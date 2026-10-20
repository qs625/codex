const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

function createThreadAutoResumeCoordinator({
  readThread,
  subscribeThread,
  sendResumeInput,
  sendRequesterInput = sendResumeInput,
  stateStore,
  logger = console,
} = {}) {
  const inFlightKeys = new Set();
  const completedKeys = new Set();

  return {
    async deliverRestartParticipantRecovery({
      threadId,
      turnId,
      recoveryOccurrenceId,
    } = {}) {
      const occurrenceId =
        normalizeAutoResumeOccurrenceId(recoveryOccurrenceId);
      const key = autoResumeFingerprint({ id: threadId }, occurrenceId);
      if (!key || !normalizeAutoResumeOccurrenceId(turnId)) {
        throw new Error(
          "restart participant recovery requires a thread, turn, and occurrence",
        );
      }
      if (inFlightKeys.has(key)) {
        throw new Error(
          `restart participant recovery is already in flight for ${threadId}`,
        );
      }
      inFlightKeys.add(key);
      try {
        if (await hasCompletedAutoResume(stateStore, key)) {
          completedKeys.add(key);
          return { delivered: false, alreadyDelivered: true, threadId };
        }
        if (completedKeys.has(key)) {
          await markCompletedAutoResume(stateStore, key);
          return { delivered: false, alreadyDelivered: true, threadId };
        }
        const text = autoResumePromptForOccurrence(occurrenceId);
        const readResult = await readThread(threadId, true);
        const thread = readResult?.thread;
        if (!thread?.id || thread.id !== threadId) {
          throw new Error(
            `thread/read returned an invalid participant recovery snapshot for ${threadId}`,
          );
        }
        if (threadContainsUserInput(thread, text)) {
          completedKeys.add(key);
          await markCompletedAutoResume(stateStore, key);
          return { delivered: false, alreadyDelivered: true, threadId };
        }
        await subscribeThread(threadId);
        await sendResumeInput(thread, text);
        completedKeys.add(key);
        await markCompletedAutoResume(stateStore, key);
        return { delivered: true, alreadyDelivered: false, threadId };
      } finally {
        inFlightKeys.delete(key);
      }
    },
    async deliverRestartRequesterResult({
      threadId,
      recoveryOccurrenceId,
      text,
    } = {}) {
      const occurrenceId =
        normalizeAutoResumeOccurrenceId(recoveryOccurrenceId);
      const key = requesterRecoveryFingerprint(threadId, occurrenceId);
      if (!key || typeof text !== "string" || !text.trim()) {
        throw new Error("restart requester recovery requires a target and prompt");
      }
      if (inFlightKeys.has(key)) {
        throw new Error(
          `restart requester recovery is already in flight for ${threadId}`,
        );
      }
      inFlightKeys.add(key);
      try {
        if (await hasCompletedAutoResume(stateStore, key)) {
          completedKeys.add(key);
          return { delivered: false, alreadyDelivered: true, threadId };
        }
        if (completedKeys.has(key)) {
          await markCompletedAutoResume(stateStore, key);
          return { delivered: false, alreadyDelivered: true, threadId };
        }
        const readResult = await readThread(threadId, true);
        const thread = readResult?.thread;
        if (!thread?.id || thread.id !== threadId) {
          throw new Error(
            `thread/read returned an invalid requester recovery snapshot for ${threadId}`,
          );
        }
        if (threadContainsUserInput(thread, text)) {
          completedKeys.add(key);
          await markCompletedAutoResume(stateStore, key);
          return { delivered: false, alreadyDelivered: true, threadId };
        }
        await subscribeThread(threadId);
        const proof = await sendRequesterInput(thread, text);
        if (proof?.durable !== true) {
          throw new Error(
            `restart requester recovery lacks durable typed user input proof for ${threadId}`,
          );
        }
        completedKeys.add(key);
        await markCompletedAutoResume(stateStore, key);
        return { delivered: true, alreadyDelivered: false, threadId };
      } finally {
        inFlightKeys.delete(key);
      }
    },
    async runAfterRuntimeRestartRecovery({
      hasDurableRestartRecovery = false,
      recoveryOccurrenceId = null,
      threads = [],
      expectedRestart,
      exactParticipantRecovery = false,
      exactRecoveryIdentities = null,
    } = {}) {
      const occurrence = autoResumeOccurrence({
        expectedRestart,
        hasDurableRestartRecovery,
        recoveryOccurrenceId,
      });
      const occurrenceId = occurrence.id;
      if (
        !hasDurableRuntimeRestartRecovery({
          expectedRestart,
          hasDurableRestartRecovery,
          recoveryOccurrenceId: occurrenceId,
        })
      ) {
        return emptyAutoResumeResult();
      }
      return run(
        threads,
        occurrence,
        exactParticipantRecovery,
        exactRecoveryIdentities,
      );
    },
  };

  async function run(
    threads = [],
    occurrence = { id: null, source: "none" },
    exactParticipantRecovery = false,
    exactRecoveryIdentities = null,
  ) {
    const occurrenceId = occurrence.id;
    const resumedThreadIds = [];
    const reconciledThreadIds = [];
    const skippedThreadIds = [];
    const failedThreadIds = [];
    const errors = [];

    for (const thread of pickAutoResumeCandidates(threads, {
      includeFinal: exactParticipantRecovery,
    })) {
      const key = autoResumeFingerprint(thread, occurrenceId);
      if (!key || inFlightKeys.has(key)) {
        skippedThreadIds.push(thread.id);
        continue;
      }

      inFlightKeys.add(key);
      try {
        if (await hasCompletedAutoResume(stateStore, key)) {
          completedKeys.add(key);
          (exactParticipantRecovery
            ? reconciledThreadIds
            : skippedThreadIds
          ).push(thread.id);
          continue;
        }
        if (completedKeys.has(key)) {
          await markCompletedAutoResume(stateStore, key);
          (exactParticipantRecovery
            ? reconciledThreadIds
            : skippedThreadIds
          ).push(thread.id);
          continue;
        }
        const readResult = await readThread(thread.id, true);
        const restoredThread = readResult?.thread;
        if (!restoredThread?.id || restoredThread.id !== thread.id) {
          throw new Error(
            `thread/read returned an invalid recovery snapshot for ${thread.id}`,
          );
        }
        if (exactParticipantRecovery) {
          const disposition = runtimeRestartRecoveryDisposition(
            readResult,
            exactRecoveryIdentities?.[thread.id],
            occurrenceId,
          );
          if (disposition === "consumed") {
            completedKeys.add(key);
            await markCompletedAutoResume(stateStore, key);
            reconciledThreadIds.push(thread.id);
            continue;
          }
          if (disposition !== "eligible") {
            failedThreadIds.push(thread.id);
            const reason =
              disposition === "superseded"
                ? "exact_runtime_restart_receipt_superseded"
                : "exact_runtime_restart_receipt_missing_or_ambiguous";
            errors.push({
              threadId: thread.id,
              reason,
              message:
                disposition === "superseded"
                  ? "exact runtime restart receipt was superseded"
                  : "exact runtime restart receipt is missing or ambiguous",
            });
            continue;
          }
        }
        if (
          !isAutoResumeEligibleThread(restoredThread, {
            exactParticipantRecovery,
          })
        ) {
          skippedThreadIds.push(thread.id);
          continue;
        }
        await subscribeThread(thread.id);
        await sendResumeInput(
          restoredThread,
          autoResumePromptForOccurrence(occurrenceId),
        );
        completedKeys.add(key);
        await markCompletedAutoResume(stateStore, key);
        resumedThreadIds.push(thread.id);
      } catch (error) {
        failedThreadIds.push(thread.id);
        const message = error instanceof Error ? error.message : String(error);
        errors.push({ threadId: thread.id, message });
        logger.warn?.(
          "[prototype] failed to fan out restart recovery to thread",
          JSON.stringify({ threadId: thread.id, message }),
        );
      } finally {
        inFlightKeys.delete(key);
      }
    }

    return {
      resumedThreadIds,
      ...(exactParticipantRecovery ? { reconciledThreadIds } : {}),
      skippedThreadIds,
      failedThreadIds,
      errors,
      focusThreadId: resumedThreadIds[0] ?? null,
    };
  }
}

