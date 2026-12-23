const test = require("node:test");
const assert = require("node:assert/strict");

const {
  createThreadAutoResumeCoordinator,
  pickAutoResumeCandidates,
} = require("./threadAutoResume.cjs");
const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

const restartInterrupted = {
  type: "final",
  result: { type: "interrupted" },
};

test("explicit recovery decisions take precedence over display status", () => {
  const lifecycleStatus = { type: "waiting", reason: "eventSubscription" };
  const confirmed = { id: "root", lifecycleStatus, restartRecoveryEligible: true };
  const veto = { ...confirmed, restartRecoveryEligible: false };
  const threads = [
    { id: "ordinary", lifecycleStatus },
    { id: "ephemeral", ephemeral: true, lifecycleStatus: restartInterrupted },
    { ...veto, id: "active", lifecycleStatus: { type: "active" } },
    confirmed,
  ];
  assert.deepEqual(pickAutoResumeCandidates(threads), [confirmed]);
  const displayMismatch = { ...confirmed, lifecycleStatus: { type: "active" } };
  assert.deepEqual(pickAutoResumeCandidates([displayMismatch]), [displayMismatch]);
  assert.deepEqual(pickAutoResumeCandidates([confirmed, veto]), []);
  assert.deepEqual(pickAutoResumeCandidates([veto, confirmed]), []);
});

test("explicit restartRecoveryEligible supersedes display lifecycle", () => {
  const interrupted = { type: "final", result: { type: "interrupted" } };
  const cancelled = { type: "final", result: { type: "cancelled" } };
  const threads = [
    // Backend did not confirm a durable boundary: not eligible even though the
    // display status looks interrupted.
    { id: "manual", lifecycleStatus: interrupted, restartRecoveryEligible: false },
    { id: "confirmed", lifecycleStatus: interrupted, restartRecoveryEligible: true },
    // Backend confirmed even though the display status is stale.
    { id: "legacy", lifecycleStatus: cancelled, restartRecoveryEligible: true },
    { id: "stale", lifecycleStatus: restartInterrupted, restartRecoveryEligible: false },
    { id: "advanced", updatedAt: 10, lifecycleStatus: interrupted, restartRecoveryEligible: true },
    { id: "advanced", updatedAt: 10, lifecycleStatus: { type: "active" }, restartRecoveryEligible: false },
  ];
  assert.deepEqual(pickAutoResumeCandidates(threads).map((thread) => thread.id), ["confirmed", "legacy"]);
  assert.deepEqual(pickAutoResumeCandidates(threads.toReversed()).map((thread) => thread.id), ["legacy", "confirmed"]);
});

test("without an explicit decision, interrupted display is eligible and cancelled is not", () => {
  assert.deepEqual(
    pickAutoResumeCandidates([
      { id: "interrupted", lifecycleStatus: { type: "final", result: { type: "interrupted" } } },
      { id: "cancelled", lifecycleStatus: { type: "final", result: { type: "cancelled" } } },
      { id: "ephemeral", ephemeral: true, lifecycleStatus: { type: "final", result: { type: "interrupted" } } },
    ]).map((thread) => thread.id),
    ["interrupted"],
  );
});

test("only shutdown-interrupted lifecycle is eligible; user cancel is not", () => {
  assert.deepEqual(
    pickAutoResumeCandidates([
      { id: "interrupted", lifecycleStatus: restartInterrupted },
      { id: "cancelled", lifecycleStatus: { type: "final", result: { type: "cancelled" } } },
      {
        id: "errored",
        lifecycleStatus: { type: "final", result: { type: "errored", message: "budget limited" } },
      },
    ]).map((thread) => thread.id),
    ["interrupted"],
  );
});

const flush = () => new Promise((resolve) => setImmediate(resolve));

function candidates(count) {
  return Array.from({ length: count }, (_, index) => ({
    id: `t${index + 1}`,
    lifecycleStatus: restartInterrupted,
    updatedAt: count - index,
  }));
}

