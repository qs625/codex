const path = require("node:path");
const { randomUUID } = require("node:crypto");

const INTENT_VERSION = 3;
const MAX_INTENT_RECORDS = 32;
const MAX_REQUEST_ID_BYTES = 256;
const RECOVERY_LEASE_MS = 60_000;
const RECOVERABLE_PHASES = new Set([
  "received",
  "executing",
  "awaiting_candidate",
  "proof_unavailable",
  "failed",
  "completed",
]);
const PARTICIPANT_RECOVERY_FAILURE_REASONS = new Set([
  "runtime_restart_participant_recovery_failed",
]);
const MAX_RECOVERY_FAILURE_THREAD_IDS = 100;
const MAX_RECOVERY_FAILURE_THREAD_ID_LENGTH = 256;

function createRuntimeRestartIntentStore(
  filePath,
  { fs, now = Date.now, createId = randomUUID } = {},
) {
  let updateQueue = Promise.resolve();

  const transact = (mutate) => {
    const operation = updateQueue.then(async () => {
      const state = await readState(filePath, fs);
      const result = await mutate(state);
      pruneRecords(state);
      await atomicWriteState(filePath, state, fs, createId);
      return result;
    });
    updateQueue = operation.catch(() => {});
    return operation;
  };

  return {
    accept(notification) {
      const input = normalizeNotification(notification);
      if (input.kind === "unsupported") {
        return transact((state) => {
          const duplicate = state.records.find(
            (record) => record.requestId === input.requestId,
          );
          if (duplicate) {
            return {
              kind: "unsupported",
              duplicate: true,
              reason: duplicate.error ?? input.reason,
              record: { ...duplicate, phase: effectivePhase(duplicate) },
            };
          }
          const timestamp = now();
          const record = {
            requestId: input.requestId,
            requestedByThreadId: input.requestedByThreadId,
            reason: input.requestedReason,
            phase: "failed",
            createdAtMs: timestamp,
            updatedAtMs: timestamp,
            error: input.reason,
          };
          state.records.push(record);
          return {
            kind: "unsupported",
            reason: input.reason,
            record: { ...record },
          };
        });
      }
      if (!input.ok) {
        return Promise.resolve(input);
      }
      return transact((state) => {
        const duplicate = state.records.find(
          (record) => record.requestId === input.requestId,
        );
        if (duplicate) {
          return { kind: "duplicate", record: { ...duplicate } };
        }

        const active = state.records.find(
          (record) =>
            !record.coalescedInto &&
            (effectivePhase(record) === "received" ||
              effectivePhase(record) === "executing"),
        );
        const timestamp = now();
        const record = {
          ...input,
          phase: "received",
          createdAtMs: timestamp,
          updatedAtMs: timestamp,
          ...(active ? { coalescedInto: active.requestId } : {}),
        };
        state.records.push(record);
        return {
          kind: active ? "coalesced" : "execute",
          record: { ...record },
          executingRequestId: active?.requestId ?? input.requestId,
        };
      });
    },

    updateGroup(
      requestId,
      phase,
      error = null,
      completedByHostInstanceId = null,
    ) {
      return transact((state) => {
        const updated = [];
        const timestamp = now();
        for (const record of state.records) {
          if (
            record.requestId !== requestId &&
            record.coalescedInto !== requestId
          ) {
            continue;
          }
          if (record.phase === "consumed") {
            continue;
          }
          if (record.phase === "recovering") {
            record.recoveryPhase = phase;
          } else {
            record.phase = phase;
          }
          record.updatedAtMs = timestamp;
          if (error) {
            record.error = error;
          } else {
            delete record.error;
          }
          if (phase === "completed" && completedByHostInstanceId) {
            record.completedByHostInstanceId = completedByHostInstanceId;
          } else if (phase !== "completed") {
            delete record.completedByHostInstanceId;
          }
          updated.push({ ...record, phase: effectivePhase(record) });
        }
        return updated;
      });
    },

    recordExpectedCandidate(
      requestId,
      expectation,
      handoffRecordedByHostInstanceId = null,
    ) {
      const normalizedExpectation = normalizeExpectedCandidate(expectation);
      return transact((state) => {
        const updated = [];
        const timestamp = now();
        const nextPhase = "awaiting_candidate";
        for (const record of state.records) {
          if (
            record.requestId !== requestId &&
            record.coalescedInto !== requestId
          ) {
            continue;
          }
          if (record.phase === "consumed") {
            continue;
          }
          if (record.phase === "recovering") {
            record.recoveryPhase = nextPhase;
          } else {
            record.phase = nextPhase;
          }
          record.expectedActivationId =
            normalizedExpectation.expectedActivationId;
          record.expectedReleaseId = normalizedExpectation.expectedReleaseId;
          delete record.error;
          if (handoffRecordedByHostInstanceId) {
            record.handoffRecordedByHostInstanceId =
              handoffRecordedByHostInstanceId;
          }
          delete record.outcomePhase;
          delete record.outcomeProof;
          record.updatedAtMs = timestamp;
          updated.push({ ...record, phase: effectivePhase(record) });
        }
        return updated;
      });
    },

    recordPrepareReport(requestId, report) {
      const normalized = normalizePrepareReport(report);
      return transact((state) => {
        const updated = [];
        const timestamp = now();
        for (const record of state.records) {
          if (
            record.requestId !== requestId &&
            record.coalescedInto !== requestId
          ) {
            continue;
          }
          record.prepareReport = normalized;
          record.updatedAtMs = timestamp;
          updated.push({ ...record, phase: effectivePhase(record) });
        }
        return updated;
      });
    },

    claimRecoverable(
      claimId,
      currentHostInstanceId = null,
      requestedByThreadId = null,
      recoverablePhases = RECOVERABLE_PHASES,
    ) {
      return transact((state) => {
        const timestamp = now();
        const claimed = [];
        for (const group of groupRecordsByPrimaryRequest(state.records)) {
          if (
            requestedByThreadId &&
            !group.some(
              (record) =>
                record.requestedByThreadId === requestedByThreadId,
            )
          ) {
            continue;
          }
          const candidates = group.filter(
            (record) =>
              typeof record.requestedByThreadId === "string" &&
              record.requestedByThreadId.length > 0 &&
              recoverablePhases.has(effectivePhase(record)),
          );
          if (candidates.length === 0) {
            continue;
          }
          const consumed = group.find(
            (record) => record.phase === "consumed",
          );
          if (consumed) {
            for (const record of candidates) {
              consumeFromGroupOutcome(record, consumed, timestamp);
            }
            continue;
          }
          if (
            candidates.some(
              (record) =>
                !canClaimRecord(
                  record,
                  timestamp,
                  currentHostInstanceId,
                ),
            )
          ) {
            continue;
          }
          for (const record of candidates) {
            claimed.push(
              claimRecord(
                record,
                claimId,
                timestamp,
                RECOVERY_LEASE_MS,
                currentHostInstanceId,
              ),
            );
          }
        }
        return claimed;
      });
    },

    consumeClaims(requestIds, claimId, outcome = null) {
      return transact((state) => {
        const requested = new Set(requestIds);
        const records = state.records.filter((record) =>
          requested.has(record.requestId),
        );
        if (
          records.length !== requested.size ||
          records.some(
            (record) =>
              record.phase !== "recovering" ||
              record.recoveryClaimId !== claimId,
          )
        ) {
          return null;
        }
        const timestamp = now();
        return records.map((record) => {
          record.outcomePhase =
            normalizeString(outcome?.phase) ?? record.recoveryPhase;
          if (outcome?.proof && typeof outcome.proof === "object") {
            record.outcomeProof = outcome.proof;
          } else {
            delete record.outcomeProof;
          }
          record.phase = "consumed";
          record.updatedAtMs = timestamp;
          clearRecoveryClaim(record);
          return { ...record };
        });
      });
    },

    releaseClaims(requestIds, claimId) {
      return transact((state) => {
        const requested = new Set(requestIds);
        const records = state.records.filter((record) =>
          requested.has(record.requestId),
        );
        if (
          records.length !== requested.size ||
          records.some(
            (record) =>
              record.phase !== "recovering" ||
              record.recoveryClaimId !== claimId,
          )
        ) {
          return null;
        }
        const timestamp = now();
        return records.map((record) => {
          record.phase = record.recoveryPhase;
          record.updatedAtMs = timestamp;
          clearRecoveryClaim(record);
          return { ...record };
        });
      });
    },

    async recoverable(
      requestedByThreadId = null,
      recoverablePhases = RECOVERABLE_PHASES,
    ) {
      await updateQueue;
      const state = await readState(filePath, fs);
      return state.records
        .filter((record) => {
          const phase =
            record.phase === "recovering" ? record.recoveryPhase : record.phase;
          return (
            recoverablePhases.has(phase) &&
            typeof record.requestedByThreadId === "string" &&
            record.requestedByThreadId.length > 0 &&
            (!requestedByThreadId ||
              record.requestedByThreadId === requestedByThreadId)
          );
        })
        .map((record) => ({
          ...record,
          phase:
            record.phase === "recovering" ? record.recoveryPhase : record.phase,
        }));
    },
  };
}

