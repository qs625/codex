const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");

const {
  createRuntimeRestartController,
  createRuntimeRestartIntentStore,
  evaluateRuntimeRestartProof,
  MAX_REQUEST_ID_BYTES,
  recoverRuntimeRestartAfterThreadTerminal,
} = require("./runtimeRestartIntent.cjs");

async function withStore(run, initialState = null) {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "runtime-restart-intent-test-"),
  );
  try {
    const filePath = path.join(directory, "intents.json");
    if (initialState) {
      await fs.writeFile(filePath, JSON.stringify(initialState), "utf8");
    }
    const store = createRuntimeRestartIntentStore(filePath, { fs });
    await run(store);
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
}

function notification(requestId, threadId = "thread-1") {
  return {
    method: "client/relaunch/requested",
    params: {
      requestId,
      requestedByThreadId: threadId,
      reason: "runtime update",
    },
  };
}

function generation(
  releaseId = "release-old",
  launchInstanceId = "launch-old",
  pid = 4100,
) {
  const payload = { pid, startIdentity: pid * 10 };
  return {
    releaseId,
    launchInstanceId,
    payload,
    processGroup: {
      leader: payload,
      pgid: pid,
    },
  };
}

const sourceGeneration = generation();
function capsule(releaseId) {
  return {
    releaseId,
    root: `/runtime/${releaseId}`,
    entrypoint: `/runtime/${releaseId}/bin/runtime`,
  };
}

const expectedCandidate = {
  activationId: "activation-1",
  releaseId: "release-new",
  sourceGeneration,
};
const expectedRecord = {
  expectedActivationId: "activation-1",
  expectedReleaseId: "release-new",
  sourceGeneration,
};
const interruptedPrepareReport = {
  status: "prepared",
  sealed: true,
  threads: [
    {
      status: "interrupted",
      threadId: "participant-thread",
      provider: "native",
      turnId: "participant-turn",
    },
  ],
};

function committedLauncherStatus({
  activationId = "activation-1",
  releaseId = "release-new",
  launchInstanceId = "launch-new",
  committedReleaseId = releaseId,
  committedSourceGeneration = sourceGeneration,
  committedAt = "2026-10-11T00:00:00Z",
  controlRevision = 42,
  includeReceipt = true,
} = {}) {
  const selected = {
    kind: "external",
    capsule: capsule(releaseId),
  };
  const activeGeneration = generation(releaseId, launchInstanceId, 5100);
  return {
    control: {
      revision: Math.max(controlRevision, 43),
      selected,
      externalCurrent: capsule(releaseId),
      activeLaunch: {
        selected,
        launchInstanceId,
        spawnAttemptId: "spawn-new",
        phase: "running",
        payloadRegistration: {
          releaseId,
          launchInstanceId,
          spawnAttemptId: "spawn-new",
          payload: activeGeneration.payload,
          processGroup: activeGeneration.processGroup,
        },
      },
      pendingSelection: null,
      committedSelection: includeReceipt
        ? {
            activationId,
            candidate: capsule(committedReleaseId),
            sourceGeneration: committedSourceGeneration,
            committedAt,
            controlRevision,
          }
        : null,
    },
    failure: null,
  };
}

function fallbackLauncherStatus() {
  const selected = {
    kind: "external",
    capsule: capsule("release-previous"),
  };
  const fallbackGeneration = generation(
    "release-previous",
    "launch-previous",
    5200,
  );
  return {
    control: {
      revision: 43,
      selected,
      externalCurrent: capsule("release-previous"),
      pendingSelection: null,
      activeLaunch: {
        selected,
        launchInstanceId: "launch-previous",
        spawnAttemptId: "spawn-previous",
        phase: "running",
        payloadRegistration: {
          releaseId: "release-previous",
          launchInstanceId: "launch-previous",
          spawnAttemptId: "spawn-previous",
          payload: fallbackGeneration.payload,
          processGroup: fallbackGeneration.processGroup,
        },
      },
      committedSelection: {
        activationId: "activation-1",
        candidate: capsule("release-new"),
        sourceGeneration,
        committedAt: "2026-10-11T00:00:00Z",
        controlRevision: 42,
      },
    },
    failure: {
      activationId: "activation-1",
      releaseId: "release-new",
      sourceGeneration,
      code: "payload_exited",
      message: "candidate failed",
      fallback: selected,
    },
  };
}

test("controller persists received intent before executing restart", async () => {
  await withStore(async (store) => {
    let releaseExecution;
    const execution = new Promise((resolve) => {
      releaseExecution = resolve;
    });
    let markExecutionStarted;
    const executionStarted = new Promise((resolve) => {
      markExecutionStarted = resolve;
    });
    let executingRecord;
    const controller = createRuntimeRestartController({
      store,
      execute: async (_notification, handoff) => {
        [executingRecord] = await store.recoverable();
        markExecutionStarted();
        const result = await execution;
        await handoff.markExpectedRestartHandoffReady(expectedCandidate);
        return { ...result, ...expectedCandidate };
      },
      recover: async () => {
        throw new Error("completed restart must recover after Host restart");
      },
      logger: { error: () => {}, warn: () => {} },
    });

    const accepted = await controller.handle(notification("restart-1"));
    assert.equal(accepted.ok, true);
    assert.equal(accepted.persisted, true);
    assert.equal(accepted.record.phase, "received");
    let handoffSettled = false;
    void accepted.handoff.then(() => {
      handoffSettled = true;
    });
    await executionStarted;
    assert.equal(executingRecord.requestId, "restart-1");
    assert.equal(executingRecord.phase, "executing");
    await Promise.resolve();
    assert.equal(handoffSettled, false);

    releaseExecution({ ok: true });
    const handoff = await accepted.handoff;
    assert.equal(handoff.ok, true);
    assert.equal(handoff.restarting, true);
    assert.equal(handoff.record.phase, "awaiting_candidate");
    assert.equal(handoff.record.expectedActivationId, "activation-1");
    assert.equal(handoff.record.expectedReleaseId, "release-new");
    await controller.waitForIdle();
    assert.equal((await store.recoverable())[0].phase, "awaiting_candidate");
  });
});

test("controller broadcasts runtime restart progress snapshots", async () => {
  await withStore(async (store) => {
    const statuses = [];
    let releaseExecution;
    const execution = new Promise((resolve) => {
      releaseExecution = resolve;
    });
    let markExecutionStarted;
    const executionStarted = new Promise((resolve) => {
      markExecutionStarted = resolve;
    });
    const controller = createRuntimeRestartController({
      store,
      execute: async (_notification, handoff) => {
        markExecutionStarted();
        const result = await execution;
        await handoff.markExpectedRestartHandoffReady(expectedCandidate);
        return { ...result, ...expectedCandidate };
      },
      recover: async () => {
        throw new Error("completed restart must recover after Host restart");
      },
      broadcastStatus: (status) => statuses.push(status),
      logger: { error: () => {}, warn: () => {} },
    });

    await controller.handle(notification("restart-1"));
    await executionStarted;
    releaseExecution({ ok: true });
    await controller.waitForIdle();

    assert.deepEqual(
      statuses.map((status) => status.runtimeRestart?.phase),
      ["received", "executing", "awaiting_candidate", "awaiting_candidate"],
    );
    assert.deepEqual(
      statuses.map((status) => status.runtimeRestart?.requestId),
      ["restart-1", "restart-1", "restart-1", "restart-1"],
    );
    assert.deepEqual(
      statuses.map((status) => status.runtimeRestart?.requestedByThreadId),
      ["thread-1", "thread-1", "thread-1", "thread-1"],
    );
  });
});