// Manual stagger clock: every injected sleep registers a resolver so a test
// decides when the next candidate may be submitted.
function manualClock() {
  const pending = [];
  return {
    sleep(ms) {
      let resolve;
      const promise = new Promise((r) => { resolve = r; });
      pending.push({ ms, resolve });
      return promise;
    },
    pending,
    fire(index = 0) {
      const entry = pending.splice(index, 1)[0];
      assert.ok(entry, "expected a pending stagger");
      entry.resolve();
      return entry.ms;
    },
  };
}

test("restart recovery submits one ordinary input per listed durable thread", async () => {
  const calls = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => {
      throw new Error("nonrequester recovery must not read back");
    },
    subscribeThread: async () => {
      throw new Error("nonrequester recovery must not subscribe");
    },
    sendResumeInput: async (thread, text) => {
      calls.push([thread.id, text]);
    },
    stateStore: {
      has: async () => {
        throw new Error("nonrequester recovery must not read a ledger");
      },
      mark: async () => {
        throw new Error("nonrequester recovery must not write a ledger");
      },
    },
  });

  const result = await coordinator.resumeRestartInterruptedThreads([
    { id: "restart-a", lifecycleStatus: restartInterrupted, updatedAt: 3 },
    { id: "cancelled", lifecycleStatus: {
      type: "final",
      result: { type: "cancelled" },
    }, updatedAt: 2 },
    { id: "restart-a", lifecycleStatus: restartInterrupted, updatedAt: 1 },
    { id: "ephemeral", lifecycleStatus: restartInterrupted, ephemeral: true },
  ]);

  assert.deepEqual(calls, [
    ["restart-a", RESTART_RECOVERY_PROMPTS.projectRootFanout],
  ]);
  assert.deepEqual(result.resumedThreadIds, ["restart-a"]);
  assert.deepEqual(result.failedThreadIds, []);
});

test("no concurrency gate or turn budget remains", () => {
  const module = require("./threadAutoResume.cjs");
  for (const removed of [
    "DEFAULT_RESTART_RECOVERY_MAX_CONCURRENT",
    "DEFAULT_RESTART_RECOVERY_TURN_BUDGET_MS",
    "DEFAULT_RESTART_RECOVERY_INTERRUPT_TIMEOUT_MS",
    "observeThreadAutoResumeNotification",
    "RESTART_RECOVERY_SUBMIT_INTERVAL_MS",
  ]) {
    assert.equal(module[removed], undefined, `${removed} must be gone`);
  }
  const source = require("node:fs").readFileSync(
    require("node:path").join(__dirname, "threadAutoResume.cjs"),
    "utf8",
  );
  for (const token of [
    "maxConcurrent",
    "turnBudgetMs",
    "interruptTimeoutMs",
    "expireSlot",
    "noteTurnProgress",
    "noteTurnSettled",
    "noteTurnStarted",
    "waitForSlot",
    "awaiting",
  ]) {
    assert.doesNotMatch(source, new RegExp(`\\b${token}\\b`), `${token} must be gone`);
  }
});

test("all 10 candidates are submitted; only a 200ms stagger separates them", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(10));
  await flush();
  assert.deepEqual(sent, ["t1"]);
  // Each later candidate wakes at its own offset; nothing is held back by a
  // previous send finishing.
  assert.deepEqual(
    clock.pending.map((entry) => entry.ms).sort((a, b) => a - b),
    [200, 400, 600, 800, 1000, 1200, 1400, 1600, 1800],
  );

  while (sent.length < 10) {
    const earliest = clock.pending.reduce(
      (best, entry, index) => (entry.ms < clock.pending[best].ms ? index : best),
      0,
    );
    clock.fire(earliest);
    await flush();
  }
  const result = await done;
  assert.deepEqual(sent, candidates(10).map((thread) => thread.id));
  assert.deepEqual(result.resumedThreadIds, candidates(10).map((thread) => thread.id));
  assert.deepEqual(result.failedThreadIds, []);
});

