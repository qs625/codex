import test from "node:test";
import assert from "node:assert/strict";

import {
  deriveRelatedThreadContext,
  RELATED_THREAD_ACTIVITY_TEXT_LIMIT,
  relatedThreadLifecycleLabel,
} from "./relatedThreadContext";
import type { Thread, ThreadItem, ThreadLifecycleStatus, Turn } from "../types";

function makeTurn(id: string, items: ThreadItem[]): Turn {
  return {
    id,
    items,
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: null,
    completedAt: null,
    durationMs: null,
  };
}

function makeThread(turns: Turn[]): Thread {
  return {
    id: "thread-1",
    threadId: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: "medium",
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
    path: "/self",
    cwd: "/tmp",
    cliVersion: "test",
    source: "appServer",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: "Browser annotations",
    skills: [],
    turns,
  };
}

test("projects only one bounded recent activity line", () => {
  const context = deriveRelatedThreadContext(
    makeThread([
      makeTurn("turn-1", [
        {
          type: "userMessage",
          id: "user-1",
          content: [{ type: "text", text: "older" }],
        },
        {
          type: "agentMessage",
          id: "agent-1",
          text: `latest ${"x".repeat(RELATED_THREAD_ACTIVITY_TEXT_LIMIT)}`,
          phase: null,
          memoryCitation: null,
        },
      ]),
    ]),
  );

  assert.equal(context.threadId, "thread-1");
  assert.equal(context.title, "/self");
  assert.equal(context.lifecycleLabel, "Running");
  assert.match(context.recentActivity ?? "", /^Agent: latest /);
  assert.ok(
    (context.recentActivity?.length ?? 0) <=
      RELATED_THREAD_ACTIVITY_TEXT_LIMIT + "Agent: ".length,
  );
  assert.match(context.recentActivity ?? "", /…$/);
});

test("maps blocked lifecycle labels without exposing transcript", () => {
  assert.equal(
    relatedThreadLifecycleLabel({
      type: "active",
      activeFlags: ["waitingOnApproval"],
    }),
    "Waiting for approval",
  );
  assert.equal(
    relatedThreadLifecycleLabel({
      type: "final",
      result: { type: "errored", message: "boom" },
    }),
    "Failed",
  );
});

test("related thread labels cover every final lifecycle result", () => {
  const cases: Array<{
    result: Extract<ThreadLifecycleStatus, { type: "final" }>["result"];
    label: string;
  }> = [
    { result: { type: "completed" }, label: "Completed" },
    { result: { type: "errored", message: "private error" }, label: "Failed" },
    { result: { type: "interrupted" }, label: "Interrupted" },
    { result: { type: "runtimeRestartInterrupted" }, label: "Interrupted" },
    { result: { type: "shutdown" }, label: "Shut down" },
  ];
  for (const { result, label } of cases) {
    const thread = makeThread([]);
    thread.lifecycleStatus = { type: "final", result };
    assert.equal(deriveRelatedThreadContext(thread).lifecycleLabel, label);
  }
});