test("controller handoff reports unsupported before Host acceptance", async () => {
  await withStore(async (store) => {
    const controller = createRuntimeRestartController({
      store,
      execute: async () => ({
        ok: false,
        unsupported: true,
        reason: "source workspace unavailable",
      }),
      recover: async () => {},
      logger: { error: () => {}, warn: () => {} },
    });

    const admission = await controller.handle(notification("restart-1"));
    const handoff = await admission.handoff;
    await controller.waitForIdle();

    assert.equal(admission.persisted, true);
    assert.equal(handoff.ok, false);
    assert.equal(handoff.unsupported, true);
    assert.equal(handoff.restarting, false);
    assert.equal(handoff.reason, "source workspace unavailable");
    assert.equal((await store.recoverable())[0].phase, "failed");
  });
});

test("controller can persist completed handoff before expected Host exit", async () => {
  await withStore(async (store) => {
    let markHandoffPersisted;
    const handoffPersisted = new Promise((resolve) => {
      markHandoffPersisted = resolve;
    });
    const controller = createRuntimeRestartController({
      store,
      execute: async (_notification, handoff) => {
        await handoff.markExpectedRestartHandoffReady(expectedCandidate);
        const [awaiting] = await store.recoverable();
        assert.equal(awaiting.requestId, "restart-1");
        assert.equal(awaiting.phase, "awaiting_candidate");
        assert.equal(awaiting.handoffRecordedByHostInstanceId, "host-1");
        markHandoffPersisted();
        return new Promise(() => {});
      },
      recover: async () => {
        throw new Error(
          "current Host must not recover its own completed handoff",
        );
      },
      hostInstanceId: "host-1",
      logger: { error: () => {}, warn: () => {} },
    });

    const accepted = await controller.handle(notification("restart-1"));
    assert.equal(accepted.ok, true);
    await handoffPersisted;

    const sameHostRecovery = await controller.recoverPending();
    assert.deepEqual(sameHostRecovery.recoveredThreadIds, []);
    assert.deepEqual(sameHostRecovery.failedThreadIds, []);
    assert.deepEqual(sameHostRecovery.expectedRequestIds, ["restart-1"]);
    assert.deepEqual(sameHostRecovery.expectedThreadIds, ["thread-1"]);
    assert.equal(
      sameHostRecovery.recoveryOccurrenceId,
      "runtime-restart:restart-1",
    );

    const recovered = [];
    const nextHost = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recover: async (record) => recovered.push(record),
      inspectLauncherStatus: () => committedLauncherStatus(),
      hostInstanceId: "host-2",
      logger: { error: () => {}, warn: () => {} },
    });
    const nextHostRecovery = await nextHost.recoverPending();

    assert.deepEqual(nextHostRecovery.recoveredThreadIds, ["thread-1"]);
    assert.deepEqual(nextHostRecovery.expectedRequestIds, ["restart-1"]);
    assert.equal(
      nextHostRecovery.recoveryOccurrenceId,
      "runtime-restart:restart-1",
    );
    assert.equal(recovered[0].phase, "completed");
    assert.equal(recovered[0].outcomeProof.kind, "committed_active");
    assert.equal(recovered[0].handoffRecordedByHostInstanceId, "host-1");
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("controller captures snake_case restart prepare outcomes from app-server", async () => {
  await withStore(async (store) => {
    const controller = createRuntimeRestartController({
      store,
      execute: async (_notification, handoff) => {
        await handoff.markExpectedRestartHandoffReady(expectedCandidate);
        await handoff.markRuntimeRestartPrepared({
          status: "prepared",
          sealed: true,
          threads: [
            {
              status: "interrupted",
              thread_id: "participant-thread",
              provider: "native",
              turn_id: "participant-turn",
            },
          ],
        });
        return { ok: true, ...expectedCandidate };
      },
      recover: async () => {
        throw new Error("completed restart must recover after Host restart");
      },
      hostInstanceId: "host-1",
      logger: { error: () => {}, warn: () => {} },
    });

    await controller.handle(notification("restart-1"));
    await controller.waitForIdle();

    const [record] = await store.recoverable();
    assert.deepEqual(record.prepareReport, {
      status: "prepared",
      sealed: true,
      threads: [
        {
          status: "interrupted",
          threadId: "participant-thread",
          provider: "native",
          turnId: "participant-turn",
        },
      ],
    });
  });
});

test("concurrent restart requests coalesce into one Runtime Capsule restart", async () => {
  await withStore(async (store) => {
    let releaseExecution;
    const execution = new Promise((resolve) => {
      releaseExecution = resolve;
    });
    let executions = 0;
    const controller = createRuntimeRestartController({
      store,
      execute: async (_notification, handoff) => {
        executions += 1;
        const result = await execution;
        await handoff.markExpectedRestartHandoffReady(expectedCandidate);
        return { ...result, ...expectedCandidate };
      },
      recover: async () => {
        throw new Error("completed restart must recover after Host restart");
      },
      logger: { error: () => {}, warn: () => {} },
    });

    const first = await controller.handle(notification("one"));
    const second = await controller.handle(notification("two"));
    assert.equal(first.ok, true);
    assert.equal(second.coalesced, true);
    let firstHandoffSettled = false;
    let secondHandoffSettled = false;
    void first.handoff.then(() => {
      firstHandoffSettled = true;
    });
    void second.handoff.then(() => {
      secondHandoffSettled = true;
    });
    await Promise.resolve();
    assert.equal(firstHandoffSettled, false);
    assert.equal(secondHandoffSettled, false);
    assert.equal(executions, 1);
    assert.equal(
      (await store.recoverable()).find((record) => record.requestId === "one")
        .phase,
      "executing",
    );

    releaseExecution({ ok: true });
    assert.equal((await first.handoff).restarting, true);
    assert.equal((await second.handoff).restarting, true);
    await controller.waitForIdle();
    assert.equal(executions, 1);
    assert.deepEqual(
      (await store.recoverable())
        .map((record) => [record.requestId, record.phase])
        .sort(),
      [
        ["one", "awaiting_candidate"],
        ["two", "awaiting_candidate"],
      ],
    );

    const recovered = [];
    const recoveryController = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute a restart");
      },
      recover: async (record) => recovered.push(record),
      inspectLauncherStatus: () => committedLauncherStatus(),
      logger: { error: () => {}, warn: () => {} },
    });
    await recoveryController.recoverPending();
    assert.deepEqual(recovered.map((record) => record.requestId).sort(), [
      "one",
    ]);
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("legacy full restart maps to the current complete restart while other modes are rejected", async () => {
  await withStore(async (store) => {
    const legacyFull = notification("legacy-full");
    legacyFull.params.mode = "full";
    const accepted = await store.accept(legacyFull);
    assert.equal(accepted.kind, "execute");
    assert.equal(accepted.record.requestId, "legacy-full");
    assert.equal(Object.hasOwn(accepted.record, "mode"), false);

    for (const mode of [undefined, null, "hot", "other"]) {
      const obsolete = notification(`obsolete-mode-${String(mode)}`);
      obsolete.params.mode = mode;

      const result = await store.accept(obsolete);

      assert.equal(result.kind, "invalid");
      assert.match(result.reason, /unsupported/i);
    }
    assert.deepEqual(
      (await store.recoverable()).map((record) => record.requestId),
      ["legacy-full"],
    );
  });
});

test("completed restart is recoverable only from a new Host instance", async () => {
  await withStore(async (store) => {
    let releaseExecution;
    const execution = new Promise((resolve) => {
      releaseExecution = resolve;
    });
    let markExecutionStarted;
    const executionStarted = new Promise((resolve) => {
      markExecutionStarted = resolve;
    });
    let currentHostRecoveries = 0;
    const currentHost = createRuntimeRestartController({
      store,
      execute: async (_notification, handoff) => {
        markExecutionStarted();
        const result = await execution;
        await handoff.markExpectedRestartHandoffReady(expectedCandidate);
        return { ...result, ...expectedCandidate };
      },
      recover: async () => {
        currentHostRecoveries += 1;
      },
      hostInstanceId: "host-1",
      logger: { error: () => {}, warn: () => {} },
    });
    await currentHost.handle(notification("restart-1"));
    await executionStarted;

    const earlyTerminalRecovery =
      await recoverRuntimeRestartAfterThreadTerminal(currentHost, {
        method: "thread/status/changed",
        params: {
          threadId: "thread-1",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed" },
          },
        },
      });
    assert.deepEqual(earlyTerminalRecovery.recoveredThreadIds, []);
    assert.equal(currentHostRecoveries, 0);

    releaseExecution({ ok: true });
    await currentHost.waitForIdle();
    assert.equal(currentHostRecoveries, 0);

    const sameHostRecovery = await currentHost.recoverPending();
    assert.deepEqual(sameHostRecovery.recoveredThreadIds, []);
    assert.deepEqual(sameHostRecovery.failedThreadIds, []);
    assert.deepEqual(sameHostRecovery.expectedRequestIds, ["restart-1"]);
    assert.deepEqual(sameHostRecovery.expectedThreadIds, ["thread-1"]);
    assert.equal(
      sameHostRecovery.recoveryOccurrenceId,
      "runtime-restart:restart-1",
    );

    const recovered = [];
    const nextHost = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recover: async (record) => recovered.push(record),
      inspectLauncherStatus: () => committedLauncherStatus(),
      hostInstanceId: "host-2",
      logger: { error: () => {}, warn: () => {} },
    });
    const nextHostRecovery = await nextHost.recoverPending();

    assert.deepEqual(nextHostRecovery.recoveredThreadIds, ["thread-1"]);
    assert.deepEqual(nextHostRecovery.expectedRequestIds, ["restart-1"]);
    assert.equal(
      nextHostRecovery.recoveryOccurrenceId,
      "runtime-restart:restart-1",
    );
    assert.equal(recovered[0].handoffRecordedByHostInstanceId, "host-1");
    assert.equal(recovered[0].outcomeProof.kind, "committed_active");
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("completed restart recovery consumes only after generic fanout succeeds", async () => {
  await withStore(
    async (store) => {
      const recovered = [];
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recover: async (record) => recovered.push(record.requestId),
        hostInstanceId: "host-new",
        logger: { error: () => {}, warn: () => {} },
      });

      const result = await controller.recoverPending();

      assert.deepEqual(recovered, ["restart-1"]);
      assert.deepEqual(result.recoveredThreadIds, ["self-thread"]);
      assert.deepEqual(result.failedThreadIds, []);
      assert.deepEqual(await store.recoverable(), []);
    },
    {
      version: 2,
      records: [
        {
          requestId: "restart-1",
          requestedByThreadId: "self-thread",
          reason: "runtime update",
          phase: "completed",
          completedByHostInstanceId: "host-old",
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
    },
  );
});

test("completed restart recovery releases its claim when generic fanout fails", async () => {
  await withStore(
    async (store) => {
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recover: async () => {
          throw new Error("fanout partial failure");
        },
        hostInstanceId: "host-new",
        logger: { error: () => {}, warn: () => {} },
      });

      const result = await controller.recoverPending();
      const [record] = await store.recoverable();

      assert.deepEqual(result.recoveredThreadIds, []);
      assert.deepEqual(result.failedThreadIds, ["self-thread"]);
      assert.equal(record.requestId, "restart-1");
      assert.equal(record.phase, "completed");
    },
    {
      version: 2,
      records: [
        {
          requestId: "restart-1",
          requestedByThreadId: "self-thread",
          reason: "runtime update",
          phase: "completed",
          completedByHostInstanceId: "host-old",
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
    },
  );
});

test("participant recovery failure retains retry work after proof and requester recovery", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.recordExpectedCandidate(
      "restart-1",
      expectedCandidate,
      "host-old",
    );
    await store.recordPrepareReport("restart-1", interruptedPrepareReport);
    let proofInspections = 0;
    let requesterRecoveries = 0;
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recoverParticipants: async () => {
        throw Object.assign(new Error("participant durable send failed"), {
          reason: "runtime_restart_participant_recovery_failed",
          failedThreadIds: ["participant-1"],
        });
      },
      recover: async () => {
        requesterRecoveries += 1;
      },
      inspectLauncherStatus: () => {
        proofInspections += 1;
        return committedLauncherStatus();
      },
      hostInstanceId: "host-new",
      logger: { error: () => {}, warn: () => {} },
    });

    const result = await controller.recoverPending();
    const [record] = await store.recoverable();

    assert.deepEqual(result.failedThreadIds, ["thread-1"]);
    assert.equal(
      result.recoveryOutcomes[0].kind,
      "participant_recovery_failed",
    );
    assert.equal(result.recoveryOutcomes[0].retryable, true);
    assert.equal(
      result.recoveryOutcomes[0].reason,
      "runtime_restart_participant_recovery_failed",
    );
    assert.deepEqual(result.recoveryOutcomes[0].failedThreadIds, [
      "participant-1",
    ]);
    assert.equal(proofInspections, 1);
    assert.equal(requesterRecoveries, 1);
    assert.equal(record.phase, "awaiting_candidate");
  });
});

