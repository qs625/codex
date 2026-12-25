import test from "node:test";
import assert from "node:assert/strict";

import {
  buildCloudThreadPlaceholder,
  cloudRowAgentPath,
} from "./cloudThreadConversation";
import { getThreadPath } from "./thread";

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
  assert.equal(placeholder.agentPath, null);
});

test("buildCloudThreadPlaceholder carries the control-service instance path as agentPath", () => {
  const placeholder = buildCloudThreadPlaceholder({
    threadId: "cloud-thread-1",
    name: "qs_bot",
    agentPath: "/qs_bot",
    now: 1_700_000_000_000,
  });
  assert.equal(placeholder.agentPath, "/qs_bot");
  // The composer placeholder (and any other getThreadPath caller) now shows
  // the real instance path instead of the `/root` fallback.
  assert.equal(getThreadPath(placeholder), "/qs_bot");
});

test("cloudRowAgentPath accepts only an absolute control-service path", () => {
  assert.equal(cloudRowAgentPath({ path: "/qs_bot" }), "/qs_bot");
  assert.equal(cloudRowAgentPath({ path: "  /owner/child  " }), "/owner/child");
  assert.equal(cloudRowAgentPath({ path: "qs_bot" }), null);
  assert.equal(cloudRowAgentPath({ path: "/" }), null);
  assert.equal(cloudRowAgentPath({ path: "" }), null);
  assert.equal(cloudRowAgentPath({ path: null }), null);
  assert.equal(cloudRowAgentPath(null), null);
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
