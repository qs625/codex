const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const { EventEmitter } = require("node:events");
const os = require("node:os");
const path = require("node:path");

const {
  autoResumePromptForOccurrence,
  autoResumeFingerprint,
  requesterRecoveryFingerprint,
  autoResumeOccurrenceId,
  collectRuntimeRecoveryThreads,
  createDurableRequesterInputSender,
  createJsonAutoResumeStateStore,
  createThreadAutoResumeCoordinator,
  isAutoResumeTargetLifecycleStatus,
  isAutoResumeEligibleThread,
  incompleteRuntimeRestartParticipantIds,
  mergeAutoResumeResults,
  pickAutoResumeCandidates,
  runRuntimeRecoveryFanout,
  runtimeRestartThreadReadResult,
  runtimeRestartRecoveryDisposition,
  scheduleRuntimeRecoveryFanoutRetries,
} = require("./threadAutoResume.cjs");

test("expected participants must be resumed or exactly reconciled", () => {
  assert.deepEqual(
    incompleteRuntimeRestartParticipantIds({
      expectedThreadIds: [
        "resumed",
        "reconciled",
        "skipped",
        "blocked",
        "requester",
      ],
      requesterThreadIds: ["requester"],
      result: {
        resumedThreadIds: ["resumed"],
        reconciledThreadIds: ["reconciled"],
        skippedThreadIds: ["skipped"],
        failedThreadIds: ["blocked"],
      },
    }),
    ["skipped", "blocked"],
  );
});

test("production thread/read response preserves typed runtime restart facts", () => {
  const thread = { id: "thread-1", turns: [] };
  const runtimeRestartHistory = [
    {
      type: "interruption",
      occurrenceId: "runtime-restart:r1",
      activationId: "activation-1",
      releaseId: "release-1",
      sourceGeneration: "{\"releaseId\":\"source-1\"}",
      classification: "active_turn",
      provider: "native",
      turnId: "turn-1",
    },
  ];

  assert.deepEqual(
    runtimeRestartThreadReadResult(thread, {
      thread,
      runConfig: { model: "gpt" },
      runtimeRestartHistory,
    }),
    { thread, runtimeRestartHistory },
  );
});

test("sealed participant recovery sends once without lifecycle or history gates", async () => {
  const occurrenceId = "runtime-restart:r1";
  const thread = projectRootThread({
    id: "participant-1",
    lifecycleStatus: {
      type: "final",
      result: { type: "errored", message: "provider failed" },
    },
  });
  const calls = [];
  const completed = new Set();
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => ({ thread }),
    subscribeThread: async (threadId) =>
      calls.push(["subscribe", threadId]),
    sendResumeInput: async (candidate, text) =>
      calls.push(["send", candidate.id, text]),
    stateStore: {
      has: async (key) => completed.has(key),
      mark: async (key) => completed.add(key),
    },
  });

  const first = await coordinator.deliverRestartParticipantRecovery({
    threadId: thread.id,
    turnId: "interrupted-turn-1",
    recoveryOccurrenceId: occurrenceId,
  });
  const second = await coordinator.deliverRestartParticipantRecovery({
    threadId: thread.id,
    turnId: "interrupted-turn-1",
    recoveryOccurrenceId: occurrenceId,
  });

  assert.equal(first.delivered, true);
  assert.equal(second.alreadyDelivered, true);
  assert.deepEqual(calls, [
    ["subscribe", "participant-1"],
    ["send", "participant-1", autoResumePromptForOccurrence(occurrenceId)],
  ]);
});

test("sealed participant recovery reconciles an existing ordinary recovery message", async () => {
  const occurrenceId = "runtime-restart:r1";
  const text = autoResumePromptForOccurrence(occurrenceId);
  const thread = projectRootThread({
    id: "participant-1",
    lifecycleStatus: {
      type: "final",
      result: { type: "errored", message: "RuntimeRestartInterrupted" },
    },
    turns: [
      {
        id: "recovery-turn",
        items: [
          {
            type: "userMessage",
            content: [{ type: "text", text }],
          },
        ],
      },
    ],
  });
  const calls = [];
  const marked = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => ({ thread }),
    subscribeThread: async () => calls.push("subscribe"),
    sendResumeInput: async () => calls.push("send"),
    stateStore: {
      has: async () => false,
      mark: async (key) => marked.push(key),
    },
  });

  const result = await coordinator.deliverRestartParticipantRecovery({
    threadId: thread.id,
    turnId: "interrupted-turn-1",
    recoveryOccurrenceId: occurrenceId,
  });

  assert.equal(result.alreadyDelivered, true);
  assert.deepEqual(calls, []);
  assert.equal(marked.length, 1);
});

test("exact restart receipt reactivates a real final interrupted participant", async () => {
  const occurrenceId = "runtime-restart:r1";
  const thread = projectRootThread({
    id: "participant-1",
    lifecycleStatus: {
      type: "final",
      result: { type: "errored", message: "RuntimeRestartInterrupted" },
    },
  });
  const receipt = {
    type: "interruption",
    occurrenceId,
    activationId: "activation-1",
    releaseId: "release-1",
    sourceGeneration: "{\"releaseId\":\"source-1\"}",
    classification: "active_turn",
    provider: "native",
    turnId: "turn-1",
  };
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => ({
      thread,
      runtimeRestartHistory: [receipt],
    }),
    subscribeThread: async (threadId) =>
      calls.push(["subscribe", threadId]),
    sendResumeInput: async (candidate, text) =>
      calls.push(["send", candidate.id, text]),
    stateStore: { has: async () => false, mark: async () => {} },
  });

  const result = await runRuntimeRecoveryFanout({
    autoResumeCoordinator: coordinator,
    expectedRestart: runtimeRestartRecovery([], "r1"),
    hasDurableRestartRecovery: true,
    listedThreads: [thread],
    readThread: async () => ({
      thread,
      runtimeRestartHistory: [receipt],
    }),
    recoveryIdentity: {
      occurrenceId,
      activationId: "activation-1",
      releaseId: "release-1",
      sourceGeneration: "{\"releaseId\":\"source-1\"}",
      classification: "active_turn",
      provider: "native",
    },
    recoveryThreadIds: ["participant-1"],
    recoveryTurnIds: { "participant-1": "turn-1" },
    recoveryOccurrenceId: occurrenceId,
  });

  assert.deepEqual(result.resumedThreadIds, ["participant-1"]);
  assert.deepEqual(result.reconciledThreadIds, []);
  assert.deepEqual(result.failedThreadIds, []);
  assert.deepEqual(calls, [
    ["subscribe", "participant-1"],
    ["send", "participant-1", autoResumePromptForOccurrence(occurrenceId)],
  ]);
});

test("missing ambiguous and superseded exact receipts never reactivate participants", async () => {
  const occurrenceId = "runtime-restart:r1";
  const thread = projectRootThread({
    id: "participant-1",
    lifecycleStatus: {
      type: "final",
      result: { type: "errored", message: "RuntimeRestartInterrupted" },
    },
  });
  const receipt = {
    type: "interruption",
    occurrenceId,
    activationId: "activation-1",
    releaseId: "release-1",
    sourceGeneration: "{\"releaseId\":\"source-1\"}",
    classification: "active_turn",
    provider: "native",
    turnId: "turn-1",
  };
  for (const [name, runtimeRestartHistory, expectedReason] of [
    [
      "missing",
      [],
      "exact_runtime_restart_receipt_missing_or_ambiguous",
    ],
    [
      "ambiguous",
      [receipt, { ...receipt }],
      "exact_runtime_restart_receipt_missing_or_ambiguous",
    ],
    [
      "superseded",
      [receipt, { type: "turnStarted", turnId: "turn-new" }],
      "exact_runtime_restart_receipt_superseded",
    ],
  ]) {
    const calls = [];
    const readResult = { thread, runtimeRestartHistory };
    const coordinator = createThreadAutoResumeCoordinator({
      readThread: async () => readResult,
      subscribeThread: async () => calls.push("subscribe"),
      sendResumeInput: async () => calls.push("send"),
      stateStore: { has: async () => false, mark: async () => {} },
    });

    const result = await runRuntimeRecoveryFanout({
      autoResumeCoordinator: coordinator,
      expectedRestart: runtimeRestartRecovery([], "r1"),
      hasDurableRestartRecovery: true,
      listedThreads: [thread],
      readThread: async () => readResult,
      recoveryIdentity: {
        occurrenceId,
        activationId: "activation-1",
        releaseId: "release-1",
        sourceGeneration: "{\"releaseId\":\"source-1\"}",
        classification: "active_turn",
        provider: "native",
      },
      recoveryThreadIds: ["participant-1"],
      recoveryTurnIds: { "participant-1": "turn-1" },
      recoveryOccurrenceId: occurrenceId,
    });

    assert.deepEqual(result.resumedThreadIds, [], name);
    assert.deepEqual(result.reconciledThreadIds, [], name);
    assert.deepEqual(result.failedThreadIds, ["participant-1"], name);
    assert.equal(result.errors[0].reason, expectedReason, name);
    assert.deepEqual(calls, [], name);
  }
});