function createRuntimeRestartController({
  store,
  execute,
  recover,
  recoverParticipants,
  inspectLauncherStatus,
  broadcastStatus,
  hostInstanceId = randomUUID(),
  logger = console,
} = {}) {
  const inFlight = new Set();
  const handoffByRequestId = new Map();
  const recoveryClaimId = randomUUID();
  const currentRequestIdByThread = new Map();
  const terminalThreadIds = new Set();
  let recoverPendingPromise = null;

  const recoverFailedAfterTerminal = async (requestedByThreadId) => {
    const threadId = normalizeString(requestedByThreadId);
    if (!threadId || !terminalThreadIds.has(threadId)) {
      return emptyRecoveryResult();
    }
    const result = await recoverPendingRuntimeRestarts({
      store,
      recover,
      recoverParticipants,
      inspectLauncherStatus,
      logger,
      claimId: recoveryClaimId,
      hostInstanceId,
      requestedByThreadId: threadId,
      recoverablePhases: new Set(["failed"]),
    });
    if (
      result.recoveredThreadIds.includes(threadId) &&
      !result.failedThreadIds.includes(threadId)
    ) {
      terminalThreadIds.delete(threadId);
    }
    return result;
  };

  const recoverFailedRecordsAfterTerminal = async (records) => {
    const threadIds = [
      ...new Set(
        records
          .map((record) => normalizeString(record.requestedByThreadId))
          .filter(Boolean),
      ),
    ];
    await Promise.all(
      threadIds.map((threadId) => recoverFailedAfterTerminal(threadId)),
    );
  };

  const clearTerminalRecords = (records) => {
    for (const record of records) {
      const threadId = normalizeString(record.requestedByThreadId);
      if (
        threadId &&
        currentRequestIdByThread.get(threadId) === record.requestId
      ) {
        terminalThreadIds.delete(threadId);
      }
    }
  };

  return {
    async handle(notification) {
      const input = normalizeNotification(notification);
      if (input.ok || input.kind === "unsupported") {
        const currentRequestId = currentRequestIdByThread.get(
          input.requestedByThreadId,
        );
        if (currentRequestId !== input.requestId) {
          currentRequestIdByThread.set(
            input.requestedByThreadId,
            input.requestId,
          );
          terminalThreadIds.delete(input.requestedByThreadId);
        }
      }
      let admission;
      try {
        admission = await store.accept(notification);
      } catch (error) {
        const reason = `Failed to persist runtime restart intent: ${errorMessage(error)}`;
        const failedRecord = {
          requestId: normalizeString(notification?.params?.requestId) ?? "",
          requestedByThreadId: normalizeString(
            notification?.params?.requestedByThreadId,
          ),
          phase: "failed",
          error: reason,
        };
        reportFailure(broadcastStatus, failedRecord, reason);
        return { ok: false, persisted: false, reason };
      }

      if (admission.kind === "invalid") {
        reportFailure(broadcastStatus, admission, admission.reason);
        return { ok: false, persisted: false, reason: admission.reason };
      }
      if (admission.kind === "unsupported") {
        reportFailure(broadcastStatus, admission.record, admission.reason);
        return {
          ok: false,
          unsupported: true,
          persisted: true,
          reason: admission.reason,
          record: admission.record,
        };
      }
      if (admission.kind === "duplicate") {
        reportProgress(broadcastStatus, admission.record);
        const executingRequestId =
          normalizeString(admission.record.coalescedInto) ??
          admission.record.requestId;
        return {
          ok: admission.record.phase !== "failed",
          duplicate: true,
          persisted: true,
          record: admission.record,
          handoff:
            handoffByRequestId.get(executingRequestId)?.promise ??
            settledHandoffForRecord(admission.record),
        };
      }
      if (admission.kind === "coalesced") {
        reportProgress(broadcastStatus, admission.record);
        return {
          ok: true,
          coalesced: true,
          persisted: true,
          record: admission.record,
          handoff:
            handoffByRequestId.get(admission.executingRequestId)?.promise ??
            settledHandoffForRecord(admission.record),
        };
      }

      const handoff = createDeferred();
      handoffByRequestId.set(admission.record.requestId, handoff);
      const execution = runAcceptedRestart({
        broadcastStatus,
        execute,
        logger,
        notification,
        clearTerminalRecords,
        recoverFailedRecordsAfterTerminal,
        hostInstanceId,
        requestId: admission.record.requestId,
        settleHandoff: handoff.resolve,
        store,
      });
      reportProgress(broadcastStatus, admission.record);
      inFlight.add(execution);
      void execution
        .catch((error) => {
          logger.error?.(
            "[prototype] failed to persist runtime restart outcome",
            JSON.stringify({
              requestId: admission.record.requestId,
              reason: errorMessage(error),
            }),
          );
        })
        .finally(() => {
          inFlight.delete(execution);
          if (
            handoffByRequestId.get(admission.record.requestId) === handoff
          ) {
            handoffByRequestId.delete(admission.record.requestId);
          }
        });
      return {
        ok: true,
        persisted: true,
        record: admission.record,
        handoff: handoff.promise,
      };
    },

    recoverPending() {
      if (!recoverPendingPromise) {
        recoverPendingPromise = recoverPendingRuntimeRestarts({
          store,
          recover,
          recoverParticipants,
          inspectLauncherStatus,
          logger,
          claimId: recoveryClaimId,
          hostInstanceId,
        }).finally(() => {
          recoverPendingPromise = null;
        });
      }
      return recoverPendingPromise;
    },

    recoverPendingForThread(requestedByThreadId) {
      const threadId = normalizeString(requestedByThreadId);
      if (!threadId) {
        return Promise.resolve(emptyRecoveryResult());
      }
      terminalThreadIds.add(threadId);
      return recoverFailedAfterTerminal(threadId);
    },

    async waitForIdle() {
      await Promise.allSettled([...inFlight]);
    },
  };
}