test("participant recovery diagnostics reject untyped and unbounded callback details", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.recordExpectedCandidate(
      "restart-1",
      expectedCandidate,
      "host-old",
    );
    await store.recordPrepareReport("restart-1", interruptedPrepareReport);
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recoverParticipants: async () => {
        throw Object.assign(new Error("private callback detail"), {
          reason: `unknown_${"x".repeat(1_000)}`,
          failedThreadIds: [
            "participant-1",
            "y".repeat(1_000),
            "participant-1",
          ],
        });
      },
      recover: async () => {
        return undefined;
      },
      inspectLauncherStatus: () => committedLauncherStatus(),
      hostInstanceId: "host-new",
      logger: { error: () => {}, warn: () => {} },
    });

    const result = await controller.recoverPending();

    assert.equal(
      result.recoveryOutcomes[0].reason,
      "runtime_restart_participant_recovery_failed",
    );
    assert.deepEqual(result.recoveryOutcomes[0].failedThreadIds, [
      "participant-1",
    ]);
    assert.equal((await store.recoverable())[0].phase, "awaiting_candidate");
  });
});

test("retry completes failed participants without repeating successful requester delivery", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.recordExpectedCandidate(
      "restart-1",
      expectedCandidate,
      "host-old",
    );
    await store.recordPrepareReport("restart-1", interruptedPrepareReport);
    let participantAttempts = 0;
    let requesterDeliveries = 0;
    let requesterCompleted = false;
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recoverParticipants: async () => {
        participantAttempts += 1;
        return {
          failedThreadIds:
            participantAttempts === 1 ? ["participant-thread"] : [],
        };
      },
      recover: async () => {
        if (!requesterCompleted) {
          requesterDeliveries += 1;
          requesterCompleted = true;
        }
      },
      inspectLauncherStatus: () => committedLauncherStatus(),
      hostInstanceId: "host-new",
      logger: { error: () => {}, warn: () => {} },
    });

    const first = await controller.recoverPending();
    assert.deepEqual(first.failedThreadIds, ["thread-1"]);
    assert.equal(
      first.recoveryOutcomes[0].kind,
      "participant_recovery_failed",
    );
    assert.equal(
      first.recoveryOutcomes[0].outcomeProof.kind,
      "committed_active",
    );
    assert.equal(requesterDeliveries, 1);
    assert.equal((await store.recoverable())[0].phase, "awaiting_candidate");

    const second = await controller.recoverPending();

    assert.deepEqual(second.recoveredThreadIds, ["thread-1"]);
    assert.equal(participantAttempts, 2);
    assert.equal(requesterDeliveries, 1);
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("requester recovery failure retries only the requester after participant progress", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.recordExpectedCandidate(
      "restart-1",
      expectedCandidate,
      "host-old",
    );
    await store.recordPrepareReport("restart-1", interruptedPrepareReport);
    let participantProgress = false;
    let participantSends = 0;
    let requesterAttempts = 0;
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recoverParticipants: async () => {
        if (!participantProgress) {
          participantSends += 1;
          participantProgress = true;
        }
      },
      recover: async () => {
        requesterAttempts += 1;
        if (requesterAttempts === 1) {
          throw new Error("requester durable send failed");
        }
      },
      inspectLauncherStatus: () => committedLauncherStatus(),
      hostInstanceId: "host-new",
      logger: { error: () => {}, warn: () => {} },
    });

    const first = await controller.recoverPending();
    assert.deepEqual(first.failedThreadIds, ["thread-1"]);
    assert.equal((await store.recoverable())[0].phase, "awaiting_candidate");

    const second = await controller.recoverPending();

    assert.deepEqual(second.recoveredThreadIds, ["thread-1"]);
    assert.equal(participantSends, 1);
    assert.equal(requesterAttempts, 2);
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("proof precedes participant recovery and pending proof performs no delivery", async () => {
  const cases = [
    {
      name: "committed",
      status: committedLauncherStatus(),
      outcome: "committed_active",
      participantRecoveries: 1,
      requesterRecoveries: 1,
      consumed: true,
    },
    {
      name: "fallback",
      status: fallbackLauncherStatus(),
      outcome: "fallback",
      participantRecoveries: 1,
      requesterRecoveries: 1,
      consumed: true,
    },
    {
      name: "source-recovered",
      status: committedLauncherStatus({
        releaseId: "release-old",
        launchInstanceId: "launch-old-restarted",
      }),
      outcome: "source_recovered_before_arm",
      participantRecoveries: 0,
      requesterRecoveries: 0,
      consumed: false,
    },
  ];
  for (const scenario of cases) {
    await withStore(async (store) => {
      await store.accept(notification(`restart-${scenario.name}`));
      await store.recordExpectedCandidate(
        `restart-${scenario.name}`,
        expectedCandidate,
        "host-old",
      );
      await store.recordPrepareReport(
        `restart-${scenario.name}`,
        interruptedPrepareReport,
      );
      const order = [];
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recoverParticipants: async () => {
          order.push("participant");
        },
        recover: async () => {
          order.push("requester");
        },
        inspectLauncherStatus: () => {
          order.push("proof");
          return scenario.status;
        },
        hostInstanceId: "host-new",
        logger: { error: () => {}, warn: () => {} },
      });

      const result = await controller.recoverPending();

      assert.equal(result.recoveryOutcomes[0].kind, scenario.outcome);
      assert.equal(order[0], "proof");
      assert.equal(
        order.filter((step) => step === "participant").length,
        scenario.participantRecoveries,
      );
      assert.equal(
        order.filter((step) => step === "requester").length,
        scenario.requesterRecoveries,
      );
      assert.equal((await store.recoverable()).length, scenario.consumed ? 0 : 1);
    });
  }
});