test("send-time exact read blocks history superseded after fanout eligibility", async () => {
  const occurrenceId = "runtime-restart:r1";
  const thread = projectRootThread({
    id: "participant-1",
    lifecycleStatus: {
      type: "final",
      result: { type: "errored", message: "RuntimeRestartInterrupted" },
    },
  });
  const receipt = {
    type: "interruption",
    occurrenceId,
    activationId: "activation-1",
    releaseId: "release-1",
    sourceGeneration: "{\"releaseId\":\"source-1\"}",
    classification: "active_turn",
    provider: "native",
    turnId: "turn-1",
  };
  for (const later of [
    { type: "turnStarted", turnId: "turn-new" },
    { type: "userMessage", message: "manual continuation" },
  ]) {
    const calls = [];
    const coordinator = createThreadAutoResumeCoordinator({
      readThread: async () => ({
        thread,
        runtimeRestartHistory: [receipt, later],
      }),
      subscribeThread: async () => calls.push("subscribe"),
      sendResumeInput: async () => calls.push("send"),
      stateStore: { has: async () => false, mark: async () => {} },
    });
    const result = await runRuntimeRecoveryFanout({
      autoResumeCoordinator: coordinator,
      expectedRestart: runtimeRestartRecovery([], "r1"),
      hasDurableRestartRecovery: true,
      listedThreads: [thread],
      readThread: async () => ({
        thread,
        runtimeRestartHistory: [receipt],
      }),
      recoveryIdentity: {
        occurrenceId,
        activationId: "activation-1",
        releaseId: "release-1",
        sourceGeneration: "{\"releaseId\":\"source-1\"}",
        classification: "active_turn",
        provider: "native",
      },
      recoveryThreadIds: ["participant-1"],
      recoveryTurnIds: { "participant-1": "turn-1" },
      recoveryOccurrenceId: occurrenceId,
    });

    assert.deepEqual(result.resumedThreadIds, []);
    assert.deepEqual(result.reconciledThreadIds, []);
    assert.deepEqual(result.failedThreadIds, ["participant-1"]);
    assert.equal(
      result.errors[0].reason,
      "exact_runtime_restart_receipt_superseded",
    );
    assert.deepEqual(calls, []);
  }
});

test("exact receipt does not reactivate a different final provider error", async () => {
  const occurrenceId = "runtime-restart:r1";
  const thread = projectRootThread({
    id: "participant-1",
    lifecycleStatus: {
      type: "final",
      result: { type: "errored", message: "provider failed" },
    },
  });
  const receipt = {
    type: "interruption",
    occurrenceId,
    activationId: "activation-1",
    releaseId: "release-1",
    sourceGeneration: "{\"releaseId\":\"source-1\"}",
    classification: "active_turn",
    provider: "native",
    turnId: "turn-1",
  };
  const calls = [];
  const readResult = { thread, runtimeRestartHistory: [receipt] };
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => readResult,
    subscribeThread: async () => calls.push("subscribe"),
    sendResumeInput: async () => calls.push("send"),
    stateStore: { has: async () => false, mark: async () => {} },
  });
  const result = await runRuntimeRecoveryFanout({
    autoResumeCoordinator: coordinator,
    expectedRestart: runtimeRestartRecovery([], "r1"),
    hasDurableRestartRecovery: true,
    listedThreads: [thread],
    readThread: async () => readResult,
    recoveryIdentity: {
      occurrenceId,
      activationId: "activation-1",
      releaseId: "release-1",
      sourceGeneration: "{\"releaseId\":\"source-1\"}",
      classification: "active_turn",
      provider: "native",
    },
    recoveryThreadIds: ["participant-1"],
    recoveryTurnIds: { "participant-1": "turn-1" },
    recoveryOccurrenceId: occurrenceId,
  });

  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(result.reconciledThreadIds, []);
  assert.deepEqual(result.skippedThreadIds, ["participant-1"]);
  assert.deepEqual(result.failedThreadIds, []);
  assert.deepEqual(
    incompleteRuntimeRestartParticipantIds({
      expectedThreadIds: ["participant-1"],
      result,
    }),
    ["participant-1"],
  );
  assert.deepEqual(calls, []);
});

test("runtime restart history requires exact receipt and honors later recovery facts", () => {
  const identity = {
    occurrenceId: "runtime-restart:r1",
    activationId: "a1",
    releaseId: "new",
    sourceGeneration: "{\"releaseId\":\"old\"}",
    classification: "active_turn",
    provider: "native",
    turnId: "turn-old",
  };
  const receipt = {
    type: "interruption",
    occurrenceId: identity.occurrenceId,
    activationId: identity.activationId,
    releaseId: identity.releaseId,
    sourceGeneration: identity.sourceGeneration,
    classification: identity.classification,
    provider: identity.provider,
    turnId: identity.turnId,
  };
  assert.equal(
    runtimeRestartRecoveryDisposition(
      { runtimeRestartHistory: [receipt] },
      identity,
      identity.occurrenceId,
    ),
    "eligible",
  );
  assert.equal(
    runtimeRestartRecoveryDisposition(
      {
        runtimeRestartHistory: [
          { ...receipt, classification: "ambiguous_external_side_effect" },
        ],
      },
      identity,
      identity.occurrenceId,
    ),
    "blocked",
  );
  assert.equal(
    runtimeRestartRecoveryDisposition(
      {
        runtimeRestartHistory: [{ ...receipt, provider: "external" }],
      },
      identity,
      identity.occurrenceId,
    ),
    "blocked",
  );
  assert.equal(
    runtimeRestartRecoveryDisposition(
      {
        runtimeRestartHistory: [
          receipt,
          { type: "turnStarted", turnId: "turn-new" },
          {
            type: "userMessage",
            message: autoResumePromptForOccurrence(identity.occurrenceId),
          },
        ],
      },
      identity,
      identity.occurrenceId,
    ),
    "consumed",
  );
  assert.equal(
    runtimeRestartRecoveryDisposition(
      {
        runtimeRestartHistory: [
          receipt,
          { type: "userMessage", message: "manual takeover" },
        ],
      },
      identity,
      identity.occurrenceId,
    ),
    "superseded",
  );
  assert.equal(
    runtimeRestartRecoveryDisposition(
      { runtimeRestartHistory: [{ ...receipt, activationId: "other" }] },
      identity,
      identity.occurrenceId,
    ),
    "blocked",
  );
});

test("durable requester sender uses the effective notification turn for active steer", async () => {
  const notifications = new EventEmitter();
  const text = "typed recovery result";
  const thread = projectRootThread({ id: "self-thread" });
  const send = createDurableRequesterInputSender({
    notificationSource: notifications,
    sendInput: async () => {
      queueMicrotask(() => {
        notifications.emit("notification", {
          method: "item/completed",
          params: {
            threadId: "self-thread",
            turnId: "active-turn",
            item: {
              type: "userMessage",
              content: [{ type: "text", text }],
            },
          },
        });
      });
      return { turn: { id: "turn-recovery" } };
    },
    readThread: async () => ({
      thread: {
        ...thread,
        turns: [
          {
            id: "active-turn",
            items: [
              {
                type: "userMessage",
                content: [{ type: "text", text }],
              },
            ],
          },
        ],
      },
    }),
  });

  assert.deepEqual(await send(thread, text), {
    durable: true,
    turnId: "active-turn",
  });
});