test("a slow send does not hold back the next candidate", async () => {
  const clock = manualClock();
  const sent = [];
  const releases = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: (thread) => {
      sent.push(thread.id);
      return new Promise((resolve) => releases.push(resolve));
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(3));
  await flush();
  assert.deepEqual(sent, ["t1"]);
  // Nothing has completed, yet the stagger alone releases the next submit.
  assert.equal(clock.fire(0), 200);
  await flush();
  assert.deepEqual(sent, ["t1", "t2"]);
  assert.equal(clock.fire(0), 400);
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  releases.forEach((resolve) => resolve());
  const result = await done;
  assert.deepEqual(result.resumedThreadIds, ["t1", "t2", "t3"]);
});

test("a non-positive or non-finite stagger submits every candidate at once", async () => {
  for (const submitStaggerMs of [0, -5, Number.NaN, Number.POSITIVE_INFINITY]) {
    const sleeps = [];
    const sent = [];
    const coordinator = createThreadAutoResumeCoordinator({
      submitStaggerMs,
      sleep: (ms) => {
        sleeps.push(ms);
        return new Promise(() => {});
      },
      sendResumeInput: async (thread) => {
        sent.push(thread.id);
      },
    });

    const result = await coordinator.resumeRestartInterruptedThreads(candidates(4));
    assert.deepEqual(sleeps, [], `stagger ${submitStaggerMs} must not sleep`);
    assert.deepEqual(sent, ["t1", "t2", "t3", "t4"]);
    assert.deepEqual(result.resumedThreadIds, ["t1", "t2", "t3", "t4"]);
    assert.deepEqual(result.failedThreadIds, []);
  }
});

test("a broken stagger clock reports the candidate instead of dropping it", async () => {
  const sent = [];
  const events = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: () => {
      throw new Error("clock failed");
    },
    diagnosticLogger: {
      record: (stage, outcome, facts) =>
        events.push([stage, outcome, facts?.attempt_index]),
    },
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const result = await coordinator.resumeRestartInterruptedThreads(candidates(3));
  assert.deepEqual(sent, ["t1"]);
  assert.deepEqual(result.resumedThreadIds, ["t1"]);
  assert.deepEqual(result.failedThreadIds, ["t2", "t3"]);
  assert.deepEqual(
    result.errors.map(({ threadId, message }) => [threadId, message]),
    [["t2", "clock failed"], ["t3", "clock failed"]],
  );
  // t1's send is async, so its end record can land after the two clock errors.
  assert.deepEqual(
    [...events].sort((left, right) => left[2] - right[2] || left[1].localeCompare(right[1])),
    [
      ["attempt", "begin", 0],
      ["attempt", "end", 0],
      ["attempt", "error", 1],
      ["attempt", "error", 2],
    ],
  );
});

test("candidates are submitted most-recently-updated first, regardless of agent path", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads([
    { id: "old", lifecycleStatus: restartInterrupted, updatedAt: 1 },
    { id: "self", agentPath: "/self", lifecycleStatus: restartInterrupted, updatedAt: 2 },
    { id: "new", lifecycleStatus: restartInterrupted, updatedAt: 9 },
  ]);
  await flush();
  // `/self` is not special-cased: the newest thread goes first.
  assert.deepEqual(sent, ["new"]);
  clock.fire(0);
  await flush();
  clock.fire(0);
  await flush();
  const result = await done;
  assert.deepEqual(sent, ["new", "self", "old"]);
  assert.deepEqual(result.resumedThreadIds, ["new", "self", "old"]);
});

test("a failed send is reported and does not stop the remaining candidates", async () => {
  const clock = manualClock();
  const sent = [];
  const warnings = [];
  const events = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    logger: { warn: (...args) => warnings.push(args) },
    diagnosticLogger: {
      record: (stage, outcome, facts) =>
        events.push([stage, outcome, facts?.attempt_index]),
    },
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
      if (thread.id === "t2") {
        throw new Error("send failed");
      }
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(3));
  await flush();
  clock.fire(0);
  await flush();
  clock.fire(0);
  await flush();
  const result = await done;

  assert.deepEqual(sent, ["t1", "t2", "t3"]);
  assert.deepEqual(result.resumedThreadIds, ["t1", "t3"]);
  assert.deepEqual(result.failedThreadIds, ["t2"]);
  assert.deepEqual(result.errors, [{ threadId: "t2", message: "send failed" }]);
  assert.equal(warnings.length, 1);
  assert.deepEqual(events, [
    ["attempt", "begin", 0],
    ["attempt", "end", 0],
    ["attempt", "begin", 1],
    ["attempt", "error", 1],
    ["attempt", "end", 1],
    ["attempt", "begin", 2],
    ["attempt", "end", 2],
  ]);
});

