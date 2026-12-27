const assert = require("node:assert/strict");
const test = require("node:test");

const {
  createAcpEventProjector,
  normalizeStopReason,
  normalizeToolStatus,
} = require("./acpEvents.cjs");

function makeProjector(overrides = {}) {
  const notifications = [];
  const projector = createAcpEventProjector({
    threadId: "acp-thread-1",
    providerId: "codex-acp",
    cwd: "/tmp/project",
    now: () => 1_700_000_000_000,
    emit: (notification) => notifications.push(notification),
    ...overrides,
  });
  return { projector, notifications };
}

function update(projector, sessionUpdate, extra = {}) {
  projector.handleUpdate({
    sessionId: "session-1",
    update: { sessionUpdate, ...extra },
  });
}

test("normalizeStopReason and normalizeToolStatus map ACP values", () => {
  assert.equal(normalizeStopReason("cancelled"), "interrupted");
  assert.equal(normalizeStopReason("canceled"), "interrupted");
  assert.equal(normalizeStopReason("error"), "failed");
  assert.equal(normalizeStopReason("end_turn"), "completed");
  assert.equal(normalizeToolStatus("in_progress"), "inProgress");
  assert.equal(normalizeToolStatus("success"), "completed");
  assert.equal(normalizeToolStatus("error"), "failed");
});

test("agent message chunks project into turn items and deltas", () => {
  const { projector, notifications } = makeProjector();
  projector.beginPrompt({ userText: "hello" });
  update(projector, "agent_message_chunk", {
    messageId: "msg-1",
    content: { type: "text", text: "Hel" },
  });
  update(projector, "agent_message_chunk", {
    messageId: "msg-1",
    content: { type: "text", text: "lo" },
  });
  const turn = projector.currentTurn;
  const message = turn.items.find((item) => item.id === "msg-1");
  assert.equal(message.type, "agentMessage");
  assert.equal(message.text, "Hello");
  assert.equal(message.startedAtMs, 1_700_000_000_000);

  const userItem = turn.items.find((item) => item.type === "userMessage");
  assert.equal(userItem.content[0].text, "hello");

  const delta = notifications.find(
    (notification) => notification.method === "item/agentMessage/delta",
  );
  assert.equal(delta.params.delta, "Hel");

  const completed = projector.endPrompt({ stopReason: "end_turn" });
  assert.equal(completed.status, "completed");
  assert.equal(completed.items.length, 2);
  assert.equal(completed.items.find((item) => item.type === "agentMessage").text, "Hello");
  assert.equal(projector.turnsSnapshot().length, 1);
});

test("thread and turn timestamps use Unix seconds while items use milliseconds", () => {
  const { projector } = makeProjector();
  projector.beginPrompt({ userText: "time check" });
  update(projector, "agent_message_chunk", {
    messageId: "msg-time",
    content: { type: "text", text: "ok" },
  });
  const completed = projector.endPrompt({ stopReason: "end_turn" });
  const thread = projector.threadSnapshot();
  assert.equal(thread.createdAt, 1_700_000_000);
  assert.equal(thread.updatedAt, 1_700_000_000);
  assert.equal(completed.startedAt, 1_700_000_000);
  assert.equal(completed.completedAt, 1_700_000_000);
  assert.equal(completed.durationMs, 0);
  const item = completed.items.find((entry) => entry.id === "msg-time");
  assert.equal(item.startedAtMs, 1_700_000_000_000);
  assert.equal(item.completedAtMs, 1_700_000_000_000);
});

test("live user_message_chunk echoes are deduped against the prompt user item", () => {
  const { projector } = makeProjector();
  projector.beginPrompt({ userText: "hello world" });
  update(projector, "user_message_chunk", {
    messageId: "echo-1",
    content: { type: "text", text: "hello world" },
  });
  const userItems = projector.currentTurn.items.filter(
    (item) => item.type === "userMessage",
  );
  assert.equal(userItems.length, 1);
  assert.equal(userItems[0].content[0].text, "hello world");
});