async function runAcceptedRestart({
  broadcastStatus,
  clearTerminalRecords,
  execute,
  logger,
  notification,
  recoverFailedRecordsAfterTerminal,
  hostInstanceId,
  requestId,
  settleHandoff,
  store,
}) {
  try {
    const executingRecords = await store.updateGroup(requestId, "executing");
    reportProgress(broadcastStatus, executingRecords[0]);
    let expectedCandidateRecords = null;
    const markExpectedRestartHandoffReady = async (expectation) => {
      const records = await store.recordExpectedCandidate(
        requestId,
        expectation,
        hostInstanceId,
      );
      expectedCandidateRecords = records;
      reportProgress(broadcastStatus, records[0]);
      clearTerminalRecords(records);
      settleHandoff({
        ok: true,
        persisted: true,
        restarting: true,
        record: records[0],
      });
      return records;
    };
    const markRuntimeRestartPrepared = async (report) => {
      const records = await store.recordPrepareReport(requestId, report);
      if (records.length === 0) {
        throw new Error("Runtime restart prepare report has no durable intent");
      }
      reportProgress(broadcastStatus, records[0]);
      return records;
    };
    const result = await execute(notification, {
      markExpectedRestartHandoffReady,
      markRuntimeRestartPrepared,
    });
    if (result?.ok) {
      if (!expectedCandidateRecords) {
        const fallbackExpectation =
          expectedCandidateFromExecutionResult(result);
        if (fallbackExpectation) {
          expectedCandidateRecords = await store.recordExpectedCandidate(
            requestId,
            fallbackExpectation,
            hostInstanceId,
          );
          settleHandoff({
            ok: true,
            persisted: true,
            restarting: true,
            record: expectedCandidateRecords[0],
          });
        } else {
          const reason =
            "Runtime restart exited without durable expected activation and release identity";
          expectedCandidateRecords = await store.updateGroup(
            requestId,
            "proof_unavailable",
            reason,
          );
          settleHandoff({
            ok: false,
            persisted: true,
            restarting: false,
            reason,
            record: expectedCandidateRecords[0],
          });
        }
      }
      reportProgress(broadcastStatus, expectedCandidateRecords[0]);
      clearTerminalRecords(expectedCandidateRecords);
      return;
    }
    const reason = result?.reason ?? "Runtime restart failed";
    const records = await store.updateGroup(requestId, "failed", reason);
    settleHandoff({
      ok: false,
      unsupported: result?.unsupported === true,
      persisted: true,
      restarting: false,
      reason,
      record: records[0],
    });
    if (records.length > 0) {
      reportFailure(broadcastStatus, records[0], reason);
    }
    await recoverFailedRecordsAfterTerminal(records);
  } catch (error) {
    const reason = errorMessage(error);
    logger.error?.(
      "[prototype] runtime restart execution failed",
      JSON.stringify({ requestId, reason }),
    );
    let records;
    try {
      records = await store.updateGroup(requestId, "failed", reason);
    } catch (persistError) {
      const failureReason = `${reason}; failed to persist failure outcome: ${errorMessage(persistError)}`;
      const record = failureRecord(notification, requestId, failureReason);
      reportFailure(broadcastStatus, record, failureReason);
      settleHandoff({
        ok: false,
        persisted: false,
        restarting: false,
        reason: failureReason,
        record,
      });
      return;
    }
    settleHandoff({
      ok: false,
      persisted: true,
      restarting: false,
      reason,
      record: records[0],
    });
    reportFailure(broadcastStatus, records[0], reason);
    await recoverFailedRecordsAfterTerminal(records);
  }
}