test("durable requester sender rejects without typed persistence notification", async () => {
  const notifications = new EventEmitter();
  const thread = projectRootThread({ id: "self-thread" });
  const send = createDurableRequesterInputSender({
    notificationSource: notifications,
    sendInput: async () => ({ turn: { id: "turn-recovery" } }),
    readThread: async () => {
      throw new Error("thread/read must not run before typed proof");
    },
    timeoutMs: 1,
  });

  await assert.rejects(
    send(thread, "typed recovery result"),
    /timed out waiting for typed requester recovery input/,
  );
  assert.equal(notifications.listenerCount("notification"), 0);
});

test("durable requester sender rejects when thread read cannot reload the input", async () => {
  const notifications = new EventEmitter();
  const text = "typed recovery result";
  const thread = projectRootThread({ id: "self-thread" });
  const send = createDurableRequesterInputSender({
    notificationSource: notifications,
    sendInput: async () => {
      queueMicrotask(() => {
        notifications.emit("notification", {
          method: "item/completed",
          params: {
            threadId: thread.id,
            turnId: "turn-recovery",
            item: {
              type: "userMessage",
              content: [{ type: "text", text }],
            },
          },
        });
      });
      return { turn: { id: "turn-recovery" } };
    },
    readThread: async () => ({ thread: { ...thread, turns: [] } }),
  });

  await assert.rejects(
    send(thread, text),
    /thread\/read did not confirm durable requester recovery input/,
  );
  assert.equal(notifications.listenerCount("notification"), 0);
});

test("restart requester result ignores lifecycle and records progress only after durable proof", async () => {
  const calls = [];
  const marked = new Set();
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return {
        thread: projectRootThread({
          id: threadId,
          lifecycleStatus: { type: "final", result: { type: "completed" } },
        }),
      };
    },
    subscribeThread: async (threadId) => calls.push(["subscribe", threadId]),
    sendRequesterInput: async (thread, text) => {
      calls.push(["send", thread.id, text]);
      return { durable: true };
    },
    stateStore: {
      has: async (key) => marked.has(key),
      mark: async (key) => {
        calls.push(["mark", key]);
        marked.add(key);
      },
    },
  });

  const result = await coordinator.deliverRestartRequesterResult({
    threadId: "self-thread",
    recoveryOccurrenceId: "runtime-restart:restart-1",
    text: "typed recovery result",
  });
  const duplicate = await coordinator.deliverRestartRequesterResult({
    threadId: "self-thread",
    recoveryOccurrenceId: "runtime-restart:restart-1",
    text: "typed recovery result",
  });

  assert.equal(result.delivered, true);
  assert.equal(duplicate.alreadyDelivered, true);
  assert.deepEqual(calls.slice(0, 3), [
    ["read", "self-thread"],
    ["subscribe", "self-thread"],
    ["send", "self-thread", "typed recovery result"],
  ]);
  assert.equal(
    marked.has(
      requesterRecoveryFingerprint(
        "self-thread",
        "runtime-restart:restart-1",
      ),
    ),
    true,
  );
});

test("requester send or durable proof failure remains retryable and unmarked", async () => {
  for (const failure of ["send", "proof"]) {
    const marked = new Set();
    let attempts = 0;
    const coordinator = createThreadAutoResumeCoordinator({
      readThread: async (threadId) => ({
        thread: projectRootThread({
          id: threadId,
          lifecycleStatus: {
            type: "waiting",
            reason: "waitingOnUserInput",
          },
        }),
      }),
      subscribeThread: async () => {},
      sendRequesterInput: async () => {
        attempts += 1;
        if (attempts === 1) {
          if (failure === "send") {
            throw new Error("target not ready");
          }
          return { durable: false };
        }
        return { durable: true };
      },
      stateStore: {
        has: async (key) => marked.has(key),
        mark: async (key) => marked.add(key),
      },
    });
    const input = {
      threadId: "waiting-thread",
      recoveryOccurrenceId: `runtime-restart:${failure}`,
      text: "recovery result",
    };

    await assert.rejects(
      coordinator.deliverRestartRequesterResult(input),
      /target not ready|durable typed user input proof/,
    );
    assert.equal(marked.size, 0);
    const retried = await coordinator.deliverRestartRequesterResult(input);
    assert.equal(retried.delivered, true);
    assert.equal(attempts, 2);
  }
});

test("requester progress mark failure retries the mark without resending", async () => {
  const text = "typed recovery result for restart-1";
  let sends = 0;
  let marks = 0;
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => ({
      thread: projectRootThread({ id: threadId }),
    }),
    subscribeThread: async () => {},
    sendRequesterInput: async () => {
      sends += 1;
      return { durable: true };
    },
    stateStore: {
      has: async () => false,
      mark: async () => {
        marks += 1;
        if (marks === 1) {
          throw new Error("progress fsync failed");
        }
      },
    },
  });
  const input = {
    threadId: "self-thread",
    recoveryOccurrenceId: "runtime-restart:restart-1",
    text,
  };

  await assert.rejects(
    coordinator.deliverRestartRequesterResult(input),
    /progress fsync failed/,
  );
  const retried = await coordinator.deliverRestartRequesterResult(input);

  assert.equal(retried.alreadyDelivered, true);
  assert.equal(sends, 1);
  assert.equal(marks, 2);
});

test("requester recovery reconciles a persisted exact input before resending", async () => {
  const text = "typed recovery result for restart-1";
  let sends = 0;
  let marks = 0;
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => ({
      thread: projectRootThread({
        id: threadId,
        turns: [
          {
            id: "prior-recovery-turn",
            items: [
              {
                type: "userMessage",
                content: [{ type: "text", text }],
              },
            ],
          },
        ],
      }),
    }),
    subscribeThread: async () => {},
    sendRequesterInput: async () => {
      sends += 1;
      return { durable: true };
    },
    stateStore: {
      has: async () => false,
      mark: async () => {
        marks += 1;
      },
    },
  });

  const result = await coordinator.deliverRestartRequesterResult({
    threadId: "self-thread",
    recoveryOccurrenceId: "runtime-restart:restart-1",
    text,
  });

  assert.equal(result.alreadyDelivered, true);
  assert.equal(sends, 0);
  assert.equal(marks, 1);
});

test("general fanout excludes requester even when requester is active running", async () => {
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => ({
      thread: projectRootThread({ id: threadId }),
    }),
    subscribeThread: async () => {},
    sendResumeInput: async (thread) => sent.push(thread.id),
    stateStore: {
      has: async () => false,
      mark: async () => {},
    },
  });

  const result = await runRuntimeRecoveryFanout({
    autoResumeCoordinator: coordinator,
    expectedRestart: runtimeRestartRecovery(["self-thread"], "restart-1"),
    listedThreads: [
      projectRootThread({ id: "self-thread", updatedAt: 2 }),
      projectRootThread({ id: "other-active", updatedAt: 1 }),
    ],
  });

  assert.deepEqual(result.resumedThreadIds, ["other-active"]);
  assert.deepEqual(sent, ["other-active"]);
});

test("a requester listed as an interrupted participant receives only requester recovery", async () => {
  const participantSends = [];
  const requesterSends = [];
  const thread = projectRootThread({ id: "same-thread" });
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => ({ thread }),
    subscribeThread: async () => {},
    sendResumeInput: async (candidate) => participantSends.push(candidate.id),
    sendRequesterInput: async (candidate) => {
      requesterSends.push(candidate.id);
      return { durable: true };
    },
    stateStore: {
      has: async () => false,
      mark: async () => {},
    },
  });

  const participantResult = await runRuntimeRecoveryFanout({
    autoResumeCoordinator: coordinator,
    expectedRestart: runtimeRestartRecovery(["same-thread"], "restart-1"),
    hasDurableRestartRecovery: true,
    listedThreads: [thread],
    recoveryThreadIds: ["same-thread"],
    recoveryOccurrenceId: "runtime-restart:restart-1",
  });
  await coordinator.deliverRestartRequesterResult({
    threadId: "same-thread",
    recoveryOccurrenceId: "runtime-restart:restart-1",
    text: "runtime restart requester result",
  });

  assert.deepEqual(participantResult.resumedThreadIds, []);
  assert.deepEqual(participantSends, []);
  assert.deepEqual(requesterSends, ["same-thread"]);
});

function projectRootThread(overrides = {}) {
  return {
    id: "thread-1",
    cwd: "/workspace/project",
    updatedAt: 10,
    source: "appServer",
    threadSource: "user",
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
    model: "gpt",
    modelProvider: "openai",
    reasoningEffort: "medium",
    turns: [],
    ...overrides,
  };
}

