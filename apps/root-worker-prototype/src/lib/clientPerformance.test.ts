import test from "node:test";
import assert from "node:assert/strict";
import {
  beginClientOperation, clientPhaseStart, endClientPhase, finishClientOperation,
  endClientReadRpc,
  readClientPerformanceEnabled,
  isCurrentClientRead, isClientOperationCommit,
} from "./clientPerformance";

test("disabled diagnostics do not read the clock or emit", (t) => {
  t.mock.method(performance, "now", () => { throw new Error("clock read while off"); });
  t.mock.method(console, "info", () => { throw new Error("log while off"); });
  assert.equal(beginClientOperation("snapshot", "thread", 1, false), null);
  endClientReadRpc(null, 0);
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
    "projectionMs", "readRpcMs", "turnCount", "turnItemCount", "cellCount",
  ].sort());
  t.mock.method(console, "info", () => { throw new Error("sink unavailable"); });
  assert.doesNotThrow(() => finishClientOperation(beginClientOperation("switch", "t", null, true), "unmounted"));
});

test("read RPC phase is isolated from projection phases and never overwritten", (t) => {
  let clock = 100;
  t.mock.method(performance, "now", () => clock);
  const lines: unknown[][] = [];
  t.mock.method(console, "info", (...args: unknown[]) => lines.push(args));

  // The operation is created before the RPC (the RPC start is a separate mark),
  // so its own start is the earliest possible point.
  const operation = beginClientOperation("snapshot", "thread-id", 7, true)!;
  const rpcStarted = performance.now();
  clock += 42; // RPC round-trip, including backend work.
  endClientReadRpc(operation, rpcStarted);
  assert.equal(operation.readRpcMs, 42);
  // `started` is re-anchored to the RPC completion, so local phases and
  // `elapsedMs` exclude the round-trip.
  assert.equal(operation.started, clock);

  // Local phases measured after the RPC must not touch readRpcMs.
  let phaseStart = clientPhaseStart(operation);
  clock += 3;
  endClientPhase(operation, "mergeNormalizeMs", phaseStart);
  phaseStart = clientPhaseStart(operation);
  clock += 5;
  endClientPhase(operation, "projectionMs", phaseStart);
  assert.equal(operation.readRpcMs, 42);
  assert.equal(operation.mergeNormalizeMs, 3);
  assert.equal(operation.projectionMs, 5);

  // A late second call (e.g. the error path) must not overwrite or double count.
  clock += 1000;
  endClientReadRpc(operation, rpcStarted);
  assert.equal(operation.readRpcMs, 42);
  assert.equal(operation.started, 142);

  finishClientOperation(operation, "react_layout_commit");
  const summary = lines[0][1] as { elapsedMs: number; readRpcMs: number };
  // elapsedMs measures only local processing after the RPC (started re-anchored
  // to clock 142, finished at 1150), while readRpcMs reports the round-trip
  // separately. Including the RPC would have made this 1050.
  assert.equal(summary.readRpcMs, 42);
  assert.equal(summary.elapsedMs, 1150 - 142);
});

import { createOutputSummary } from "./clientPerformance";

const id = { threadId: "thread", turnId: "turn", itemId: "item" };
test("one summary counts all ingress and shares coalesced checkpoints", () => {
  let ms = 0;
  const rows: any[] = [];
  const sample = createOutputSummary(() => ms, (row) => rows.push(row), () => {});
  const start = sample.start(id)!;
  for (let i = 0; i < 300; i++) {
    ms++;
    sample.ingress(id, 4);
  }
  const applied = { ...start, revision: 300, count: 300, length: 1200 };
  sample.observe(applied, 1200);
  ms++;
  sample.complete(id, 1200);
  sample.observe({ ...applied, terminal: true });
  assert.equal(sample.start(id), null);
  assert.equal(rows.length, 1);
  assert.equal(rows[0].sourceComplete, true);
  assert.equal(rows[0].ingressCount, 300);
  assert.deepEqual(rows[0].finalLayout, [1200, 300]);
  assert.deepEqual(rows[0].checkpoints.slice(0, 3), [
    [[256, 64], [1200, 300]], [[512, 128], [1200, 300]], [[1024, 256], [1200, 300]],
  ]);
});

test("same-length reconciliation cannot use the old revision", () => {
  const rows: any[] = [];
  const sample = createOutputSummary(() => 0, (row) => rows.push(row), () => {});
  const start = sample.start(id)!;
  sample.ingress(id, 512);
  const applied = { ...start, revision: 1, count: 1, length: 512 };
  sample.observe(applied, 512);
  sample.complete(id, 512);
  const terminal = { ...applied, revision: 2, terminal: true, reconciled: true };
  sample.observe(terminal);
  assert.equal(rows.length, 0);
  sample.observe(terminal, 512);
  assert.equal(rows[0].sourceComplete, false);
  assert.equal(rows[0].finalCommitObserved, true);
});

test("interruption and delayed deadlines never make a missing layout pass", () => {
  for (const scenario of ["selection", "disconnect", "completion", "layout"]) {
    let ms = 0;
    const rows: any[] = [], timers: (() => void)[] = [];
    const sample = createOutputSummary(() => ms, (row) => rows.push(row), (fn) => timers.push(fn));
    const start = sample.start(id)!;
    if (scenario === "selection") sample.selection("other");
    if (scenario === "disconnect") sample.invalidate();
    if (scenario === "completion") { ms = 600001; timers[0]!(); }
    if (scenario === "layout") {
      sample.ingress(id, 5);
      sample.complete(id, 5);
      const terminal = { ...start, count: 1, length: 5, revision: 1, terminal: true };
      sample.observe(terminal);
      ms = 5001;
      sample.observe(terminal, 5);
    }
    assert.equal(rows.length, 1);
    assert.equal(rows[0].finalCommitObserved, false);
    assert.equal(rows[0].sourceComplete, scenario === "layout");
  }
});