async function collectRuntimeRecoveryThreads({
  listedThreads = [],
  listLoadedThreadIds,
  logger = console,
} = {}) {
  const threadsById = new Map();
  for (const thread of listedThreads) {
    if (thread?.id) {
      threadsById.set(thread.id, thread);
    }
  }
  if (typeof listLoadedThreadIds !== "function") {
    return [...threadsById.values()];
  }

  let loadedThreadIds = [];
  try {
    loadedThreadIds = await listLoadedThreadIds();
  } catch (error) {
    throw new Error(
      `failed to list loaded threads for restart recovery: ${errorMessage(error)}`,
    );
  }

  for (const threadId of loadedThreadIds) {
    if (typeof threadId !== "string" || !threadId.trim()) {
      continue;
    }
    const id = threadId.trim();
    if (threadsById.has(id)) {
      continue;
    }
    threadsById.set(id, { id, updatedAt: 0 });
  }

  return [...threadsById.values()];
}

async function runRuntimeRecoveryFanout({
  autoResumeCoordinator,
  expectedRestart,
  hasDurableRestartRecovery = false,
  listedThreads = [],
  listLoadedThreadIds,
  readThread,
  recoveryIdentity = null,
  recoveryThreadIds = null,
  recoveryTurnIds = null,
  recoveryOccurrenceId = null,
  logger = console,
} = {}) {
  const occurrenceId = autoResumeOccurrenceId({
    expectedRestart,
    hasDurableRestartRecovery,
    recoveryOccurrenceId,
  });
  if (
    !hasDurableRuntimeRestartRecovery({
      expectedRestart,
      hasDurableRestartRecovery,
      recoveryOccurrenceId: occurrenceId,
    })
  ) {
    return emptyAutoResumeResult();
  }
  const recoveryThreads = await collectRuntimeRecoveryThreads({
    listedThreads,
    listLoadedThreadIds,
    logger,
  });
  const requesterThreadIds = new Set(
    Array.isArray(expectedRestart?.expectedThreadIds)
      ? expectedRestart.expectedThreadIds
      : [],
  );
  const exactRecoveryThreadIds = Array.isArray(recoveryThreadIds)
    ? new Set(recoveryThreadIds)
    : null;
  const exactParticipantRecovery = Boolean(
    recoveryIdentity && exactRecoveryThreadIds,
  );
  const eligibleThreads = [];
  const exactRecoveryIdentities = {};
  const reconciledThreadIds = [];
  const blockedThreadIds = [];
  const blockedReasons = new Map();
  const recoveryThreadsById = new Map(
    recoveryThreads
      .filter((thread) => typeof thread?.id === "string")
      .map((thread) => [thread.id, thread]),
  );
  const candidates = exactParticipantRecovery
    ? [...exactRecoveryThreadIds]
        .filter((threadId) => !requesterThreadIds.has(threadId))
        .map((threadId) => recoveryThreadsById.get(threadId) ?? { id: threadId })
    : recoveryThreads;
  for (const thread of candidates) {
    if (
      requesterThreadIds.has(thread?.id) ||
      (exactRecoveryThreadIds && !exactRecoveryThreadIds.has(thread?.id))
    ) {
      continue;
    }
    if (recoveryIdentity) {
      const readResult = await readThread(thread.id, true);
      const disposition = runtimeRestartRecoveryDisposition(
        readResult,
        {
          ...recoveryIdentity,
          turnId: recoveryTurnIds?.[thread.id] ?? recoveryIdentity.turnId,
        },
        occurrenceId,
      );
      if (disposition === "blocked" && exactRecoveryThreadIds) {
        blockedThreadIds.push(thread.id);
        blockedReasons.set(
          thread.id,
          "exact_runtime_restart_receipt_missing_or_ambiguous",
        );
      } else if (disposition === "superseded" && exactRecoveryThreadIds) {
        blockedThreadIds.push(thread.id);
        blockedReasons.set(
          thread.id,
          "exact_runtime_restart_receipt_superseded",
        );
      } else if (disposition === "consumed" && exactRecoveryThreadIds) {
        reconciledThreadIds.push(thread.id);
      }
      if (disposition !== "eligible") {
        continue;
      }
      exactRecoveryIdentities[thread.id] = {
        ...recoveryIdentity,
        turnId: recoveryTurnIds?.[thread.id] ?? recoveryIdentity.turnId,
      };
    }
    eligibleThreads.push(thread);
  }
  const result = await autoResumeCoordinator.runAfterRuntimeRestartRecovery({
    hasDurableRestartRecovery,
    recoveryOccurrenceId,
    threads: eligibleThreads,
    expectedRestart,
    exactParticipantRecovery,
    exactRecoveryIdentities,
  });
  if (exactParticipantRecovery) {
    result.reconciledThreadIds.push(...reconciledThreadIds);
  }
  if (blockedThreadIds.length > 0) {
    result.failedThreadIds.push(...blockedThreadIds);
    result.errors.push(
      ...blockedThreadIds.map((threadId) => ({
        threadId,
        reason: blockedReasons.get(threadId),
        message:
          blockedReasons.get(threadId) ===
          "exact_runtime_restart_receipt_superseded"
            ? "exact runtime restart receipt was superseded"
            : "exact runtime restart receipt is missing or ambiguous",
      })),
    );
  }
  return result;
}

