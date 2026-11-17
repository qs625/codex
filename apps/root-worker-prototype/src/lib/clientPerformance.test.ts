import test from "node:test";
import assert from "node:assert/strict";
import {
  beginClientOperation, clientPhaseStart, endClientPhase, finishClientOperation,
  readClientPerformanceEnabled,
  isCurrentClientRead, isClientOperationCommit,
} from "./clientPerformance";

test("disabled diagnostics do not read the clock or emit", (t) => {
  t.mock.method(performance, "now", () => { throw new Error("clock read while off"); });
  t.mock.method(console, "info", () => { throw new Error("log while off"); });
  assert.equal(beginClientOperation("snapshot", "thread", 1, false), null);
  assert.equal(clientPhaseStart(null), 0);
  endClientPhase(null, "projectionMs", 0);
  finishClientOperation(null, "react_layout_commit");
});

test("old read failure cannot end a new A switch after A to B to A", async (t) => {
  const lines: unknown[][] = [];
  t.mock.method(console, "info", (...args: unknown[]) => lines.push(args));
  const oldA = beginClientOperation("switch", "A", null, true)!;
  let rejectOld!: (error: Error) => void;
  const read = new Promise<never>((_, reject) => { rejectOld = reject; });
  let current = oldA;
  // This uses the exact predicate the production catch invokes before touching current.
  const oldFailure = read.catch(() => {
    if (isCurrentClientRead("A", 1, 1, "A", 2, 3)) {
      finishClientOperation(current, "error");
    }
  });
  finishClientOperation(current, "superseded");
  current = beginClientOperation("switch", "B", null, true)!;
  finishClientOperation(current, "superseded");
  current = beginClientOperation("switch", "A", null, true)!;
  rejectOld(new Error("private failure"));
  await oldFailure;
  assert.equal(current.finished, false);
  assert.equal(lines.length, 2);
  assert.equal(isCurrentClientRead("A", 2, 3, "A", 2, 3), true);
  assert.equal(isCurrentClientRead("A", 2, 1, "A", 2, 3), false);
  assert.equal(isCurrentClientRead("A", 2, 3, "B", 2, 3), false);
});

test("commit requires the projected object and a live operation; superseded and aborted renders do not commit", (t) => {
  t.mock.method(console, "info", () => {});
  const operation = beginClientOperation("snapshot", "A", 2, true)!;
  const first = { id: "A" }, second = { id: "A" };
  assert.equal(isClientOperationCommit(operation, null, first), false);
  assert.equal(isClientOperationCommit(operation, first, second), false);
  assert.equal(isClientOperationCommit(operation, first, first), true);
  finishClientOperation(operation, "superseded");
  assert.equal(isClientOperationCommit(operation, first, first), false);
  assert.equal(isClientOperationCommit(null, first, first), false);
});

test("flag is exact and storage exceptions fail closed", () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, "window");
  try {
    for (const value of [null, "", "true", "1\n", "0", "1"]) {
      Object.defineProperty(globalThis, "window", { configurable: true,
        value: { localStorage: { getItem: () => value } } });
      assert.equal(readClientPerformanceEnabled(), value === "1");
    }
    Object.defineProperty(globalThis, "window", { configurable: true,
      get: () => { throw new Error("storage denied"); } });
    assert.equal(readClientPerformanceEnabled(), false);
  } finally {
    if (original) Object.defineProperty(globalThis, "window", original);
    else Reflect.deleteProperty(globalThis, "window");
  }
});

test("each operation emits one fixed projection and diagnostic failures are harmless", (t) => {
  let clock = 10;
  t.mock.method(performance, "now", () => clock++);
  const lines: unknown[][] = [];
  t.mock.method(console, "info", (...args: unknown[]) => lines.push(args));
  const operation = beginClientOperation("snapshot", "thread-id", 4, true)!;
  Object.assign(operation, { content: "private-sentinel", rawSnapshot: "private-sentinel" });
  const started = clientPhaseStart(operation);
  endClientPhase(operation, "mergeNormalizeMs", started);
  finishClientOperation(operation, "react_layout_commit");
  finishClientOperation(operation, "error");
  assert.equal(lines.length, 1);
  assert.equal(JSON.stringify(lines).includes("private-sentinel"), false);
  assert.deepEqual(Object.keys(lines[0][1] as object).sort(), [
    "operation", "boundary", "threadId", "requestId", "elapsedMs", "mergeNormalizeMs",
    "projectionMs", "turnCount", "turnItemCount", "cellCount",
  ].sort());
  t.mock.method(console, "info", () => { throw new Error("sink unavailable"); });
  assert.doesNotThrow(() => finishClientOperation(beginClientOperation("switch", "t", null, true), "unmounted"));
});