function createDeferred() {
  let resolve;
  const promise = new Promise((resolvePromise) => {
    resolve = resolvePromise;
  });
  return { promise, resolve };
}

function settledHandoffForRecord(record) {
  const phase = effectivePhase(record);
  if (
    phase === "awaiting_candidate" &&
    normalizeString(record?.expectedActivationId) &&
    normalizeString(record?.expectedReleaseId)
  ) {
    return Promise.resolve({
      ok: true,
      duplicate: true,
      persisted: true,
      restarting: true,
      record,
    });
  }
  return Promise.resolve({
    ok: false,
    duplicate: true,
    persisted: true,
    restarting: false,
    reason:
      record?.error ??
      "Runtime restart intent has no executor-owned durable handoff",
    record,
  });
}

async function recoverPendingRuntimeRestarts({
  store,
  recover,
  recoverParticipants,
  inspectLauncherStatus,
  logger = console,
  claimId = randomUUID(),
  hostInstanceId = randomUUID(),
  requestedByThreadId = null,
  recoverablePhases = RECOVERABLE_PHASES,
}) {
  const recoveredThreadIds = [];
  const failedThreadIds = [];
  const recoveryOutcomes = [];
  const records = await store.claimRecoverable(
    claimId,
    hostInstanceId,
    requestedByThreadId,
    recoverablePhases,
  );
  const expectedRecords = [
    ...records,
    ...(await store.recoverable(requestedByThreadId, recoverablePhases)),
  ];
  for (const group of groupRecoveryRecords(records)) {
    const recovery = await recoverClaimedGroup(
      store,
      group,
      claimId,
      recover,
      recoverParticipants,
      inspectLauncherStatus,
      logger,
    );
    recoveryOutcomes.push({
      ...recovery.outcome,
      requestIds: group.map((candidate) => candidate.requestId).sort(),
      requestedByThreadId: group[0].requestedByThreadId,
    });
    if (recovery.disposition === "recovered") {
      recoveredThreadIds.push(group[0].requestedByThreadId);
    } else if (recovery.disposition === "failed") {
      failedThreadIds.push(group[0].requestedByThreadId);
    }
  }
  return {
    recoveredThreadIds,
    failedThreadIds,
    expectedRequestIds: restartRecoveryRequestIds(expectedRecords),
    expectedThreadIds: [
      ...new Set(expectedRecords.map((record) => record.requestedByThreadId)),
    ],
    recoveryOutcomes,
    recoveryOccurrenceId: restartRecoveryOccurrenceId(expectedRecords),
    focusThreadId: recoveredThreadIds[0] ?? null,
  };
}

function restartRecoveryRequestIds(records) {
  return [
    ...new Set(
      records
        .map(
          (record) => normalizeString(record.coalescedInto) ?? record.requestId,
        )
        .filter(Boolean),
    ),
  ].sort();
}

function restartRecoveryOccurrenceId(records) {
  const requestIds = restartRecoveryRequestIds(records);
  return requestIds.length > 0
    ? `runtime-restart:${requestIds.join(",")}`
    : null;
}

function recoverRuntimeRestartAfterThreadTerminal(controller, notification) {
  const threadId = normalizeString(notification?.params?.threadId);
  if (
    notification?.method !== "thread/status/changed" ||
    notification?.params?.lifecycleStatus?.type !== "final" ||
    !threadId
  ) {
    return Promise.resolve(emptyRecoveryResult());
  }
  return controller.recoverPendingForThread(threadId);
}