function runtimeRestartRecoveryDisposition(
  readResult,
  identity,
  occurrenceId,
) {
  const events = Array.isArray(readResult?.runtimeRestartHistory)
    ? readResult.runtimeRestartHistory
    : [];
  const receiptIndexes = events
    .map((event, index) => ({ event, index }))
    .filter(
      ({ event }) =>
        event?.type === "interruption" &&
        event.occurrenceId === identity.occurrenceId &&
        event.activationId === identity.activationId &&
        event.releaseId === identity.releaseId &&
        event.sourceGeneration === identity.sourceGeneration &&
        (!identity.classification ||
          event.classification === identity.classification) &&
        (!identity.provider || event.provider === identity.provider) &&
        (!identity.turnId || event.turnId === identity.turnId),
    )
    .map(({ index }) => index);
  if (receiptIndexes.length !== 1) {
    return "blocked";
  }
  const receiptIndex = receiptIndexes[0];
  const recoveryPrompt = autoResumePromptForOccurrence(occurrenceId);
  const later = events.slice(receiptIndex + 1);
  if (
    later.some(
      (event) =>
        event?.type === "userMessage" && event.message === recoveryPrompt,
    )
  ) {
    return "consumed";
  }
  if (
    later.some(
      (event) =>
        event?.type === "userMessage" || event?.type === "turnStarted",
    )
  ) {
    return "superseded";
  }
  return "eligible";
}

