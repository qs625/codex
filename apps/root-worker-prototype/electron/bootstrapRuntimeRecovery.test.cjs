const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");

const {
  createBootstrapRuntimeRecovery,
  restartRecoveryNeedsRetry,
} = require("./bootstrapRuntimeRecovery.cjs");
const {
  createRuntimeRestartController,
  createRuntimeRestartIntentStore,
} = require("./runtimeRestartIntent.cjs");
const {
  autoResumeFingerprint,
  autoResumePromptForOccurrence,
  createThreadAutoResumeCoordinator,
  mergeAutoResumeResults,
} = require("./threadAutoResume.cjs");

function deferred() {
  let resolve;
  const promise = new Promise((next) => {
    resolve = next;
  });
  return { promise, resolve };
}

test("bootstrap returns the first metadata list without awaiting restart recovery", async () => {
  const pendingRecovery = deferred();
  const calls = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      calls.push("list");
      return { threads: [{ id: "thread-a" }] };
    },
    recoverPending: async () => {
      calls.push("recover");
      return pendingRecovery.promise;
    },
    runRecoveryFanout: async () => {
      calls.push("fanout");
      return {};
    },
    scheduleRecoveryRetries: () => calls.push("schedule"),
    mergeRecoveryResults: (...results) => results,
  });

  const listResult = await bootstrap.loadMetadata();

  assert.deepEqual(listResult.threads, [{ id: "thread-a" }]);
  assert.deepEqual(calls, ["list", "recover"]);

  pendingRecovery.resolve({ recoveryOccurrenceId: "restart-1" });
  await bootstrap.recoveryTask();
  assert.deepEqual(calls, [
    "list",
    "recover",
    "schedule",
    "fanout",
    "list",
    "fanout",
  ]);
});

test("multiple bootstrap loads share one background recovery task", async () => {
  const calls = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      calls.push("list");
      return { threads: [] };
    },
    recoverPending: async () => {
      calls.push("recover");
      return {};
    },
    runRecoveryFanout: async () => {
      calls.push("fanout");
      return {};
    },
    scheduleRecoveryRetries: () => calls.push("schedule"),
    mergeRecoveryResults: (...results) => results,
  });

  await bootstrap.loadMetadata();
  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();

  assert.equal(calls.filter((call) => call === "recover").length, 1);
  assert.equal(calls.filter((call) => call === "fanout").length, 2);
});

test("bootstrap skips recovery orchestration when typed recovery facts are absent", async () => {
  const calls = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      calls.push("list");
      return { threads: [{ id: "thread-a" }] };
    },
    recoverPending: async () => {
      calls.push("recover");
      return {};
    },
    shouldRunRecovery: (expectedRestart) => {
      calls.push("gate");
      return Boolean(expectedRestart.recoveryOccurrenceId);
    },
    runRecoveryFanout: async () => {
      calls.push("fanout");
      return {};
    },
    scheduleRecoveryRetries: () => calls.push("schedule"),
    mergeRecoveryResults: (...results) => {
      calls.push("merge");
      return { resultCount: results.length };
    },
  });

  const listResult = await bootstrap.loadMetadata();
  const recoveryResult = await bootstrap.recoveryTask();

  assert.deepEqual(listResult.threads, [{ id: "thread-a" }]);
  assert.deepEqual(calls, ["list", "recover", "gate", "merge"]);
  assert.deepEqual(recoveryResult, {
    expectedRestart: {},
    autoResume: { resultCount: 0 },
  });
});

test("pending recovery outcome keeps two-phase fanout and retry scheduling", async () => {
  const calls = [];
  const expectedRestart = {
    recoveryOutcomes: [{ kind: "in_progress" }],
  };
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      calls.push("list");
      return { threads: [{ id: "thread-a" }] };
    },
    recoverPending: async () => {
      calls.push("recover");
      return expectedRestart;
    },
    shouldRunRecovery: restartRecoveryNeedsRetry,
    runRecoveryFanout: async () => {
      calls.push("fanout");
      return {};
    },
    scheduleRecoveryRetries: () => calls.push("schedule"),
    mergeRecoveryResults: (...results) => results,
  });

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();

  assert.deepEqual(calls, [
    "list",
    "recover",
    "schedule",
    "fanout",
    "list",
    "fanout",
  ]);
});