function emptyRecoveryResult() {
  return {
    recoveredThreadIds: [],
    failedThreadIds: [],
    expectedRequestIds: [],
    expectedThreadIds: [],
    recoveryOutcomes: [],
    recoveryOccurrenceId: null,
    focusThreadId: null,
  };
}

function groupRecoveryRecords(records) {
  return groupRecordsByPrimaryRequest(records).map((group) =>
    group.sort((left, right) => {
      const leftIsCoalesced = left.coalescedInto ? 1 : 0;
      const rightIsCoalesced = right.coalescedInto ? 1 : 0;
      return leftIsCoalesced - rightIsCoalesced;
    }),
  );
}

function groupRecordsByPrimaryRequest(records) {
  const groups = new Map();
  for (const record of records) {
    const primaryRequestId = record.coalescedInto ?? record.requestId;
    const group = groups.get(primaryRequestId) ?? [];
    group.push(record);
    groups.set(primaryRequestId, group);
  }
  return [...groups.values()];
}

async function recoverClaimedGroup(
  store,
  records,
  claimId,
  recover,
  recoverParticipants,
  inspectLauncherStatus,
  logger,
) {
  const record = records[0];
  const requestIds = records.map((candidate) => candidate.requestId);
  const outcome = await resolveRecoveryOutcome(record, inspectLauncherStatus);
  if (!outcome.terminal) {
    await store.releaseClaims(requestIds, claimId);
    return { disposition: "pending", outcome: outcome.proof };
  }
  let participantFailure = null;
  if (typeof recoverParticipants === "function") {
    try {
      const participantRecovery = await recoverParticipants({
        ...record,
        phase: outcome.phase,
        outcomeProof: outcome.proof,
        recoveryRecords: records,
      });
      const failedThreadIds = normalizeRecoveryFailureThreadIds(
        participantRecovery?.failedThreadIds,
      );
      if (failedThreadIds.length > 0) {
        participantFailure = {
          reason: "runtime_restart_participant_recovery_failed",
          failedThreadIds,
          detail: "one or more participant recoveries remain retryable",
        };
      }
    } catch (error) {
      const proposedReason = normalizeString(error?.reason);
      const reason = PARTICIPANT_RECOVERY_FAILURE_REASONS.has(proposedReason)
        ? proposedReason
        : "runtime_restart_participant_recovery_failed";
      participantFailure = {
        reason,
        failedThreadIds: normalizeRecoveryFailureThreadIds(
          error?.failedThreadIds,
        ),
        detail: errorMessage(error),
      };
    }
  }
  if (participantFailure) {
    logger.warn?.(
      "[prototype] failed to recover runtime restart participants",
      JSON.stringify({
        requestIds,
        threadId: record.requestedByThreadId,
        reason: participantFailure.reason,
        failedThreadIds: participantFailure.failedThreadIds,
        detail: participantFailure.detail,
      }),
    );
  }
  if (typeof recover !== "function" || !record?.requestedByThreadId) {
    await store.releaseClaims(requestIds, claimId);
    return participantFailure
      ? participantRecoveryFailureOutcome(participantFailure, outcome.proof)
      : { disposition: "failed", outcome: outcome.proof };
  }
  try {
    await recover({
      ...record,
      phase: outcome.phase,
      outcomeProof: outcome.proof,
      recoveryRecords: records,
    });
    if (participantFailure) {
      await store.releaseClaims(requestIds, claimId);
      return participantRecoveryFailureOutcome(
        participantFailure,
        outcome.proof,
      );
    }
    const consumed = await store.consumeClaims(requestIds, claimId, {
      phase: outcome.phase,
      proof: outcome.proof,
    });
    if (!consumed) {
      logger.warn?.(
        "[prototype] runtime restart recovery claim was lost before consumption",
        JSON.stringify({
          requestIds,
          threadId: record.requestedByThreadId,
        }),
      );
      return { disposition: "failed", outcome: outcome.proof };
    }
    return { disposition: "recovered", outcome: outcome.proof };
  } catch (error) {
    await store.releaseClaims(requestIds, claimId).catch(() => {});
    logger.warn?.(
      "[prototype] failed to recover runtime restart intent",
      JSON.stringify({
        requestIds,
        threadId: record.requestedByThreadId,
        reason: errorMessage(error),
      }),
    );
    return { disposition: "failed", outcome: outcome.proof };
  }
}

function participantRecoveryFailureOutcome(failure, outcomeProof) {
  return {
    disposition: "failed",
    outcome: {
      kind: "participant_recovery_failed",
      retryable: true,
      reason: failure.reason,
      failedThreadIds: failure.failedThreadIds,
      outcomeProof,
    },
  };
}

function normalizeRecoveryFailureThreadIds(threadIds) {
  return Array.isArray(threadIds)
    ? [
        ...new Set(
          threadIds
            .map(normalizeString)
            .filter(
              (threadId) =>
                threadId &&
                threadId.length <= MAX_RECOVERY_FAILURE_THREAD_ID_LENGTH,
            ),
        ),
      ].slice(0, MAX_RECOVERY_FAILURE_THREAD_IDS)
    : [];
}

