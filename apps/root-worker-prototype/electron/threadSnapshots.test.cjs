const test = require("node:test");
const assert = require("node:assert/strict");

const { normalizeThreadSnapshot } = require("./threadSnapshots.cjs");

// The main-process snapshot normalizer is a smaller sibling of the renderer's
// `normalizeThreadSnapshot` in `src/lib/thread.ts`. These tests pin the subset
// the Electron main process actually relies on: id-keyed turn/item merge,
// live-derived completed-agent-turn dedupe, and timestamp-ordered insertion
// for in-flight turns. See the module header for what the renderer copy adds.

function makeThread(turns) {
  return { id: "thread-1", turns };
}

test("normalizeThreadSnapshot returns the same object when nothing changes", () => {
  const thread = makeThread([
    {
      id: "turn-1",
      status: "completed",
      items: [{ id: "i1", type: "userMessage", text: "a" }],
    },
  ]);
  assert.equal(normalizeThreadSnapshot(thread), thread);
});

test("normalizeThreadSnapshot merges duplicate turn ids", () => {
  const normalized = normalizeThreadSnapshot(
    makeThread([
      {
        id: "turn-1",
        status: "running",
        items: [
          { id: "i1", type: "userMessage", text: "a", createdAtMs: 1000 },
          { id: "i2", type: "agentMessage", text: "b", createdAtMs: 5000 },
        ],
      },
      {
        id: "turn-1",
        status: "running",
        items: [{ id: "i2", type: "agentMessage", text: "b more", createdAtMs: 5000 }],
      },
    ]),
  );
  assert.deepEqual(normalized.turns, [
    {
      id: "turn-1",
      status: "running",
      items: [
        { id: "i1", type: "userMessage", text: "a", createdAtMs: 1000 },
        { id: "i2", type: "agentMessage", text: "b more", createdAtMs: 5000 },
      ],
    },
  ]);
});

test("normalizeThreadSnapshot keeps the more complete agent message text", () => {
  const normalized = normalizeThreadSnapshot(
    makeThread([
      {
        id: "turn-1",
        status: "completed",
        items: [{ id: "i1", type: "agentMessage", text: "hello world" }],
      },
      {
        id: "turn-1",
        status: "completed",
        items: [{ id: "i1", type: "agentMessage", text: "hello" }],
      },
    ]),
  );
  assert.equal(normalized.turns[0].items[0].text, "hello world");
});

test("normalizeThreadSnapshot dedupes repeated item ids inside a turn", () => {
  const normalized = normalizeThreadSnapshot(
    makeThread([
      {
        id: "turn-1",
        status: "completed",
        items: [
          { id: "i1", type: "agentMessage", text: "he" },
          { id: "i1", type: "agentMessage", text: "hello" },
        ],
      },
    ]),
  );
  assert.deepEqual(normalized.turns[0].items, [
    { id: "i1", type: "agentMessage", text: "hello" },
  ]);
});

test("normalizeThreadSnapshot drops a duplicate live-derived completed agent turn", () => {
  const normalized = normalizeThreadSnapshot(
    makeThread([
      {
        id: "turn-1",
        status: "completed",
        items: [{ id: "x", type: "agentMessage", text: "hi" }],
      },
      {
        id: "turn-2",
        status: "completed",
        items: [{ id: "x", type: "agentMessage", text: "hi" }],
      },
    ]),
  );
  assert.deepEqual(normalized.turns, [
    {
      id: "turn-2",
      status: "completed",
      items: [{ id: "x", type: "agentMessage", text: "hi" }],
    },
  ]);
});

test("normalizeThreadSnapshot keeps a live-derived turn that also has non-agent items", () => {
  const normalized = normalizeThreadSnapshot(
    makeThread([
      {
        id: "turn-1",
        status: "completed",
        items: [
          { id: "x", type: "agentMessage", text: "hi" },
          { id: "u", type: "userMessage", text: "q" },
        ],
      },
      {
        id: "turn-2",
        status: "completed",
        items: [{ id: "x", type: "agentMessage", text: "hi" }],
      },
    ]),
  );
  assert.deepEqual(normalized.turns, [
    {
      id: "turn-1",
      status: "completed",
      items: [
        { id: "x", type: "agentMessage", text: "hi" },
        { id: "u", type: "userMessage", text: "q" },
      ],
    },
  ]);
});

test("normalizeThreadSnapshot inserts an unmatched existing item by timestamp for in-flight turns", () => {
  const normalized = normalizeThreadSnapshot(
    makeThread([
      {
        id: "turn-1",
        status: "running",
        items: [{ id: "i1", type: "userMessage", text: "a", createdAtMs: 1000 }],
      },
      {
        id: "turn-1",
        status: "running",
        items: [
          { id: "i2", type: "agentMessage", text: "early", createdAtMs: 500 },
          { id: "i3", type: "agentMessage", text: "late", createdAtMs: 3000 },
        ],
      },
    ]),
  );
  assert.deepEqual(
    normalized.turns[0].items.map((item) => item.id),
    ["i2", "i1", "i3"],
  );
});

test("normalizeThreadSnapshot falls back to appending items without timestamps", () => {
  const normalized = normalizeThreadSnapshot(
    makeThread([
      {
        id: "turn-1",
        status: "running",
        items: [{ id: "i1", type: "userMessage", text: "a" }],
      },
      {
        id: "turn-1",
        status: "running",
        items: [{ id: "i2", type: "agentMessage", text: "no-ts" }],
      },
    ]),
  );
  assert.deepEqual(
    normalized.turns[0].items.map((item) => item.id),
    ["i2", "i1"],
  );
});
