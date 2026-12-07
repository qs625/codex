const test = require("node:test");
const assert = require("node:assert/strict");

const {
  createThreadAutoResumeCoordinator,
  isAutoResumeTargetLifecycleStatus,
  observeThreadAutoResumeNotification,
  pickAutoResumeCandidates,
  DEFAULT_RESTART_RECOVERY_MAX_CONCURRENT,
  DEFAULT_RESTART_RECOVERY_SLOT_WATCHDOG_TIMEOUT_MS,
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
  assert.equal(isAutoResumeTargetLifecycleStatus(restartInterrupted), true);
  assert.equal(
    isAutoResumeTargetLifecycleStatus({
      type: "final",
      result: { type: "cancelled" },
    }),
    false,
  );
  assert.equal(
    isAutoResumeTargetLifecycleStatus({
      type: "final",
      result: { type: "errored", message: "budget limited" },
    }),
    false,
  );
});

test("restart recovery submits one ordinary input per listed durable thread", async () => {
  const calls = [];
  const sleeps = [];
  const coordinator = createThreadAutoResumeCoordinator({
    readThread: async () => {
      throw new Error("nonrequester recovery must not read back");
    },
    subscribeThread: async () => {
      throw new Error("nonrequester recovery must not subscribe");
    },
    sendResumeInput: async (thread, text) => {
      calls.push([thread.id, text]);
      coordinator.noteTurnProgress(thread.id);
    },
    sleep: (ms) => {
      sleeps.push(ms);
      return new Promise(() => {});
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
  // No pacing sleep: the only timer is the stall watchdog.
  assert.deepEqual(sleeps, [DEFAULT_RESTART_RECOVERY_SLOT_WATCHDOG_TIMEOUT_MS]);
});

// Manual clock: every injected sleep registers a resolver so a test decides
// when (and whether) the slot watchdog fires.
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
      assert.ok(entry, "expected a pending timeout");
      entry.resolve();
      return entry.ms;
    },
  };
}

const flush = () => new Promise((resolve) => setImmediate(resolve));

function candidates(count) {
  return Array.from({ length: count }, (_, index) => ({
    id: `t${index + 1}`,
    lifecycleStatus: restartInterrupted,
    updatedAt: count - index,
  }));
}

test("defaults are a concurrency bound plus a stall watchdog, not an interval", () => {
  assert.equal(DEFAULT_RESTART_RECOVERY_MAX_CONCURRENT, 3);
  assert.equal(DEFAULT_RESTART_RECOVERY_SLOT_WATCHDOG_TIMEOUT_MS, 600_000);
  assert.equal(
    require("./threadAutoResume.cjs").RESTART_RECOVERY_SUBMIT_INTERVAL_MS,
    undefined,
  );
});

test("A: at most K recovery turns are in flight at once", async () => {
  const clock = manualClock();
  const sent = [];
  let released = 0;
  let maxInFlight = 0;
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
      maxInFlight = Math.max(maxInFlight, sent.length - released);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(16));
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  for (let step = 0; step < 16; step += 1) {
    const threadId = sent[step];
    assert.ok(threadId, "every candidate must eventually be submitted");
    coordinator.noteTurnProgress(threadId);
    released += 1;
    await flush();
  }
  const result = await done;

  assert.equal(maxInFlight, 3);
  assert.equal(sent.length, 16);
  assert.deepEqual(result.resumedThreadIds, candidates(16).map((thread) => thread.id));
  assert.deepEqual(result.failedThreadIds, []);
});

test("B: first assistant output releases the slot immediately, no 12s gap", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(5));
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);
  // The only sleeps are the 10min stall watchdogs; nothing paces submissions.
  assert.deepEqual(clock.pending.map((entry) => entry.ms), [600_000, 600_000, 600_000]);

  observeThreadAutoResumeNotification(coordinator, {
    method: "item/started",
    params: { threadId: "t1", turnId: "turn-1", item: { type: "agentMessage" } },
  });
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3", "t4"]);

  coordinator.dispose();
  await done;
});

test("B5: a retrying turn keeps its slot - releasing early would not stop its retries", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    maxConcurrent: 1,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(2));
  await flush();
  assert.deepEqual(sent, ["t1"]);

  // turn/started arrives with the ack; the turn is now retrying 429s with no
  // output. It must keep its only slot, so t2 stays unsubmitted.
  observeThreadAutoResumeNotification(coordinator, {
    method: "turn/started",
    params: { threadId: "t1", turn: { id: "turn-1" } },
  });
  await flush();
  assert.deepEqual(sent, ["t1"]);

  // Only a real settle frees it.
  observeThreadAutoResumeNotification(coordinator, {
    method: "turn/completed",
    params: { threadId: "t1", turn: { id: "turn-1", status: "failed" } },
  });
  await flush();
  assert.deepEqual(sent, ["t1", "t2"]);

  coordinator.dispose();
  await done;
});