test("persisted legacy full intents recover through the current complete restart path", async () => {
  await withStore(
    async (store) => {
      const recoverable = await store.recoverable();
      assert.equal(recoverable.length, 1);
      assert.equal(recoverable[0].requestId, "legacy-full");
      assert.equal(Object.hasOwn(recoverable[0], "mode"), false);
    },
    {
      version: 1,
      records: [
        {
          requestId: "legacy-full",
          requestedByThreadId: "thread-1",
          mode: "full",
          phase: "completed",
        },
      ],
    },
  );
});

test("duplicate request id does not execute twice across controller instances", async () => {
  await withStore(async (store) => {
    let executions = 0;
    const first = createRuntimeRestartController({
      store,
      execute: async () => {
        executions += 1;
        return { ok: true };
      },
      recover: async () => {
        throw new Error("completed restart must recover after Host restart");
      },
      logger: { error: () => {}, warn: () => {} },
    });
    await first.handle(notification("restart-1"));
    await first.waitForIdle();

    const second = createRuntimeRestartController({
      store,
      execute: async () => {
        executions += 1;
        return { ok: true };
      },
      recover: async () => {},
      logger: { error: () => {}, warn: () => {} },
    });
    const duplicate = await second.handle(notification("restart-1"));

    assert.equal(duplicate.duplicate, true);
    assert.equal(executions, 1);
  });
});