function runtimeRestartThreadReadResult(thread, response) {
  const result = { thread };
  if (Array.isArray(response?.runtimeRestartHistory)) {
    result.runtimeRestartHistory = response.runtimeRestartHistory;
  }
  return result;
}

function incompleteRuntimeRestartParticipantIds({
  expectedThreadIds = [],
  requesterThreadIds = [],
  result,
} = {}) {
  const requesterIds = new Set(requesterThreadIds);
  const completedIds = new Set([
    ...(Array.isArray(result?.resumedThreadIds)
      ? result.resumedThreadIds
      : []),
    ...(Array.isArray(result?.reconciledThreadIds)
      ? result.reconciledThreadIds
      : []),
  ]);
  return [
    ...new Set(
      expectedThreadIds.filter(
        (threadId) =>
          typeof threadId === "string" &&
          threadId &&
          !requesterIds.has(threadId) &&
          !completedIds.has(threadId),
      ),
    ),
  ];
}

function scheduleRuntimeRecoveryFanoutRetries({
  delaysMs = [],
  logger = console,
  runFanout,
  setTimeoutFn = setTimeout,
} = {}) {
  if (typeof runFanout !== "function" || typeof setTimeoutFn !== "function") {
    return [];
  }
  return delaysMs
    .filter((delayMs) => Number.isFinite(delayMs) && delayMs >= 0)
    .map((delayMs) =>
      setTimeoutFn(() => {
        return Promise.resolve()
          .then(() => runFanout())
          .catch((error) => {
            logger.warn?.(
              "[prototype] delayed restart recovery fanout failed",
              JSON.stringify({ message: errorMessage(error) }),
            );
          });
      }, delayMs),
    );
}

