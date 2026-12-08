const test = require("node:test");
const assert = require("node:assert/strict");

const { createClientInputIndex } = require("./clientInputIndex.cjs");

test("indexes mcpInput provenance by thread and input id", () => {
  const index = createClientInputIndex();
  index.rememberThread({
    id: "thread-a",
    turns: [
      {
        items: [
          {
            type: "mcpInput",
            inputId: "om_1",
            source: { kind: "external_app", label: "飞书", ref: "om_1" },
          },
          { type: "agentMessage", text: "ignored" },
        ],
      },
    ],
  });
  assert.deepEqual(index.lookup("thread-a", "om_1"), {
    source: { kind: "external_app", label: "飞书", ref: "om_1" },
    ref: "om_1",
  });
  assert.equal(index.lookup("thread-b", "om_1"), null);
  assert.equal(index.lookup("thread-a", "missing"), null);
});

test("notification items update the index and non-input items are ignored", () => {
  const index = createClientInputIndex();
  index.rememberItem("thread-a", {
    type: "mcpInput",
    inputId: "client-1",
    source: { kind: "client", label: "Morpheus" },
  });
  index.rememberItem("thread-a", { type: "agentMessage", text: "x" });
  index.rememberItem("thread-a", { type: "mcpInput", inputId: "" });
  assert.deepEqual(index.lookup("thread-a", "client-1"), {
    source: { kind: "client", label: "Morpheus" },
    ref: null,
  });
});

test("clearing a thread drops only that thread's inputs", () => {
  const index = createClientInputIndex();
  index.rememberItem("thread-a", {
    type: "mcpInput",
    inputId: "a-1",
    source: { kind: "event", label: "event" },
  });
  index.rememberItem("thread-b", {
    type: "mcpInput",
    inputId: "b-1",
    source: { kind: "event", label: "event" },
  });
  index.clearThread("thread-a");
  assert.equal(index.lookup("thread-a", "a-1"), null);
  assert.ok(index.lookup("thread-b", "b-1"));
});

test("indexes client-authored user messages by their stable item id", () => {
  const index = createClientInputIndex();
  index.rememberItem("thread-a", {
    type: "userMessage",
    id: "user-msg-1",
    content: [{ type: "text", text: "ship it" }],
  });
  assert.deepEqual(index.lookup("thread-a", "user-msg-1"), {
    source: { kind: "client" },
    ref: null,
  });
});

test("excludes goal-context user messages from the client input index", () => {
  const index = createClientInputIndex();
  index.rememberItem("thread-a", {
    type: "userMessage",
    id: "goal-ctx-1",
    content: [
      {
        type: "text",
        text: "<goal_context>\nContinue working.\n</goal_context>",
      },
    ],
  });
  assert.equal(index.lookup("thread-a", "goal-ctx-1"), null);
});