test("failed execution is durable and recovery prompt prevents duplicate same-request restart", async () => {
  await withStore(async (store) => {
    const recovered = [];
    let releaseExecution;
    const execution = new Promise((resolve) => {
      releaseExecution = resolve;
    });
    let markExecutionStarted;
    const executionStarted = new Promise((resolve) => {
      markExecutionStarted = resolve;
    });
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        markExecutionStarted();
        return execution;
      },
      recover: async (pending) => recovered.push(pending),
      logger: { error: () => {}, warn: () => {} },
    });
    await controller.handle(notification("restart-1"));
    await executionStarted;

    const earlyTerminalRecovery =
      await recoverRuntimeRestartAfterThreadTerminal(controller, {
        method: "thread/status/changed",
        params: {
          threadId: "thread-1",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed" },
          },
        },
      });
    assert.deepEqual(earlyTerminalRecovery.recoveredThreadIds, []);
    assert.equal(recovered.length, 0);
    assert.equal((await store.recoverable())[0].phase, "executing");

    releaseExecution({ ok: false, reason: "build failed" });
    await controller.waitForIdle();

    const [record] = recovered;
    assert.equal(record.phase, "failed");
    assert.equal(record.error, "build failed");
    assert.equal(recovered.length, 1);
    assert.equal(recovered[0].requestId, "restart-1");
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("an old terminal fact does not recover a newer failed restart generation", async () => {
  await withStore(async (store) => {
    const recovered = [];
    const controller = createRuntimeRestartController({
      store,
      execute: async () => ({ ok: false, reason: "build failed" }),
      recover: async (record) => recovered.push(record),
      logger: { error: () => {}, warn: () => {} },
    });
    const finalNotification = {
      method: "thread/status/changed",
      params: {
        threadId: "thread-1",
        lifecycleStatus: {
          type: "final",
          result: { type: "completed" },
        },
      },
    };

    await recoverRuntimeRestartAfterThreadTerminal(
      controller,
      finalNotification,
    );
    await controller.handle(notification("restart-1"));
    await controller.waitForIdle();

    assert.equal(recovered.length, 0);
    assert.equal((await store.recoverable())[0].phase, "failed");

    await recoverRuntimeRestartAfterThreadTerminal(
      controller,
      finalNotification,
    );
    assert.equal(recovered.length, 1);
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("coalesced failed restarts recover every terminal originating thread", async () => {
  await withStore(async (store) => {
    let releaseExecution;
    const execution = new Promise((resolve) => {
      releaseExecution = resolve;
    });
    let markExecutionStarted;
    const executionStarted = new Promise((resolve) => {
      markExecutionStarted = resolve;
    });
    const recovered = [];
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        markExecutionStarted();
        return execution;
      },
      recover: async (record) => recovered.push(record),
      logger: { error: () => {}, warn: () => {} },
    });

    await controller.handle(notification("restart-a", "thread-a"));
    await executionStarted;
    const coalesced = await controller.handle(
      notification("restart-b", "thread-b"),
    );
    assert.equal(coalesced.coalesced, true);

    for (const threadId of ["thread-a", "thread-b"]) {
      await recoverRuntimeRestartAfterThreadTerminal(controller, {
        method: "thread/status/changed",
        params: {
          threadId,
          lifecycleStatus: {
            type: "final",
            result: { type: "completed" },
          },
        },
      });
    }
    assert.equal(recovered.length, 0);

    releaseExecution({ ok: false, reason: "build failed" });
    await controller.waitForIdle();

    assert.deepEqual(recovered.map((record) => record.requestId).sort(), [
      "restart-a",
      "restart-b",
    ]);
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("same-thread coalesced failed restarts create one recovery turn", async () => {
  await withStore(async (store) => {
    let releaseExecution;
    const execution = new Promise((resolve) => {
      releaseExecution = resolve;
    });
    let markExecutionStarted;
    const executionStarted = new Promise((resolve) => {
      markExecutionStarted = resolve;
    });
    const recovered = [];
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        markExecutionStarted();
        return execution;
      },
      recover: async (record) => recovered.push(record),
      logger: { error: () => {}, warn: () => {} },
    });

    await controller.handle(notification("restart-a"));
    await executionStarted;
    assert.equal(
      (await controller.handle(notification("restart-b"))).coalesced,
      true,
    );
    await recoverRuntimeRestartAfterThreadTerminal(controller, {
      method: "thread/status/changed",
      params: {
        threadId: "thread-1",
        lifecycleStatus: {
          type: "final",
          result: { type: "completed" },
        },
      },
    });

    releaseExecution({ ok: false, reason: "build failed" });
    await controller.waitForIdle();

    assert.deepEqual(
      recovered.map((record) => record.requestId),
      ["restart-a"],
    );
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("atomic persistence failure prevents restart execution", async () => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "runtime-restart-intent-test-"),
  );
  try {
    const failingFs = {
      ...fs,
      rename: async () => {
        const error = new Error("atomic rename failed");
        error.code = "EIO";
        throw error;
      },
    };
    const store = createRuntimeRestartIntentStore(
      path.join(directory, "intents.json"),
      { fs: failingFs },
    );
    let executions = 0;
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        executions += 1;
        return { ok: true };
      },
      recover: async () => {},
      logger: { error: () => {}, warn: () => {} },
    });

    const result = await controller.handle(notification("restart-1"));

    assert.equal(result.ok, false);
    assert.equal(result.persisted, false);
    assert.match(result.reason, /atomic rename failed/);
    assert.equal(executions, 0);
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
});

test("concurrent recoverPending calls claim each intent once", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.updateGroup("restart-1", "completed");
    let recoveries = 0;
    let releaseRecovery;
    const recoveryBlocked = new Promise((resolve) => {
      releaseRecovery = resolve;
    });
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute a restart");
      },
      recover: async () => {
        recoveries += 1;
        await recoveryBlocked;
      },
      logger: { error: () => {}, warn: () => {} },
    });

    const first = controller.recoverPending();
    const second = controller.recoverPending();
    assert.equal(first, second);
    releaseRecovery();
    const [firstResult, secondResult] = await Promise.all([first, second]);

    assert.equal(recoveries, 1);
    assert.deepEqual(firstResult, secondResult);
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("failed recovery releases its durable claim for a later retry", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.updateGroup("restart-1", "failed", "build failed");
    const first = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute a restart");
      },
      recover: async () => {
        throw new Error("thread unavailable");
      },
      logger: { error: () => {}, warn: () => {} },
    });

    const failed = await first.recoverPending();
    assert.deepEqual(failed.failedThreadIds, ["thread-1"]);
    assert.equal((await store.recoverable())[0].phase, "failed");

    let recoveries = 0;
    const second = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute a restart");
      },
      recover: async () => {
        recoveries += 1;
      },
      logger: { error: () => {}, warn: () => {} },
    });
    const retried = await second.recoverPending();

    assert.equal(recoveries, 1);
    assert.deepEqual(retried.recoveredThreadIds, ["thread-1"]);
    assert.deepEqual(retried.expectedRequestIds, ["restart-1"]);
    assert.equal(retried.recoveryOccurrenceId, "runtime-restart:restart-1");
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("execution outcome update preserves an in-progress recovery claim", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.updateGroup("restart-1", "executing");
    let markRecoveryStarted;
    const recoveryStarted = new Promise((resolve) => {
      markRecoveryStarted = resolve;
    });
    let releaseRecovery;
    const recoveryBlocked = new Promise((resolve) => {
      releaseRecovery = resolve;
    });
    let recoveries = 0;
    const first = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute a restart");
      },
      recover: async () => {
        recoveries += 1;
        markRecoveryStarted();
        await recoveryBlocked;
      },
      logger: { error: () => {}, warn: () => {} },
    });

    const firstRecovery = first.recoverPending();
    await recoveryStarted;
    await store.updateGroup("restart-1", "completed");

    const second = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute a restart");
      },
      recover: async () => {
        recoveries += 1;
      },
      logger: { error: () => {}, warn: () => {} },
    });
    const secondRecovery = await second.recoverPending();
    assert.equal(recoveries, 1);
    assert.deepEqual(secondRecovery.recoveredThreadIds, []);
    assert.deepEqual(secondRecovery.failedThreadIds, []);
    assert.deepEqual(secondRecovery.expectedRequestIds, ["restart-1"]);
    assert.deepEqual(secondRecovery.expectedThreadIds, ["thread-1"]);
    assert.equal(
      secondRecovery.recoveryOccurrenceId,
      "runtime-restart:restart-1",
    );

    releaseRecovery();
    assert.deepEqual((await firstRecovery).recoveredThreadIds, ["thread-1"]);
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("execution outcome update does not revive a consumed recovery intent", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.updateGroup("restart-1", "failed", "build failed");
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute a restart");
      },
      recover: async () => {},
      logger: { error: () => {}, warn: () => {} },
    });

    assert.deepEqual((await controller.recoverPending()).recoveredThreadIds, [
      "thread-1",
    ]);
    await store.updateGroup("restart-1", "completed");

    assert.deepEqual(await store.recoverable(), []);
    const duplicate = await store.accept(notification("restart-1"));
    assert.equal(duplicate.kind, "duplicate");
    assert.equal(duplicate.record.phase, "consumed");
    assert.equal(duplicate.record.outcomePhase, "failed");
  });
});

test("requestId accepts the byte limit and rejects an oversized value", async () => {
  await withStore(async (store) => {
    const accepted = await store.accept(
      notification("a".repeat(MAX_REQUEST_ID_BYTES)),
    );
    assert.equal(accepted.kind, "execute");

    const oversized = await store.accept(
      notification("é".repeat(MAX_REQUEST_ID_BYTES)),
    );
    assert.equal(oversized.kind, "invalid");
    assert.match(oversized.reason, /UTF-8 bytes/);
  });
});

test("authoritative Launcher proof requires a matching committed activation receipt and active generation", () => {
  const proof = evaluateRuntimeRestartProof(
    expectedRecord,
    committedLauncherStatus(),
  );

  assert.equal(proof.kind, "committed_active");
  assert.equal(proof.expectedActivationId, "activation-1");
  assert.equal(proof.expectedReleaseId, "release-new");
  assert.equal(proof.launchInstanceId, "launch-new");
  assert.equal(proof.commitRevision, 42);
  assert.equal(proof.sourceLaunchInstanceId, "launch-old");
});

test("unarmed pending candidate proves retryable source recovery before arm", () => {
  const selected = { kind: "external", capsule: capsule("release-old") };
  const restartedSource = generation(
    "release-old",
    "launch-source-restarted",
    4299,
  );
  const proof = evaluateRuntimeRestartProof(expectedRecord, {
    control: {
      revision: 7,
      selected,
      externalCurrent: capsule("release-old"),
      activeLaunch: {
        selected,
        phase: "running",
        launchInstanceId: restartedSource.launchInstanceId,
        spawnAttemptId: "source-spawn",
        payloadRegistration: {
          releaseId: restartedSource.releaseId,
          launchInstanceId: restartedSource.launchInstanceId,
          spawnAttemptId: "source-spawn",
          payload: restartedSource.payload,
          processGroup: restartedSource.processGroup,
        },
      },
      pendingSelection: {
        activationId: expectedRecord.expectedActivationId,
        candidate: capsule(expectedRecord.expectedReleaseId),
        sourceGeneration,
        handoffReady: false,
      },
      committedSelection: null,
    },
    failure: null,
  });

  assert.equal(proof.kind, "source_recovered_before_arm");
  assert.equal(proof.retryable, true);
  assert.equal(proof.sourceLaunchInstanceId, "launch-old");
  assert.equal(proof.launchInstanceId, "launch-source-restarted");
});