test("B2: non-assistant items and turn/started do not release a slot", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(5));
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  observeThreadAutoResumeNotification(coordinator, {
    method: "turn/started",
    params: { threadId: "t1", turn: { id: "turn-1" } },
  });
  observeThreadAutoResumeNotification(coordinator, {
    method: "item/started",
    params: { threadId: "t1", turnId: "turn-1", item: { type: "commandExecution" } },
  });
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  coordinator.dispose();
  await done;
});

test("B4: the first streamed assistant delta releases the slot", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(4));
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  observeThreadAutoResumeNotification(coordinator, {
    method: "item/agentMessage/delta",
    params: { threadId: "t1", turnId: "turn-1", itemId: "item-1", delta: "hi" },
  });
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3", "t4"]);

  coordinator.dispose();
  await done;
});

test("B3: an assistant item from a different turn does not release the slot", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(5));
  await flush();
  observeThreadAutoResumeNotification(coordinator, {
    method: "turn/started",
    params: { threadId: "t1", turn: { id: "turn-1" } },
  });
  observeThreadAutoResumeNotification(coordinator, {
    method: "item/completed",
    params: { threadId: "t1", turnId: "turn-old", item: { type: "agentMessage" } },
  });
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  observeThreadAutoResumeNotification(coordinator, {
    method: "item/completed",
    params: { threadId: "t1", turnId: "turn-1", item: { type: "agentMessage" } },
  });
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3", "t4"]);

  coordinator.dispose();
  await done;
});

test("C: a lost notification is caught by the stall watchdog", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(4));
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  assert.equal(clock.fire(0), 600_000);
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3", "t4"]);

  coordinator.dispose();
  const result = await done;
  assert.deepEqual(result.resumedThreadIds, ["t1", "t2", "t3", "t4"]);
});

test("C2: settle releases the slot without waiting for the timeout", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(4));
  await flush();
  observeThreadAutoResumeNotification(coordinator, {
    method: "turn/started",
    params: { threadId: "t2", turn: { id: "turn-2" } },
  });
  observeThreadAutoResumeNotification(coordinator, {
    method: "turn/completed",
    params: { threadId: "t2", turn: { id: "turn-2", status: "failed" } },
  });
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3", "t4"]);

  coordinator.dispose();
  await done;
});

test("C3: a settle that cannot be attributed to the resumed turn falls back to the timeout", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(4));
  await flush();
  // No turn/started observed, so a stale settle must not free the slot.
  observeThreadAutoResumeNotification(coordinator, {
    method: "turn/completed",
    params: { threadId: "t1", turn: { id: "turn-old" } },
  });
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  assert.equal(clock.fire(0), 600_000);
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3", "t4"]);

  coordinator.dispose();
  await done;
});

test("D: a failed send frees its slot and keeps the other candidates going", async () => {
  const clock = manualClock();
  const sent = [];
  const warnings = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    logger: { warn: (...args) => warnings.push(args) },
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
      if (thread.id === "t2") {
        throw new Error("send failed");
      }
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(4));
  await flush();
  // t2's failure frees its slot, so t4 is submitted without any signal.
  assert.deepEqual(sent, ["t1", "t2", "t3", "t4"]);

  coordinator.dispose();
  const result = await done;
  assert.deepEqual(result.resumedThreadIds, ["t1", "t3", "t4"]);
  assert.deepEqual(result.failedThreadIds, ["t2"]);
  assert.deepEqual(result.errors, [{ threadId: "t2", message: "send failed" }]);
  assert.equal(warnings.length, 1);
});

test("E: dispose stops submitting new candidates and unblocks in-flight waits", async () => {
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
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  coordinator.dispose();
  const result = await done;

  assert.deepEqual(sent, ["t1", "t2", "t3"]);
  assert.deepEqual(result.resumedThreadIds, ["t1", "t2", "t3"]);
  assert.deepEqual(result.failedThreadIds, []);
});

test("E2: dispose during a pending send resolves the fanout without waiting for it", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: (thread) => {
      sent.push(thread.id);
      // Never settles: a hung send must not block shutdown.
      return new Promise(() => {});
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(3));
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  coordinator.dispose();
  const result = await done;
  assert.deepEqual(result.resumedThreadIds, []);
});