test("prompt lifecycle reports running and session_info_update preserves active flags", () => {
  const { projector, notifications } = makeProjector();
  projector.beginPrompt({ userText: "hello" });
  const initial = notifications.find(
    (notification) => notification.method === "thread/status/changed",
  );
  assert.deepEqual(initial.params.lifecycleStatus, {
    type: "active",
    activeFlags: ["running"],
  });

  update(projector, "session_info_update", {
    _meta: {
      codex: {
        threadStatus: {
          type: "active",
          activeFlags: ["running", "waitingOnApproval"],
        },
      },
    },
  });
  assert.deepEqual(projector.lifecycleStatus, {
    type: "active",
    activeFlags: ["running", "waitingOnApproval"],
  });

  update(projector, "session_info_update", {
    _meta: {
      codex: {
        threadStatus: {
          type: "active",
          activeFlags: ["running", "unknownFlag"],
        },
      },
    },
  });
  assert.deepEqual(projector.lifecycleStatus, {
    type: "active",
    activeFlags: ["running"],
  });

  update(projector, "session_info_update", {
    _meta: {
      codex: {
        threadStatus: { type: "waiting", reason: "approval" },
      },
    },
  });
  assert.deepEqual(projector.lifecycleStatus, {
    type: "active",
    activeFlags: ["waitingOnApproval"],
  });
});

test("session_info_update maps terminal and legacy lifecycle statuses", () => {
  const { projector, notifications } = makeProjector();
  projector.beginPrompt({ userText: "hello" });

  update(projector, "session_info_update", {
    _meta: {
      codex: {
        threadStatus: {
          type: "final",
          result: { type: "completed", lastAgentMessage: "done" },
        },
      },
    },
  });
  assert.deepEqual(projector.lifecycleStatus, {
    type: "final",
    result: { type: "completed", lastAgentMessage: "done" },
  });

  update(projector, "session_info_update", {
    _meta: {
      codex: { threadStatus: { type: "systemError", message: "boom" } },
    },
  });
  assert.deepEqual(projector.lifecycleStatus, {
    type: "systemError",
    message: "boom",
  });

  update(projector, "session_info_update", {
    _meta: { codex: { threadStatus: { type: "idle" } } },
  });
  assert.deepEqual(projector.lifecycleStatus, {
    type: "final",
    result: { type: "completed" },
  });

  const statusCount = notifications.filter(
    (notification) => notification.method === "thread/status/changed",
  ).length;
  update(projector, "session_info_update", {
    _meta: { codex: { threadStatus: { type: "futureStatus" } } },
  });
  assert.equal(
    notifications.filter(
      (notification) => notification.method === "thread/status/changed",
    ).length,
    statusCount,
    "unknown status shapes must not re-emit a stale lifecycle status",
  );
});

test("tool calls project into mcpToolCall, commandExecution and dynamicToolCall", () => {
  const { projector, notifications } = makeProjector();
  projector.beginPrompt({ userText: "run tools" });
  update(projector, "tool_call", {
    toolCallId: "mcp-1",
    kind: "other",
    title: "morpheus_browser: echo",
    status: "in_progress",
    rawInput: { server: "morpheus_browser", tool: "echo", arguments: { text: "x" } },
    _meta: { is_mcp_tool_call: true },
  });
  update(projector, "tool_call_update", {
    toolCallId: "mcp-1",
    status: "completed",
    rawOutput: { echoed: "x" },
  });
  update(projector, "tool_call", {
    toolCallId: "cmd-1",
    kind: "execute",
    title: "ls",
    status: "in_progress",
    rawInput: { command: "ls -la" },
  });
  update(projector, "tool_call_update", {
    toolCallId: "cmd-1",
    status: "completed",
    content: [{ type: "content", content: { type: "text", text: "file.txt" } }],
  });
  update(projector, "tool_call", {
    toolCallId: "dyn-1",
    kind: "read",
    title: "read file",
    status: "failed",
  });
  const items = projector.currentTurn.items;
  const mcp = items.find((item) => item.id === "mcp-1");
  assert.equal(mcp.type, "mcpToolCall");
  assert.equal(mcp.server, "morpheus_browser");
  assert.equal(mcp.tool, "echo");
  assert.equal(mcp.status, "completed");
  assert.deepEqual(mcp.result, { echoed: "x" });
  const command = items.find((item) => item.id === "cmd-1");
  assert.equal(command.type, "commandExecution");
  assert.equal(command.command, "ls -la");
  assert.equal(command.status, "completed");
  assert.equal(command.aggregatedOutput, "file.txt");
  assert.equal(command.exitCode, 0);
  const dynamic = items.find((item) => item.id === "dyn-1");
  assert.equal(dynamic.type, "dynamicToolCall");
  assert.equal(dynamic.status, "failed");
  assert.equal(dynamic.success, false);

  assert.ok(
    notifications.some((notification) => notification.method === "item/started"),
  );
  assert.ok(
    notifications.some((notification) => notification.method === "item/completed"),
  );
});