test("receipt activation release and source mismatches never complete a restart", () => {
  const cases = [
    committedLauncherStatus({ activationId: "activation-other" }),
    committedLauncherStatus({ committedReleaseId: "release-other" }),
    committedLauncherStatus({
      committedSourceGeneration: generation(
        "release-old",
        "launch-unrelated",
        4300,
      ),
    }),
  ];

  for (const status of cases) {
    const proof = evaluateRuntimeRestartProof(expectedRecord, status);
    assert.equal(proof.kind, "mismatch");
  }
});

test("a receipt with an impossible future control revision never completes a restart", () => {
  const status = committedLauncherStatus({ controlRevision: 44 });
  status.control.revision = 43;

  const proof = evaluateRuntimeRestartProof(expectedRecord, status);

  assert.equal(proof.kind, "mismatch");
  assert.equal(proof.commitRevision, 44);
});

test("malformed committed receipt fields never complete a restart", () => {
  const malformedTimestamp = committedLauncherStatus({
    committedAt: "not-rfc3339",
  });
  assert.equal(
    evaluateRuntimeRestartProof(expectedRecord, malformedTimestamp).kind,
    "mismatch",
  );

  const incompleteCandidate = committedLauncherStatus();
  incompleteCandidate.control.committedSelection.candidate = {
    releaseId: "release-new",
  };
  assert.equal(
    evaluateRuntimeRestartProof(expectedRecord, incompleteCandidate).kind,
    "mismatch",
  );

  const relativeCandidate = committedLauncherStatus();
  relativeCandidate.control.committedSelection.candidate = {
    releaseId: "release-new",
    root: "relative/runtime",
    entrypoint: "relative/runtime/bin/runtime",
  };
  assert.equal(
    evaluateRuntimeRestartProof(expectedRecord, relativeCandidate).kind,
    "mismatch",
  );

  const escapedEntrypoint = committedLauncherStatus();
  escapedEntrypoint.control.committedSelection.candidate = {
    releaseId: "release-new",
    root: "/runtime/release-new",
    entrypoint: "/runtime/other/bin/runtime",
  };
  assert.equal(
    evaluateRuntimeRestartProof(expectedRecord, escapedEntrypoint).kind,
    "mismatch",
  );

  const invalidCalendarDate = committedLauncherStatus({
    committedAt: "2026-02-30T00:00:00Z",
  });
  assert.equal(
    evaluateRuntimeRestartProof(expectedRecord, invalidCalendarDate).kind,
    "mismatch",
  );
});

test("active payload registration must prove a complete distinct generation", () => {
  const missingRegistration = committedLauncherStatus();
  missingRegistration.control.activeLaunch.payloadRegistration = null;
  assert.notEqual(
    evaluateRuntimeRestartProof(expectedRecord, missingRegistration).kind,
    "committed_active",
  );

  const mismatchedRegistration = committedLauncherStatus();
  mismatchedRegistration.control.activeLaunch.payloadRegistration.launchInstanceId =
    "launch-mismatch";
  assert.notEqual(
    evaluateRuntimeRestartProof(expectedRecord, mismatchedRegistration).kind,
    "committed_active",
  );

  const reusedSourcePayload = committedLauncherStatus();
  reusedSourcePayload.control.activeLaunch.payloadRegistration.payload =
    sourceGeneration.payload;
  reusedSourcePayload.control.activeLaunch.payloadRegistration.processGroup =
    sourceGeneration.processGroup;
  assert.notEqual(
    evaluateRuntimeRestartProof(expectedRecord, reusedSourcePayload).kind,
    "committed_active",
  );
});

test("a later same-release activation receipt cannot complete an older request", () => {
  const proof = evaluateRuntimeRestartProof(
    expectedRecord,
    committedLauncherStatus({
      activationId: "activation-later",
      launchInstanceId: "launch-later",
    }),
  );

  assert.equal(proof.kind, "mismatch");
  assert.equal(proof.committedActivationId, "activation-later");
});

test("legacy control without a committed selection receipt is proof unavailable", () => {
  const proof = evaluateRuntimeRestartProof(
    expectedRecord,
    committedLauncherStatus({ includeReceipt: false }),
  );

  assert.equal(proof.kind, "proof_unavailable");
  assert.equal(proof.retryable, false);
});

test("matching receipt remains in progress between commit and running payload registration", () => {
  const committed = committedLauncherStatus();
  committed.control.activeLaunch = null;
  const afterCommit = evaluateRuntimeRestartProof(expectedRecord, committed);
  assert.equal(afterCommit.kind, "in_progress");
  assert.equal(afterCommit.stage, "awaiting_candidate_active");

  committed.control.activeLaunch = {
    selected: committed.control.selected,
    launchInstanceId: "launch-new",
    spawnAttemptId: "spawn-new",
    phase: "spawn_planned",
  };
  const spawnPlanned = evaluateRuntimeRestartProof(expectedRecord, committed);
  assert.equal(spawnPlanned.kind, "in_progress");
  assert.equal(spawnPlanned.stage, "candidate_spawn_planned");
});

test("old release relaunch proves source recovery before candidate arm", () => {
  const proof = evaluateRuntimeRestartProof(
    expectedRecord,
    committedLauncherStatus({
      releaseId: "release-old",
      launchInstanceId: "launch-old-restarted",
    }),
  );

  assert.equal(proof.kind, "source_recovered_before_arm");
  assert.equal(proof.retryable, true);
  assert.equal(proof.sourceReleaseId, "release-old");
});

test("matching Launcher failure evidence projects previous and Seed fallback", () => {
  for (const fallbackKind of ["external", "seed"]) {
    const fallbackReleaseId =
      fallbackKind === "external" ? "release-previous" : "release-seed";
    const selected = {
      kind: fallbackKind,
      capsule: capsule(fallbackReleaseId),
    };
    const fallbackGeneration = generation(
      fallbackReleaseId,
      `launch-${fallbackKind}`,
      fallbackKind === "external" ? 5200 : 5300,
    );
    const proof = evaluateRuntimeRestartProof(
      expectedRecord,
      {
        control: {
          revision: 43,
          selected,
          externalCurrent:
            fallbackKind === "external"
              ? capsule(fallbackReleaseId)
              : null,
          pendingSelection: null,
          activeLaunch: {
            selected,
            launchInstanceId: `launch-${fallbackKind}`,
            spawnAttemptId: `spawn-${fallbackKind}`,
            phase: "running",
            payloadRegistration: {
              releaseId: fallbackReleaseId,
              launchInstanceId: `launch-${fallbackKind}`,
              spawnAttemptId: `spawn-${fallbackKind}`,
              payload: fallbackGeneration.payload,
              processGroup: fallbackGeneration.processGroup,
            },
          },
          committedSelection: {
            activationId: "activation-1",
            candidate: capsule("release-new"),
            sourceGeneration,
            committedAt: "2026-10-11T00:00:00Z",
            controlRevision: 42,
          },
        },
        failure: {
          activationId: "activation-1",
          releaseId: "release-new",
          sourceGeneration,
          code: "payload_exited",
          message: "candidate failed",
          fallback: selected,
        },
      },
    );

    assert.equal(proof.kind, "fallback");
    assert.equal(proof.fallbackKind, fallbackKind);
    assert.equal(proof.fallbackReleaseId, fallbackReleaseId);
  }
});