function runtimeRestartRecovery(
  expectedThreadIds = ["system-self"],
  requestId = "restart-1",
) {
  return {
    expectedRequestIds: [requestId],
    expectedThreadIds,
    recoveryOccurrenceId: `runtime-restart:${requestId}`,
  };
}

test("auto-resume eligibility requires fresh active/running lifecycle and durable addressability", () => {
  assert.equal(isAutoResumeEligibleThread(projectRootThread()), true);
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "running",
        lifecycleStatus: { type: "active", activeFlags: ["running"] },
      }),
    ),
    true,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "interrupted",
        lifecycleStatus: { type: "final", result: { type: "interrupted" } },
      }),
    ),
    false,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "waiting",
        lifecycleStatus: { type: "waiting", reason: "command" },
      }),
    ),
    false,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "shutdown",
        lifecycleStatus: { type: "final", result: { type: "shutdown" } },
      }),
    ),
    false,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "initializing",
        lifecycleStatus: { type: "initializing" },
      }),
    ),
    false,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "completed",
        lifecycleStatus: { type: "final", result: { type: "completed" } },
      }),
    ),
    false,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "errored",
        lifecycleStatus: {
          type: "final",
          result: { type: "errored", message: "provider failed" },
        },
      }),
    ),
    false,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "system-error",
        lifecycleStatus: { type: "systemError", message: "runtime failed" },
      }),
    ),
    false,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "subagent",
        threadSource: "subagent",
        agentPath: "/root/worker",
      }),
    ),
    true,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "external-readonly",
        modelProvider: "opencode",
      }),
    ),
    true,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "chat",
        cwd: "/workspace/.my-codex-root-worker-chat-cwd",
      }),
    ),
    true,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "child-with-parent",
        parentThreadId: "parent-1",
      }),
    ),
    true,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({ id: "source-subagent", source: { subAgent: true } }),
    ),
    true,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({ id: "snake-case-child", parent_thread_id: "parent-2" }),
    ),
    true,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({ id: "system-self", name: "/self" }),
    ),
    true,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({ id: "agent-self", agentPath: "/self" }),
    ),
    true,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({
        id: "self-owner",
        agentPath: "/self/owner_dev_3",
      }),
    ),
    true,
  );
});

test("auto-resume targets only typed active/running lifecycle", () => {
  const statuses = [
    { type: "initializing" },
    { type: "active", activeFlags: [] },
    { type: "active", activeFlags: ["waitingOnApproval"] },
    { type: "active", activeFlags: ["waitingOnUserInput"] },
    { type: "active", activeFlags: ["running", "waitingOnApproval"] },
    { type: "active", activeFlags: ["running", "waitingOnUserInput"] },
    { type: "active", activeFlags: ["running"] },
    { type: "waiting", reason: "child" },
    { type: "waiting", reason: "command" },
    { type: "waiting", reason: "eventSubscription" },
    { type: "waiting", reason: "unknown" },
    { type: "systemError", message: "runtime failed" },
    { type: "final", result: { type: "completed" } },
    { type: "final", result: { type: "interrupted" } },
    { type: "final", result: { type: "shutdown" } },
    {
      type: "final",
      result: { type: "errored", message: "provider failed" },
    },
  ];

  for (const status of statuses) {
    assert.equal(
      isAutoResumeTargetLifecycleStatus(status),
      status.type === "active" &&
        status.activeFlags.length === 1 &&
        status.activeFlags[0] === "running",
      JSON.stringify(status),
    );
  }
});

test("ephemeral threads are excluded only because restart leaves no durable address", () => {
  assert.equal(
    isAutoResumeTargetLifecycleStatus({
      type: "active",
      activeFlags: ["running"],
    }),
    true,
  );
  assert.equal(
    isAutoResumeEligibleThread(
      projectRootThread({ id: "ephemeral", ephemeral: true }),
    ),
    false,
  );
});

test("semantic list lifecycle reads only active/running recovery candidates", async () => {
  const lifecycleById = new Map([
    ["initializing", { type: "initializing" }],
    ["active", { type: "active", activeFlags: ["running"] }],
    ["waiting-child", { type: "waiting", reason: "child" }],
    ["waiting-command", { type: "waiting", reason: "command" }],
    [
      "waiting-subscription",
      { type: "waiting", reason: "eventSubscription" },
    ],
    ["waiting-unknown", { type: "waiting", reason: "unknown" }],
    ["system-error", { type: "systemError", message: "runtime failed" }],
    ["completed", { type: "final", result: { type: "completed" } }],
    ["interrupted", { type: "final", result: { type: "interrupted" } }],
    ["shutdown", { type: "final", result: { type: "shutdown" } }],
    [
      "errored",
      {
        type: "final",
        result: { type: "errored", message: "provider failed" },
      },
    ],
  ]);
  const readThreadIds = [];
  const subscribedThreadIds = [];
  const sentThreadIds = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      readThreadIds.push(threadId);
      return {
        thread: projectRootThread({
          id: threadId,
          lifecycleStatus: lifecycleById.get(threadId),
        }),
      };
    },
    subscribeThread: async (threadId) => subscribedThreadIds.push(threadId),
    sendResumeInput: async (thread) => sentThreadIds.push(thread.id),
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });
  const threads = [...lifecycleById.entries()].map(([id, lifecycleStatus]) =>
    projectRootThread({ id, lifecycleStatus }),
  );

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads,
    expectedRestart: runtimeRestartRecovery(),
  });

  const expectedActiveIds = ["active"];
  assert.deepEqual(readThreadIds, expectedActiveIds);
  assert.deepEqual(subscribedThreadIds, expectedActiveIds);
  assert.deepEqual(sentThreadIds, expectedActiveIds);
  assert.deepEqual(result.resumedThreadIds, expectedActiveIds);
  assert.deepEqual(result.skippedThreadIds, []);
});

test("auto-resume candidates are newest first and unique by thread id", () => {
  assert.deepEqual(
    pickAutoResumeCandidates([
      projectRootThread({ id: "old", updatedAt: 1 }),
      projectRootThread({
        id: "skip",
        lifecycleStatus: { type: "final", result: { type: "completed" } },
      }),
      projectRootThread({ id: "new", updatedAt: 3 }),
      projectRootThread({ id: "old", updatedAt: 5 }),
    ]).map((thread) => thread.id),
    ["old", "new"],
  );
});

test("many Done threads do not add restart recovery reads", async () => {
  const calls = [];
  const active = projectRootThread({ id: "active", updatedAt: 1_000 });
  const done = Array.from({ length: 100 }, (_, index) =>
    projectRootThread({
      id: `done-${index}`,
      updatedAt: index,
      lifecycleStatus: { type: "final", result: { type: "completed" } },
    }),
  );
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return { thread: active };
    },
    subscribeThread: async (threadId) => calls.push(["subscribe", threadId]),
    sendResumeInput: async (thread) => calls.push(["send", thread.id]),
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [...done, active],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, ["active"]);
  assert.deepEqual(calls, [
    ["read", "active"],
    ["subscribe", "active"],
    ["send", "active"],
  ]);
});

test("restart recovery fanout resumes once and submits recovery input", async () => {
  const calls = [];
  const marked = new Set();
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async (key) => marked.has(key),
      mark: async (key) => marked.add(key),
    },
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return { thread: projectRootThread({ id: threadId }) };
    },
    subscribeThread: async (threadId) => {
      calls.push(["subscribe", threadId]);
      return { thread: projectRootThread({ id: threadId }) };
    },
    sendResumeInput: async (thread, text) => {
      calls.push([
        "send",
        thread.id,
        thread.model,
        thread.modelProvider,
        thread.reasoningEffort,
        text,
      ]);
      return { turn: { id: "turn-1" } };
    },
    logger: { warn: () => {} },
  });

  const first = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread({ id: "thread-a" })],
    expectedRestart: runtimeRestartRecovery(),
  });
  const second = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread({ id: "thread-a" })],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(first.resumedThreadIds, ["thread-a"]);
  assert.equal(first.focusThreadId, "thread-a");
  assert.deepEqual(second.resumedThreadIds, []);
  assert.deepEqual(second.skippedThreadIds, ["thread-a"]);
  assert.deepEqual(calls, [
    ["read", "thread-a"],
    ["subscribe", "thread-a"],
    [
      "send",
      "thread-a",
      "gpt",
      "openai",
      "medium",
      autoResumePromptForOccurrence("runtime-restart:restart-1"),
    ],
  ]);
  assert.equal(
    marked.has(
      autoResumeFingerprint(
        projectRootThread({ id: "thread-a" }),
        "runtime-restart:restart-1",
      ),
    ),
    true,
  );
});