function mergeAutoResumeResults(...results) {
  const resumedThreadIds = [];
  const skippedThreadIds = [];
  const failedThreadIds = [];
  const errors = [];
  let focusThreadId = null;
  for (const result of results) {
    if (!result) {
      continue;
    }
    appendUnique(resumedThreadIds, result.resumedThreadIds);
    appendUnique(skippedThreadIds, result.skippedThreadIds);
    appendUnique(failedThreadIds, result.failedThreadIds);
    errors.push(...(Array.isArray(result.errors) ? result.errors : []));
    focusThreadId = focusThreadId ?? result.focusThreadId ?? null;
  }
  removeAll(failedThreadIds, resumedThreadIds);
  removeAll(skippedThreadIds, resumedThreadIds);
  removeAll(skippedThreadIds, failedThreadIds);
  const finalFailedThreadIds = new Set(failedThreadIds);
  return {
    resumedThreadIds,
    skippedThreadIds,
    failedThreadIds,
    errors: errors.filter((error) => finalFailedThreadIds.has(error?.threadId)),
    focusThreadId,
  };
}

function hasDurableRuntimeRestartRecovery({
  expectedRestart,
  hasDurableRestartRecovery,
  recoveryOccurrenceId = null,
}) {
  return (
    hasDurableRestartRecovery === true ||
    Boolean(recoveryOccurrenceId) ||
    (Array.isArray(expectedRestart?.expectedThreadIds) &&
      expectedRestart.expectedThreadIds.length > 0)
  );
}

function emptyAutoResumeResult() {
  return {
    resumedThreadIds: [],
    skippedThreadIds: [],
    failedThreadIds: [],
    errors: [],
    focusThreadId: null,
  };
}

async function hasCompletedAutoResume(stateStore, key) {
  return Boolean(await stateStore?.has?.(key));
}

async function markCompletedAutoResume(stateStore, key) {
  await stateStore?.mark?.(key);
}

function appendUnique(target, values) {
  for (const value of Array.isArray(values) ? values : []) {
    if (!target.includes(value)) {
      target.push(value);
    }
  }
}

function removeAll(target, values) {
  for (const value of values) {
    const index = target.indexOf(value);
    if (index >= 0) {
      target.splice(index, 1);
    }
  }
}

function pickAutoResumeCandidates(threads = [], { includeFinal = false } = {}) {
  const representatives = new Map();
  for (const thread of threads) {
    if (!thread?.id) {
      continue;
    }
    const current = representatives.get(thread.id);
    if (
      !current ||
      (thread.updatedAt ?? 0) > (current.updatedAt ?? 0)
    ) {
      representatives.set(thread.id, thread);
    }
  }
  return [...representatives.values()]
    .filter((thread) => {
      // Loaded/list discovery contributes an id-only placeholder. It still
      // needs one authoritative read. Listed metadata already carries the
      // backend-owned semantic lifecycle, so a Done thread needs no history
      // read during restart recovery.
      return (
        includeFinal ||
        thread.lifecycleStatus == null ||
        isAutoResumeTargetLifecycleStatus(thread.lifecycleStatus)
      );
    })
    .sort(
      (left, right) => (right.updatedAt ?? 0) - (left.updatedAt ?? 0),
    );
}

function isAutoResumeEligibleThread(
  thread,
  { exactParticipantRecovery = false } = {},
) {
  if (
    !thread?.id ||
    (exactParticipantRecovery
      ? !isExactRuntimeRestartParticipantLifecycleStatus(
          thread.lifecycleStatus,
        )
      : !isAutoResumeTargetLifecycleStatus(thread.lifecycleStatus))
  ) {
    return false;
  }
  // Restart recovery can only address threads that survived as durable records.
  if (thread.ephemeral) {
    return false;
  }
  return true;
}

function isExactRuntimeRestartParticipantLifecycleStatus(status) {
  return (
    isAutoResumeTargetLifecycleStatus(status) ||
    (status?.type === "final" &&
      status.result?.type === "errored" &&
      status.result?.message === "RuntimeRestartInterrupted")
  );
}

function autoResumeFingerprint(thread, occurrenceId = null) {
  if (!thread?.id) {
    return null;
  }
  const occurrence = normalizeAutoResumeOccurrenceId(occurrenceId);
  if (occurrence) {
    return `restart-v2:${occurrence}:${thread.id}`;
  }
  return `${thread.id}:${thread.updatedAt ?? "unknown"}`;
}