test("fallback proof requires failure evidence for the same activation and source generation", () => {
  const selected = {
    kind: "external",
    capsule: capsule("release-previous"),
  };
  const fallbackGeneration = generation(
    "release-previous",
    "launch-previous",
    5200,
  );
  const status = {
    control: {
      revision: 43,
      selected,
      externalCurrent: capsule("release-previous"),
      pendingSelection: null,
      activeLaunch: {
        selected,
        launchInstanceId: "launch-previous",
        spawnAttemptId: "spawn-previous",
        phase: "running",
        payloadRegistration: {
          releaseId: "release-previous",
          launchInstanceId: "launch-previous",
          spawnAttemptId: "spawn-previous",
          payload: fallbackGeneration.payload,
          processGroup: fallbackGeneration.processGroup,
        },
      },
      committedSelection: {
        activationId: "activation-1",
        candidate: capsule("release-new"),
        sourceGeneration,
        committedAt: "2026-10-11T00:00:00Z",
        controlRevision: 42,
      },
    },
    failure: {
      activationId: "activation-other",
      releaseId: "release-new",
      sourceGeneration,
      code: "payload_exited",
      message: "candidate failed",
      fallback: selected,
    },
  };

  assert.equal(evaluateRuntimeRestartProof(expectedRecord, status).kind, "mismatch");

  status.failure.activationId = "activation-1";
  status.failure.sourceGeneration = generation(
    "release-old",
    "launch-unrelated",
    4300,
  );
  assert.equal(evaluateRuntimeRestartProof(expectedRecord, status).kind, "mismatch");
});

test("armed candidate remains in progress", () => {
  const proof = evaluateRuntimeRestartProof(expectedRecord, {
    control: {
      selected: {
        kind: "external",
        capsule: { releaseId: "release-old" },
      },
      externalCurrent: { releaseId: "release-old" },
      activeLaunch: null,
      pendingSelection: {
        activationId: "activation-1",
        candidate: { releaseId: "release-new" },
        sourceGeneration,
        handoffReady: true,
      },
      committedSelection: null,
    },
    failure: null,
  });

  assert.equal(proof.kind, "in_progress");
  assert.equal(proof.stage, "armed_pending_commit");
});

test("same-release restart requires a new active generation", () => {
  const sameReleaseSource = generation(
    "release-current",
    "launch-old",
    4200,
  );
  const record = {
    expectedActivationId: "activation-same",
    expectedReleaseId: "release-current",
    sourceGeneration: sameReleaseSource,
  };

  assert.equal(
    evaluateRuntimeRestartProof(
      record,
      committedLauncherStatus({
        activationId: "activation-same",
        releaseId: "release-current",
        launchInstanceId: "launch-old",
        committedSourceGeneration: sameReleaseSource,
      }),
    ).kind,
    "mismatch",
  );
  assert.equal(
    evaluateRuntimeRestartProof(
      record,
      committedLauncherStatus({
        activationId: "activation-same",
        releaseId: "release-current",
        launchInstanceId: "launch-new",
        committedSourceGeneration: sameReleaseSource,
      }),
    ).kind,
    "committed_active",
  );
});

test("missing source generation cannot prove same-release restart completed", () => {
  const proof = evaluateRuntimeRestartProof(
    {
      expectedActivationId: "activation-same",
      expectedReleaseId: "release-current",
    },
    committedLauncherStatus({
      releaseId: "release-current",
      launchInstanceId: "launch-current",
    }),
  );

  assert.equal(proof.kind, "proof_unavailable");
  assert.equal(proof.retryable, false);
  assert.match(proof.reason, /source generation identity/i);
});

test("partial source generation cannot prove restart completion", () => {
  const proof = evaluateRuntimeRestartProof(
    {
      expectedActivationId: "activation-1",
      expectedReleaseId: "release-new",
      sourceGeneration: {
        releaseId: "release-old",
        launchInstanceId: "launch-old",
      },
    },
    committedLauncherStatus(),
  );

  assert.equal(proof.kind, "proof_unavailable");
  assert.equal(proof.retryable, false);
  assert.match(proof.reason, /complete source generation identity/i);
});

test("missing source generation is terminal before Launcher status inspection", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.recordExpectedCandidate(
      "restart-1",
      {
        activationId: "activation-1",
        releaseId: "release-current",
      },
      "host-old",
    );
    let inspections = 0;
    let notices = 0;
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute");
      },
      recover: async (record) => {
        notices += 1;
        assert.equal(record.phase, "proof_unavailable");
        assert.equal(record.outcomeProof.retryable, false);
      },
      inspectLauncherStatus: () => {
        inspections += 1;
        throw new Error("status unavailable");
      },
      hostInstanceId: "host-new",
      logger: { error: () => {}, warn: () => {} },
    });

    const first = await controller.recoverPending();
    const second = await controller.recoverPending();

    assert.equal(inspections, 0);
    assert.equal(notices, 1);
    assert.equal(first.recoveryOutcomes[0].kind, "proof_unavailable");
    assert.equal(first.recoveryOutcomes[0].retryable, false);
    assert.deepEqual(second.expectedRequestIds, []);
    assert.deepEqual(await store.recoverable(), []);
    const duplicate = await store.accept(notification("restart-1"));
    assert.equal(duplicate.record.outcomePhase, "proof_unavailable");
  });
});

test("crash between Host resume and Launcher commit remains retryable and idempotent", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.recordExpectedCandidate(
      "restart-1",
      expectedCandidate,
      "host-old",
    );
    await store.recordPrepareReport("restart-1", interruptedPrepareReport);
    let proofReady = false;
    let participantProgress = false;
    let participantRuns = 0;
    let participantSends = 0;
    let requesterRecoveries = 0;
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recoverParticipants: async () => {
        participantRuns += 1;
        if (!participantProgress) {
          participantSends += 1;
          participantProgress = true;
        }
      },
      recover: async () => {
        requesterRecoveries += 1;
      },
      inspectLauncherStatus: () =>
        proofReady
          ? committedLauncherStatus()
          : {
              control: {
                selected: {
                  kind: "external",
                  capsule: { releaseId: "release-old" },
                },
                externalCurrent: { releaseId: "release-old" },
                activeLaunch: null,
                pendingSelection: {
                  activationId: "activation-1",
                  candidate: { releaseId: "release-new" },
                  sourceGeneration,
                  handoffReady: true,
                },
                committedSelection: null,
              },
              failure: null,
            },
      hostInstanceId: "host-new",
      logger: { error: () => {}, warn: () => {} },
    });

    const first = await controller.recoverPending();
    const second = await controller.recoverPending();

    assert.equal(first.recoveryOutcomes[0].kind, "in_progress");
    assert.equal(second.recoveryOutcomes[0].kind, "in_progress");
    assert.equal(participantRuns, 0);
    assert.equal(participantSends, 0);
    assert.equal(requesterRecoveries, 0);
    assert.equal((await store.recoverable())[0].phase, "awaiting_candidate");

    proofReady = true;
    const completed = await controller.recoverPending();

    assert.deepEqual(completed.recoveredThreadIds, ["thread-1"]);
    assert.equal(participantRuns, 1);
    assert.equal(participantSends, 1);
    assert.equal(requesterRecoveries, 1);
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("temporarily unavailable Launcher proof remains retryable", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.recordExpectedCandidate(
      "restart-1",
      expectedCandidate,
      "host-old",
    );
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recover: async () => {
        throw new Error("unknown proof must not emit a terminal notice");
      },
      inspectLauncherStatus: () => {
        throw new Error("status unavailable");
      },
      hostInstanceId: "host-new",
      logger: { error: () => {}, warn: () => {} },
    });

    const recovery = await controller.recoverPending();

    assert.equal(recovery.recoveryOutcomes[0].kind, "proof_unavailable");
    assert.equal(recovery.recoveryOutcomes[0].retryable, true);
    assert.equal((await store.recoverable())[0].phase, "awaiting_candidate");
  });
});