test("dispose stops further submissions without wedging", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(16));
  await flush();
  assert.deepEqual(sent, ["t1"]);
  coordinator.dispose();
  clock.fire(0);
  const result = await done;
  assert.deepEqual(sent, ["t1"]);
  assert.deepEqual(result.resumedThreadIds, ["t1"]);
  assert.equal(result.skippedThreadIds.length, 15);
  assert.equal(result.skippedThreadIds.includes("t1"), false);
});

test("dispose during a hung send resolves the fanout without waiting for it", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: (thread) => {
      sent.push(thread.id);
      return new Promise(() => {});
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(3));
  await flush();
  assert.deepEqual(sent, ["t1"]);
  coordinator.dispose();
  const result = await done;
  assert.deepEqual(result.resumedThreadIds, []);
  assert.deepEqual(result.failedThreadIds, []);
  // The in-flight candidate was aborted and the remaining ones were skipped.
  assert.equal(result.skippedThreadIds.length, 3);
});

test("a duplicate fanout call joins the running one", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const first = coordinator.resumeRestartInterruptedThreads(candidates(3));
  const second = coordinator.resumeRestartInterruptedThreads(candidates(3));
  await flush();
  clock.fire(0);
  await flush();
  clock.fire(0);
  await flush();
  const [firstResult, secondResult] = await Promise.all([first, second]);
  assert.deepEqual(sent, ["t1", "t2", "t3"]);
  assert.deepEqual(secondResult, firstResult);
  assert.deepEqual(firstResult.resumedThreadIds, ["t1", "t2", "t3"]);
});

test("main.cjs no longer observes recovery notifications or interrupts turns", () => {
  const fs = require("node:fs");
  const path = require("node:path");
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  assert.doesNotMatch(source, /observeThreadAutoResumeNotification/);
  assert.doesNotMatch(source, /interruptAutoResumeTurn/);
  assert.match(source, /createThreadAutoResumeCoordinator\(\{/);
  assert.match(source, /autoResumeCoordinator\?\.dispose\?\.\(\)/);
});

test("client recovery code has no 429 or rate-limit logic", () => {
  const fs = require("node:fs");
  const path = require("node:path");
  const source = fs.readFileSync(path.join(__dirname, "threadAutoResume.cjs"), "utf8");
  const code = source
    .split("\n")
    .filter((line) => !line.trim().startsWith("//"))
    .join("\n");
  assert.doesNotMatch(code, /429/);
  assert.doesNotMatch(code, /rate_limit|rateLimit|rate-limit/i);
});

test("candidate selection deduplicates the startup snapshot by thread id", () => {
  assert.deepEqual(
    pickAutoResumeCandidates([
      { id: "a", lifecycleStatus: restartInterrupted, updatedAt: 1 },
      { id: "a", lifecycleStatus: restartInterrupted, updatedAt: 2 },
      { id: "b", lifecycleStatus: restartInterrupted, updatedAt: 3 },
    ]).map((thread) => [thread.id, thread.updatedAt]),
    [["b", 3], ["a", 2]],
  );
});

test("equal updatedAt keeps snapshot order regardless of agent path", () => {
  // A tie must not be broken by identity: `/self` gets no priority, so the
  // stable sort leaves the snapshot order untouched.
  for (const threads of [
    [
      { id: "self", agentPath: "/self", lifecycleStatus: restartInterrupted, updatedAt: 5 },
      { id: "other", lifecycleStatus: restartInterrupted, updatedAt: 5 },
    ],
    [
      { id: "other", lifecycleStatus: restartInterrupted, updatedAt: 5 },
      { id: "self", agentPath: "/self", lifecycleStatus: restartInterrupted, updatedAt: 5 },
    ],
  ]) {
    assert.deepEqual(
      pickAutoResumeCandidates(threads).map((thread) => thread.id),
      threads.map((thread) => thread.id),
    );
  }
});