test("restart-scoped auto-resume does not infer delivery from matching history text", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async () => false,
      mark: async () => {},
    },
    readThread: async (threadId) => ({
      thread: projectRootThread({
        id: threadId,
        turns: [
          {
            items: [
              {
                type: "userMessage",
                content: [
                  {
                    type: "text",
                    text: autoResumePromptForOccurrence(
                      "runtime-restart:restart-1",
                    ),
                  },
                ],
              },
            ],
          },
        ],
      }),
    }),
    subscribeThread: async () => calls.push("subscribe"),
    sendResumeInput: async () => calls.push("send"),
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread({ id: "thread-a" })],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, ["thread-a"]);
  assert.deepEqual(result.skippedThreadIds, []);
  assert.deepEqual(calls, ["subscribe", "send"]);
});

test("restart-scoped auto-resume markers allow a later restart with unchanged updatedAt", async () => {
  const calls = [];
  const marked = new Set();
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async (key) => marked.has(key),
      mark: async (key) => marked.add(key),
    },
    readThread: async (threadId) => ({
      thread: projectRootThread({
        id: threadId,
        updatedAt: 10,
        turns: [
          {
            id: "older-turn",
            items: [
              {
                type: "userMessage",
                content: [
                  {
                    type: "text",
                    text: autoResumePromptForOccurrence(),
                  },
                ],
              },
            ],
          },
        ],
      }),
    }),
    subscribeThread: async (threadId) => calls.push(["subscribe", threadId]),
    sendResumeInput: async (thread) => calls.push(["send", thread.id]),
    logger: { warn: () => {} },
  });
  const thread = projectRootThread({ id: "thread-a", updatedAt: 10 });

  const first = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [thread],
    expectedRestart: runtimeRestartRecovery(["system-self"], "restart-a"),
  });
  const repeatedFirst = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [thread],
    expectedRestart: runtimeRestartRecovery(["system-self"], "restart-a"),
  });
  const second = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [thread],
    expectedRestart: runtimeRestartRecovery(["system-self"], "restart-b"),
  });

  assert.deepEqual(first.resumedThreadIds, ["thread-a"]);
  assert.deepEqual(repeatedFirst.resumedThreadIds, []);
  assert.deepEqual(repeatedFirst.skippedThreadIds, ["thread-a"]);
  assert.deepEqual(second.resumedThreadIds, ["thread-a"]);
  assert.deepEqual(calls, [
    ["subscribe", "thread-a"],
    ["send", "thread-a"],
    ["subscribe", "thread-a"],
    ["send", "thread-a"],
  ]);
  assert.equal(marked.has("thread-a:10"), false);
  assert.equal(
    marked.has("restart-v2:runtime-restart:restart-a:thread-a"),
    true,
  );
  assert.equal(
    marked.has("restart-v2:runtime-restart:restart-b:thread-a"),
    true,
  );
});

test("completed expected restart recovery still fans out after an earlier empty pass", async () => {
  const marked = new Set();
  const sent = [];
  const reads = [];
  const root = projectRootThread({
    id: "root",
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
  });
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async (key) => marked.has(key),
      mark: async (key) => marked.add(key),
    },
    readThread: async (threadId) => {
      reads.push(threadId);
      return { thread: root };
    },
    subscribeThread: async () => {},
    sendResumeInput: async (thread, text) =>
      sent.push({ threadId: thread.id, text }),
    logger: { warn: () => {} },
  });
  const expectedRestart = runtimeRestartRecovery(["self-thread"], "restart-1");

  const emptyPass = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [],
    expectedRestart,
  });
  const fanout = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [root],
    expectedRestart,
  });
  const duplicate = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [root],
    expectedRestart,
  });

  assert.deepEqual(emptyPass.resumedThreadIds, []);
  assert.deepEqual(fanout.resumedThreadIds, ["root"]);
  assert.deepEqual(duplicate.resumedThreadIds, []);
  assert.deepEqual(duplicate.skippedThreadIds, ["root"]);
  assert.deepEqual(reads, ["root"]);
  assert.deepEqual(sent, [
    {
      threadId: "root",
      text: autoResumePromptForOccurrence("runtime-restart:restart-1"),
    },
  ]);
  assert.equal(
    marked.has("restart-v2:runtime-restart:restart-1:root"),
    true,
  );
});

test("runtime recovery late pass reaches an active root from loaded discovery", async () => {
  const marked = new Set();
  const sent = [];
  const reads = [];
  const loadedCalls = [];
  const root = projectRootThread({
    id: "root",
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
    updatedAt: 20,
  });
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async (key) => marked.has(key),
      mark: async (key) => marked.add(key),
    },
    readThread: async (threadId, includeTurns) => {
      reads.push({ threadId, includeTurns });
      return { thread: root };
    },
    subscribeThread: async () => {},
    sendResumeInput: async (thread, text) =>
      sent.push({ threadId: thread.id, text }),
    logger: { warn: () => {} },
  });
  const expectedRestart = runtimeRestartRecovery(["self-thread"], "restart-1");
  const runPass = (listedThreads, loadedThreadIds) =>
    runRuntimeRecoveryFanout({
      autoResumeCoordinator: coordinator,
      expectedRestart,
      listedThreads,
      listLoadedThreadIds: async () => {
        loadedCalls.push([...loadedThreadIds]);
        return loadedThreadIds;
      },
      readThread: async (threadId, includeTurns) => {
        reads.push({ threadId, includeTurns });
        return { thread: root };
      },
      recoveryOccurrenceId: expectedRestart.recoveryOccurrenceId,
      logger: { warn: () => {} },
    });

  const early = await runPass([], []);
  const late = await runPass([], ["root"]);
  const merged = mergeAutoResumeResults(early, late);
  const duplicate = await runPass([], ["root"]);

  assert.deepEqual(early.resumedThreadIds, []);
  assert.deepEqual(late.resumedThreadIds, ["root"]);
  assert.deepEqual(merged.resumedThreadIds, ["root"]);
  assert.equal(merged.focusThreadId, "root");
  assert.deepEqual(duplicate.resumedThreadIds, []);
  assert.deepEqual(duplicate.skippedThreadIds, ["root"]);
  assert.deepEqual(loadedCalls, [[], ["root"], ["root"]]);
  assert.deepEqual(reads, [{ threadId: "root", includeTurns: true }]);
  assert.deepEqual(sent, [
    {
      threadId: "root",
      text: autoResumePromptForOccurrence("runtime-restart:restart-1"),
    },
  ]);
  assert.equal(
    marked.has("restart-v2:runtime-restart:restart-1:root"),
    true,
  );
});

test("runtime recovery fanout does not enumerate candidates without durable recovery", async () => {
  const result = await runRuntimeRecoveryFanout({
    autoResumeCoordinator: {
      runAfterRuntimeRestartRecovery: async () => {
        throw new Error("auto-resume should not run");
      },
    },
    listLoadedThreadIds: async () => {
      throw new Error("loaded threads should not be listed");
    },
    readThread: async () => {
      throw new Error("threads should not be read");
    },
  });

  assert.deepEqual(result, {
    resumedThreadIds: [],
    skippedThreadIds: [],
    failedThreadIds: [],
    errors: [],
    focusThreadId: null,
  });
});

test("auto-resume result merge keeps one highest-priority status per thread", () => {
  assert.deepEqual(
    mergeAutoResumeResults(
      {
        resumedThreadIds: [],
        skippedThreadIds: [],
        failedThreadIds: ["root"],
        errors: [{ threadId: "root", message: "early failure" }],
        focusThreadId: null,
      },
      {
        resumedThreadIds: ["root"],
        skippedThreadIds: [],
        failedThreadIds: [],
        errors: [],
        focusThreadId: "root",
      },
      {
        resumedThreadIds: [],
        skippedThreadIds: ["root", "skipped-only", "failed-later"],
        failedThreadIds: ["failed-later"],
        errors: [{ threadId: "failed-later", message: "boom" }],
        focusThreadId: null,
      },
    ),
    {
      resumedThreadIds: ["root"],
      skippedThreadIds: ["skipped-only"],
      failedThreadIds: ["failed-later"],
      errors: [{ threadId: "failed-later", message: "boom" }],
      focusThreadId: "root",
    },
  );
});