test("legacy consumed completed outcome migrates to conservative proof unavailable audit", async () => {
  await withStore(
    async (store) => {
      const duplicate = await store.accept(
        notification("restart-legacy", "thread-legacy"),
      );
      assert.equal(duplicate.kind, "duplicate");
      assert.equal(duplicate.record.phase, "consumed");
      assert.equal(duplicate.record.outcomePhase, "proof_unavailable");
      assert.equal(duplicate.record.outcomeProof.kind, "proof_unavailable");
    },
    {
      version: 2,
      records: [
        {
          requestId: "restart-legacy",
          requestedByThreadId: "thread-legacy",
          phase: "consumed",
          outcomePhase: "completed",
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
    },
  );
});

test("duplicate consumed legacy outcome broadcasts proof unavailable instead of consumed completed", async () => {
  await withStore(
    async (store) => {
      const statuses = [];
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("duplicate must not execute");
        },
        recover: async () => {},
        broadcastStatus: (status) => statuses.push(status),
        logger: { error: () => {}, warn: () => {} },
      });

      const duplicate = await controller.handle(
        notification("restart-legacy", "thread-legacy"),
      );

      assert.equal(duplicate.duplicate, true);
      assert.equal(statuses[0].runtimeRestart.phase, "proof_unavailable");
      assert.equal(statuses[0].runtimeRestart.proof.kind, "proof_unavailable");
    },
    {
      version: 2,
      records: [
        {
          requestId: "restart-legacy",
          requestedByThreadId: "thread-legacy",
          phase: "consumed",
          outcomePhase: "completed",
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
    },
  );
});

test("bootstrap recovery outcomes retain request-group identity across mixed proofs", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-committed", "thread-committed"));
    await store.recordExpectedCandidate(
      "restart-committed",
      expectedCandidate,
      "host-old",
    );
    await store.accept(notification("restart-mismatch", "thread-mismatch"));
    await store.recordExpectedCandidate(
      "restart-mismatch",
      {
        ...expectedCandidate,
        activationId: "activation-2",
        releaseId: "release-other",
      },
      "host-old",
    );
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute");
      },
      recover: async () => {},
      inspectLauncherStatus: (record) =>
        record.requestId === "restart-committed"
          ? committedLauncherStatus()
          : committedLauncherStatus({
              releaseId: "release-old",
              launchInstanceId: "launch-old-restarted",
            }),
      hostInstanceId: "host-new",
      logger: { error: () => {}, warn: () => {} },
    });

    const recovery = await controller.recoverPending();
    const byRequest = new Map(
      recovery.recoveryOutcomes.map((outcome) => [
        outcome.requestIds[0],
        outcome,
      ]),
    );

    assert.equal(byRequest.get("restart-committed").kind, "committed_active");
    assert.equal(
      byRequest.get("restart-committed").requestedByThreadId,
      "thread-committed",
    );
    assert.equal(
      byRequest.get("restart-mismatch").kind,
      "source_recovered_before_arm",
    );
    assert.equal(byRequest.get("restart-mismatch").retryable, true);
    assert.equal(
      byRequest.get("restart-mismatch").requestedByThreadId,
      "thread-mismatch",
    );
    assert.deepEqual(recovery.failedThreadIds, []);
    assert.deepEqual(recovery.recoveredThreadIds, ["thread-committed"]);
    assert.equal((await store.recoverable()).length, 1);
  });
});

test("a newer restart cannot prune or consume an older partial occurrence", async () => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "runtime-restart-occurrence-test-"),
  );
  const filePath = path.join(directory, "intents.json");
  const occurrenceA = {
    requestId: "restart-a",
    requestedByThreadId: "requester-a",
    reason: "runtime update a",
    phase: "awaiting_candidate",
    createdAtMs: 1,
    updatedAtMs: 2,
    expectedActivationId: "activation-a",
    expectedReleaseId: "release-a",
    sourceGeneration,
    handoffRecordedByHostInstanceId: "host-old",
    prepareReport: {
      status: "prepared",
      sealed: true,
      threads: [
        {
          status: "interrupted",
          threadId: "participant-a",
          provider: "native",
          turnId: "turn-a",
        },
      ],
    },
  };
  const consumedAudit = Array.from({ length: 31 }, (_, index) => ({
    requestId: `consumed-${index}`,
    requestedByThreadId: `audit-${index}`,
    phase: "consumed",
    outcomePhase: "completed",
    createdAtMs: 10 + index,
    updatedAtMs: 10 + index,
  }));
  await fs.writeFile(
    filePath,
    JSON.stringify({
      version: 3,
      records: [occurrenceA, ...consumedAudit],
    }),
    "utf8",
  );

  try {
    const store = createRuntimeRestartIntentStore(filePath, { fs });
    const occurrenceBExpectation = {
      activationId: "activation-b",
      releaseId: "release-b",
      sourceGeneration,
    };
    const occurrenceBReport = {
      status: "prepared",
      sealed: true,
      threads: [
        {
          status: "interrupted",
          threadId: "participant-b",
          provider: "native",
          turnId: "turn-b",
        },
      ],
    };
    const executionController = createRuntimeRestartController({
      store,
      execute: async (_notification, handoff) => {
        await handoff.markRuntimeRestartPrepared(occurrenceBReport);
        await handoff.markExpectedRestartHandoffReady(occurrenceBExpectation);
        return { ok: true, ...occurrenceBExpectation };
      },
      logger: { error: () => {}, warn: () => {} },
    });

    const acceptedB = await executionController.handle(
      notification("restart-b", "requester-a"),
    );
    assert.equal(acceptedB.coalesced, undefined);
    assert.equal((await acceptedB.handoff).restarting, true);
    await executionController.waitForIdle();

    const afterB = await store.recoverable();
    assert.deepEqual(
      afterB.map((record) => record.requestId).sort(),
      ["restart-a", "restart-b"],
    );
    assert.equal(
      afterB.find((record) => record.requestId === "restart-a").prepareReport
        .threads[0].turnId,
      "turn-a",
    );

    const participantAttempts = [];
    const participantMarkers = new Set();
    const requesterMarkers = new Set();
    const requesterDeliveries = [];
    let failA = true;
    const createRecoveryController = (recoveryStore, hostInstanceId) =>
      createRuntimeRestartController({
        store: recoveryStore,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recoverParticipants: async (record) => {
          const marker = `${record.requestId}:${record.prepareReport.threads[0].turnId}`;
          if (participantMarkers.has(marker)) {
            return { failedThreadIds: [] };
          }
          participantAttempts.push(marker);
          if (record.requestId === "restart-a" && failA) {
            return { failedThreadIds: ["participant-a"] };
          }
          participantMarkers.add(marker);
          return { failedThreadIds: [] };
        },
        recover: async (record) => {
          if (!requesterMarkers.has(record.requestId)) {
            requesterMarkers.add(record.requestId);
            requesterDeliveries.push(record.requestId);
          }
        },
        inspectLauncherStatus: (record) =>
          committedLauncherStatus({
            activationId:
              record.requestId === "restart-a"
                ? "activation-a"
                : "activation-b",
            releaseId:
              record.requestId === "restart-a" ? "release-a" : "release-b",
          }),
        hostInstanceId,
        logger: { error: () => {}, warn: () => {} },
      });

    const firstRecovery = await createRecoveryController(
      store,
      "host-new",
    ).recoverPending();
    assert.deepEqual(firstRecovery.failedThreadIds, ["requester-a"]);
    assert.deepEqual(firstRecovery.recoveredThreadIds, ["requester-a"]);
    assert.deepEqual(
      (await store.recoverable()).map((record) => record.requestId),
      ["restart-a"],
    );
    assert.deepEqual(participantAttempts, [
      "restart-a:turn-a",
      "restart-b:turn-b",
    ]);
    assert.deepEqual(requesterDeliveries, ["restart-a", "restart-b"]);

    failA = false;
    const reloadedStore = createRuntimeRestartIntentStore(filePath, { fs });
    const secondRecovery = await createRecoveryController(
      reloadedStore,
      "host-newer",
    ).recoverPending();

    assert.deepEqual(secondRecovery.recoveredThreadIds, ["requester-a"]);
    assert.deepEqual(secondRecovery.failedThreadIds, []);
    assert.deepEqual(await reloadedStore.recoverable(), []);
    assert.deepEqual(participantAttempts, [
      "restart-a:turn-a",
      "restart-b:turn-b",
      "restart-a:turn-a",
    ]);
    assert.deepEqual([...participantMarkers].sort(), [
      "restart-a:turn-a",
      "restart-b:turn-b",
    ]);
    assert.deepEqual(requesterDeliveries, ["restart-a", "restart-b"]);
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
});
