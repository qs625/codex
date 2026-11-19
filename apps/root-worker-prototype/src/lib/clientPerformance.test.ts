import assert from "node:assert/strict";
import test from "node:test";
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