test("bootstrap preserves metadata list errors and does not start recovery", async () => {
  let recoveryCalls = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      throw new Error("typed list failure");
    },
    recoverPending: async () => {
      recoveryCalls += 1;
      return {};
    },
    runRecoveryFanout: async () => ({}),
    scheduleRecoveryRetries: () => {},
    mergeRecoveryResults: (...results) => results,
  });

  await assert.rejects(bootstrap.loadMetadata(), /typed list failure/);
  assert.equal(recoveryCalls, 0);
  assert.equal(bootstrap.recoveryTask(), null);
});

test("initial fanout failure keeps delayed retries and permits bootstrap reentry", async () => {
  const calls = [];
  let fanoutAttempts = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      calls.push("list");
      return { threads: [{ id: "thread-a" }] };
    },
    recoverPending: async () => {
      calls.push("recover");
      return { recoveryOccurrenceId: "restart-1" };
    },
    runRecoveryFanout: async () => {
      calls.push("fanout");
      fanoutAttempts += 1;
      if (fanoutAttempts === 1) {
        throw new Error("transient loaded-list failure");
      }
      return {};
    },
    scheduleRecoveryRetries: () => calls.push("schedule"),
    mergeRecoveryResults: (...results) => results,
    logger: { warn: () => {} },
  });

  await bootstrap.loadMetadata();
  assert.equal(await bootstrap.recoveryTask(), null);
  assert.deepEqual(calls, ["list", "recover", "schedule", "fanout"]);

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  assert.equal(calls.filter((call) => call === "recover").length, 2);
  assert.equal(calls.filter((call) => call === "schedule").length, 2);
  assert.equal(calls.filter((call) => call === "fanout").length, 3);
});

test("recoverPending failure permits a later bootstrap retry", async () => {
  let recoverAttempts = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({ threads: [] }),
    recoverPending: async () => {
      recoverAttempts += 1;
      if (recoverAttempts === 1) {
        throw new Error("transient intent-store failure");
      }
      return {};
    },
    runRecoveryFanout: async () => ({}),
    scheduleRecoveryRetries: () => {},
    mergeRecoveryResults: (...results) => results,
    logger: { warn: () => {} },
  });

  await bootstrap.loadMetadata();
  assert.equal(await bootstrap.recoveryTask(), null);
  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();

  assert.equal(recoverAttempts, 2);
});

test("background metadata refresh failure permits a later bootstrap retry", async () => {
  let listCalls = 0;
  let recoverCalls = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      listCalls += 1;
      if (listCalls === 2) {
        throw new Error("transient metadata refresh failure");
      }
      return { threads: [] };
    },
    recoverPending: async () => {
      recoverCalls += 1;
      return {};
    },
    runRecoveryFanout: async () => ({}),
    scheduleRecoveryRetries: () => {},
    mergeRecoveryResults: (...results) => results,
    logger: { warn: () => {} },
  });

  await bootstrap.loadMetadata();
  assert.equal(await bootstrap.recoveryTask(), null);
  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();

  assert.equal(recoverCalls, 2);
  assert.equal(listCalls, 4);
});

test("typed fanout failures keep the occurrence re-enterable", async () => {
  let recoveryRuns = 0;
  const successfulThreadIds = new Set();
  const deliveredThreadIds = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({
      threads: [{ id: "thread-a" }, { id: "thread-b" }],
    }),
    recoverPending: async () => ({}),
    runRecoveryFanout: async () => {
      recoveryRuns += 1;
      if (recoveryRuns <= 2) {
        if (!successfulThreadIds.has("thread-b")) {
          deliveredThreadIds.push("thread-b");
        }
        successfulThreadIds.add("thread-b");
        return {
          resumedThreadIds: recoveryRuns === 1 ? ["thread-b"] : [],
          failedThreadIds: ["thread-a"],
        };
      }
      if (!successfulThreadIds.has("thread-a")) {
        deliveredThreadIds.push("thread-a");
      }
      successfulThreadIds.add("thread-a");
      return {
        resumedThreadIds: ["thread-a"],
        failedThreadIds: [],
      };
    },
    scheduleRecoveryRetries: () => {},
    mergeRecoveryResults: (...results) => ({
      resumedThreadIds: [
        ...new Set(results.flatMap((result) => result.resumedThreadIds ?? [])),
      ],
      failedThreadIds: [
        ...new Set(results.flatMap((result) => result.failedThreadIds ?? [])),
      ].filter((threadId) => !successfulThreadIds.has(threadId)),
    }),
  });

  await bootstrap.loadMetadata();
  const firstTask = bootstrap.recoveryTask();
  const first = await firstTask;
  assert.deepEqual(first.autoResume.failedThreadIds, ["thread-a"]);
  assert.equal(bootstrap.recoveryTask(), null);

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  assert.equal(recoveryRuns, 4);
  assert.deepEqual([...successfulThreadIds].sort(), ["thread-a", "thread-b"]);
  assert.deepEqual(deliveredThreadIds, ["thread-b", "thread-a"]);
});

