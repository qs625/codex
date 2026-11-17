import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import type { Thread } from "../types";
import { acceptAuthoritativeThreadSnapshot, appendAgentDelta } from "./thread";
import { buildConversationState } from "./conversation";
import { filterConversationCellsForDisplay } from "./conversationPresentation";
import { beginClientOperation, clientPhaseStart, endClientPhase, finishClientOperation } from "./clientPerformance";

function fixture(turns: number, items: number): Thread {
  return {
    id: "fixture-thread", sessionId: "fixture-session", forkedFromId: null,
    preview: "", ephemeral: false, modelProvider: "openai", model: "fixture",
    reasoningEffort: null, createdAt: 1, updatedAt: 2,
    lifecycleStatus: { type: "active", activeFlags: [] }, path: null, cwd: "/tmp",
    cliVersion: "fixture", source: "cli", threadSource: null, agentNickname: null,
    agentRole: null, gitInfo: null, name: null, skills: [],
    turns: Array.from({ length: turns }, (_, turn): Thread["turns"][number] => ({
      id: `turn-${turn}`, status: "completed", itemsView: "full", error: null, startedAt: 1, completedAt: 2,
      durationMs: 1000, items: Array.from({ length: items }, (_, item) => ({
        id: `item-${turn}-${item}`, type: "agentMessage", text: `fixture ${turn} ${item}`,
        phase: null, memoryCitation: null,
      })),
    })),
  };
}

test("snapshot pipeline counts existing turns without changing projection or reuse", (t) => {
  t.mock.method(console, "info", () => {});
  const input = fixture(12, 20);
  const existing = acceptAuthoritativeThreadSnapshot(null, input, new Map());
  const previous = buildConversationState(existing);
  const operation = beginClientOperation("snapshot", input.id, 2, true)!;
  const next = acceptAuthoritativeThreadSnapshot(existing, input, new Map());
  const off = buildConversationState(next, previous);
  const on = buildConversationState(next, previous, operation);
  assert.deepEqual(on, off);
  assert.equal(operation.turnCount, 12);
  assert.equal(operation.turnItemCount, 240);
  buildConversationState(next, previous, operation);
  assert.equal(operation.turnItemCount, 240, "repeat render replaces counts rather than doubling them");
  const delta = appendAgentDelta(next, "turn-11", "item-11-19", " tail");
  assert.deepEqual(buildConversationState(delta, on), buildConversationState(delta, off));
  finishClientOperation(operation, "skipped"); // Pure pipeline fixture has no React commit.
});

// Explicit opt-in: paired timing is reported evidence, not a single noisy CI time limit.
test("paired snapshot and delta baseline", { skip: process.env.CLIENT_PERFORMANCE_BENCH !== "1" }, (t) => {
  let sinkBytes = 0;
  let recordStages = false;
  const mergeStages: number[] = [], projectionStages: number[] = [];
  t.mock.method(console, "info", (...args: unknown[]) => {
    sinkBytes += JSON.stringify(args).length;
    if (recordStages) {
      const summary = args[1] as { mergeNormalizeMs: number; projectionMs: number };
      mergeStages.push(summary.mergeNormalizeMs);
      projectionStages.push(summary.projectionMs);
    }
  });
  const quantile = (values: number[], q: number) => [...values].sort((a, b) => a - b)[Math.floor((values.length - 1) * q)]!;
  for (const [name, turns, items] of [
    ["ordinary_snapshot", 10, 10], ["large_snapshot", 200, 20], ["ordinary_delta", 10, 10],
  ] as const) {
    const input = fixture(turns, items);
    const inputHash = createHash("sha256").update(JSON.stringify(input)).digest("hex");
    const existing = acceptAuthoritativeThreadSnapshot(null, input, new Map());
    const previous = buildConversationState(existing);
    const run = (enabled: boolean) => {
      // Deltas deliberately have no diagnostic operation, even when the switch is on.
      const operation = beginClientOperation("snapshot", input.id, 1, enabled && name !== "ordinary_delta");
      let started = clientPhaseStart(operation);
      const next = name === "ordinary_delta"
        ? appendAgentDelta(existing, `turn-${turns - 1}`, `item-${turns - 1}-${items - 1}`, " tail")
        : acceptAuthoritativeThreadSnapshot(existing, input, new Map());
      endClientPhase(operation, "mergeNormalizeMs", started);
      started = clientPhaseStart(operation);
      const projection = buildConversationState(next, previous, operation);
      const cells = filterConversationCellsForDisplay(projection.cells);
      endClientPhase(operation, "projectionMs", started);
      if (operation) operation.cellCount = cells.length;
      finishClientOperation(operation, "skipped"); // Does not claim to measure a React commit.
      return cells.length;
    };
    for (let warmup = 0; warmup < 12; warmup++) { run(false); run(true); }
    const off: number[] = [], on: number[] = [], ratios: number[] = [];
    for (let pair = 0; pair < 31; pair++) {
      let a = 0, b = 0;
      for (const enabled of pair % 2 ? [true, false] : [false, true]) {
        const started = performance.now();
        let count = 0;
        for (let repeat = 0; repeat < 5; repeat++) count += run(enabled);
        assert.ok(count > 0);
        const ms = (performance.now() - started) / 5;
        (enabled ? on : off).push(ms);
        if (enabled) b = ms; else a = ms;
      }
      ratios.push(b / a);
    }
    // Separate stage sampling does not add array writes inside the paired timings.
    mergeStages.length = 0;
    projectionStages.length = 0;
    recordStages = true;
    for (let sample = 0; sample < 31; sample++) run(true);
    recordStages = false;
    const report = {
      fixture: name, inputHash, pairs: 31, repeats: 5,
      offMedianMs: quantile(off, .5), onMedianMs: quantile(on, .5),
      offP95Ms: quantile(off, .95), onP95Ms: quantile(on, .95),
      pairedMedianRatio: quantile(ratios, .5), pairedP95Ratio: quantile(ratios, .95),
      mergeNormalizeMedianMs: mergeStages.length ? quantile(mergeStages, .5) : null,
      projectionMedianMs: projectionStages.length ? quantile(projectionStages, .5) : null,
      // A repeated-run investigation budget, not a one-run CI failure criterion.
      investigationBudget: "median ratio >1.20 across two runs; paired p95 >1.50",
      sink: "synchronous JSON serialization of fixed summary; excludes DevTools transport/React/browser",
    };
    t.diagnostic(JSON.stringify(report));
  }
  assert.ok(sinkBytes > 0);
});