test("plan, reasoning, usage, mode and session_info updates project", () => {
  const { projector, notifications } = makeProjector();
  projector.beginPrompt({ userText: "think" });
  update(projector, "agent_thought_chunk", {
    messageId: "thought-1",
    content: { type: "text", text: "considering" },
  });
  update(projector, "plan", {
    entries: [
      { content: "Step one", status: "completed" },
      { content: "Step two", status: "in_progress" },
    ],
  });
  update(projector, "usage_update", {
    used: 120,
    size: 2000,
    _meta: { _claude: { model: "claude-x" } },
  });
  update(projector, "current_mode_update", { currentModeId: "plan" });
  update(projector, "session_info_update", { title: "Named thread" });

  const items = projector.currentTurn.items;
  const reasoning = items.find((item) => item.type === "reasoning");
  assert.deepEqual(reasoning.content, ["considering"]);
  const plan = items.find((item) => item.type === "plan");
  assert.match(plan.text, /Step one \[completed\]/);
  assert.match(plan.text, /Step two \[in_progress\]/);
  assert.equal(projector.modeId, "plan");
  assert.equal(projector.title, "Named thread");
  assert.equal(projector.usage.used, 120);
  assert.ok(
    notifications.some(
      (notification) => notification.method === "thread/tokenUsage/updated",
    ),
  );
  assert.ok(
    notifications.some(
      (notification) =>
        notification.method === "thread/name/updated" &&
        notification.params.threadName === "Named thread",
    ),
  );
});