test("runtime recovery retry scheduler runs bounded loaded-only passes", async () => {
  const scheduled = [];
  const warnings = [];
  let calls = 0;

  const timers = scheduleRuntimeRecoveryFanoutRetries({
    delaysMs: [1000, -1, Number.POSITIVE_INFINITY, 5000],
    runFanout: async () => {
      calls += 1;
      if (calls === 2) {
        throw new Error("late retry failed");
      }
    },
    setTimeoutFn: (callback, delayMs) => {
      scheduled.push({ callback, delayMs });
      return `timer-${delayMs}`;
    },
    logger: {
      warn: (...args) => warnings.push(args),
    },
  });

  assert.deepEqual(timers, ["timer-1000", "timer-5000"]);
  assert.deepEqual(
    scheduled.map((entry) => entry.delayMs),
    [1000, 5000],
  );
  await scheduled[0].callback();
  await scheduled[1].callback();

  assert.equal(calls, 2);
  assert.equal(warnings.length, 1);
  assert.match(warnings[0][0], /delayed restart recovery fanout failed/);
});

test("fallback recovery does not infer progress from matching history text", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async () => false,
      mark: async () => {},
    },
    readThread: async (threadId) => ({
      thread: projectRootThread({
        id: threadId,
        turns: [
          {
            items: [
              {
                type: "userMessage",
                content: [
                  {
                    type: "text",
                    text: autoResumePromptForOccurrence(
                      "runtime-restart:restart-1",
                    ),
                  },
                ],
              },
            ],
          },
        ],
      }),
    }),
    subscribeThread: async () => calls.push("subscribe"),
    sendResumeInput: async () => calls.push("send"),
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    hasDurableRestartRecovery: true,
    recoveryOccurrenceId: "payload:restart-1",
    threads: [projectRootThread()],
    expectedRestart: { expectedThreadIds: [] },
  });

  assert.deepEqual(result.resumedThreadIds, ["thread-1"]);
  assert.deepEqual(result.skippedThreadIds, []);
  assert.deepEqual(calls, ["subscribe", "send"]);
});

test("expected restart with a different occurrence still fans out once", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async () => false,
      mark: async () => {},
    },
    readThread: async (threadId) => ({
      thread: projectRootThread({
        id: threadId,
        turns: [
          {
            items: [
              {
                type: "userMessage",
                content: [
                  {
                    type: "text",
                    text: autoResumePromptForOccurrence(
                      "runtime-restart:restart-a",
                    ),
                  },
                ],
              },
            ],
          },
        ],
      }),
    }),
    subscribeThread: async (threadId) => calls.push(["subscribe", threadId]),
    sendResumeInput: async (thread, text) =>
      calls.push(["send", thread.id, text]),
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread()],
    expectedRestart: runtimeRestartRecovery(["system-self"], "restart-b"),
  });

  assert.deepEqual(result.resumedThreadIds, ["thread-1"]);
  assert.deepEqual(calls, [
    ["subscribe", "thread-1"],
    [
      "send",
      "thread-1",
      autoResumePromptForOccurrence("runtime-restart:restart-b"),
    ],
  ]);
});

test("cold startup without a durable restart fact does not fan out", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => {
      calls.push("read");
      return { thread: projectRootThread() };
    },
    subscribeThread: async () => calls.push("subscribe"),
    sendResumeInput: async () => calls.push("send"),
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread()],
    expectedRestart: { expectedThreadIds: [] },
  });

  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(calls, []);
});

test("failed or interrupted restart facts still fan out generic recovery", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => {
      calls.push("read");
      return { thread: projectRootThread() };
    },
    subscribeThread: async () => calls.push("subscribe"),
    sendResumeInput: async () => calls.push("send"),
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread()],
    expectedRestart: {
      expectedThreadIds: ["system-self"],
    },
  });

  assert.deepEqual(result.resumedThreadIds, ["thread-1"]);
  assert.deepEqual(calls, ["read", "subscribe", "send"]);
});

test("mark failure preserves restart intent and retries only the durable mark in-process", async () => {
  const calls = [];
  let markAttempts = 0;
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return { thread: projectRootThread({ id: threadId }) };
    },
    subscribeThread: async (threadId) => calls.push(["subscribe", threadId]),
    sendResumeInput: async (thread) => calls.push(["send", thread.id]),
    stateStore: {
      has: async () => false,
      mark: async () => {
        markAttempts += 1;
        if (markAttempts === 1) {
          throw new Error("state store unavailable");
        }
      },
    },
    logger: { warn: () => {} },
  });

  const expected = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread({ id: "thread-a" })],
    expectedRestart: runtimeRestartRecovery(["system-self"], "restart-1"),
  });
  const fallback = await coordinator.runAfterRuntimeRestartRecovery({
    hasDurableRestartRecovery: true,
    recoveryOccurrenceId: "runtime-restart:restart-1",
    threads: [projectRootThread({ id: "thread-a" })],
    expectedRestart: { expectedThreadIds: [] },
  });

  assert.deepEqual(expected.resumedThreadIds, []);
  assert.deepEqual(expected.failedThreadIds, ["thread-a"]);
  assert.deepEqual(fallback.resumedThreadIds, []);
  assert.deepEqual(fallback.failedThreadIds, []);
  assert.deepEqual(fallback.skippedThreadIds, ["thread-a"]);
  assert.equal(markAttempts, 2);
  assert.deepEqual(calls, [
    ["read", "thread-a"],
    ["subscribe", "thread-a"],
    ["send", "thread-a"],
  ]);
});

test("durable progress read failure blocks delivery and preserves retryability", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => {
      calls.push("read");
      return { thread: projectRootThread() };
    },
    subscribeThread: async () => calls.push("subscribe"),
    sendResumeInput: async () => calls.push("send"),
    stateStore: {
      has: async () => {
        throw new Error("state read unavailable");
      },
      mark: async () => calls.push("mark"),
    },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread()],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(result.failedThreadIds, ["thread-1"]);
  assert.match(result.errors[0].message, /state read unavailable/);
  assert.deepEqual(calls, []);
});

test("json progress store commits cache only after a successful write", async () => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "thread-auto-resume-state-"),
  );
  try {
    const filePath = path.join(directory, "state.json");
    let failWrite = true;
    const store = createJsonAutoResumeStateStore(filePath, {
      ...fs,
      async open(...args) {
        const handle = await fs.open(...args);
        return {
          close: (...handleArgs) => handle.close(...handleArgs),
          sync: (...handleArgs) => handle.sync(...handleArgs),
          async writeFile(...handleArgs) {
            if (failWrite) {
              failWrite = false;
              throw new Error("injected write failure");
            }
            return handle.writeFile(...handleArgs);
          },
        };
      },
    });
    const sends = [];
    const coordinator = createThreadAutoResumeCoordinator({
      readThread: async (threadId) => ({
        thread: projectRootThread({ id: threadId }),
      }),
      subscribeThread: async () => {},
      sendResumeInput: async (thread) => sends.push(thread.id),
      stateStore: store,
      logger: { warn: () => {} },
    });
    const input = {
      threads: [projectRootThread({ id: "thread-a" })],
      expectedRestart: runtimeRestartRecovery(),
    };

    const first = await coordinator.runAfterRuntimeRestartRecovery(input);
    const second = await coordinator.runAfterRuntimeRestartRecovery(input);
    const durableStore = createJsonAutoResumeStateStore(filePath, fs);
    const key = autoResumeFingerprint(
      projectRootThread({ id: "thread-a" }),
      "runtime-restart:restart-1",
    );

    assert.deepEqual(first.failedThreadIds, ["thread-a"]);
    assert.deepEqual(second.failedThreadIds, []);
    assert.deepEqual(second.skippedThreadIds, ["thread-a"]);
    assert.deepEqual(sends, ["thread-a"]);
    assert.equal(await durableStore.has(key), true);
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
});