async function resolveRecoveryOutcome(record, inspectLauncherStatus) {
  if (record?.phase === "failed") {
    return {
      terminal: true,
      phase: "failed",
      proof: {
        kind: "failed",
        reason: normalizeString(record.error) ?? "Runtime restart failed",
      },
    };
  }
  const expectedActivationId = normalizeString(record?.expectedActivationId);
  const expectedReleaseId = normalizeString(record?.expectedReleaseId);
  if (!expectedActivationId || !expectedReleaseId) {
    return {
      terminal: false,
      phase: "proof_unavailable",
      proof: {
        kind: "proof_unavailable",
        retryable: true,
        reason:
          "Runtime restart handoff has not recorded durable expected activation and release identity",
      },
    };
  }
  if (typeof inspectLauncherStatus !== "function") {
    return {
      terminal: false,
      phase: "proof_unavailable",
      proof: {
        kind: "proof_unavailable",
        retryable: true,
        expectedActivationId,
        expectedReleaseId,
        reason: "Runtime launcher status is unavailable",
      },
    };
  }
  try {
    const status = await inspectLauncherStatus(record);
    const proof = evaluateRuntimeRestartProof(record, status);
    if (proof.kind === "selected_current") {
      return { terminal: true, phase: "completed", proof };
    }
    if (proof.kind === "fallback") {
      return { terminal: true, phase: "fallback", proof };
    }
    return {
      terminal: proof.kind === "proof_unavailable" && proof.retryable === false,
      phase: proof.kind,
      proof,
    };
  } catch (error) {
    return {
      terminal: false,
      phase: "proof_unavailable",
      proof: {
        kind: "proof_unavailable",
        retryable: true,
        expectedActivationId,
        expectedReleaseId,
        reason: `Runtime launcher status could not be read: ${errorMessage(error)}`,
      },
    };
  }
}

function evaluateRuntimeRestartProof(record, status) {
  const expectedActivationId = normalizeString(record?.expectedActivationId);
  const expectedReleaseId = normalizeString(record?.expectedReleaseId);
  if (!expectedActivationId || !expectedReleaseId) {
    return {
      kind: "proof_unavailable",
      retryable: false,
      reason:
        "Runtime restart intent is missing expected activation or release identity",
    };
  }
  const current =
    status?.current && typeof status.current === "object"
      ? status.current
      : status?.control;
  if (!current || typeof current !== "object") {
    return {
      kind: "proof_unavailable",
      retryable: true,
      expectedActivationId,
      expectedReleaseId,
      reason: "Runtime launcher status has no authoritative control state",
    };
  }

  const selected = selectedIdentity(current.selected);
  const externalCurrentReleaseId =
    normalizeString(current.currentReleaseId) ??
    normalizeString(current.currentRelease) ??
    capsuleReleaseId(current.externalCurrent ?? current.currentRelease);
  const directChildReleaseId = normalizeString(current.directChild?.releaseId);
  const candidateCurrent =
    selected.kind === "external" &&
    selected.releaseId === expectedReleaseId &&
    externalCurrentReleaseId === expectedReleaseId &&
    directChildReleaseId === expectedReleaseId;
  if (candidateCurrent) {
    return {
      kind: "selected_current",
      expectedActivationId,
      expectedReleaseId,
      selectedKind: "external",
      currentReleaseId: externalCurrentReleaseId,
    };
  }

  const diagnostic = current.lastDiagnostic ?? status?.lastDiagnostic;
  const diagnosticReleaseId = normalizeString(diagnostic?.releaseId);
  if (
    selected.releaseId &&
    selected.releaseId !== expectedReleaseId &&
    directChildReleaseId === selected.releaseId
  ) {
    return {
      kind: "fallback",
      expectedActivationId,
      expectedReleaseId,
      fallbackKind: selected.kind,
      fallbackReleaseId: selected.releaseId,
      failureCode: normalizeString(diagnostic?.code),
      reason:
        (diagnosticReleaseId === expectedReleaseId
          ? normalizeString(diagnostic?.message)
          : null) ??
        "The expected Runtime Capsule failed and Launcher selected a fallback",
    };
  }

  return {
    kind: "mismatch",
    retryable: true,
    expectedActivationId,
    expectedReleaseId,
    actualSelectedKind: selected.kind,
    actualSelectedReleaseId: selected.releaseId,
    externalCurrentReleaseId,
    reason:
      "Launcher current selection does not match the expected Runtime Capsule release",
  };
}

function selectedIdentity(selected) {
  const kind = normalizeString(selected?.kind);
  return {
    kind: kind === "external" || kind === "seed" ? kind : null,
    releaseId:
      normalizeString(selected?.releaseId) ?? capsuleReleaseId(selected?.capsule),
  };
}

function capsuleReleaseId(capsule) {
  return normalizeString(capsule?.releaseId);
}

function normalizeNotification(notification) {
  const requestId = normalizeString(notification?.params?.requestId);
  const requestedByThreadId = normalizeString(
    notification?.params?.requestedByThreadId,
  );
  if (
    !requestId ||
    Buffer.byteLength(requestId, "utf8") > MAX_REQUEST_ID_BYTES ||
    !requestedByThreadId
  ) {
    return {
      kind: "invalid",
      requestId: requestId ?? "",
      requestedByThreadId,
      reason: !requestId
        ? "Invalid runtime restart requestId"
        : Buffer.byteLength(requestId, "utf8") > MAX_REQUEST_ID_BYTES
          ? `Runtime restart requestId exceeds ${MAX_REQUEST_ID_BYTES} UTF-8 bytes`
          : "Invalid runtime restart requestedByThreadId",
    };
  }
  const hasLegacyMode = Object.hasOwn(notification?.params ?? {}, "mode");
  const legacyMode = hasLegacyMode
    ? normalizeString(notification?.params?.mode)
    : null;
  if (hasLegacyMode && legacyMode !== "full") {
    return {
      kind: "invalid",
      requestId,
      requestedByThreadId,
      reason:
        legacyMode === "hot"
          ? "Hot Runtime restart is unsupported; use the complete Runtime Capsule restart."
          : "Unsupported Runtime restart mode.",
    };
  }
  return {
    ok: true,
    requestId,
    requestedByThreadId,
    reason: normalizeString(notification?.params?.reason),
  };
}