function requesterRecoveryFingerprint(threadId, occurrenceId = null) {
  const thread = normalizeAutoResumeOccurrenceId(threadId);
  const occurrence = normalizeAutoResumeOccurrenceId(occurrenceId);
  if (!thread || !occurrence) {
    return null;
  }
  return `restart-requester-v1:${occurrence}:${thread}`;
}

function createDurableRequesterInputSender({
  notificationSource,
  sendInput,
  readThread,
  timeoutMs = 15_000,
  setTimeoutFn = setTimeout,
  clearTimeoutFn = clearTimeout,
} = {}) {
  return async function sendDurableRequesterInput(thread, text) {
    const observed = [];
    let observedTurnId = null;
    let resolveObserved;
    const observedPromise = new Promise((resolve) => {
      resolveObserved = resolve;
    });
    const onNotification = (notification) => {
      observed.push(notification);
      const turnId = requesterUserInputTurnId(
        notification,
        thread.id,
        text,
      );
      if (turnId) {
        observedTurnId = turnId;
        resolveObserved(turnId);
      }
    };
    notificationSource.on("notification", onNotification);
    let timeoutHandle;
    try {
      await sendInput(thread, text);
      if (!observedTurnId) {
        observedTurnId =
          observed
            .map((notification) =>
              requesterUserInputTurnId(notification, thread.id, text),
            )
            .find(Boolean) ?? null;
      }
      if (observedTurnId) {
        resolveObserved(observedTurnId);
      }
      const turnId = await Promise.race([
        observedPromise,
        new Promise((_, reject) => {
          timeoutHandle = setTimeoutFn(
            () =>
              reject(
                new Error(
                  `timed out waiting for typed requester recovery input on ${thread.id}`,
                ),
              ),
            timeoutMs,
          );
        }),
      ]);
      const readResult = await readThread(thread.id, true);
      if (!threadReadContainsUserInput(readResult?.thread, turnId, text)) {
        throw new Error(
          `thread/read did not confirm durable requester recovery input for ${thread.id}`,
        );
      }
      return { durable: true, turnId };
    } finally {
      if (timeoutHandle != null) {
        clearTimeoutFn(timeoutHandle);
      }
      notificationSource.off("notification", onNotification);
    }
  };
}

function requesterUserInputTurnId(notification, threadId, text) {
  if (
    notification?.method === "item/completed" &&
    notification?.params?.threadId === threadId &&
    userMessageContainsText(notification?.params?.item, text)
  ) {
    return normalizeAutoResumeOccurrenceId(notification?.params?.turnId);
  }
  return null;
}

function threadReadContainsUserInput(thread, turnId, text) {
  return Boolean(
    thread?.turns
      ?.find((turn) => turn?.id === turnId)
      ?.items?.some((item) => userMessageContainsText(item, text)),
  );
}

function threadContainsUserInput(thread, text) {
  return Boolean(
    thread?.turns?.some((turn) =>
      turn?.items?.some((item) => userMessageContainsText(item, text)),
    ),
  );
}

function userMessageContainsText(item, text) {
  return (
    item?.type === "userMessage" &&
    Array.isArray(item.content) &&
    item.content.some(
      (content) => content?.type === "text" && content.text === text,
    )
  );
}

function autoResumeOccurrenceId({
  expectedRestart,
  hasDurableRestartRecovery,
  recoveryOccurrenceId,
} = {}) {
  return autoResumeOccurrence({
    expectedRestart,
    hasDurableRestartRecovery,
    recoveryOccurrenceId,
  }).id;
}

function autoResumeOccurrence({
  expectedRestart,
  hasDurableRestartRecovery,
  recoveryOccurrenceId,
} = {}) {
  const explicit = normalizeAutoResumeOccurrenceId(recoveryOccurrenceId);
  const expected = normalizeAutoResumeOccurrenceId(
    expectedRestart?.recoveryOccurrenceId,
  );
  if (explicit) {
    return {
      id: explicit,
      source: expected && explicit === expected ? "expected" : "explicit",
    };
  }
  if (expected) {
    return { id: expected, source: "expected" };
  }
  if (hasDurableRestartRecovery === true) {
    return {
      id: normalizeAutoResumeOccurrenceId(expectedRestart?.payloadRecoveryId),
      source: "payload",
    };
  }
  return { id: null, source: "none" };
}