test("json progress store replaces state atomically without partial target writes", async () => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "thread-auto-resume-atomic-state-"),
  );
  try {
    const filePath = path.join(directory, "state.json");
    const store = createJsonAutoResumeStateStore(filePath, fs);
    await store.mark("restart-v2:one:thread-a");
    await store.mark("restart-v2:one:thread-b");

    assert.deepEqual(JSON.parse(await fs.readFile(filePath, "utf8")), {
      completed: ["restart-v2:one:thread-a", "restart-v2:one:thread-b"],
    });
    assert.deepEqual(
      (await fs.readdir(directory)).filter((entry) => entry.endsWith(".tmp")),
      [],
    );
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
});

test("json progress store preserves the previous target when atomic rename fails", async () => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "thread-auto-resume-rename-failure-"),
  );
  try {
    const filePath = path.join(directory, "state.json");
    await createJsonAutoResumeStateStore(filePath, fs).mark("old-key");
    let failRename = true;
    const store = createJsonAutoResumeStateStore(filePath, {
      ...fs,
      async rename(...args) {
        if (failRename) {
          failRename = false;
          throw new Error("injected rename failure");
        }
        return fs.rename(...args);
      },
    });

    await assert.rejects(store.mark("new-key"), /injected rename failure/);
    assert.deepEqual(JSON.parse(await fs.readFile(filePath, "utf8")), {
      completed: ["old-key"],
    });
    assert.deepEqual(
      (await fs.readdir(directory)).filter((entry) => entry.endsWith(".tmp")),
      [],
    );

    await store.mark("new-key");
    assert.deepEqual(JSON.parse(await fs.readFile(filePath, "utf8")), {
      completed: ["new-key", "old-key"],
    });
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
});

test("json progress store treats directory sync as best effort after rename", async () => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "thread-auto-resume-directory-sync-"),
  );
  try {
    const filePath = path.join(directory, "state.json");
    let directoryOpenAttempts = 0;
    const store = createJsonAutoResumeStateStore(filePath, {
      ...fs,
      async open(target, ...args) {
        if (target === directory) {
          directoryOpenAttempts += 1;
          throw new Error("directory fsync unsupported");
        }
        return fs.open(target, ...args);
      },
    });

    await store.mark("new-key");

    assert.equal(directoryOpenAttempts, 1);
    assert.equal(await store.has("new-key"), true);
    assert.deepEqual(JSON.parse(await fs.readFile(filePath, "utf8")), {
      completed: ["new-key"],
    });
    assert.deepEqual(
      (await fs.readdir(directory)).filter((entry) => entry.endsWith(".tmp")),
      [],
    );
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
});

test("json progress store commits when an opened directory cannot be synced", async () => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "thread-auto-resume-directory-sync-error-"),
  );
  try {
    const filePath = path.join(directory, "state.json");
    let directoryHandleClosed = false;
    const store = createJsonAutoResumeStateStore(filePath, {
      ...fs,
      async open(target, ...args) {
        if (target === directory) {
          return {
            async sync() {
              throw new Error("directory sync unsupported");
            },
            async close() {
              directoryHandleClosed = true;
            },
          };
        }
        return fs.open(target, ...args);
      },
    });

    await store.mark("new-key");

    assert.equal(directoryHandleClosed, true);
    assert.equal(await store.has("new-key"), true);
    assert.deepEqual(JSON.parse(await fs.readFile(filePath, "utf8")), {
      completed: ["new-key"],
    });
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
});

test("loaded discovery failure rejects the durable fanout pass", async () => {
  await assert.rejects(
    collectRuntimeRecoveryThreads({
      listedThreads: [projectRootThread({ id: "thread-a" })],
      listLoadedThreadIds: async () => {
        throw new Error("app-server unavailable");
      },
    }),
    /failed to list loaded threads.*app-server unavailable/,
  );
});

test("fresh authoritative read can widen stale ephemeral list metadata", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return { thread: projectRootThread({ id: threadId, ephemeral: false }) };
    },
    subscribeThread: async (threadId) => calls.push(["subscribe", threadId]),
    sendResumeInput: async (thread) => calls.push(["send", thread.id]),
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread({ id: "thread-a", ephemeral: true })],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, ["thread-a"]);
  assert.deepEqual(calls, [
    ["read", "thread-a"],
    ["subscribe", "thread-a"],
    ["send", "thread-a"],
  ]);
});

test("fresh authoritative ephemeral state suppresses delivery", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return { thread: projectRootThread({ id: threadId, ephemeral: true }) };
    },
    subscribeThread: async () => {
      throw new Error("must not subscribe");
    },
    sendResumeInput: async () => {
      throw new Error("must not send");
    },
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread({ id: "thread-a" })],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(result.skippedThreadIds, ["thread-a"]);
  assert.deepEqual(calls, [["read", "thread-a"]]);
});

test("duplicate thread ids in the list are dispatched once in a pass", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return { thread: projectRootThread({ id: threadId }) };
    },
    subscribeThread: async (threadId) => calls.push(["subscribe", threadId]),
    sendResumeInput: async (thread) => calls.push(["send", thread.id]),
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [
      projectRootThread({ id: "thread-a", updatedAt: 1 }),
      projectRootThread({ id: "thread-a", updatedAt: 2 }),
    ],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, ["thread-a"]);
  assert.deepEqual(calls, [
    ["read", "thread-a"],
    ["subscribe", "thread-a"],
    ["send", "thread-a"],
  ]);
});

test("duplicate thread ids use the newest semantic lifecycle candidate", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return { thread: projectRootThread({ id: threadId }) };
    },
    subscribeThread: async (threadId) => calls.push(["subscribe", threadId]),
    sendResumeInput: async (thread) => calls.push(["send", thread.id]),
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [
      projectRootThread({ id: "thread-a", updatedAt: 1 }),
      projectRootThread({
        id: "thread-a",
        updatedAt: 2,
        lifecycleStatus: { type: "final", result: { type: "completed" } },
      }),
    ],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(calls, []);
});

test("semantic Done list snapshots suppress history reads", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return { thread: projectRootThread({ id: threadId }) };
    },
    subscribeThread: async (threadId) => calls.push(["subscribe", threadId]),
    sendResumeInput: async (thread) => calls.push(["send", thread.id]),
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [
      projectRootThread({
        id: "interrupted",
        lifecycleStatus: { type: "final", result: { type: "interrupted" } },
      }),
      projectRootThread({
        id: "completed",
        lifecycleStatus: { type: "final", result: { type: "completed" } },
      }),
      projectRootThread({
        id: "initializing",
        lifecycleStatus: { type: "initializing" },
      }),
    ],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(calls, []);
});

test("fresh thread read can narrow a listed eligible candidate to Done", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return {
        thread: projectRootThread({
          id: threadId,
          lifecycleStatus: { type: "final", result: { type: "completed" } },
        }),
      };
    },
    subscribeThread: async () => {
      throw new Error("must not subscribe");
    },
    sendResumeInput: async () => {
      throw new Error("must not send");
    },
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread({ id: "thread-a" })],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(result.skippedThreadIds, ["thread-a"]);
  assert.deepEqual(calls, [["read", "thread-a"]]);
});

test("listed Done candidate is not read or widened during recovery", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async (threadId) => {
      calls.push(["read", threadId]);
      return { thread: projectRootThread({ id: threadId }) };
    },
    subscribeThread: async (threadId) => calls.push(["subscribe", threadId]),
    sendResumeInput: async (thread) => calls.push(["send", thread.id]),
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [
      projectRootThread({
        id: "thread-a",
        lifecycleStatus: { type: "final", result: { type: "completed" } },
      }),
    ],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(result.skippedThreadIds, []);
  assert.deepEqual(calls, []);
});

test("invalid authoritative read is a retryable fanout failure", async () => {
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => ({
      thread: projectRootThread({ id: "different-thread" }),
    }),
    subscribeThread: async () => {
      throw new Error("must not subscribe");
    },
    sendResumeInput: async () => {
      throw new Error("must not send");
    },
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread({ id: "thread-a" })],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(result.failedThreadIds, ["thread-a"]);
  assert.match(result.errors[0].message, /invalid recovery snapshot/);
});

