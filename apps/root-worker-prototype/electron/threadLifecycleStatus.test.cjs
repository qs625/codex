const test = require("node:test");
const assert = require("node:assert/strict");

const {
  normalizeThreadLifecycleStatus,
} = require("./threadLifecycleStatus.cjs");

function isDoneThreadLifecycleStatus(status) {
  if (status?.type === "notLoaded") {
    return true;
  }
  if (status?.type === "waiting") {
    return !["child", "command", "eventSubscription"].includes(status.reason);
  }
  if (status?.type === "final") {
    return status.result?.type !== "errored";
  }
  if (
    status?.type === "initializing" ||
    status?.type === "active" ||
    status?.type === "systemError"
  ) {
    return false;
  }
  return true;
}

test("normalizeThreadLifecycleStatus preserves new waiting and final payloads", () => {
  assert.deepEqual(
    normalizeThreadLifecycleStatus({ type: "waiting", reason: "child" }),
    { type: "waiting", reason: "child" },
  );
  assert.deepEqual(
    normalizeThreadLifecycleStatus({
      type: "final",
      result: { type: "completed", lastAgentMessage: "done" },
    }),
    { type: "final", result: { type: "completed", lastAgentMessage: "done" } },
  );
  assert.deepEqual(
    normalizeThreadLifecycleStatus({
      type: "systemError",
      message: "manager unavailable",
    }),
    { type: "systemError", message: "manager unavailable" },
  );
  assert.deepEqual(
    normalizeThreadLifecycleStatus({
      type: "final",
      result: { type: "cancelled" },
    }),
    {
      type: "final",
      result: { type: "cancelled" },
    },
  );
});

test("normalizeThreadLifecycleStatus maps legacy thread status shapes", () => {
  assert.deepEqual(
    normalizeThreadLifecycleStatus({ type: "idle", reason: "waitChild" }),
    { type: "waiting", reason: "child" },
  );
  assert.deepEqual(normalizeThreadLifecycleStatus({ type: "complete" }), {
    type: "final",
    result: { type: "completed" },
  });
  assert.deepEqual(normalizeThreadLifecycleStatus("active"), {
    type: "active",
    activeFlags: [],
  });
  assert.deepEqual(normalizeThreadLifecycleStatus("systemError"), {
    type: "systemError",
    message: null,
  });
  assert.deepEqual(normalizeThreadLifecycleStatus({ type: "notLoaded" }), {
    type: "final",
    result: { type: "completed" },
  });
  assert.deepEqual(normalizeThreadLifecycleStatus("notLoaded"), {
    type: "final",
    result: { type: "completed" },
  });
});

test("Done mapping covers every typed thread lifecycle variant", () => {
  const cases = [
    [{ type: "initializing" }, false],
    [{ type: "active", activeFlags: [] }, false],
    [{ type: "waiting", reason: "child" }, false],
    [{ type: "waiting", reason: "command" }, false],
    [{ type: "waiting", reason: "eventSubscription" }, false],
    [{ type: "waiting", reason: "unknown" }, true],
    [{ type: "futureLifecycle" }, true],
    [{ type: "systemError", message: "runtime failed" }, false],
    [{ type: "final", result: { type: "completed" } }, true],
    [{ type: "final", result: { type: "cancelled" } }, true],
    [{ type: "final", result: { type: "interrupted" } }, true],
    [{ type: "final", result: { type: "shutdown" } }, true],
    [
      {
        type: "final",
        result: { type: "errored", message: "provider failed" },
      },
      false,
    ],
  ];

  for (const [status, expectedDone] of cases) {
    assert.equal(
      isDoneThreadLifecycleStatus(status),
      expectedDone,
      JSON.stringify(status),
    );
  }
});

test("invalid lifecycle shapes normalize to the Done boundary", () => {
  const cases = [
    { type: "waiting" },
    { type: "waiting", reason: 42 },
    { type: "futureLifecycle" },
    "futureLifecycle",
  ];

  for (const status of cases) {
    const normalized = normalizeThreadLifecycleStatus(status);
    assert.equal(isDoneThreadLifecycleStatus(normalized), true, JSON.stringify(status));
  }
});
