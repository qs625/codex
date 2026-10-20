import test from "node:test";
import assert from "node:assert/strict";

import {
  appendPendingTerminalDelta,
  clearPendingTerminalReplay,
  createPendingTerminalReplay,
  renderedTerminalReplay,
  shouldReconcileTerminalSnapshot,
  shouldWriteTerminalDelta,
  terminalReplayForMount,
} from "./terminalReplayReconciliation";

const tab = (
  overrides: Partial<{
    id: string;
    lastSequence: number | null;
    replayThroughSequence: number;
    hasSequenceGap: boolean;
  }> = {},
) => ({
  id: "terminal",
  lastSequence: 4,
  replayThroughSequence: 4,
  hasSequenceGap: false,
  ...overrides,
});

test("terminal replay ignores snapshots already covered by streamed deltas", () => {
  const rendered = renderedTerminalReplay(tab());

  assert.equal(shouldReconcileTerminalSnapshot(rendered, tab()), false);
  assert.equal(
    shouldReconcileTerminalSnapshot(
      rendered,
      tab({ lastSequence: 3, replayThroughSequence: 3 }),
    ),
    false,
  );
});

test("terminal replay reconciles a snapshot that proves a missing delta", () => {
  const rendered = renderedTerminalReplay(tab());

  assert.equal(
    shouldReconcileTerminalSnapshot(
      rendered,
      tab({ lastSequence: 6, replayThroughSequence: 6 }),
    ),
    true,
  );
});

test("terminal replay reconciles when a complete snapshot repairs a gap", () => {
  const rendered = renderedTerminalReplay(tab({ hasSequenceGap: true }));

  assert.equal(
    shouldReconcileTerminalSnapshot(rendered, tab({ hasSequenceGap: false })),
    true,
  );
});

test("terminal replay writes each sequenced delta at most once", () => {
  const rendered = renderedTerminalReplay(tab());

  assert.equal(
    shouldWriteTerminalDelta(
      rendered,
      tab({ lastSequence: 5, replayThroughSequence: 4 }),
    ),
    true,
  );
  assert.equal(shouldWriteTerminalDelta(rendered, tab()), false);
  assert.equal(
    shouldWriteTerminalDelta(
      rendered,
      tab({ lastSequence: 3, replayThroughSequence: 3 }),
    ),
    false,
  );
});

test("terminal replay keeps unsequenced deltas live without inventing ordering", () => {
  const rendered = renderedTerminalReplay(
    tab({ lastSequence: null, replayThroughSequence: 0 }),
  );

  assert.equal(
    shouldWriteTerminalDelta(
      rendered,
      tab({ lastSequence: null, replayThroughSequence: 0 }),
    ),
    true,
  );
});

test("terminal mount uses the latest same-tab replay after a delayed runtime import", () => {
  const initial = {
    id: "terminal",
    replayBase64: Buffer.from("before").toString("base64"),
  };
  const latest = {
    id: "terminal",
    replayBase64: Buffer.from("before-after").toString("base64"),
  };

  assert.equal(
    terminalReplayForMount("terminal", initial, latest).replayBase64,
    latest.replayBase64,
  );
  assert.equal(
    terminalReplayForMount("terminal", initial, {
      id: "other",
      replayBase64: "unrelated",
    }),
    initial,
  );
});

test("terminal mount pending replay remains bounded and keeps the newest tail", () => {
  const pending = createPendingTerminalReplay<{ lastSequence: number }>();

  appendPendingTerminalDelta(
    pending,
    "terminal",
    Uint8Array.from([1, 2, 3]),
    { lastSequence: 1 },
    4,
  );
  appendPendingTerminalDelta(
    pending,
    "terminal",
    Uint8Array.from([4, 5, 6]),
    { lastSequence: 2 },
    4,
  );

  assert.equal(pending.totalBytes, 4);
  assert.equal(pending.truncated, true);
  assert.deepEqual(
    Array.from(
      pending.chunks.reduce((all, chunk) => {
        all.push(...chunk.bytes);
        return all;
      }, [] as number[]),
    ),
    [3, 4, 5, 6],
  );
  assert.equal(pending.chunks.at(-1)?.tab.lastSequence, 2);

  clearPendingTerminalReplay(pending, "terminal");
  assert.deepEqual(pending, {
    tabId: null,
    chunks: [],
    totalBytes: 0,
    truncated: false,
  });
});