function normalizeAutoResumeOccurrenceId(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function isCompletedFinalLifecycleStatus(status) {
  return status?.type === "final" && status.result?.type === "completed";
}

function isActiveLifecycleStatus(status) {
  return status?.type === "active";
}

function isAutoResumeTargetLifecycleStatus(status) {
  return (
    status?.type === "active" &&
    Array.isArray(status.activeFlags) &&
    status.activeFlags.length === 1 &&
    status.activeFlags[0] === "running"
  );
}

function autoResumePromptForOccurrence(occurrenceId = null) {
  const occurrence = normalizeAutoResumeOccurrenceId(occurrenceId);
  if (!occurrence) {
    return RESTART_RECOVERY_PROMPTS.projectRootFanout;
  }
  return `${RESTART_RECOVERY_PROMPTS.projectRootFanout}\n\n恢复标识：${occurrence}`;
}

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}

async function syncDirectoryBestEffort(directory, fs) {
  let handle = null;
  try {
    handle = await fs.open(directory, "r");
    await handle.sync();
  } catch {
    // Directory handles and directory fsync are not supported on every platform.
  } finally {
    await handle?.close().catch(() => {});
  }
}

function createJsonAutoResumeStateStore(filePath, fs) {
  let loaded = null;
  let writeQueue = Promise.resolve();

  async function load() {
    if (loaded) {
      return loaded;
    }
    try {
      const raw = await fs.readFile(filePath, "utf8");
      const parsed = JSON.parse(raw);
      loaded = new Set(
        Array.isArray(parsed?.completed) ? parsed.completed : [],
      );
    } catch (error) {
      if (error?.code !== "ENOENT") {
        throw error;
      }
      loaded = new Set();
    }
    return loaded;
  }

  return {
    async has(key) {
      return (await load()).has(key);
    },
    async mark(key) {
      const operation = writeQueue.then(async () => {
        const completed = await load();
        const nextCompleted = new Set(completed);
        nextCompleted.add(key);
        const directory = require("node:path").dirname(filePath);
        await fs.mkdir(directory, {
          recursive: true,
        });
        const tempPath = `${filePath}.${process.pid}.${Date.now()}.${Math.random()
          .toString(16)
          .slice(2)}.tmp`;
        let tempHandle = null;
        try {
          tempHandle = await fs.open(tempPath, "wx");
          await tempHandle.writeFile(
            `${JSON.stringify({ completed: [...nextCompleted].sort() }, null, 2)}\n`,
            "utf8",
          );
          await tempHandle.sync();
          await tempHandle.close();
          tempHandle = null;
          await fs.rename(tempPath, filePath);
          await syncDirectoryBestEffort(directory, fs);
        } catch (error) {
          if (tempHandle) {
            await tempHandle.close().catch(() => {});
          }
          await fs.unlink(tempPath).catch((unlinkError) => {
            if (unlinkError?.code !== "ENOENT") {
              throw unlinkError;
            }
          });
          throw error;
        }
        loaded = nextCompleted;
      });
      writeQueue = operation.catch(() => {});
      return operation;
    },
  };
}

module.exports = {
  autoResumePromptForOccurrence,
  autoResumeFingerprint,
  requesterRecoveryFingerprint,
  autoResumeOccurrenceId,
  collectRuntimeRecoveryThreads,
  createDurableRequesterInputSender,
  createJsonAutoResumeStateStore,
  createThreadAutoResumeCoordinator,
  hasDurableRuntimeRestartRecovery,
  isAutoResumeTargetLifecycleStatus,
  isCompletedFinalLifecycleStatus,
  isActiveLifecycleStatus,
  isAutoResumeEligibleThread,
  incompleteRuntimeRestartParticipantIds,
  mergeAutoResumeResults,
  pickAutoResumeCandidates,
  runRuntimeRecoveryFanout,
  runtimeRestartThreadReadResult,
  runtimeRestartRecoveryDisposition,
  scheduleRuntimeRecoveryFanoutRetries,
};