test("F: submissions follow the existing candidate order", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    maxConcurrent: 1,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
      coordinator.noteTurnProgress(thread.id);
    },
  });

  const result = await coordinator.resumeRestartInterruptedThreads([
    { id: "old", lifecycleStatus: restartInterrupted, updatedAt: 1 },
    { id: "new", lifecycleStatus: restartInterrupted, updatedAt: 9 },
    { id: "mid", lifecycleStatus: restartInterrupted, updatedAt: 5 },
    { id: "cancelled", lifecycleStatus: { type: "final", result: { type: "cancelled" } }, updatedAt: 10 },
  ]);

  assert.deepEqual(sent, ["new", "mid", "old"]);
  assert.deepEqual(result.resumedThreadIds, ["new", "mid", "old"]);
  assert.equal(result.focusThreadId, "new");
});

test("attempt diagnostics bracket only the send, never the slot wait", async () => {
  const clock = manualClock();
  const events = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    diagnosticLogger: {
      record: (stage, outcome, facts) =>
        events.push([stage, outcome, facts.attempt_index]),
    },
    sendResumeInput: async () => {},
  });

  const done = coordinator.resumeRestartInterruptedThreads(candidates(4));
  await flush();
  // Three concurrent sends: each attempt opens and closes exactly once, and
  // nothing is emitted for the slot wait that follows.
  assert.deepEqual(
    [...events].sort((left, right) => left[2] - right[2] || left[1].localeCompare(right[1])),
    [
      ["attempt", "begin", 0],
      ["attempt", "end", 0],
      ["attempt", "begin", 1],
      ["attempt", "end", 1],
      ["attempt", "begin", 2],
      ["attempt", "end", 2],
    ],
  );

  // Releasing t1's slot submits t4; the wait itself emitted no attempt event.
  coordinator.noteTurnProgress("t1");
  await flush();
  assert.deepEqual(events.slice(-2), [
    ["attempt", "begin", 3],
    ["attempt", "end", 3],
  ]);

  coordinator.dispose();
  await done;
});

test("a single candidate is submitted immediately without waiting for a slot", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const done = coordinator.resumeRestartInterruptedThreads([
    { id: "only", lifecycleStatus: restartInterrupted, updatedAt: 1 },
  ]);
  await flush();
  assert.deepEqual(sent, ["only"]);

  coordinator.noteTurnProgress("only");
  const result = await done;
  assert.deepEqual(result.resumedThreadIds, ["only"]);
});

test("a non-positive or non-finite concurrency limit still submits every candidate", async () => {
  for (const maxConcurrent of [0, -4, Number.NaN]) {
    const clock = manualClock();
    const sent = [];
    const coordinator = createThreadAutoResumeCoordinator({
      sleep: clock.sleep,
      maxConcurrent,
      sendResumeInput: async (thread) => {
        sent.push(thread.id);
        coordinator.noteTurnProgress(thread.id);
      },
    });
    const result = await coordinator.resumeRestartInterruptedThreads(candidates(3));
    assert.deepEqual(sent, ["t1", "t2", "t3"], `limit=${maxConcurrent}`);
    assert.deepEqual(result.resumedThreadIds, ["t1", "t2", "t3"]);
  }
});

test("a duplicate fanout call joins the running one instead of corrupting slots", async () => {
  const clock = manualClock();
  const sent = [];
  const coordinator = createThreadAutoResumeCoordinator({
    sleep: clock.sleep,
    sendResumeInput: async (thread) => {
      sent.push(thread.id);
    },
  });

  const first = coordinator.resumeRestartInterruptedThreads(candidates(4));
  const second = coordinator.resumeRestartInterruptedThreads(candidates(4));
  await flush();
  assert.deepEqual(sent, ["t1", "t2", "t3"]);

  coordinator.dispose();
  const [firstResult, secondResult] = await Promise.all([first, second]);
  assert.deepEqual(secondResult, firstResult);
  assert.deepEqual(firstResult.resumedThreadIds, ["t1", "t2", "t3"]);
});

test("main.cjs routes slot signals from app-server notifications and stops on quit", () => {
  const fs = require("node:fs");
  const path = require("node:path");
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  assert.match(
    source,
    /observeThreadAutoResumeNotification\(autoResumeCoordinator, normalizedNotification\)/,
  );
  assert.match(source, /autoResumeCoordinator\?\.dispose\?\.\(\)/);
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