test("delayed retry refreshes semantic metadata for cold candidates", async () => {
  let recoverCalls = 0;
  let retryFanout = null;
  const fanoutCandidates = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({
      threads: [{ id: "cold-active", lifecycleStatus: { type: "active" } }],
    }),
    recoverPending: async () => {
      recoverCalls += 1;
      return { attempt: recoverCalls };
    },
    runRecoveryFanout: async ({ listedThreads }) => {
      fanoutCandidates.push(listedThreads.map((thread) => thread.id));
      return { resumedThreadIds: [], failedThreadIds: [] };
    },
    scheduleRecoveryRetries: ({ runFanout }) => {
      retryFanout = runFanout;
    },
    mergeRecoveryResults: () => ({
      resumedThreadIds: [],
      failedThreadIds: [],
    }),
  });

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  await retryFanout();

  assert.equal(recoverCalls, 2);
  assert.deepEqual(fanoutCandidates, [
    ["cold-active"],
    ["cold-active"],
    ["cold-active"],
  ]);
});

test("bootstrap replaces and disposes the owned retry schedule", async () => {
  const schedules = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({ threads: [] }),
    recoverPending: async () => ({
      recoveryOutcomes: [{ kind: "in_progress" }],
    }),
    shouldRunRecovery: restartRecoveryNeedsRetry,
    runRecoveryFanout: async () => ({
      resumedThreadIds: [],
      failedThreadIds: [],
    }),
    scheduleRecoveryRetries: () => {
      const schedule = {
        cancelCalls: 0,
        cancel() {
          schedule.cancelCalls += 1;
        },
      };
      schedules.push(schedule);
      return schedule;
    },
    mergeRecoveryResults: mergeAutoResumeResults,
  });

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();

  assert.equal(schedules.length, 2);
  assert.equal(schedules[0].cancelCalls, 1);
  assert.equal(schedules[1].cancelCalls, 0);

  bootstrap.dispose();
  bootstrap.dispose();
  assert.equal(schedules[1].cancelCalls, 1);
});

test("bootstrap reentry cancels a retry schedule when no work remains", async () => {
  const schedules = [];
  let recoverCalls = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({ threads: [] }),
    recoverPending: async () => {
      recoverCalls += 1;
      return recoverCalls === 1
        ? { recoveryOutcomes: [{ kind: "in_progress" }] }
        : {};
    },
    shouldRunRecovery: restartRecoveryNeedsRetry,
    runRecoveryFanout: async () => ({
      resumedThreadIds: [],
      failedThreadIds: [],
    }),
    scheduleRecoveryRetries: () => {
      const schedule = {
        cancelCalls: 0,
        cancel() {
          schedule.cancelCalls += 1;
        },
      };
      schedules.push(schedule);
      return schedule;
    },
    mergeRecoveryResults: mergeAutoResumeResults,
  });

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();

  assert.equal(schedules.length, 1);
  assert.equal(schedules[0].cancelCalls, 1);
});

