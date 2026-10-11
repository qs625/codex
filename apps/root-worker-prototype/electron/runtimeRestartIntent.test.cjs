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
const {
  expectedRuntimeRestartRecoveryPrompt,
} = require("./restartRecoveryPrompts.cjs");
const {
  notifyRecoverableRestartErrorOnSelf,
} = require("./restartRecoverySelfNotice.cjs");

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
    await executionStarted;
    assert.equal(executingRecord.requestId, "restart-1");
    assert.equal(executingRecord.phase, "executing");

    releaseExecution({ ok: true });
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

    assert.equal((await controller.handle(notification("one"))).ok, true);
    assert.equal(
      (await controller.handle(notification("two"))).coalesced,
      true,
    );
    assert.equal(executions, 1);
    assert.equal(
      (await store.recoverable()).find((record) => record.requestId === "one")
        .phase,
      "executing",
    );

    releaseExecution({ ok: true });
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

test("completed restart recovery consumes only after durable /self notice recording", async () => {
  await withStore(
    async (store) => {
      const selfThread = {
        id: "self-thread",
        name: "/self",
        turns: [],
      };
      const calls = [];
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recover: (record) =>
          notifyRecoverableRestartErrorOnSelf({
            sourceThreadId: record.requestedByThreadId,
            noticeId: `runtime-restart-recovery:${record.requestId}`,
            prompt: expectedRuntimeRestartRecoveryPrompt(record),
            listThreads: async () => {
              throw new Error("source /self should be used directly");
            },
            readThread: async (threadId) => {
              calls.push(["read", threadId]);
              return { thread: selfThread };
            },
            subscribeThread: async (threadId) => {
              calls.push(["subscribe", threadId]);
            },
            submitRecoveryMessage: async (thread, message) => {
              calls.push(["submit", thread.id, message.id, message.text]);
              thread.turns.push({
                items: [
                  {
                    type: "userMessage",
                    id: message.id,
                    content: [{ type: "text", text: message.text }],
                  },
                ],
              });
              return {};
            },
          }),
        hostInstanceId: "host-new",
        logger: { error: () => {}, warn: () => {} },
      });

      const result = await controller.recoverPending();

      assert.deepEqual(result.recoveredThreadIds, ["self-thread"]);
      assert.deepEqual(result.failedThreadIds, []);
      assert.deepEqual(await store.recoverable(), []);
      assert.deepEqual(
        calls.map((call) => call.slice(0, 3)),
        [
          ["read", "self-thread"],
          ["subscribe", "self-thread"],
          ["submit", "self-thread", "runtime-restart-recovery:restart-1"],
          ["read", "self-thread"],
        ],
      );
      assert.match(
        selfThread.turns[0].items[0].content[0].text,
        /Morpheus 已恢复预期的 Runtime Capsule 重启请求 restart-1/,
      );

      const duplicate = await store.accept(
        notification("restart-1", "self-thread"),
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

test("completed restart recovery releases claim when submitted notice is not durable", async () => {
  await withStore(
    async (store) => {
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recover: (record) =>
          notifyRecoverableRestartErrorOnSelf({
            sourceThreadId: record.requestedByThreadId,
            noticeId: `runtime-restart-recovery:${record.requestId}`,
            prompt: expectedRuntimeRestartRecoveryPrompt(record),
            listThreads: async () => {
              throw new Error("source /self should be used directly");
            },
            readThread: async (threadId) => ({
              thread: { id: threadId, name: "/self", turns: [] },
            }),
            subscribeThread: async () => {},
            submitRecoveryMessage: async () => ({}),
            verifyAttempts: 1,
          }),
        hostInstanceId: "host-new",
        logger: { error: () => {}, warn: () => {} },
      });

      const result = await controller.recoverPending();
      const [record] = await store.recoverable();

      assert.deepEqual(result.recoveredThreadIds, []);
      assert.deepEqual(result.failedThreadIds, ["self-thread"]);
      assert.equal(record.requestId, "restart-1");
      assert.equal(record.phase, "completed");

      const duplicate = await store.accept(
        notification("restart-1", "self-thread"),
      );
      assert.notEqual(duplicate.record.phase, "consumed");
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

test("completed restart recovery retry consumes an already-submitted user notice", async () => {
  await withStore(
    async (store) => {
      let readCount = 0;
      let submitCount = 0;
      let submittedItem = null;
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recover: (record) =>
          notifyRecoverableRestartErrorOnSelf({
            sourceThreadId: record.requestedByThreadId,
            noticeId: `runtime-restart-recovery:${record.requestId}`,
            prompt: expectedRuntimeRestartRecoveryPrompt(record),
            listThreads: async () => {
              throw new Error("source /self should be used directly");
            },
            readThread: async (threadId) => {
              readCount += 1;
              return {
                thread: {
                  id: threadId,
                  name: "/self",
                  turns:
                    submittedItem && readCount >= 3
                      ? [{ items: [submittedItem] }]
                      : [],
                },
              };
            },
            subscribeThread: async () => {},
            submitRecoveryMessage: async (_thread, message) => {
              submitCount += 1;
              submittedItem = {
                type: "userMessage",
                id: message.id,
                content: [{ type: "text", text: message.text }],
              };
              return { submitted: true };
            },
            verifyAttempts: 1,
          }),
        hostInstanceId: "host-new",
        logger: { error: () => {}, warn: () => {} },
      });

      const first = await controller.recoverPending();
      const second = await controller.recoverPending();

      assert.deepEqual(first.recoveredThreadIds, []);
      assert.deepEqual(first.failedThreadIds, ["self-thread"]);
      assert.deepEqual(second.recoveredThreadIds, ["self-thread"]);
      assert.deepEqual(second.failedThreadIds, []);
      assert.equal(submitCount, 1);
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

test("completed restart recovery ignores existing typed client recovery until user message is durable", async () => {
  await withStore(
    async (store) => {
      let submitted = false;
      const calls = [];
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recover: (record) =>
          notifyRecoverableRestartErrorOnSelf({
            sourceThreadId: record.requestedByThreadId,
            noticeId: `runtime-restart-recovery:${record.requestId}`,
            prompt: expectedRuntimeRestartRecoveryPrompt(record),
            readThread: async (threadId) => ({
              thread: {
                id: threadId,
                name: "/self",
                turns: [
                  {
                    items: [
                      {
                        type: "clientRecovery",
                        id: `runtime-restart-recovery:${record.requestId}`,
                        reason: expectedRuntimeRestartRecoveryPrompt(record),
                      },
                      ...(submitted
                        ? [
                            {
                              type: "userMessage",
                              id: "submitted-user-message",
                              content: [
                                {
                                  type: "text",
                                  text: expectedRuntimeRestartRecoveryPrompt(
                                    record,
                                  ),
                                },
                              ],
                            },
                          ]
                        : []),
                    ],
                  },
                ],
              },
            }),
            subscribeThread: async (threadId) =>
              calls.push(["subscribe", threadId]),
            submitRecoveryMessage: async (thread, message) => {
              calls.push(["submit", thread.id, message.id]);
              submitted = true;
              return {};
            },
          }),
        hostInstanceId: "host-new",
        logger: { error: () => {}, warn: () => {} },
      });

      const result = await controller.recoverPending();

      assert.deepEqual(result.recoveredThreadIds, ["self-thread"]);
      assert.deepEqual(result.failedThreadIds, []);
      assert.deepEqual(calls, [
        ["subscribe", "self-thread"],
        ["submit", "self-thread", "runtime-restart-recovery:restart-1"],
      ]);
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

test("completed restart recovery releases claim when durable notice submission fails", async () => {
  await withStore(
    async (store) => {
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recover: (record) =>
          notifyRecoverableRestartErrorOnSelf({
            sourceThreadId: record.requestedByThreadId,
            noticeId: `runtime-restart-recovery:${record.requestId}`,
            prompt: expectedRuntimeRestartRecoveryPrompt(record),
            listThreads: async () => {
              throw new Error("source /self should be used directly");
            },
            readThread: async (threadId) => ({
              thread: { id: threadId, name: "/self", turns: [] },
            }),
            subscribeThread: async () => {},
            submitRecoveryMessage: async () => {
              throw new Error("durable submission unavailable");
            },
          }),
        hostInstanceId: "host-new",
        logger: { error: () => {}, warn: () => {} },
      });

      const result = await controller.recoverPending();
      const [record] = await store.recoverable();

      assert.deepEqual(result.recoveredThreadIds, []);
      assert.deepEqual(result.failedThreadIds, ["self-thread"]);
      assert.equal(record.requestId, "restart-1");
      assert.equal(record.phase, "completed");
      assert.equal(record.completedByHostInstanceId, "host-old");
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

test("completed restart recovery releases claim when source /self read mismatches", async () => {
  await withStore(
    async (store) => {
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recover: (record) =>
          notifyRecoverableRestartErrorOnSelf({
            sourceThreadId: record.requestedByThreadId,
            noticeId: `runtime-restart-recovery:${record.requestId}`,
            prompt: expectedRuntimeRestartRecoveryPrompt(record),
            listThreads: async () => ({ selfProjectThreadId: "self-thread" }),
            readThread: async (threadId) => ({
              thread:
                threadId === "self-thread"
                  ? { id: "another-thread", name: "/self", turns: [] }
                  : { id: threadId, name: "/self", turns: [] },
            }),
            subscribeThread: async () => {
              throw new Error("must not subscribe");
            },
            submitRecoveryMessage: async () => {
              throw new Error("must not submit");
            },
          }),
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

test("completed restart recovery consumes when the durable notice already exists", async () => {
  await withStore(
    async (store) => {
      const controller = createRuntimeRestartController({
        store,
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recover: (record) =>
          notifyRecoverableRestartErrorOnSelf({
            sourceThreadId: record.requestedByThreadId,
            noticeId: `runtime-restart-recovery:${record.requestId}`,
            prompt: expectedRuntimeRestartRecoveryPrompt(record),
            listThreads: async () => {
              throw new Error("source /self should be used directly");
            },
            readThread: async (threadId) => ({
              thread: {
                id: threadId,
                name: "/self",
                turns: [
                  {
                    items: [
                      {
                        type: "userMessage",
                        id: "runtime-restart-recovery:restart-1",
                        content: [
                          {
                            type: "text",
                            text: expectedRuntimeRestartRecoveryPrompt(record),
                          },
                        ],
                      },
                    ],
                  },
                ],
              },
            }),
            subscribeThread: async () => {
              throw new Error("must not subscribe");
            },
            submitRecoveryMessage: async () => {
              throw new Error("must not submit");
            },
          }),
        hostInstanceId: "host-new",
        logger: { error: () => {}, warn: () => {} },
      });

      const result = await controller.recoverPending();

      assert.deepEqual(result.recoveredThreadIds, ["self-thread"]);
      assert.deepEqual(await store.recoverable(), []);
      const duplicate = await store.accept(
        notification("restart-1", "self-thread"),
      );
      assert.equal(duplicate.record.phase, "consumed");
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
    const prompt = expectedRuntimeRestartRecoveryPrompt(record);
    assert.match(prompt, /预期的 Runtime Capsule 重启请求/);
    assert.match(prompt, /请勿为了同一个请求连续调用/);
    assert.match(prompt, /新的代码修改/);
    assert.doesNotMatch(prompt, /\(hot\)|\(full\)/);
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

test("old release relaunch is a mismatch rather than completed proof", () => {
  const proof = evaluateRuntimeRestartProof(
    expectedRecord,
    committedLauncherStatus({
      releaseId: "release-old",
      launchInstanceId: "launch-old-restarted",
    }),
  );

  assert.equal(proof.kind, "mismatch");
  assert.equal(proof.actualSelectedReleaseId, "release-old");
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

test("pending or armed candidate remains in progress", () => {
  for (const handoffReady of [false, true]) {
    const proof = evaluateRuntimeRestartProof(
      expectedRecord,
      {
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
            handoffReady,
          },
          committedSelection: null,
        },
        failure: null,
      },
    );

    assert.equal(proof.kind, "in_progress");
    assert.equal(
      proof.stage,
      handoffReady ? "armed_pending_commit" : "pending_commit",
    );
  }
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
    const controller = createRuntimeRestartController({
      store,
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recover: async () => {
        throw new Error("in-progress recovery must not emit a terminal notice");
      },
      inspectLauncherStatus: () => ({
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
      }),
      hostInstanceId: "host-new",
      logger: { error: () => {}, warn: () => {} },
    });

    const first = await controller.recoverPending();
    const second = await controller.recoverPending();

    assert.equal(first.recoveryOutcomes[0].kind, "in_progress");
    assert.equal(second.recoveryOutcomes[0].kind, "in_progress");
    assert.equal((await store.recoverable())[0].phase, "awaiting_candidate");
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
    assert.equal(byRequest.get("restart-mismatch").kind, "mismatch");
    assert.equal(
      byRequest.get("restart-mismatch").requestedByThreadId,
      "thread-mismatch",
    );
  });
});