test("usage updates emit the complete renderer context usage shape", () => {
  const { projector, notifications } = makeProjector();
  projector.beginPrompt({ userText: "check usage" });
  update(projector, "usage_update", {
    used: 120,
    size: 2000,
    _meta: { _claude: { model: "claude-x" } },
  });

  const contextUpdate = notifications.find(
    (notification) => notification.method === "thread/contextUsage/updated",
  );
  assert.ok(contextUpdate);
  assert.deepEqual(contextUpdate.params.tokenUsage, {
    total: {
      totalTokens: 120,
      inputTokens: 120,
      cachedInputTokens: 0,
      outputTokens: 0,
      reasoningOutputTokens: 0,
    },
    last: {
      totalTokens: 120,
      inputTokens: 120,
      cachedInputTokens: 0,
      outputTokens: 0,
      reasoningOutputTokens: 0,
    },
    modelContextWindow: 2000,
  });
  assert.deepEqual(contextUpdate.params.contextUsage, {
    totalBytes: 0,
    budgetUsedPercent: 6,
    categories: {
      compact: 0,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 0,
      toolCalls: 0,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
    loadedSkills: {
      loadedCount: 0,
      totalCount: null,
      skills: [],
    },
  });
});

test("usage updates clamp percent to 0..100 and ignore invalid sizes", () => {
  const { projector, notifications } = makeProjector();
  update(projector, "usage_update", { used: 250, size: 100 });
  let updates = notifications.filter(
    (notification) => notification.method === "thread/contextUsage/updated",
  );
  assert.equal(updates.length, 1);
  assert.equal(updates[0].params.contextUsage.budgetUsedPercent, 100);

  update(projector, "usage_update", { used: -50, size: 100 });
  updates = notifications.filter(
    (notification) => notification.method === "thread/contextUsage/updated",
  );
  assert.equal(updates.length, 2);
  assert.equal(updates[1].params.contextUsage.budgetUsedPercent, 0);
  assert.equal(updates[1].params.tokenUsage.last.totalTokens, 0);

  update(projector, "usage_update", { used: 10, size: 0 });
  update(projector, "usage_update", { used: 10, size: Number.NaN });
  assert.equal(
    notifications.filter(
      (notification) => notification.method === "thread/contextUsage/updated",
    ).length,
    2,
  );
});

test("config_option_update stores adapter config options and exposes model/effort", () => {
  const { projector } = makeProjector();
  assert.deepEqual(projector.configOptions, []);
  update(projector, "config_option_update", {
    configOptions: [
      {
        id: "model",
        category: "model",
        type: "select",
        currentValue: "gpt-6.3-astra",
        options: [
          { value: "gpt-6.3-astra", name: "6.3 Astra" },
          { value: "gpt-5.6-luna", name: "5.6 Luna" },
        ],
      },
      {
        id: "reasoning_effort",
        category: "thought_level",
        type: "select",
        currentValue: "low",
        options: [{ value: "low", name: "Low" }],
      },
    ],
  });
  assert.equal(projector.configOptions.length, 2);
  assert.equal(projector.configOptions[0].currentValue, "gpt-6.3-astra");
  assert.equal(projector.configOptions[1].category, "thought_level");
  // A later update replaces the whole list (the adapter sends the full set).
  update(projector, "config_option_update", {
    configOptions: [
      {
        id: "model",
        category: "model",
        type: "select",
        currentValue: "gpt-5.6-luna",
        options: [{ value: "gpt-5.6-luna", name: "5.6 Luna" }],
      },
    ],
  });
  assert.equal(projector.configOptions.length, 1);
  assert.equal(projector.configOptions[0].currentValue, "gpt-5.6-luna");
  // A non-array payload must not wipe the current catalog.
  update(projector, "config_option_update", { configOptions: null });
  assert.equal(projector.configOptions.length, 1);
});

test("session/load replay dedupes existing turns and appends replayed items once", () => {
  const { projector } = makeProjector();
  projector.setExistingTurns([
    {
      id: "acp-turn-1",
      items: [
        {
          type: "userMessage",
          id: "replay-user-1",
          content: [{ type: "text", text: "earlier question" }],
        },
        {
          type: "agentMessage",
          id: "replay-agent-1",
          text: "earlier answer",
        },
      ],
    },
  ]);
  projector.beginReplay({ mode: "load" });
  update(projector, "user_message_chunk", {
    messageId: "replay-user-1",
    content: { type: "text", text: "earlier question" },
  });
  update(projector, "agent_message_chunk", {
    messageId: "replay-agent-1",
    content: { type: "text", text: "earlier answer" },
  });
  projector.endReplay({ finalize: false });
  assert.equal(projector.turnsSnapshot().length, 1);
  assert.equal(projector.turnsSnapshot()[0].items.length, 2);
});

test("session/load replay dedupes user text whose cached id differs from the adapter message id", () => {
  const { projector } = makeProjector();
  projector.setExistingTurns([
    {
      id: "acp-turn-1",
      items: [
        {
          type: "userMessage",
          id: "acp-user-client-generated",
          content: [{ type: "text", text: "earlier question" }],
        },
      ],
    },
  ]);
  projector.beginReplay({ mode: "load" });
  update(projector, "user_message_chunk", {
    messageId: "adapter-user-id",
    content: { type: "text", text: "earlier " },
  });
  update(projector, "user_message_chunk", {
    messageId: "adapter-user-id",
    content: { type: "text", text: "question" },
  });
  projector.endReplay({ finalize: false });
  const turns = projector.turnsSnapshot();
  assert.equal(turns.length, 1);
  assert.equal(turns[0].items.length, 1, "replayed user text must not duplicate the cached message");
});

test("session/load replay keeps a new user message that only shares a prefix with a cached one", () => {
  const { projector } = makeProjector();
  projector.setExistingTurns([
    {
      id: "acp-turn-1",
      items: [
        {
          type: "userMessage",
          id: "acp-user-client-generated",
          content: [{ type: "text", text: "earlier question" }],
        },
      ],
    },
  ]);
  projector.beginReplay({ mode: "load" });
  update(projector, "user_message_chunk", {
    messageId: "adapter-user-2",
    content: { type: "text", text: "earlier question " },
  });
  update(projector, "user_message_chunk", {
    messageId: "adapter-user-2",
    content: { type: "text", text: "and a follow-up" },
  });
  projector.endReplay({ finalize: false });
  const turns = projector.turnsSnapshot();
  const userItems = turns.flatMap((turn) =>
    turn.items.filter((item) => item.type === "userMessage"),
  );
  assert.equal(userItems.length, 2, "distinct replayed user text must be preserved");
});

test("interrupt stop reason maps to interrupted and failed prompts to failed", () => {
  const { projector } = makeProjector();
  projector.beginPrompt({ userText: "cancel me" });
  const cancelled = projector.endPrompt({ stopReason: "cancelled" });
  assert.equal(cancelled.status, "interrupted");
  assert.deepEqual(projector.lifecycleStatus, {
    type: "final",
    result: { type: "interrupted" },
  });

  projector.beginPrompt({ userText: "fail me" });
  const failed = projector.endPrompt({
    stopReason: "error",
    error: new Error("boom"),
  });
  assert.equal(failed.status, "failed");
  assert.equal(failed.error.message, "boom");
  assert.equal(projector.lifecycleStatus.type, "systemError");
});

test("explicit lifecycle status survives later session updates", () => {
  const { projector } = makeProjector();
  assert.equal(projector.lifecycleStatus.type, "initializing");
  projector.lifecycleStatus = { type: "final", result: { type: "completed" } };
  update(projector, "usage_update", { used: 10, size: 100 });
  assert.deepEqual(projector.lifecycleStatus, {
    type: "final",
    result: { type: "completed" },
  });
});

test("top-level auth status notifications project unauthenticated states", () => {
  const { projector, notifications } = makeProjector();
  projector.lifecycleStatus = { type: "final", result: { type: "completed" } };

  projector.handleNotification("auth/status_update", {
    state: "unauthenticated",
  });
  assert.deepEqual(projector.lifecycleStatus, {
    type: "systemError",
    message: "Authentication required",
  });
  assert.ok(
    notifications.some(
      (notification) =>
        notification.method === "thread/status/changed" &&
        notification.params.lifecycleStatus.type === "systemError",
    ),
  );

  projector.handleNotification("_auth/status_update", {
    authStatus: { kind: "none", label: "Not logged in" },
  });
  assert.deepEqual(projector.lifecycleStatus, {
    type: "systemError",
    message: "Authentication required",
  });

  projector.lifecycleStatus = { type: "final", result: { type: "completed" } };
  projector.handleNotification("auth/status_update", {
    state: "authenticated",
    accounts: [{ label: "ChatGPT Pro", active: true }],
  });
  projector.handleNotification("_auth/status_update", {
    authStatus: { kind: "account", label: "Claude subscription" },
  });
  assert.deepEqual(projector.lifecycleStatus, {
    type: "final",
    result: { type: "completed" },
  });
});

test("session/load replay keeps tool updates for tools first seen during replay", () => {
  const { projector, notifications } = makeProjector();
  projector.beginReplay({ mode: "load" });
  update(projector, "tool_call", {
    toolCallId: "new-tool-1",
    kind: "execute",
    title: "ls",
    status: "in_progress",
    rawInput: { command: "ls -la" },
  });
  update(projector, "tool_call_update", {
    toolCallId: "new-tool-1",
    status: "completed",
    content: [{ type: "content", content: { type: "text", text: "file.txt" } }],
  });
  projector.endReplay({ finalize: false });
  const items = projector
    .turnsSnapshot()
    .flatMap((turn) => turn.items)
    .filter((item) => item.id === "new-tool-1");
  assert.equal(items.length, 1, "the replayed-new tool must appear exactly once");
  assert.equal(items[0].status, "completed");
  assert.equal(items[0].aggregatedOutput, "file.txt");
  assert.equal(items[0].exitCode, 0);
  assert.equal(
    notifications.some(
      (notification) =>
        notification.method === "item/completed" &&
        notification.params?.item?.id === "new-tool-1",
    ),
    true,
    "the tool completion must be emitted",
  );
});

test("session/load replay still skips tools that already exist in the cached history", () => {
  const { projector } = makeProjector();
  projector.setExistingTurns([
    {
      id: "acp-turn-1",
      items: [
        {
          type: "commandExecution",
          id: "old-tool-1",
          command: "echo hi",
          status: "completed",
          aggregatedOutput: "hi",
        },
      ],
    },
  ]);
  projector.beginReplay({ mode: "load" });
  update(projector, "tool_call", {
    toolCallId: "old-tool-1",
    kind: "execute",
    title: "echo hi",
    status: "in_progress",
    rawInput: { command: "echo hi" },
  });
  update(projector, "tool_call_update", {
    toolCallId: "old-tool-1",
    status: "completed",
    content: [{ type: "content", content: { type: "text", text: "hi" } }],
  });
  projector.endReplay({ finalize: false });
  const items = projector
    .turnsSnapshot()
    .flatMap((turn) => turn.items)
    .filter((item) => item.id === "old-tool-1");
  assert.equal(items.length, 1, "existing cached tool must not be duplicated");
  assert.equal(items[0].status, "completed");
  assert.equal(items[0].aggregatedOutput, "hi");
});
