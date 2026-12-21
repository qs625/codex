import test from "node:test";
import assert from "node:assert/strict";

import {
  buildCloudThreadPlaceholder,
  extractThreadFromReadPayload,
  isCloudThread,
} from "./cloudThreadConversation";
import { projectCloudAgentConversation } from "./cloudAgentConversation";

function rawThread(overrides: Record<string, unknown> = {}) {
  return {
    id: "cloud-thread-1",
    sessionId: "session-1",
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
    cwd: "",
    cliVersion: "test",
    source: { custom: "cloud" },
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: "客服助手",
    skills: [],
    turns: [],
    ...overrides,
  };
}

test("extractThreadFromReadPayload accepts bare, wrapped and bundled thread responses", () => {
  const thread = rawThread();
  assert.equal(extractThreadFromReadPayload(thread)?.id, "cloud-thread-1");
  assert.equal(extractThreadFromReadPayload({ thread })?.id, "cloud-thread-1");
  assert.equal(
    extractThreadFromReadPayload({
      thread,
      effectiveInitContext: { id: "ctx", effectiveFromTurnId: "turn-1" },
      runtimeRestartHistory: [{ eventType: "runtimeRestarted" }],
    })?.id,
    "cloud-thread-1",
  );
  assert.equal(
    extractThreadFromReadPayload({ data: { thread } })?.id,
    "cloud-thread-1",
  );
  assert.equal(extractThreadFromReadPayload(null), null);
  assert.equal(extractThreadFromReadPayload({}), null);
  assert.equal(extractThreadFromReadPayload("nope"), null);
});

test("projectCloudAgentConversation tolerates multi-key read responses", () => {
  const thread = rawThread({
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
            content: [{ type: "text", text: "你好" }],
          },
        ],
      },
    ],
  });
  const cells = projectCloudAgentConversation({
    thread,
    effectiveInitContext: { id: "ctx", effectiveFromTurnId: "turn-1" },
    runtimeRestartHistory: [{ eventType: "runtimeRestarted" }],
  });
  assert.ok(cells.length > 0);
  // Wrapped and bare shapes project the same cells.
  assert.equal(
    projectCloudAgentConversation({ thread }).length,
    cells.length,
  );
  assert.equal(projectCloudAgentConversation(thread).length, cells.length);
});

test("buildCloudThreadPlaceholder registers identity without fabricating turns", () => {
  const placeholder = buildCloudThreadPlaceholder({
    threadId: "cloud-thread-1",
    name: "客服助手",
    now: 1_700_000_000_000,
  });
  assert.equal(placeholder.id, "cloud-thread-1");
  assert.equal(placeholder.threadId, "cloud-thread-1");
  assert.equal(placeholder.name, "客服助手");
  assert.deepEqual(placeholder.turns, []);
  assert.equal(placeholder.cwd, "");
  assert.equal(isCloudThread(placeholder), true);
  assert.equal(isCloudThread({ id: "cloud-thread-1", source: "cli" }, new Set(["cloud-thread-1"])), true);
  assert.equal(isCloudThread({ id: "local-1", source: "cli" }), false);
});

test("a cloud thread still renders through the shared conversation projection and is hidden from the local tree", async () => {
  const { buildConversationState } = await import("./conversation");
  const { filterConversationCellsForDisplay } = await import(
    "./conversationPresentation"
  );
  const { buildLocalAgentSidebar } = await import("./thread");
  const { excludeCloudThreads } = await import("./cloudThreadConnection");

  const cloudThread = rawThread({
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
            content: [{ type: "text", text: "你好" }],
          },
        ],
      },
    ],
  });
  const state = buildConversationState(cloudThread as never);
  const cells = filterConversationCellsForDisplay(state.cells);
  assert.ok(cells.length > 0);

  const localThread = rawThread({
    id: "local-1",
    sessionId: "session-local",
    source: "cli",
    name: "本地助手",
    cwd: "/work/project",
  });
  const threads = [localThread, cloudThread];
  const cloudIds = new Set(["cloud-thread-1"]);
  // The unified threads array keeps the cloud thread...
  assert.equal(threads.length, 2);
  // ...but the local tree only receives the filtered copy.
  const sidebar = buildLocalAgentSidebar(excludeCloudThreads(threads, cloudIds) as never);
  const treeIds = sidebar.roots.flatMap((node) => [node.threadId]);
  assert.deepEqual(treeIds, ["local-1"]);
  assert.ok(!treeIds.includes("cloud-thread-1"));
});