test("bootstrap dispose prevents a pending recovery from scheduling retries", async () => {
  const pendingRecovery = deferred();
  let scheduleCalls = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({ threads: [] }),
    recoverPending: async () => pendingRecovery.promise,
    shouldRunRecovery: restartRecoveryNeedsRetry,
    runRecoveryFanout: async () => ({
      resumedThreadIds: [],
      failedThreadIds: [],
    }),
    scheduleRecoveryRetries: () => {
      scheduleCalls += 1;
      return { cancel() {} };
    },
    mergeRecoveryResults: mergeAutoResumeResults,
  });

  await bootstrap.loadMetadata();
  bootstrap.dispose();
  pendingRecovery.resolve({
    recoveryOutcomes: [{ kind: "in_progress" }],
  });

  assert.equal(await bootstrap.recoveryTask(), null);
  assert.equal(scheduleCalls, 0);

  await bootstrap.loadMetadata();
  assert.equal(scheduleCalls, 0);
});

test("retry classification keeps pending proof and failed recovery re-enterable", () => {
  assert.equal(
    restartRecoveryNeedsRetry({
      recoveryOutcomes: [{ kind: "in_progress" }],
    }),
    true,
  );
  assert.equal(
    restartRecoveryNeedsRetry({
      recoveryOutcomes: [{ kind: "proof_unavailable", retryable: true }],
    }),
    true,
  );
  assert.equal(
    restartRecoveryNeedsRetry({
      failedThreadIds: ["requester"],
      recoveryOutcomes: [{ kind: "committed_active" }],
    }),
    true,
  );
  assert.equal(
    restartRecoveryNeedsRetry({
      recoveredThreadIds: ["requester"],
      recoveryOutcomes: [{ kind: "committed_active" }],
    }),
    false,
  );
  assert.equal(
    restartRecoveryNeedsRetry({
      recoveredThreadIds: ["requester"],
      recoveryOutcomes: [{ kind: "fallback" }],
    }),
    false,
  );
  assert.equal(
    restartRecoveryNeedsRetry({
      recoveryOutcomes: [
        { kind: "source_recovered_before_arm", retryable: true },
      ],
    }),
    true,
  );
});