function failureRecord(notification, requestId, reason) {
  return {
    requestId,
    requestedByThreadId: normalizeString(
      notification?.params?.requestedByThreadId,
    ),
    phase: "failed",
    error: reason,
  };
}

function normalizeString(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function normalizeExpectedCandidate(expectation) {
  const expectedActivationId = normalizeString(expectation?.activationId);
  const expectedReleaseId = normalizeString(expectation?.releaseId);
  if (!expectedActivationId || !expectedReleaseId) {
    throw new Error(
      "Runtime restart handoff requires expected activation and release identity",
    );
  }
  return {
    expectedActivationId,
    expectedReleaseId,
  };
}

function normalizePrepareReport(report) {
  const status = normalizeString(report?.status);
  if (status !== "prepared" && status !== "blocked") {
    throw new Error("Runtime restart prepare report has an invalid status");
  }
  if (!Array.isArray(report?.threads)) {
    throw new Error("Runtime restart prepare report threads must be an array");
  }
  const seenThreadIds = new Set();
  const threads = report.threads.map((outcome) => {
        const outcomeStatus = normalizeString(outcome?.status);
        const threadId = normalizeString(
          outcome?.threadId ?? outcome?.thread_id,
        );
        const provider = normalizeString(outcome?.provider);
        if (!outcomeStatus || !threadId || !provider) {
          throw new Error("Runtime restart prepare report has an invalid outcome");
        }
        if (
          outcomeStatus !== "interrupted" &&
          outcomeStatus !== "no_active_turn" &&
          outcomeStatus !== "unsupported_external" &&
          outcomeStatus !== "failed"
        ) {
          throw new Error(
            "Runtime restart prepare report has an invalid outcome status",
          );
        }
        const turnId = normalizeString(outcome?.turnId ?? outcome?.turn_id);
        if (outcomeStatus === "interrupted" && (!turnId || provider !== "native")) {
          throw new Error(
            "Runtime restart interrupted outcome requires native provider and turn id",
          );
        }
        if (seenThreadIds.has(threadId)) {
          throw new Error(
            "Runtime restart prepare report has duplicate thread outcomes",
          );
        }
        const message = normalizeString(outcome?.message);
        if (outcomeStatus === "failed" && !message) {
          throw new Error(
            "Runtime restart failed outcome requires a message",
          );
        }
        seenThreadIds.add(threadId);
        return {
          status: outcomeStatus,
          threadId,
          provider,
          ...(turnId ? { turnId } : {}),
          ...(message ? { message } : {}),
        };
      });
  return { status, sealed: report?.sealed === true, threads };
}

function expectedCandidateFromExecutionResult(result) {
  const activationId = normalizeString(result?.activationId);
  const releaseId = normalizeString(result?.releaseId);
  if (!activationId || !releaseId) {
    return null;
  }
  return {
    activationId,
    releaseId,
  };
}

function claimRecord(
  record,
  claimId,
  timestamp,
  leaseMs,
  currentHostInstanceId = null,
) {
  if (!canClaimRecord(record, timestamp, currentHostInstanceId)) {
    return null;
  }
  const recovering = record.phase === "recovering";
  const recoveryPhase = recovering ? record.recoveryPhase : record.phase;
  record.phase = "recovering";
  record.recoveryPhase = recoveryPhase;
  record.recoveryClaimId = claimId;
  record.recoveryLeaseExpiresAtMs = timestamp + leaseMs;
  record.updatedAtMs = timestamp;
  return { ...record, phase: recoveryPhase };
}

function canClaimRecord(
  record,
  timestamp,
  currentHostInstanceId = null,
) {
  const recovering =
    record.phase === "recovering" &&
    typeof record.recoveryPhase === "string" &&
    RECOVERABLE_PHASES.has(record.recoveryPhase);
  if (
    recovering &&
    Number.isFinite(record.recoveryLeaseExpiresAtMs) &&
    record.recoveryLeaseExpiresAtMs > timestamp
  ) {
    return false;
  }
  const recoveryPhase = recovering ? record.recoveryPhase : record.phase;
  if (!RECOVERABLE_PHASES.has(recoveryPhase)) {
    return false;
  }
  if (
    (recoveryPhase === "completed" ||
      recoveryPhase === "awaiting_candidate" ||
      recoveryPhase === "proof_unavailable") &&
    currentHostInstanceId &&
    (record.completedByHostInstanceId === currentHostInstanceId ||
      record.handoffRecordedByHostInstanceId === currentHostInstanceId)
  ) {
    return false;
  }
  return true;
}

function consumeFromGroupOutcome(record, consumed, timestamp) {
  record.phase = "consumed";
  record.outcomePhase =
    normalizeString(consumed.outcomePhase) ?? "proof_unavailable";
  if (consumed.outcomeProof && typeof consumed.outcomeProof === "object") {
    record.outcomeProof = consumed.outcomeProof;
  } else {
    delete record.outcomeProof;
  }
  record.updatedAtMs = timestamp;
  clearRecoveryClaim(record);
}

function clearRecoveryClaim(record) {
  delete record.recoveryPhase;
  delete record.recoveryClaimId;
  delete record.recoveryLeaseExpiresAtMs;
}

function effectivePhase(record) {
  return record.phase === "recovering" &&
    typeof record.recoveryPhase === "string"
    ? record.recoveryPhase
    : record.phase;
}

async function readState(filePath, fs) {
  try {
    const parsed = JSON.parse(await fs.readFile(filePath, "utf8"));
    return {
      version: INTENT_VERSION,
      records: Array.isArray(parsed?.records)
        ? parsed.records.flatMap(normalizeStoredRecord)
        : [],
    };
  } catch (error) {
    if (error?.code === "ENOENT") {
      return { version: INTENT_VERSION, records: [] };
    }
    throw error;
  }
}

async function atomicWriteState(filePath, state, fs, createId) {
  const directory = path.dirname(filePath);
  const temporaryPath = path.join(
    directory,
    `.${path.basename(filePath)}.${createId()}.tmp`,
  );
  await fs.mkdir(directory, { recursive: true });
  let handle;
  try {
    handle = await fs.open(temporaryPath, "wx", 0o600);
    await handle.writeFile(`${JSON.stringify(state, null, 2)}\n`, "utf8");
    await handle.sync();
    await handle.close();
    handle = null;
    await fs.rename(temporaryPath, filePath);
    await syncDirectoryBestEffort(directory, fs);
  } catch (error) {
    await handle?.close().catch(() => {});
    await fs.unlink(temporaryPath).catch(() => {});
    throw error;
  }
}

async function syncDirectoryBestEffort(directory, fs) {
  let handle;
  try {
    handle = await fs.open(directory, "r");
    await handle.sync();
  } catch {
    // Some platforms do not support fsync on directory handles.
  } finally {
    await handle?.close().catch(() => {});
  }
}

function pruneRecords(state) {
  if (state.records.length <= MAX_INTENT_RECORDS) {
    return;
  }
  const durableRecords = state.records.filter((record) =>
    RECOVERABLE_PHASES.has(effectivePhase(record)),
  );
  const auditRecords = state.records.filter(
    (record) => !RECOVERABLE_PHASES.has(effectivePhase(record)),
  );
  const auditLimit = Math.max(
    0,
    MAX_INTENT_RECORDS - durableRecords.length,
  );
  const retainedAuditRecords =
    auditLimit === 0 ? [] : auditRecords.slice(-auditLimit);
  const retained = new Set([...durableRecords, ...retainedAuditRecords]);
  state.records = state.records.filter((record) => retained.has(record));
}

function normalizeStoredRecord(record) {
  if (
    !record ||
    typeof record.requestId !== "string" ||
    typeof record.phase !== "string"
  ) {
    return [];
  }
  if (
    Object.hasOwn(record, "mode") &&
    normalizeString(record.mode) !== "full"
  ) {
    return [];
  }
  const normalized = { ...record };
  delete normalized.mode;
  if (
    normalized.phase === "consumed" &&
    normalized.outcomePhase === "completed" &&
    (!normalizeString(normalized.expectedActivationId) ||
      !normalizeString(normalized.expectedReleaseId) ||
      normalized.outcomeProof?.kind !== "selected_current")
  ) {
    normalized.outcomePhase = "proof_unavailable";
    normalized.outcomeProof = {
      kind: "proof_unavailable",
      retryable: false,
      reason:
        "Legacy completed restart outcome had no authoritative current selection proof",
    };
    delete normalized.completedByHostInstanceId;
  }
  return [normalized];
}

function reportFailure(broadcastStatus, record, reason) {
  broadcastStatus?.({
    runtimeRestart: restartProgressSnapshot(record, "failed", reason),
    lifecycle: {
      type: "clientRelaunch",
      phase: "failed",
      requestId: record?.requestId ?? "",
      reason,
    },
    relaunch: {
      ok: false,
      relaunching: false,
      reason,
    },
  });
}

function reportProgress(broadcastStatus, record, phase = null, reason = null) {
  const snapshot = restartProgressSnapshot(record, phase, reason);
  if (!snapshot) {
    return;
  }
  broadcastStatus?.({ runtimeRestart: snapshot });
}

function restartProgressSnapshot(record, phase = null, reason = null) {
  const requestId = normalizeString(record?.requestId);
  if (!requestId) {
    return null;
  }
  const resolvedPhase =
    phase ??
    (record?.phase === "consumed"
      ? (normalizeString(record?.outcomePhase) ?? "proof_unavailable")
      : effectivePhase(record));
  return {
    requestId,
    requestedByThreadId: normalizeString(record?.requestedByThreadId),
    phase: resolvedPhase,
    reason:
      normalizeString(reason) ??
      normalizeString(record?.outcomeProof?.reason) ??
      normalizeString(record?.error) ??
      normalizeString(record?.reason),
    createdAtMs: Number.isFinite(record?.createdAtMs)
      ? record.createdAtMs
      : null,
    updatedAtMs: Number.isFinite(record?.updatedAtMs)
      ? record.updatedAtMs
      : null,
    coalescedInto: normalizeString(record?.coalescedInto),
    activationId: normalizeString(record?.expectedActivationId),
    releaseId: normalizeString(record?.expectedReleaseId),
    proof:
      record?.outcomeProof && typeof record.outcomeProof === "object"
        ? record.outcomeProof
        : null,
  };
}

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}

module.exports = {
  createRuntimeRestartController,
  createRuntimeRestartIntentStore,
  evaluateRuntimeRestartProof,
  MAX_REQUEST_ID_BYTES,
  recoverRuntimeRestartAfterThreadTerminal,
};
