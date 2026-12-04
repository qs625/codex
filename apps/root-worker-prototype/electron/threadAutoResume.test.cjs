const test = require("node:test");
const assert = require("node:assert/strict");

const {
  createThreadAutoResumeCoordinator,
  isAutoResumeTargetLifecycleStatus,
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