test("delayed proof retry consumes persisted same-release participant recovery", async () => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "bootstrap-runtime-recovery-test-"),
  );
  try {
    const intentPath = path.join(directory, "intents.json");
    const sourceGeneration = {
      releaseId: "release-same",
      launchInstanceId: "launch-old",
      payload: { pid: 41, startIdentity: 410 },
      processGroup: {
        leader: { pid: 41, startIdentity: 410 },
        pgid: 41,
      },
    };
    const occurrenceId = "runtime-restart:restart-1";
    const participantThreadId = "participant-thread";
    const participantTurnId = "participant-turn";
    await fs.writeFile(
      intentPath,
      JSON.stringify({
        version: 3,
        records: [
          {
            requestId: "restart-1",
            requestedByThreadId: "requester-thread",
            reason: "runtime update",
            phase: "awaiting_candidate",
            createdAtMs: 1,
            updatedAtMs: 2,
            expectedActivationId: "activation-1",
            expectedReleaseId: "release-same",
            sourceGeneration,
            handoffRecordedByHostInstanceId: "host-old",
            prepareReport: {
              status: "prepared",
              sealed: true,
              threads: [
                {
                  status: "interrupted",
                  threadId: participantThreadId,
                  provider: "native",
                  turnId: participantTurnId,
                },
              ],
            },
          },
        ],
      }),
      "utf8",
    );
    const store = createRuntimeRestartIntentStore(intentPath, { fs });
    const completed = new Set();
    const sent = [];
    const recoveryPrompt = autoResumePromptForOccurrence(occurrenceId);
    const participant = {
      id: participantThreadId,
      cwd: "/workspace/project",
      source: "appServer",
      threadSource: "user",
      lifecycleStatus: {
        type: "final",
        result: {
          type: "errored",
          message: "RuntimeRestartInterrupted",
        },
      },
      model: "gpt",
      modelProvider: "openai",
      turns: [],
    };
    const coordinator = createThreadAutoResumeCoordinator({
      readThread: async () => ({
        thread: {
          ...participant,
          turns: sent.map((message, index) => ({
            id: `recovery-turn-${index}`,
            items: [
              {
                type: "userMessage",
                content: [{ type: "text", text: message }],
              },
            ],
          })),
        },
      }),
      subscribeThread: async () => {},
      sendResumeInput: async (_thread, text) => {
        sent.push(text);
      },
      stateStore: {
        has: async (key) => completed.has(key),
        mark: async (key) => completed.add(key),
      },
    });
    let proofReady = false;
    let requesterRecoveries = 0;
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recoverParticipants: async () => {
        await coordinator.deliverRestartParticipantRecovery({
          threadId: participantThreadId,
          turnId: participantTurnId,
          recoveryOccurrenceId: occurrenceId,
        });
      },
      recover: async () => {
        requesterRecoveries += 1;
      },
      inspectLauncherStatus: () =>
        proofReady
          ? committedSameReleaseStatus(sourceGeneration)
          : armedSameReleaseStatus(sourceGeneration),
      hostInstanceId: "host-new",
      logger: { error: () => {}, warn: () => {} },
    });
    let delayedRetry = null;
    const bootstrap = createBootstrapRuntimeRecovery({
      listThreads: async () => ({ threads: [participant] }),
      recoverPending: () => controller.recoverPending(),
      runRecoveryFanout: async () => ({
        resumedThreadIds: [],
        skippedThreadIds: [],
        failedThreadIds: [],
        errors: [],
      }),
      scheduleRecoveryRetries: ({ runFanout }) => {
        delayedRetry = runFanout;
      },
      mergeRecoveryResults: mergeAutoResumeResults,
    });

    await bootstrap.loadMetadata();
    const initial = await bootstrap.recoveryTask();
    assert.equal(initial.expectedRestart.recoveryOutcomes[0].kind, "in_progress");
    assert.equal(bootstrap.recoveryTask(), null);
    assert.deepEqual(sent, []);
    assert.equal(
      completed.has(autoResumeFingerprint(participant, occurrenceId)),
      false,
    );
    assert.equal(requesterRecoveries, 0);
    assert.equal((await store.recoverable())[0].phase, "awaiting_candidate");

    proofReady = true;
    await delayedRetry();

    assert.deepEqual(sent, [recoveryPrompt]);
    assert.equal(
      completed.has(autoResumeFingerprint(participant, occurrenceId)),
      true,
    );
    assert.equal(requesterRecoveries, 1);
    assert.deepEqual(await store.recoverable(), []);
    const persisted = JSON.parse(await fs.readFile(intentPath, "utf8"));
    assert.equal(persisted.records[0].phase, "consumed");
    assert.equal(persisted.records[0].outcomePhase, "completed");
    assert.equal(
      persisted.records[0].outcomeProof.kind,
      "committed_active",
    );
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
});

function capsule(releaseId) {
  return {
    releaseId,
    root: `/runtime/${releaseId}`,
    entrypoint: `/runtime/${releaseId}/bin/runtime`,
  };
}

function armedSameReleaseStatus(sourceGeneration) {
  return {
    control: {
      revision: 10,
      selected: { kind: "external", capsule: capsule("release-same") },
      externalCurrent: capsule("release-same"),
      activeLaunch: null,
      pendingSelection: {
        activationId: "activation-1",
        candidate: capsule("release-same"),
        sourceGeneration,
        handoffReady: true,
      },
      committedSelection: null,
    },
    failure: null,
  };
}

function committedSameReleaseStatus(sourceGeneration) {
  const selected = { kind: "external", capsule: capsule("release-same") };
  return {
    control: {
      revision: 12,
      selected,
      externalCurrent: capsule("release-same"),
      activeLaunch: {
        selected,
        launchInstanceId: "launch-new",
        spawnAttemptId: "spawn-new",
        phase: "running",
        payloadRegistration: {
          releaseId: "release-same",
          launchInstanceId: "launch-new",
          spawnAttemptId: "spawn-new",
          payload: { pid: 42, startIdentity: 420 },
          processGroup: {
            leader: { pid: 42, startIdentity: 420 },
            pgid: 42,
          },
        },
      },
      pendingSelection: null,
      committedSelection: {
        activationId: "activation-1",
        candidate: capsule("release-same"),
        sourceGeneration,
        committedAt: "2026-10-20T00:00:00Z",
        controlRevision: 11,
      },
    },
    failure: null,
  };
}