test("payload fallback restart fact fans out without expected intent ids", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => {
      calls.push("read");
      return { thread: projectRootThread() };
    },
    subscribeThread: async () => calls.push("subscribe"),
    sendResumeInput: async () => calls.push("send"),
    stateStore: { has: async () => false, mark: async () => {} },
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    hasDurableRestartRecovery: true,
    threads: [projectRootThread()],
    expectedRestart: { expectedThreadIds: [] },
  });

  assert.deepEqual(result.resumedThreadIds, ["thread-1"]);
  assert.deepEqual(calls, ["read", "subscribe", "send"]);
});

test("durable restart fans out exactly once to every eligible thread including self and subagents", async () => {
  const sent = [];
  const marked = new Set();
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async (key) => marked.has(key),
      mark: async (key) => marked.add(key),
    },
    readThread: async (threadId) => {
      const listed = threads.find((thread) => thread.id === threadId);
      return { thread: listed };
    },
    subscribeThread: async () => {},
    sendResumeInput: async (thread) => sent.push(thread.id),
    logger: { warn: () => {} },
  });
  const threads = [
    projectRootThread({ id: "running", updatedAt: 5 }),
    projectRootThread({
      id: "waiting",
      updatedAt: 4,
      lifecycleStatus: { type: "waiting", reason: "command" },
    }),
    projectRootThread({
      id: "completed",
      updatedAt: 3,
      lifecycleStatus: { type: "final", result: { type: "completed" } },
    }),
    projectRootThread({
      id: "child",
      updatedAt: 2,
      parentThreadId: "running",
    }),
    projectRootThread({
      id: "system-self",
      name: "/self",
      updatedAt: 1,
    }),
  ];

  assert.deepEqual(
    (
      await coordinator.runAfterRuntimeRestartRecovery({
        threads,
        expectedRestart: runtimeRestartRecovery(),
      })
    ).resumedThreadIds,
    ["running", "child", "system-self"],
  );
  assert.deepEqual(sent, ["running", "child", "system-self"]);
  assert.deepEqual(
    (
      await coordinator.runAfterRuntimeRestartRecovery({
        threads,
        expectedRestart: runtimeRestartRecovery(),
      })
    ).resumedThreadIds,
    [],
  );
  assert.deepEqual(sent, ["running", "child", "system-self"]);
});

test("runtime recovery includes loaded active subagents missing from thread list", async () => {
  const listedThreads = [
    projectRootThread({ id: "root", updatedAt: 3 }),
    projectRootThread({
      id: "completed-root",
      lifecycleStatus: { type: "final", result: { type: "completed" } },
    }),
  ];
  const loadedSnapshots = {
    owner: projectRootThread({
      id: "owner",
      agentPath: "/project/owner",
      parentThreadId: "root",
      threadSource: "subagent",
      updatedAt: 4,
    }),
    "completed-owner": projectRootThread({
      id: "completed-owner",
      agentPath: "/project/completed_owner",
      parentThreadId: "root",
      threadSource: "subagent",
      lifecycleStatus: { type: "final", result: { type: "completed" } },
      updatedAt: 5,
    }),
  };
  const fanoutReads = [];
  const sent = [];

  const recoveryThreads = await collectRuntimeRecoveryThreads({
    listedThreads,
    listLoadedThreadIds: async () => ["root", "owner", "completed-owner"],
    logger: { warn: () => {} },
  });
  const authoritativeThreads = new Map([
    ...listedThreads.map((thread) => [thread.id, thread]),
    ...Object.values(loadedSnapshots).map((thread) => [thread.id, thread]),
  ]);
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: { has: async () => false, mark: async () => {} },
    readThread: async (threadId) => {
      fanoutReads.push(threadId);
      return { thread: authoritativeThreads.get(threadId) };
    },
    subscribeThread: async () => {},
    sendResumeInput: async (thread, text) =>
      sent.push({ threadId: thread.id, text }),
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: recoveryThreads,
    expectedRestart: runtimeRestartRecovery(["system-self"], "restart-1"),
  });

  assert.deepEqual(
    recoveryThreads.map((thread) => thread.id),
    ["root", "completed-root", "owner", "completed-owner"],
  );
  assert.deepEqual(result.resumedThreadIds, ["root", "owner"]);
  assert.deepEqual(result.skippedThreadIds, ["completed-owner"]);
  assert.deepEqual(fanoutReads, ["root", "owner", "completed-owner"]);
  assert.deepEqual(sent, [
    {
      threadId: "root",
      text: autoResumePromptForOccurrence("runtime-restart:restart-1"),
    },
    {
      threadId: "owner",
      text: autoResumePromptForOccurrence("runtime-restart:restart-1"),
    },
  ]);
});

test("auto-resume ignores matching recovery text when durable delivery progress is absent", async () => {
  const restored = projectRootThread({
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "userMessage",
            content: [
              {
                type: "text",
                text: autoResumePromptForOccurrence(),
              },
            ],
          },
        ],
      },
    ],
  });
  const marked = new Set();
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async () => false,
      mark: async (key) => marked.add(key),
    },
    readThread: async () => ({ thread: restored }),
    subscribeThread: async () => {},
    sendResumeInput: async () => {},
    logger: { warn: () => {} },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread()],
    expectedRestart: { expectedThreadIds: ["system-self"] },
  });

  assert.deepEqual(result.resumedThreadIds, ["thread-1"]);
  assert.deepEqual(result.skippedThreadIds, []);
  assert.equal(marked.has(autoResumeFingerprint(projectRootThread())), true);
});

test("autoResumeOccurrenceId prefers explicit and restart recovery identities", () => {
  assert.equal(
    autoResumeOccurrenceId({
      recoveryOccurrenceId: " explicit ",
      expectedRestart: runtimeRestartRecovery(),
    }),
    "explicit",
  );
  assert.equal(
    autoResumeOccurrenceId({
      expectedRestart: runtimeRestartRecovery(["system-self"], "restart-z"),
    }),
    "runtime-restart:restart-z",
  );
  assert.equal(
    autoResumeOccurrenceId({
      hasDurableRestartRecovery: true,
      expectedRestart: { payloadRecoveryId: " payload " },
    }),
    "payload",
  );
});

test("auto-resume coordinator handles failures without throwing", async () => {
  const warnings = [];
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async () => false,
      mark: async () => {
        throw new Error("must not mark failed attempts");
      },
    },
    readThread: async () => ({ thread: projectRootThread() }),
    subscribeThread: async () => {
      throw new Error("resume failed");
    },
    sendResumeInput: async () => {
      throw new Error("must not send after subscribe failure");
    },
    logger: { warn: (...args) => warnings.push(args) },
  });

  const result = await coordinator.runAfterRuntimeRestartRecovery({
    threads: [projectRootThread()],
    expectedRestart: runtimeRestartRecovery(),
  });

  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(result.failedThreadIds, ["thread-1"]);
  assert.equal(result.errors[0].message, "resume failed");
  assert.equal(result.focusThreadId, null);
  assert.equal(warnings.length, 1);
});

test("partial fanout retry submits only threads without durable delivery progress", async () => {
  const marked = new Set();
  const attempts = [];
  let failSecond = true;
  const coordinator = createThreadAutoResumeCoordinator({
    stateStore: {
      has: async (key) => marked.has(key),
      mark: async (key) => marked.add(key),
    },
    readThread: async (threadId) => ({
      thread: projectRootThread({ id: threadId }),
    }),
    subscribeThread: async () => {},
    sendResumeInput: async (thread) => {
      attempts.push(thread.id);
      if (thread.id === "thread-b" && failSecond) {
        failSecond = false;
        throw new Error("temporary provider failure");
      }
    },
    logger: { warn: () => {} },
  });
  const threads = [
    projectRootThread({ id: "thread-a", updatedAt: 2 }),
    projectRootThread({ id: "thread-b", updatedAt: 1 }),
  ];
  const expectedRestart = runtimeRestartRecovery();

  const first = await coordinator.runAfterRuntimeRestartRecovery({
    threads,
    expectedRestart,
  });
  const second = await coordinator.runAfterRuntimeRestartRecovery({
    threads,
    expectedRestart,
  });

  assert.deepEqual(first.resumedThreadIds, ["thread-a"]);
  assert.deepEqual(first.failedThreadIds, ["thread-b"]);
  assert.deepEqual(second.resumedThreadIds, ["thread-b"]);
  assert.deepEqual(second.failedThreadIds, []);
  assert.deepEqual(attempts, ["thread-a", "thread-b", "thread-b"]);
});
