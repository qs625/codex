import test from "node:test";
import assert from "node:assert/strict";

import {
  CONSOLE_LOAD_ERROR_FALLBACK,
  loadStateFromThreadResult,
} from "./consoleConversationLoad";

function threadWithUserMessage(text: string) {
  return {
    id: "thread-fixture",
    sessionId: "session-fixture",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    path: null,
    cwd: "/fixture",
    cliVersion: "fixture",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [
      {
        id: "turn-1",
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1000,
        items: [
          {
            type: "userMessage",
            id: "user-1",
            content: [{ type: "text", text }],
          },
        ],
      },
    ],
  };
}

test("ok envelope with a thread projects to ready cells", () => {
  const state = loadStateFromThreadResult({
    ok: true,
    data: threadWithUserMessage("hello from the raw endpoint"),
  });
  assert.equal(state.status, "ready");
  if (state.status !== "ready") return;
  assert.ok(state.cells.length > 0);
});

test("ok envelope with a thread that has no renderable cells is empty", () => {
  const emptyThread = { ...threadWithUserMessage(""), turns: [] };
  const state = loadStateFromThreadResult({ ok: true, data: emptyThread });
  assert.deepEqual(state, { status: "empty" });
});

test("error envelope surfaces its message", () => {
  const state = loadStateFromThreadResult({
    ok: false,
    error: { code: "thread_not_found", message: "Instance not found." },
  });
  assert.deepEqual(state, { status: "error", message: "Instance not found." });
});

test("error envelope without a message falls back to a non-empty message", () => {
  for (const error of [
    { code: "thread_not_found" },
    { code: "", message: "   " },
    {},
  ]) {
    const state = loadStateFromThreadResult({ ok: false, error });
    assert.equal(state.status, "error");
    if (state.status !== "error") return;
    assert.ok(state.message.length > 0, "error state must never be blank");
    assert.ok(state.message.startsWith(CONSOLE_LOAD_ERROR_FALLBACK));
  }
});

test("a bare thread payload is still projected (tolerant of a missing envelope)", () => {
  const state = loadStateFromThreadResult(threadWithUserMessage("bare payload"));
  assert.equal(state.status, "ready");
});

test("a malformed payload becomes a non-empty error, not a throw", () => {
  for (const payload of [null, undefined, 42, "not a thread", { ok: true, data: null }]) {
    const state = loadStateFromThreadResult(payload);
    assert.equal(state.status, "error");
    if (state.status !== "error") return;
    assert.ok(state.message.length > 0);
  }
});
