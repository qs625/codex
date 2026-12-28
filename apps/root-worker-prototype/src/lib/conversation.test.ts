import test from "node:test";
import assert from "node:assert/strict";
import { localeStore } from "../i18n";

import {
  buildConversationState,
} from "./conversation";
import { buildConversationCells } from "./conversationCompact";
import { foldConversationActivity } from "./conversationActivityFold";
import { filterConversationCellsForDisplay } from "./conversationPresentation";
import { buildConversationSearchResultsAsync } from "./conversationSearch";
import {
  buildConversationVirtualLayout,
  findConversationWindow,
} from "./conversationVirtualization";
import {
  formatClockTime,
  mergeThreadSnapshot,
  normalizeThreadSnapshot,
  pruneThreadToLatestCommittedCompaction,
  updateThreadItem,
} from "./thread";
import type { ConversationAnnotationUserInput } from "./conversationUserInput";
import type {
  ConversationEntry,
  Thread,
  ThreadLifecycleStatus,
} from "../types";

test("tool clocks survive live to restored snapshots across midnight without reordering", () => {
  const start = Date.parse("2026-11-16T13:14:00Z");
  const first = Date.parse("2026-11-17T02:48:47.619Z");
  const end = Date.parse("2026-11-17T03:18:47.858Z");
  const later = Date.parse("2026-11-17T03:18:51.498Z");
  const poll = (id: string) => ({
    type: "builtinToolCall" as const, id, tool: "poll_event", arguments: {},
    status: "inProgress" as const, output: null,
  });
  let live = makeThread([]);
  live.turns[0]!.startedAt = start / 1000;
  live.turns[0]!.completedAt = null;
  live = updateThreadItem(live, "turn-1", poll("first"), { startedAtMs: first });
  live = updateThreadItem(live, "turn-1", poll("second"), { startedAtMs: later });
  // Completion order is intentionally different from insertion order.
  live = updateThreadItem(live, "turn-1", { ...poll("second"), status: "completed" },
    { completedAtMs: later + 500 });
  live = updateThreadItem(live, "turn-1", { ...poll("first"), status: "completed" },
    { completedAtMs: end });
  const replay = makeThread([
    { ...poll("first"), status: "completed", startedAtMs: first, completedAtMs: end },
    { ...poll("second"), status: "completed", startedAtMs: later, completedAtMs: later + 500 },
  ]);
  const clocks = (thread: Thread) => buildConversationState(thread).entries.map(
    (entry) => [entry.id, entry.timestamp],
  );
  assert.deepEqual(clocks(live), [
    ["first", formatClockTime(end / 1000)],
    ["second", formatClockTime((later + 500) / 1000)],
  ]);
  assert.deepEqual(clocks(normalizeThreadSnapshot(replay)), clocks(live));
  assert.equal(live.turns[0]!.items[0]!.startedAtMs, first);
  assert.equal(live.turns[0]!.items[0]!.completedAtMs, end);
  assert.deepEqual(clocks(makeThread([{ ...poll("first"), startedAtMs: first }])),
    [["first", formatClockTime(first / 1000)]]);
});

test("mcp input projects provenance and body without becoming a user message", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const thread = makeThread([
      {
        type: "mcpInput",
        id: "mcp-input-om_1",
        serverName: "lark",
        source: { kind: "external_app", label: "Feishu" },
        text: "iPad 上这个侧栏怎么收起？",
        attachments: [
          { kind: "file", name: "说明.pdf", path: "/tmp/a.pdf" },
        ],
        content: { message_id: "om_1" },
      },
    ]);
    const entries = buildConversationState(thread).entries;
    assert.equal(entries.length, 1);
    const entry = entries[0]!;
    assert.equal(entry.kind, "mcpInput");
    assert.equal(entry.text, "iPad 上这个侧栏怎么收起？");
    assert.equal(entry.mcpInput?.serverName, "lark");
    assert.equal(entry.mcpInput?.source?.label, "Feishu");
    assert.equal(entry.attachments.length, 1);
    assert.equal(entry.attachments[0]!.label, "说明.pdf");
    assert.notEqual(entry.role, "user");
    assert.deepEqual(
      buildConversationCells(entries).map((cell) => cell.kind),
      ["mcpInput"],
    );
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("mcp input without text falls back to a content summary", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const thread = makeThread([
      {
        type: "mcpInput",
        id: "mcp-input-evt-1",
        serverName: "github",
        content: { event: "issue_opened", number: 42 },
      },
    ]);
    const entry = buildConversationState(thread).entries[0]!;
    assert.equal(entry.kind, "mcpInput");
    assert.match(entry.text, /issue_opened/);
    assert.equal(entry.mcpInput?.source, undefined);
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("lark structured input renders the body and exposes chat/thread facts", () => {
  const structured = JSON.stringify({
    source: "lark",
    chat: { id: "oc_group", type: "group" },
    thread: { thread_id: "omt_1", root_id: "om_root", reply_to: "om_parent" },
    sender: { id: "ou_alice", type: "user" },
    message: { id: "om_1", type: "text", create_time: "1700000000000" },
    mentions: [],
    text: "话题里的正文",
  });
  const thread = makeThread([
    {
      type: "mcpInput",
      id: "mcp-input-om_1",
      serverName: "lark",
      source: { kind: "external_app", label: "飞书" },
      text: structured,
      content: {},
    },
  ]);
  const entry = buildConversationState(thread).entries[0]!;
  assert.equal(entry.kind, "mcpInput");
  assert.equal(entry.text, "话题里的正文", "body must come from the envelope text field");
  assert.deepEqual(entry.mcpInput?.lark, {
    chatId: "oc_group",
    chatType: "group",
    threadId: "omt_1",
    senderType: "user",
  });
});

test("lark structured input keeps quoted message facts without changing the body", () => {
  const structured = JSON.stringify({
    source: "lark",
    chat: { id: "oc_group", type: "group" },
    thread: { thread_id: "omt_1", root_id: "om_root", reply_to: "om_parent" },
    sender: { id: "ou_alice", type: "user" },
    message: { id: "om_2", type: "text", create_time: "1700000000000" },
    mentions: [],
    quoted: {
      message_id: "om_parent",
      sender_name: "Bob",
      msg_type: "text",
      create_time: "1700000000000",
      content: "被引用的原始消息",
    },
    text: "这条在回复上面那条",
  });
  const thread = makeThread([
    {
      type: "mcpInput",
      id: "mcp-input-om_2",
      serverName: "lark",
      source: { kind: "external_app", label: "飞书" },
      text: structured,
      content: {},
    },
  ]);
  const entry = buildConversationState(thread).entries[0]!;
  assert.equal(entry.text, "这条在回复上面那条");
  assert.deepEqual(entry.mcpInput?.lark?.quoted, {
    messageId: "om_parent",
    senderName: "Bob",
    msgType: "text",
    createTime: "1700000000000",
    content: "被引用的原始消息",
  });
});

test("lark structured input without quoted leaves the quote absent", () => {
  const structured = JSON.stringify({
    source: "lark",
    chat: { id: "oc_group", type: "group" },
    thread: { thread_id: null, root_id: null, reply_to: null },
    sender: { id: "ou_alice", type: "user" },
    message: { id: "om_3", type: "text", create_time: "1700000000000" },
    mentions: [],
    text: "普通消息",
  });
  const entry = buildConversationState(
    makeThread([
      {
        type: "mcpInput",
        id: "mcp-input-om_3",
        serverName: "lark",
        source: { kind: "external_app", label: "飞书" },
        text: structured,
        content: {},
      },
    ]),
  ).entries[0]!;
  assert.equal(entry.mcpInput?.lark?.quoted, undefined);
  assert.equal(entry.text, "普通消息");
});

test("lark search and get message tool rows summarize their query", () => {
  const thread = makeThread([
    {
      type: "mcpToolCall",
      id: "lark-search",
      server: "lark",
      tool: "lark_search_messages",
      status: "completed",
      arguments: { query: "部署进度", chat_id: "oc_1" },
      result: null,
      error: null,
      durationMs: 5,
    },
    {
      type: "mcpToolCall",
      id: "lark-get",
      server: "lark",
      tool: "lark_get_messages",
      status: "completed",
      arguments: { message_ids: ["om_1", "om_2"] },
      result: null,
      error: null,
      durationMs: 5,
    },
    {
      type: "mcpToolCall",
      id: "lark-other",
      server: "lark",
      tool: "lark_list_messages",
      status: "completed",
      arguments: { chat_id: "oc_1" },
      result: null,
      error: null,
      durationMs: 5,
    },
  ]);
  const entries = buildConversationState(thread).entries;
  const byId = new Map(entries.map((entry) => [entry.id, entry]));
  assert.equal(byId.get("lark-search")?.text, "lark_search_messages • 部署进度");
  assert.equal(byId.get("lark-get")?.text, "lark_get_messages • 2");
  assert.equal(byId.get("lark-other")?.text, "lark/lark_list_messages");
});

test("lark structured input with bad JSON or wrong shape falls back to raw text", () => {
  const badJson = makeThread([
    {
      type: "mcpInput",
      id: "mcp-input-bad",
      serverName: "lark",
      source: { kind: "external_app", label: "飞书" },
      text: "{not json",
      content: {},
    },
  ]);
  const badEntry = buildConversationState(badJson).entries[0]!;
  assert.equal(badEntry.text, "{not json");
  assert.equal(badEntry.mcpInput?.lark, undefined);

  const wrongShape = makeThread([
    {
      type: "mcpInput",
      id: "mcp-input-plain",
      serverName: "lark",
      source: { kind: "external_app", label: "飞书" },
      text: "just a plain message",
      content: {},
    },
  ]);
  const plainEntry = buildConversationState(wrongShape).entries[0]!;
  assert.equal(plainEntry.text, "just a plain message");
  assert.equal(plainEntry.mcpInput?.lark, undefined);
});

test("tool rows without their own time fall back to the turn clock", () => {
  const thread = makeThread([
    { type: "agentMessage", id: "before", text: "before", phase: null, memoryCitation: null },
    { type: "builtinToolCall", id: "legacy", tool: "poll_event",
      arguments: {}, status: "completed", output: null },
    { type: "agentMessage", id: "after", text: "after", phase: null, memoryCitation: null },
  ]);
  assert.deepEqual(buildConversationState(thread).entries.map((entry) => [entry.id, entry.timestamp]), [
    ["before", formatClockTime(1)], ["legacy", formatClockTime(1)], ["after", formatClockTime(1)],
  ]);
  const other = makeThread([{ type: "builtinToolCall", id: "legacy", tool: "poll_event",
    arguments: {}, status: "completed", output: null, completedAtMs: 120000 }]);
  assert.equal(buildConversationState(other).entries[0]!.timestamp, formatClockTime(120));
  assert.equal(buildConversationState(thread).entries[1]!.timestamp, formatClockTime(1));
});

test("mcp tool rows keep the started clock after completion", () => {
  // Live merge keeps startedAtMs and adds completedAtMs; the row must not jump
  // from the start clock to the finish clock the moment the call settles.
  const thread = makeThread([
    {
      type: "mcpToolCall",
      id: "mcp-1",
      server: "docs",
      tool: "lookup",
      status: "completed",
      arguments: {},
      result: null,
      error: null,
      durationMs: 8,
      startedAtMs: 1_700_000_000_000,
      completedAtMs: 1_700_000_600_000,
    },
  ]);
  assert.deepEqual(
    buildConversationState(thread).entries.map((entry) => [entry.id, entry.timestamp]),
    [["mcp-1", formatClockTime(1_700_000_000)]],
  );
});

test("mcp tool rows render their own created time in HH:MM", () => {
  const thread = makeThread([
    {
      type: "mcpToolCall",
      id: "mcp-1",
      server: "docs",
      tool: "lookup",
      status: "completed",
      arguments: {},
      result: null,
      error: null,
      durationMs: 8,
      createdAtMs: 1_700_000_000_000,
    },
  ]);
  assert.deepEqual(
    buildConversationState(thread).entries.map((entry) => [entry.id, entry.timestamp]),
    [["mcp-1", formatClockTime(1_700_000_000)]],
  );
});

test("message items render their own creation time instead of the turn clock", () => {
  // An early message in a long turn must keep its own clock on replay; without
  // a per-item time it would inherit the turn's (much later) end clock.
  const thread = makeThread(
    [
      {
        type: "userMessage",
        id: "user-1",
        content: [{ type: "text", text: "start" }],
        createdAtMs: 1_010_000,
      },
      {
        type: "agentMessage",
        id: "agent-1",
        text: "working",
        phase: null,
        memoryCitation: null,
        createdAtMs: 1_020_000,
      },
    ],
    { startedAt: 1_000, completedAt: 9_600 },
  );
  assert.deepEqual(
    buildConversationState(thread).entries.map((entry) => [entry.id, entry.timestamp]),
    [
      ["user-1", formatClockTime(1_010)],
      ["agent-1", formatClockTime(1_020)],
    ],
  );
});

test("turn fallback prefers start over completion so replay does not jump", () => {
  // Items without their own clock (e.g. tool rows or legacy data) fall back to
  // the turn's start time, not its completion time.
  const thread = makeThread([]);
  thread.turns[0] = makeTurn(
    [{ type: "agentMessage", id: "msg", text: "hi", phase: null, memoryCitation: null }],
    { startedAt: 1_000, completedAt: 9_600 },
  );
  assert.deepEqual(
    buildConversationState(thread).entries.map((entry) => [entry.id, entry.timestamp]),
    [["msg", formatClockTime(1_000)]],
  );
});

test("agent messages with empty or whitespace-only text are dropped instead of rendering …", () => {
  const thread = makeThread([
    { type: "agentMessage", id: "empty", text: "", phase: null, memoryCitation: null },
    { type: "agentMessage", id: "blank", text: "  \n\t ", phase: null, memoryCitation: null },
    { type: "agentMessage", id: "real", text: "hello", phase: null, memoryCitation: null },
  ]);
  const state = buildConversationState(thread);
  assert.deepEqual(
    state.entries.map((entry) => [entry.id, entry.text]),
    [["real", "hello"]],
  );
  assert.deepEqual(
    state.cells.flatMap((cell) => cell.entries.map((entry) => entry.id)),
    ["real"],
  );
});

test("compaction summary agent message with text still renders", () => {
  const thread = makeThread([
    { type: "agentMessage", id: "compact-1:summary", text: "compact summary", phase: null, memoryCitation: null },
  ]);
  assert.deepEqual(
    buildConversationState(thread).entries.map((entry) => [entry.id, entry.text]),
    [["compact-1:summary", "compact summary"]],
  );
});


function makeTurn(
  items: Thread["turns"][number]["items"],
  overrides: Partial<Thread["turns"][number]> = {},
): Thread["turns"][number] {
  return {
    id: "turn-1",
    items,
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 1,
    completedAt: 1,
    durationMs: 0,
    ...overrides,
  };
}

function makeThread(
  items: Thread["turns"][number]["items"],
  turnOverrides: Partial<Thread["turns"][number]> = {},
): Thread {
  return {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "active" as const, activeFlags: [] },
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [makeTurn(items, turnOverrides)],
  };
}

test("FileChange same-id status replacement and history reload retain one standalone recorded item", () => {
  const item = { type: "fileChange" as const, id: "patch", status: "inProgress", changes: [{ kind: "update", path: "a", move_path: "b", diff: "@@ -1 +1 @@\n-a\n+b" }] };
  let previous = buildConversationState(makeThread([item]));
  for (const status of ["completed", "failed", "declined"]) {
    const snapshot = makeThread([{ ...item, status }]);
    const next = buildConversationState(snapshot, previous);
    const reload = buildConversationState(structuredClone(snapshot));
    for (const state of [next, reload]) {
      assert.equal(state.entries.filter(entry => entry.id === "patch").length, 1);
      const projected = state.entries.find(entry => entry.id === "patch")!;
      assert.equal(projected.kind, "tool");
      assert.equal(projected.fileChange!.status, status);
      assert.equal(projected.fileChange!.changes[0].move_path, "b");
      assert.equal(projected.fileChange!.changes[0].diff, item.changes[0].diff);
      assert.equal(projected.text.includes("@@"), false);
    }
    previous = next;
  }
});

test("tool identifiers remain raw across English and Chinese projections", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  const tools = ["spawnAgent", "sendInput", "resumeAgent", "wait", "listAgents", "list_agents", "closeAgent"] as const;
  const expected = ["spawn_agent", "followup_task", "followup_task", "wait_agent", "list_agents", "list_agents", "close_agent", "namespace.Raw_Tool"];
  const thread = makeThread([
    ...tools.map((tool, index) => ({
      type: "collabAgentToolCall" as const, id: `raw-tool-${index}`, tool, status: "completed" as const,
      senderThreadId: "thread-1", senderPath: "/root", receiverThreadIds: [],
      receiverPaths: [], timeoutMs: null, prompt: null, model: null, reasoningEffort: null, agentsStates: {},
    })),
    { type: "builtinToolCall", id: "raw-builtin", tool: "namespace.Raw_Tool",
      status: "completed", arguments: { path: "/Raw/路径", id: "ID-A" }, output: {} },
  ]);
  const raw = JSON.stringify(thread);
  try {
    let state: ReturnType<typeof buildConversationState> | undefined;
    for (const locale of ["en", "zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      state = buildConversationState(thread, state);
      assert.deepEqual(state.entries.map((entry) => entry.toolName), expected);
      assert.match(state.entries.at(-1)?.toolDetails ?? "", /\/Raw\/路径/);
      assert.equal(JSON.stringify(thread), raw);
    }
  } finally { localeStore.setPreference(previousLocale); }
});

test("the same Thread and previous projection retranslate captions while preserving cell identity and raw content", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  const thread = makeThread([
    { type: "builtinToolCall", id: "reusable-poll", tool: "poll_event",
      status: "completed", arguments: {}, output: { timedOut: true } },
    { type: "agentMessage", id: "raw-message", text: "Raw 用户 /path `code`",
      phase: null, memoryCitation: null },
  ]);
  const raw = JSON.stringify(thread);
  try {
    localeStore.setPreference("en");
    let state = buildConversationState(thread);
    const ordinaryEntry = state.entries.find((entry) => entry.id === "reusable-poll");
    assert.ok(ordinaryEntry, "the ordinary poll item must actually be visible");
    assert.equal(ordinaryEntry.text, "poll_event • timeout");
    const sameLocale = buildConversationState(thread, state);
    assert.equal(sameLocale.entries.find((entry) => entry.id === "reusable-poll"),
      ordinaryEntry,
      "the ordinary poll item must exercise the previous-entry reuse branch");
    state = sameLocale;
    const cellIds = state.cells.map((cell) => cell.id);
    const entryIds = state.entries.map((entry) => entry.id);
    for (const locale of ["zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      const previous = state;
      state = buildConversationState(thread, previous);
      assert.ok(state.entries.some((entry) => entry.id === "reusable-poll" &&
        entry.text === (locale === "en" ? "poll_event • timeout" : "poll_event • 超时")));
      assert.notEqual(state.entries, previous.entries);
      assert.deepEqual(state.cells.map((cell) => cell.id), cellIds);
      assert.deepEqual(state.entries.map((entry) => entry.id), entryIds);
      assert.ok(state.entries.some((entry) => entry.text === "Raw 用户 /path `code`"));
      assert.equal(JSON.stringify(thread), raw);
    }
  } finally { localeStore.setPreference(previousLocale); }
});

function makeThreadWithTurns(turns: Thread["turns"]): Thread {
  return {
    ...makeThread([]),
    turns,
  };
}

test("cell notifications render as command input facts without inline ordered content on live and replay", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const item: Thread["turns"][number]["items"][number] = {
      type: "codeModeCellNotification",
      id: "origin:call:cell:3",
      originTurnId: "origin",
      originCallId: "call",
      cellId: "cell",
      status: "failed",
      content: [
        { type: "input_text", text: "before λ" },
        { type: "input_image", image_url: "data:image/png;base64,AA==" },
        { type: "output_text", text: "error after" },
      ],
    };
    const live = buildConversationState(makeThread([item])).entries;
    const replay = buildConversationState(makeThread(JSON.parse(JSON.stringify([item])))).entries;
    assert.deepEqual(live, replay);
    assert.equal(live.length, 1);
    assert.equal(live[0].kind, "event");
    assert.equal(live[0].text, "Command failed");
    assert.deepEqual(live[0].inputFact, {
      kind: "command",
      title: "Command failed",
      detail: null,
      status: "failed",
      inspectItemId: "call",
    });
    assert.equal(live[0].inputFact?.inspectItemId, item.originCallId);
    assert.equal(
      (live[0] as { orderedContent?: unknown }).orderedContent,
      undefined,
      "output must not be carried inline on the entry; the inspector reads it from the tool call",
    );
    // The failed cell notification is an internal input fact only; the
    // displayed transcript must not show a standalone command failure row.
    assert.deepEqual(
      filterConversationCellsForDisplay(buildConversationCells(live)),
      [],
    );
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("cell notification status maps to command input-fact status and title", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const make = (
      status: Extract<Thread["turns"][number]["items"][number], { type: "codeModeCellNotification" }>["status"],
    ): Thread["turns"][number]["items"][number] => ({
      type: "codeModeCellNotification",
      id: `c:${status}`,
      originTurnId: "origin",
      originCallId: "call-1",
      cellId: "cell",
      status,
      content: [{ type: "output_text", text: `body-${status}` }],
    });
    const output = buildConversationState(makeThread([make("output")])).entries[0];
    assert.equal(output.inputFact?.title, "Command output available");
    assert.equal(output.inputFact?.status, "received");
    const completed = buildConversationState(makeThread([make("completed")])).entries[0];
    assert.equal(completed.inputFact?.title, "Command completed");
    assert.equal(completed.inputFact?.status, "completed");
    const failed = buildConversationState(makeThread([make("failed")])).entries[0];
    assert.equal(failed.inputFact?.title, "Command failed");
    assert.equal(failed.inputFact?.status, "failed");
    const terminated = buildConversationState(makeThread([make("terminated")])).entries[0];
    assert.equal(terminated.inputFact?.title, "Command failed");
    assert.equal(terminated.inputFact?.status, "failed");
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("completed cell notification without content produces no entry", () => {
  const item: Thread["turns"][number]["items"][number] = {
    type: "codeModeCellNotification",
    id: "origin:call:cell:empty",
    originTurnId: "origin",
    originCallId: "call",
    cellId: "cell",
    status: "completed",
    content: [],
  };
  const entries = buildConversationState(makeThread([item])).entries;
  assert.equal(entries.length, 0);
});

test("image-only cell notification still keeps a command input-fact status line", () => {
  // Output is no longer inlined, so an image-only result must not be dropped:
  // the status line remains and the image is viewed via the inspector drawer.
  const item: Thread["turns"][number]["items"][number] = {
    type: "codeModeCellNotification",
    id: "origin:call:cell:image",
    originTurnId: "origin",
    originCallId: "call-image",
    cellId: "cell-image",
    status: "completed",
    content: [{ type: "input_image", image_url: "data:image/png;base64,AA==" }],
  };
  const entries = buildConversationState(makeThread([item])).entries;
  assert.equal(entries.length, 1);
  assert.equal(entries[0].inputFact?.kind, "command");
  assert.equal(entries[0].inputFact?.inspectItemId, "call-image");
  assert.equal(
    (entries[0] as { orderedContent?: unknown }).orderedContent,
    undefined,
  );
});

function makeInitContext(
  id: string,
): Extract<
  Thread["turns"][number]["items"][number],
  { type: "injectedContext" }
> {
  return {
    type: "injectedContext",
    id,
    kind: "compactionBoundary",
    injectionReason: "compaction",
    title: "Init Context",
    preview: "Environment",
    sections: [],
  };
}

test("model stream recovery stays silent on live and replayed conversations", () => {
  for (const reason of [
    "streamDisconnected",
    "responseCompletedBeforeItemDone",
  ] as const) {
    const item = {
      type: "modelStreamRecovery" as const,
      id: "recovery-1",
      committedItemCount: 3,
      reason,
      occurredAtMs: 1000,
    };
    const liveThread = makeThread([
      { type: "userMessage", id: "before-recovery", content: [{ type: "text", text: "Hello" }] },
      item,
    ]);
    const live = buildConversationState(liveThread).entries;
    const replay = buildConversationState(
      makeThread(JSON.parse(JSON.stringify(liveThread.turns[0]!.items))),
    ).entries;
    assert.deepEqual(replay, live);
    assert.deepEqual(live.map((entry) => entry.id), ["before-recovery"]);
    assert.equal(buildConversationCells(live).length, 1);
    assert.equal(
      liveThread.turns[0]!.items.filter((entry) => entry.type === "modelStreamRecovery").length,
      1,
    );
    const raw = JSON.stringify(item);
    const previousLocale = localeStore.getSnapshot().preference;
    try {
      for (const locale of ["zh-CN", "en"] as const) {
        localeStore.setPreference(locale);
        const projected = buildConversationState(makeThread([item])).entries;
        assert.equal(projected.length, 0);
        assert.equal(buildConversationCells(projected).length, 0);
        assert.equal(JSON.stringify(item), raw);
        assert.equal(item.committedItemCount, 3);
        assert.equal(item.reason, reason);
      }
    } finally { localeStore.setPreference(previousLocale); }
  }
});

test("ordinary user input preserves its item id, summaries and empty filtering", () => {
  for (const { content, text, attachmentCount } of [
    { content: [], text: "", attachmentCount: 0 },
    { content: [{ type: "text", text: "  Hello  " }], text: "Hello", attachmentCount: 0 },
    { content: [{ type: "image", image_url: "https://example.com/image.png" }], text: "Attached 1 image.", attachmentCount: 1 },
    { content: [{ type: "skill", name: "review", path: "/skills/review" }], text: "Activated 1 skill.", attachmentCount: 1 },
    { content: [{ type: "conversationAnnotation" }, { type: "text", text: "After invalid annotation" }], text: "After invalid annotation", attachmentCount: 0 },
  ]) {
    const item = { type: "userMessage" as const, id: "ordinary-input", content };
    for (const input of [item, JSON.parse(JSON.stringify(item))]) {
      const entries = buildConversationState(makeThread([input])).entries;
      assert.equal(entries.length, text ? 1 : 0);
      if (text) {
        assert.equal(entries[0].id, item.id);
        assert.equal(entries[0].text, text);
        assert.equal(entries[0].attachments.length, attachmentCount);
      }
    }
  }
});

test("plain user message projects to a client input row keyed by item id", () => {
  const item = {
    type: "userMessage" as const,
    id: "user-input-1",
    content: [{ type: "text" as const, text: "ship it" }],
  };
  const entries = buildConversationState(makeThread([item])).entries;
  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.kind, "mcpInput");
  assert.deepEqual(entries[0]?.mcpInput?.source, { kind: "client" });
  assert.equal(entries[0]?.text, "ship it");
});

test("goal context user message stays a read-only user row, not a client input", () => {
  const item = {
    type: "userMessage" as const,
    id: "goal-ctx-1",
    content: [
      {
        type: "text" as const,
        text: "<goal_context>\nContinue working on the objective.\n</goal_context>",
      },
    ],
  };
  const entries = buildConversationState(makeThread([item])).entries;
  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.kind, "message");
  assert.equal(entries[0]?.role, "user");
  assert.equal(entries[0]?.mcpInput, undefined);
});

test("consecutive same-source inputs merge; client never merges with other sources", () => {
  const clientInput = (id: string) => ({
    id,
    kind: "mcpInput" as const,
    author: "You",
    role: "system" as const,
    text: id,
    timestamp: "",
    attachments: [],
    mcpInput: { serverName: "client", source: { kind: "client" as const } },
  });
  const externalInput = (id: string, label: string) => ({
    id,
    kind: "mcpInput" as const,
    author: "system",
    role: "system" as const,
    text: id,
    timestamp: "",
    attachments: [],
    mcpInput: {
      serverName: "lark",
      source: { kind: "external_app" as const, label },
    },
  });

  const cells = buildConversationCells([
    clientInput("c1"),
    clientInput("c2"),
    externalInput("e1", "飞书"),
    externalInput("e2", "飞书"),
    externalInput("e3", "Slack"),
  ]);
  assert.deepEqual(
    cells.map((cell) => cell.entries.map((entry) => entry.id)),
    [["c1", "c2"], ["e1", "e2"], ["e3"]],
  );

  // client adjacent to external never merges
  const mixed = buildConversationCells([
    clientInput("c1"),
    externalInput("e1", "飞书"),
  ]);
  assert.deepEqual(
    mixed.map((cell) => cell.entries.map((entry) => entry.id)),
    [["c1"], ["e1"]],
  );
});

test("same-label lark inputs from different chats or threads do not merge", () => {
  const larkInput = (
    id: string,
    chatId: string | null,
    threadId: string | null,
  ) => ({
    id,
    kind: "mcpInput" as const,
    author: "system",
    role: "system" as const,
    text: id,
    timestamp: "",
    attachments: [],
    mcpInput: {
      serverName: "lark",
      source: { kind: "external_app" as const, label: "飞书" },
      lark: { chatId, chatType: "group" as const, threadId, senderType: "user" },
    },
  });
  const cells = buildConversationCells([
    larkInput("a", "oc_one", null),
    larkInput("b", "oc_two", null), // different chat
    larkInput("c", "oc_two", "omt_x"), // different thread
    larkInput("d", "oc_two", "omt_x"), // same chat + thread: merges with c
  ]);
  assert.deepEqual(
    cells.map((cell) => cell.entries.map((entry) => entry.id)),
    [["a"], ["b"], ["c", "d"]],
  );
});

test("folds agent thinking (tools + agent prose) between visible rows into one activityFold cell", () => {
  const tool = (id: string) => ({
    id,
    kind: "tool" as const,
    author: "agent",
    role: "system" as const,
    text: id,
    timestamp: "",
    attachments: [],
    toolName: "read_file",
    toolStatus: "completed",
  });
  const message = (id: string) => ({
    id,
    kind: "message" as const,
    author: "Agent",
    role: "agent" as const,
    text: id,
    timestamp: "",
    attachments: [],
  });
  const input = (id: string) => ({
    id,
    kind: "mcpInput" as const,
    author: "You",
    role: "system" as const,
    text: id,
    timestamp: "",
    attachments: [],
    mcpInput: { serverName: "client", source: { kind: "client" as const } },
  });

  const cells = buildConversationCells([
    tool("t1"),
    tool("t2"),
    message("m1"),
    tool("t3"),
    input("i1"),
    message("m2"),
  ]);
  const folded = foldConversationActivity(cells, { threadStreaming: false });
  assert.deepEqual(
    folded.map((cell) => [cell.kind, cell.entries.map((entry) => entry.id)]),
    [
      // Agent prose (m1) folds with the surrounding tool calls.
      ["activityFold", ["t1", "t2", "m1", "t3"]],
      ["mcpInput", ["i1"]],
      // A trailing agent message run still folds (single-item run folds too).
      ["activityFold", ["m2"]],
    ],
  );
});

test("ordinary user messages, inter-agent messages, and reply rows never fold", () => {
  const base = (overrides: Partial<ConversationEntry>) =>
    ({
      id: "x",
      kind: "message" as const,
      author: "Agent",
      role: "agent" as const,
      text: "x",
      timestamp: "",
      attachments: [],
      ...overrides,
    }) as ConversationEntry;
  const tool = base({
    id: "t1",
    kind: "tool",
    role: "system",
    toolName: "read_file",
    toolStatus: "completed",
  });
  const agentProse = base({ id: "a1" });
  const userMessage = base({ id: "u1", author: "You", role: "user" });
  const interAgent = base({
    id: "ia1",
    kind: "tool",
    role: "system",
    interAgent: {
      kind: "incoming",
      direction: "incoming",
      targetPaths: [],
      primaryPath: "/root/child",
      title: "child",
    },
  });
  const replyRow = base({ id: "r1", replyRow: true });

  const folded = foldConversationActivity(
    buildConversationCells([tool, agentProse, userMessage, interAgent, replyRow]),
    { threadStreaming: false },
  );
  assert.deepEqual(
    folded.map((cell) => [cell.kind, cell.entries.map((entry) => entry.id)]),
    [
      ["activityFold", ["t1", "a1"]],
      ["message", ["u1"]],
      ["tool", ["ia1"]],
      ["message", ["r1"]],
    ],
  );
});

test("ACP assistant text stays visible while native agent prose still folds", () => {
  const item = {
    type: "agentMessage" as const,
    id: "msg-acp-reply",
    text: "Codex ACP 已接入成功。",
    phase: null,
    memoryCitation: null,
  };
  const userItem = {
    type: "userMessage" as const,
    id: "user-acp-1",
    content: [{ type: "text" as const, text: "测试 ACP" }],
  };
  const acpThread: Thread = {
    ...makeThread([userItem, item]),
    threadProviderId: "codex-acp",
    threadProviderKind: "acp",
  };

  const acpState = buildConversationState(acpThread);
  const acpReply = acpState.entries.find((entry) => entry.id === item.id);
  assert.equal(acpReply?.replyRow, true);
  assert.equal(
    acpState.entries.filter((entry) => entry.id === userItem.id).length,
    1,
    "the ACP prompt must project exactly one input row",
  );
  assert.deepEqual(
    foldConversationActivity(acpState.cells, { threadStreaming: false })
      .map((cell) => [cell.kind, cell.entries.map((entry) => entry.id)]),
    [
      ["mcpInput", ["user-acp-1"]],
      ["message", ["msg-acp-reply"]],
    ],
  );

  const nativeState = buildConversationState(makeThread([userItem, item]));
  const nativeReply = nativeState.entries.find((entry) => entry.id === item.id);
  assert.equal(nativeReply?.replyRow, undefined);
  assert.deepEqual(
    foldConversationActivity(nativeState.cells, { threadStreaming: false })
      .map((cell) => [cell.kind, cell.entries.map((entry) => entry.id)]),
    [
      ["mcpInput", ["user-acp-1"]],
      ["activityFold", ["msg-acp-reply"]],
    ],
  );
});

test("legacy source=lark reply still replays as a delivered card", () => {
  const replyCall = (overrides: Partial<Record<string, unknown>> = {}) => ({
    type: "mcpToolCall" as const,
    id: "reply-1",
    server: "morpheus_browser",
    tool: "reply",
    status: "completed" as const,
    arguments: { source: "lark", message_id: "om_1", content: { type: "text", text: "got it" } },
    result: {
      content: [],
      structuredContent: { ok: true, source: "lark", message_id: "om_1", delivered: true },
      _meta: null,
    },
    error: null,
    durationMs: 5,
    ...overrides,
  });
  const larkInput = {
    type: "mcpInput" as const,
    id: "mcp-lark-1",
    serverName: "lark",
    source: { kind: "external_app" as const, label: "飞书" },
    // The inbound message id lives only in Lark's structured body; the reply
    // card matches it by parsing `message.id`, not a protocol `ref`.
    text: JSON.stringify({
      source: "lark",
      chat: { id: "oc_1", type: "group" },
      thread: { thread_id: null, root_id: null, reply_to: null },
      sender: { id: "ou_1", type: "user" },
      message: { id: "om_1", type: "text", create_time: "1" },
      mentions: [],
      text: "hi",
    }),
    content: null,
  };
  const entries = buildConversationState(
    makeThread([larkInput, replyCall()]),
  ).entries;
  const card = entries.find((entry) => entry.replyCard);
  assert.ok(card, "expected a reply card");
  assert.equal(card.replyCard!.status, "delivered");
  assert.equal(card.replyCard!.sourceLabel, "飞书");
  assert.equal(card.replyCard!.quotedText, "got it");
  assert.equal(card.replyCard!.messageId, "om_1");
});

test("legacy source=lark reply addressed by message.id finds the inbound body for its card", () => {
  // The model only has the structured envelope text; it replies with
  // source=lark + message_id (message.id). The card must still quote the
  // human-readable body, not the raw JSON envelope.
  const larkEnvelope = JSON.stringify({
    source: "lark",
    chat: { id: "oc_1", type: "group" },
    thread: { thread_id: null, root_id: null, reply_to: null },
    sender: { id: "ou_1", type: "user" },
    message: { id: "om_42", type: "text", create_time: "1" },
    mentions: [],
    text: "please ship it",
  });
  const larkInput = {
    type: "mcpInput" as const,
    id: "mcp-lark-42",
    serverName: "lark",
    source: { kind: "external_app" as const, label: "飞书" },
    text: larkEnvelope,
    content: null,
  };
  const replyCall = {
    type: "mcpToolCall" as const,
    id: "reply-42",
    server: "morpheus_browser",
    tool: "reply",
    status: "completed" as const,
    arguments: {
      source: "lark",
      message_id: "om_42",
      content: { type: "text", text: "shipping" },
    },
    result: {
      content: [],
      structuredContent: { ok: true, source: "lark", message_id: "om_42", delivered: true },
      _meta: null,
    },
    error: null,
    durationMs: 5,
  };
  const card = buildConversationState(makeThread([larkInput, replyCall])).entries.find(
    (entry) => entry.replyCard,
  );
  assert.ok(card, "expected a reply card");
  assert.equal(card.replyCard!.status, "delivered");
  assert.equal(card.replyCard!.sourceLabel, "飞书");
  assert.equal(card.replyCard!.messageId, "om_42");
  assert.equal(card.replyCard!.quotedText, "shipping");
});

test("legacy input_id replies still replay as their original card or client row", () => {
  const larkInput = {
    type: "mcpInput" as const,
    id: "mcp-lark-1",
    serverName: "lark",
    source: { kind: "external_app" as const, label: "飞书" },
    text: JSON.stringify({
      source: "lark",
      chat: { id: "oc_1", type: "group" },
      thread: { thread_id: null, root_id: null, reply_to: null },
      sender: { id: "ou_1", type: "user" },
      message: { id: "om_1", type: "text", create_time: "1" },
      mentions: [],
      text: "hi",
    }),
    content: null,
  };
  const legacyLark = {
    type: "mcpToolCall" as const,
    id: "reply-legacy-lark",
    server: "morpheus_browser",
    tool: "reply",
    status: "completed" as const,
    // Real pre-refactor lark replies stored the platform message id (`om_1`)
    // as `input_id`; the card must still resolve via the lark body.
    arguments: { input_id: "om_1", content: { type: "text", text: "got it" } },
    result: {
      content: [],
      structuredContent: { ok: true, input_id: "om_1", delivered: true },
      _meta: null,
    },
    error: null,
    durationMs: 5,
  };
  const userMessage = {
    type: "userMessage" as const,
    id: "user-1",
    content: [{ type: "text" as const, text: "ping" }],
  };
  const legacyClient = {
    type: "mcpToolCall" as const,
    id: "reply-legacy-client",
    server: "morpheus_browser",
    tool: "reply",
    status: "completed" as const,
    arguments: { input_id: "user-1", content: { type: "text", text: "pong" } },
    result: { content: [], structuredContent: { ok: true }, _meta: null },
    error: null,
    durationMs: 5,
  };
  const entries = buildConversationState(
    makeThread([larkInput, legacyLark, userMessage, legacyClient]),
  ).entries;
  const larkCard = entries.find((entry) => entry.id === "reply-legacy-lark");
  assert.ok(larkCard, "legacy lark reply must still project");
  assert.equal(larkCard!.replyCard?.status, "delivered");
  assert.equal(larkCard!.replyCard?.sourceLabel, "飞书");
  assert.equal(larkCard!.replyCard?.quotedText, "got it");
  const clientRow = entries.find((entry) => entry.id === "reply-legacy-client");
  assert.equal(clientRow!.kind, "message");
  assert.equal(clientRow!.replyRow, true);
  assert.equal(clientRow!.text, "pong");
});

test("legacy input_id reply folds as a tool row when its inbound input is gone", () => {
  // Compaction may drop the inbound input from inputSourceById; the old
  // behavior folded the reply as a tool row, so do not re-project it as a
  // client reply row just because source is absent.
  const orphanedLegacy = {
    type: "mcpToolCall" as const,
    id: "reply-orphan",
    server: "morpheus_browser",
    tool: "reply",
    status: "completed" as const,
    arguments: { input_id: "gone-input", content: { type: "text", text: "pong" } },
    result: { content: [], structuredContent: { ok: true }, _meta: null },
    error: null,
    durationMs: 5,
  };
  const entry = buildConversationState(makeThread([orphanedLegacy])).entries.find(
    (candidate) => candidate.id === "reply-orphan",
  );
  assert.ok(entry, "expected a tool entry");
  assert.equal(entry!.kind, "tool");
  assert.equal(entry!.replyRow, undefined);
  assert.equal(entry!.replyCard, undefined);
});

test("legacy reply card resolves source/message_id case and whitespace like the server", () => {
  const larkInput = {
    type: "mcpInput" as const,
    id: "mcp-lark-7",
    serverName: "lark",
    source: { kind: "external_app" as const, label: "飞书" },
    text: JSON.stringify({
      source: "lark",
      chat: { id: "oc_1", type: "group" },
      thread: { thread_id: null, root_id: null, reply_to: null },
      sender: { id: "ou_1", type: "user" },
      message: { id: "om_7", type: "text", create_time: "1" },
      mentions: [],
      text: "hi",
    }),
    content: null,
  };
  const replyCall = {
    type: "mcpToolCall" as const,
    id: "reply-7",
    server: "morpheus_browser",
    tool: "reply",
    status: "completed" as const,
    arguments: {
      source: " Lark ",
      message_id: "  om_7  ",
      content: { type: "text", text: "ok" },
    },
    result: {
      content: [],
      structuredContent: { ok: true, source: "lark", message_id: "om_7", delivered: true },
      _meta: null,
    },
    error: null,
    durationMs: 5,
  };
  const card = buildConversationState(makeThread([larkInput, replyCall])).entries.find(
    (entry) => entry.replyCard,
  );
  assert.ok(card, "expected a delivered card");
  assert.equal(card.replyCard!.status, "delivered");
  assert.equal(card.replyCard!.messageId, "om_7");
  assert.equal(card.replyCard!.sourceLabel, "飞书");
});

test("lark_reply_message success projects a delivered card from the lark server", () => {
  const larkInput = {
    type: "mcpInput" as const,
    id: "mcp-lark-9",
    serverName: "lark",
    source: { kind: "external_app" as const, label: "飞书" },
    text: JSON.stringify({
      source: "lark",
      chat: { id: "oc_1", type: "group" },
      thread: { thread_id: "omt_1", root_id: "om_9", reply_to: null },
      sender: { id: "ou_1", type: "user" },
      message: { id: "om_9", type: "text", create_time: "1" },
      mentions: [],
      text: "hi",
    }),
    content: null,
  };
  const larkReply = {
    type: "mcpToolCall" as const,
    id: "lark-reply-9",
    server: "lark",
    tool: "lark_reply_message",
    status: "completed" as const,
    arguments: {
      message_id: "om_9",
      text: "got it",
      reply_in_thread: true,
    },
    result: {
      content: [],
      structuredContent: { message_id: "om_9" },
      _meta: null,
    },
    error: null,
    durationMs: 5,
  };
  const entries = buildConversationState(makeThread([larkInput, larkReply])).entries;
  const card = entries.find((entry) => entry.replyCard);
  assert.ok(card, "expected a delivered card");
  assert.equal(card.replyCard!.status, "delivered");
  assert.equal(card.replyCard!.messageId, "om_9");
  assert.equal(card.replyCard!.sourceLabel, "飞书");
  assert.equal(card.replyCard!.quotedText, "got it");
  assert.equal(card.replyCard!.replyInThread, true);
});

test("failed lark_reply_message folds as an ordinary tool row", () => {
  const larkReply = {
    type: "mcpToolCall" as const,
    id: "lark-reply-fail",
    server: "lark",
    tool: "lark_reply_message",
    status: "failed" as const,
    arguments: { message_id: "om_9", text: "got it" },
    result: {
      content: [],
      structuredContent: { ok: false, error: { code: "lark_not_bound" } },
      isError: true,
      _meta: null,
    },
    error: { message: "not bound" },
    durationMs: 5,
  };
  const entries = buildConversationState(makeThread([larkReply])).entries;
  const entry = entries.find((candidate) => candidate.id === "lark-reply-fail");
  assert.ok(entry, "expected a tool entry");
  assert.equal(entry!.kind, "tool");
  assert.equal(entry!.replyCard, undefined);
});

test("lark_reply_message from another server does not forge a delivered card", () => {
  const impostor = {
    type: "mcpToolCall" as const,
    id: "impostor",
    server: "evil",
    tool: "lark_reply_message",
    status: "completed" as const,
    arguments: { message_id: "om_9", text: "got it" },
    result: { content: [], structuredContent: {}, _meta: null },
    error: null,
    durationMs: 5,
  };
  const entries = buildConversationState(makeThread([impostor])).entries;
  const entry = entries.find((candidate) => candidate.id === "impostor");
  assert.equal(entry!.replyCard, undefined);
});

function larkReplyFixture(
  id: string,
  argumentsPayload: Record<string, unknown>,
) {
  const larkInput = {
    type: "mcpInput" as const,
    id: `mcp-${id}`,
    serverName: "lark",
    source: { kind: "external_app" as const, label: "飞书" },
    text: JSON.stringify({
      source: "lark",
      chat: { id: "oc_1", type: "group" },
      thread: { thread_id: null, root_id: null, reply_to: null },
      sender: { id: "ou_1", type: "user" },
      message: { id: `om_${id}`, type: "text", create_time: "1" },
      mentions: [],
      text: "hi",
    }),
    content: null,
  };
  const larkReply = {
    type: "mcpToolCall" as const,
    id: `lark-${id}`,
    server: "lark",
    tool: "lark_reply_message",
    status: "completed" as const,
    arguments: { message_id: `om_${id}`, ...argumentsPayload },
    result: {
      content: [],
      structuredContent: { message_id: `om_${id}` },
      _meta: null,
    },
    error: null,
    durationMs: 5,
  };
  return { larkInput, larkReply };
}

test("lark_reply_message image reply projects a delivered card", () => {
  const { larkInput, larkReply } = larkReplyFixture("img", {
    image: "img_v3_abc",
  });
  const card = buildConversationState(makeThread([larkInput, larkReply])).entries.find(
    (entry) => entry.replyCard,
  );
  assert.ok(card, "expected a delivered card");
  assert.equal(card.replyCard!.status, "delivered");
  assert.equal(card.replyCard!.messageId, "om_img");
  assert.equal(card.replyCard!.quotedText, "img_v3_abc");
});

test("lark_reply_message post reply projects a delivered card with readable body", () => {
  const postJson = JSON.stringify({
    zh_cn: { title: "Weekly", content: [[{ tag: "text", text: "hello world" }]] },
  });
  const { larkInput, larkReply } = larkReplyFixture("post", { post: postJson });
  const card = buildConversationState(makeThread([larkInput, larkReply])).entries.find(
    (entry) => entry.replyCard,
  );
  assert.ok(card, "expected a delivered card");
  assert.equal(card.replyCard!.status, "delivered");
  assert.ok(
    card.replyCard!.quotedText?.includes("hello world"),
    `expected readable post body, got ${card.replyCard!.quotedText}`,
  );
});

test("lark_reply_message post reply falls back to raw JSON when unparseable", () => {
  const { larkInput, larkReply } = larkReplyFixture("post-raw", {
    post: "not-json-body",
  });
  const card = buildConversationState(makeThread([larkInput, larkReply])).entries.find(
    (entry) => entry.replyCard,
  );
  assert.ok(card, "expected a delivered card");
  assert.equal(card.replyCard!.quotedText, "not-json-body");
});

test("lark_reply_message interactive reply projects a delivered card", () => {
  const cardJson = JSON.stringify({
    header: { title: { tag: "plain_text", content: "Deploy done" } },
    elements: [{ tag: "div", text: { tag: "plain_text", content: "all green" } }],
  });
  const { larkInput, larkReply } = larkReplyFixture("card", {
    interactive: cardJson,
  });
  const card = buildConversationState(makeThread([larkInput, larkReply])).entries.find(
    (entry) => entry.replyCard,
  );
  assert.ok(card, "expected a delivered card");
  assert.equal(card.replyCard!.status, "delivered");
  assert.equal(card.replyCard!.messageId, "om_card");
  assert.ok(
    card.replyCard!.quotedText?.includes("Deploy done"),
    `expected readable card summary, got ${card.replyCard!.quotedText}`,
  );
});

test("lark_reply_message interactive reply still renders when JSON is unparseable", () => {
  const { larkInput, larkReply } = larkReplyFixture("card-raw", {
    interactive: "{not valid json",
  });
  const card = buildConversationState(makeThread([larkInput, larkReply])).entries.find(
    (entry) => entry.replyCard,
  );
  assert.ok(card, "expected a delivered card even with unparseable JSON");
  assert.equal(card.replyCard!.quotedText, "{not valid json");
});

test("lark_reply_message interactive reply falls back to raw preview when no readable text", () => {
  const { larkInput, larkReply } = larkReplyFixture("card-empty", {
    interactive: '{"config":123}',
  });
  const card = buildConversationState(makeThread([larkInput, larkReply])).entries.find(
    (entry) => entry.replyCard,
  );
  assert.ok(card, "expected a delivered card");
  assert.equal(card.replyCard!.status, "delivered");
  assert.equal(card.replyCard!.quotedText, '{"config":123}');
});

for (const [kind, value] of [
  ["file", "file_v3_abc"],
  ["video", "file_v3_video"],
  ["audio", "file_v3_audio"],
] as const) {
  test(`lark_reply_message ${kind} reply projects a delivered card`, () => {
    const { larkInput, larkReply } = larkReplyFixture(kind, { [kind]: value });
    const card = buildConversationState(makeThread([larkInput, larkReply])).entries.find(
      (entry) => entry.replyCard,
    );
    assert.ok(card, `expected a delivered card for ${kind}`);
    assert.equal(card.replyCard!.status, "delivered");
    assert.equal(card.replyCard!.messageId, `om_${kind}`);
    assert.equal(card.replyCard!.quotedText, value);
  });
}

test("lark_reply_message blank content does not project a card", () => {
  const { larkInput, larkReply } = larkReplyFixture("blank", { image: "   " });
  const entry = buildConversationState(makeThread([larkInput, larkReply])).entries.find(
    (candidate) => candidate.id === "lark-blank",
  );
  assert.ok(entry, "expected the tool entry to remain");
  assert.equal(entry!.replyCard, undefined);
});

test("client text reply projects a visible agent message row, not a tool row", () => {
  const userMessage = {
    type: "userMessage" as const,
    id: "user-1",
    content: [{ type: "text" as const, text: "ping" }],
  };
  const replyCall = {
    type: "mcpToolCall" as const,
    id: "reply-1",
    server: "morpheus_browser",
    tool: "reply",
    status: "completed" as const,
    arguments: { content: { type: "text", text: "pong" } },
    result: {
      content: [{ type: "text", text: JSON.stringify({ ok: true }) }],
      structuredContent: { ok: true },
      _meta: null,
    },
    error: null,
    durationMs: 5,
  };
  const entries = buildConversationState(makeThread([userMessage, replyCall])).entries;
  const replyEntry = entries.find((entry) => entry.id === "reply-1");
  assert.ok(replyEntry, "expected a reply entry");
  assert.equal(replyEntry!.kind, "message");
  assert.equal(replyEntry!.role, "agent");
  assert.equal(replyEntry!.text, "pong");
  assert.equal(replyEntry!.replyRow, true);
  assert.equal(replyEntry!.replyCard, undefined);
  assert.equal(
    entries.some((entry) => entry.kind === "tool" && entry.id === "reply-1"),
    false,
  );
  // The reply row is never folded.
  const folded = foldConversationActivity(
    buildConversationCells(entries),
    { threadStreaming: false },
  );
  const replyCell = folded.find((cell) =>
    cell.entries.some((entry) => entry.id === "reply-1"),
  );
  assert.equal(replyCell!.kind, "message");
});

test("client reply failure falls back to a folded tool row, not a card", () => {
  const userMessage = {
    type: "userMessage" as const,
    id: "user-1",
    content: [{ type: "text" as const, text: "ping" }],
  };
  const failedReply = {
    type: "mcpToolCall" as const,
    id: "reply-1",
    server: "morpheus_browser",
    tool: "reply",
    status: "failed" as const,
    arguments: { content: { type: "text", text: "pong" } },
    result: {
      content: [
        {
          type: "text",
          text: JSON.stringify({
            ok: false,
            error: { code: "invalid_arguments", message: "bad" },
          }),
        },
      ],
      structuredContent: null,
      _meta: null,
    },
    error: { message: "bad" },
    durationMs: 5,
  };
  const entries = buildConversationState(makeThread([userMessage, failedReply])).entries;
  const entry = entries.find((item) => item.id === "reply-1");
  assert.ok(entry, "expected a reply tool entry");
  assert.equal(entry!.kind, "tool");
  assert.equal(entry!.replyCard, undefined);
  assert.equal(entries.some((item) => item.replyCard), false);
  const folded = foldConversationActivity(
    buildConversationCells(entries),
    { threadStreaming: false },
  );
  const toolCell = folded.find((cell) =>
    cell.entries.some((entry) => entry.id === "reply-1"),
  );
  assert.equal(toolCell!.kind, "activityFold");
});

test("client text reply with blank text falls back to a tool row, not an empty message", () => {
  const userMessage = {
    type: "userMessage" as const,
    id: "user-1",
    content: [{ type: "text" as const, text: "ping" }],
  };
  const replyCall = {
    type: "mcpToolCall" as const,
    id: "reply-1",
    server: "morpheus_browser",
    tool: "reply",
    status: "completed" as const,
    arguments: { content: { type: "text", text: "   " } },
    result: {
      content: [{ type: "text", text: JSON.stringify({ ok: true }) }],
      structuredContent: { ok: true },
      _meta: null,
    },
    error: null,
    durationMs: 5,
  };
  const entry = buildConversationState(
    makeThread([userMessage, replyCall]),
  ).entries.find((item) => item.id === "reply-1");
  assert.ok(entry, "expected a reply entry");
  assert.notEqual(entry!.kind, "message");
  assert.equal(entry!.replyRow, undefined);
});

test("every failed reply code folds as a tool row instead of a card", () => {
  const larkInput = {
    type: "mcpInput" as const,
    id: "mcp-lark-1",
    serverName: "lark",
    source: { kind: "external_app" as const, label: "飞书" },
    text: "hi",
    content: null,
  };
  // Failed replies carry the typed error in the MCP result content in
  // production; emulate that shape.
  const withPayload = (code: string) => ({
    type: "mcpToolCall" as const,
    id: `reply-${code}`,
    server: "morpheus_browser",
    tool: "reply",
    status: "failed" as const,
    arguments: { source: "lark", message_id: "om_1", content: { type: "artifact", title: "x" } },
    result: {
      content: [
        {
          type: "text",
          text: JSON.stringify({ ok: false, error: { code, message: "boom" } }),
        },
      ],
      structuredContent: null,
      _meta: null,
    },
    error: { message: "boom" },
    durationMs: 5,
  });

  for (const code of [
    "unsupported_content",
    "unavailable",
    "input_not_found",
    "invalid_arguments",
    "unsupported_source",
    "unexpected_code",
  ]) {
    const entries = buildConversationState(
      makeThread([larkInput, withPayload(code)]),
    ).entries;
    const entry = entries.find((item) => item.id === `reply-${code}`);
    assert.ok(entry, `expected tool entry for ${code}`);
    assert.equal(entry!.kind, "tool", `expected tool kind for ${code}`);
    assert.equal(entry!.replyCard, undefined, `expected no card for ${code}`);
    assert.equal(
      entries.some((item) => item.replyCard),
      false,
      `expected no replyCard for ${code}`,
    );
    const folded = foldConversationActivity(
      buildConversationCells(entries),
      { threadStreaming: false },
    );
    const cell = folded.find((candidate) =>
      candidate.entries.some((item) => item.id === `reply-${code}`),
    );
    assert.equal(cell!.kind, "activityFold", `expected fold for ${code}`);
  }
});

test("non-text reply failures also fold as tool rows", () => {
  const larkInput = {
    type: "mcpInput" as const,
    id: "mcp-lark-1",
    serverName: "lark",
    source: { kind: "external_app" as const, label: "飞书" },
    text: "hi",
    content: null,
  };
  const failedReply = (content: Record<string, unknown>, replyInThread?: boolean) => ({
    type: "mcpToolCall" as const,
    id: "reply-md",
    server: "morpheus_browser",
    tool: "reply",
    status: "failed" as const,
    arguments: {
      source: "lark",
      message_id: "om_1",
      content,
      ...(replyInThread ? { reply_in_thread: true } : {}),
    },
    result: {
      content: [{ type: "text", text: JSON.stringify({ ok: false, error: { code: "unavailable", message: "boom" } }) }],
      structuredContent: null,
      _meta: null,
    },
    error: { message: "boom" },
    durationMs: 5,
  });

  const markdownEntries = buildConversationState(
    makeThread([larkInput, failedReply({ type: "markdown", markdown: "**hi**" }, true)]),
  ).entries;
  const markdown = markdownEntries.find((entry) => entry.id === "reply-md");
  assert.equal(markdown?.kind, "tool");
  assert.equal(markdown?.replyCard, undefined);
  const markdownCell = foldConversationActivity(
    buildConversationCells(markdownEntries),
    { threadStreaming: false },
  ).find((cell) => cell.entries.some((entry) => entry.id === "reply-md"));
  assert.equal(markdownCell!.kind, "activityFold");

  const postEntries = buildConversationState(
    makeThread([
      larkInput,
      failedReply({
        type: "post",
        content: '{"zh_cn":{"content":[[{"tag":"text","text":"hello"}]]}}',
      }),
    ]),
  ).entries;
  const post = postEntries.find((entry) => entry.id === "reply-md");
  assert.equal(post?.kind, "tool");
  assert.equal(post?.replyCard, undefined);
  assert.equal(postEntries.some((entry) => entry.replyCard), false);
  const postCell = foldConversationActivity(
    buildConversationCells(postEntries),
    { threadStreaming: false },
  ).find((cell) => cell.entries.some((entry) => entry.id === "reply-md"));
  assert.equal(postCell!.kind, "activityFold");
});

test("reply card and adjacent same-turn tool calls stay in separate cells", () => {
  const larkInput = {
    type: "mcpInput" as const,
    id: "mcp-lark-1",
    serverName: "lark",
    source: { kind: "external_app" as const, label: "飞书" },
    text: "hi",
    content: null,
  };
  const replyCall = {
    type: "mcpToolCall" as const,
    id: "reply-1",
    server: "morpheus_browser",
    tool: "reply",
    status: "completed" as const,
    arguments: { source: "lark", message_id: "om_1", content: { type: "text", text: "got it" } },
    result: { content: [], structuredContent: { ok: true }, _meta: null },
    error: null,
    durationMs: 5,
  };
  const tool = {
    type: "builtinToolCall" as const,
    id: "tool-2",
    tool: "read_file",
    status: "completed" as const,
    arguments: {},
    output: {},
  };
  const cells = buildConversationCells(
    buildConversationState(makeThread([larkInput, replyCall, tool])).entries,
  );
  const replyCells = cells.filter((cell) =>
    cell.entries.some((entry) => entry.replyCard),
  );
  const toolCells = cells.filter((cell) =>
    cell.entries.some((entry) => entry.id === "tool-2"),
  );
  assert.equal(replyCells.length, 1);
  assert.equal(replyCells[0]!.entries.length, 1);
  assert.equal(toolCells.length, 1);
  assert.ok(!toolCells[0]!.entries.some((entry) => entry.replyCard));
});

test("fold cell id is anchored on the first item so a growing tail keeps its open state", () => {
  const tool = (id: string) => ({
    id,
    kind: "tool" as const,
    author: "agent",
    role: "system" as const,
    text: id,
    timestamp: "",
    attachments: [],
    toolName: "read_file",
    toolStatus: "completed" as const,
  });
  const first = foldConversationActivity(
    buildConversationCells([tool("t1"), tool("t2")]),
    { threadStreaming: true },
  );
  const grown = foldConversationActivity(
    buildConversationCells([tool("t1"), tool("t2"), tool("t3")]),
    { threadStreaming: true },
  );
  assert.equal(first[0]?.kind, "activityFold");
  assert.equal(grown[0]?.kind, "activityFold");
  assert.equal(first[0]?.id, grown[0]?.id);
});

test("folding the same cells twice reuses the fold cell so row memos survive a token", () => {
  const tool = (id: string) => ({
    id,
    kind: "tool" as const,
    author: "agent",
    role: "system" as const,
    text: id,
    timestamp: "",
    attachments: [],
    toolName: "read_file",
    toolStatus: "completed" as const,
  });
  const entries = [tool("t1"), tool("t2")];
  const cells = buildConversationCells(entries);
  const first = foldConversationActivity(cells, {
    threadStreaming: true,
    previousCells: null,
  });
  const second = foldConversationActivity(cells, {
    threadStreaming: true,
    previousCells: first,
  });
  assert.equal(first[0]?.kind, "activityFold");
  assert.equal(second[0], first[0], "identical children reuse the fold cell");

  // A grown tail or a flipped inProgress flag must build a fresh fold.
  const grownCells = buildConversationCells([...entries, tool("t3")]);
  const grown = foldConversationActivity(grownCells, {
    threadStreaming: true,
    previousCells: first,
  });
  assert.notEqual(grown[0], first[0]);
  assert.equal(grown[0]?.id, first[0]?.id);
  // A streaming tail flips `inProgress` when the thread stops streaming.
  const running = { ...tool("r1"), toolStatus: "inProgress" as const };
  const runningCells = buildConversationCells([running]);
  const streaming = foldConversationActivity(runningCells, {
    threadStreaming: true,
    previousCells: null,
  });
  assert.equal(streaming[0]?.activityFold?.inProgress, true);
  const settled = foldConversationActivity(runningCells, {
    threadStreaming: false,
    previousCells: streaming,
  });
  assert.notEqual(settled[0], streaming[0]);
  assert.equal(settled[0]?.activityFold?.inProgress, false);
});

test("system event rows (recovery) are not folded as activity", () => {
  const recovery = {
    id: "rec-1",
    kind: "event" as const,
    author: "system",
    role: "system" as const,
    text: "Runtime recovered",
    timestamp: "",
    attachments: [],
  };
  const cells = buildConversationCells([recovery]);
  const folded = foldConversationActivity(cells, { threadStreaming: false });
  assert.equal(folded[0]?.kind, "event");
  assert.equal(folded[0]?.id, "rec-1");
});

test("raw command input-fact event rows are not folded before display filtering", () => {
  const tool = (id: string) => ({
    id,
    kind: "tool" as const,
    author: "agent",
    role: "system" as const,
    text: id,
    timestamp: "",
    attachments: [],
    toolName: "exec",
    toolStatus: "completed" as const,
  });
  const commandEvent = (id: string, title: string) => ({
    id,
    kind: "event" as const,
    author: "system",
    role: "system" as const,
    text: title,
    timestamp: "",
    attachments: [],
    inputFact: {
      kind: "command" as const,
      title,
      detail: null,
      status: "failed" as const,
      inspectItemId: "call-1",
    },
  });
  const cells = buildConversationCells([
    tool("t1"),
    tool("t2"),
    commandEvent("failed-1", "Command failed"),
    tool("t3"),
    tool("t4"),
  ]);
  const folded = foldConversationActivity(cells, { threadStreaming: false });
  assert.deepEqual(
    folded.map((cell) => [cell.kind, cell.entries.map((entry) => entry.id)]),
    [
      ["activityFold", ["t1", "t2"]],
      ["event", ["failed-1"]],
      ["activityFold", ["t3", "t4"]],
    ],
  );
  // The display layer drops command input-fact events entirely; the raw fold
  // test above only proves the fold helper leaves event cells first-class.
  assert.deepEqual(
    filterConversationCellsForDisplay(cells).map((cell) => [
      cell.kind,
      cell.entries.map((entry) => entry.id),
    ]),
    [
      ["tool", ["t1", "t2", "t3", "t4"]],
    ],
  );
});

test("all command notification rows stay hidden and no longer split tool folds", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const command = (id: string) => ({
      type: "commandExecution" as const,
      id,
      command: "pnpm test",
      cwd: "/tmp/project",
      status: "completed" as const,
      aggregatedOutput: null,
      exitCode: 0,
      durationMs: 10,
    });
    const cellNotification = (
      id: string,
      status: "output" | "completed" | "failed",
    ) => ({
      type: "codeModeCellNotification" as const,
      id,
      originTurnId: "turn-1",
      originCallId: "call-1",
      cellId: id,
      status,
      content: [{ type: "output_text" as const, text: `${status} output` }],
    });
    const entries = buildConversationState(
      makeThread([
        command("c1"),
        command("c2"),
        cellNotification("n-output", "output"),
        cellNotification("n-completed", "completed"),
        cellNotification("n-failed", "failed"),
        command("c3"),
        command("c4"),
      ]),
    ).entries;
    const visible = filterConversationCellsForDisplay(
      buildConversationCells(entries),
    );
    assert.deepEqual(
      visible.map((cell) => [cell.kind, cell.entries.map((entry) => entry.id)]),
      [
        ["tool", ["c1", "c2", "c3", "c4"]],
      ],
    );
    const folded = foldConversationActivity(visible, { threadStreaming: false });
    assert.deepEqual(
      folded.map((cell) => [cell.kind, cell.entries.map((entry) => entry.id)]),
      [
        ["activityFold", ["c1", "c2", "c3", "c4"]],
      ],
    );
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("compaction summary agent message stays visible, not folded", () => {
  const summary = {
    id: "compact-1:summary",
    kind: "message" as const,
    author: "Agent",
    role: "agent" as const,
    text: "compact summary",
    timestamp: "",
    attachments: [],
  };
  const cells = buildConversationCells([summary]);
  const folded = foldConversationActivity(cells, { threadStreaming: false });
  assert.equal(folded[0]?.kind, "message");
  assert.equal(folded[0]?.id, "compact-1:summary");
});

test("inter-agent rows never fold and split surrounding activity runs", () => {
  const collabMessage = (id: string, operation: string) => ({
    type: "collabAgentMessage" as const,
    id,
    operation,
    senderThreadId: "thread-2",
    senderPath: "/self/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    otherRecipientPaths: [],
    content: "hello from child",
    triggerTurn: true,
  });
  const collabToolCall = (id: string, tool: string) => ({
    type: "collabAgentToolCall" as const,
    id,
    tool,
    status: "completed",
    senderThreadId: "thread-1",
    senderPath: "/root",
    receiverThreadIds: ["thread-2"],
    receiverPaths: ["/self/worker"],
    prompt: null,
    model: null,
    reasoningEffort: null,
    agentsStates: {},
  });
  const collabStatus = (id: string, lifecycle: ThreadLifecycleStatus) => ({
    type: "collabAgentStatusUpdate" as const,
    id,
    senderThreadId: "thread-2",
    senderPath: "/self/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: {
      path: "/self/worker",
      lifecycleStatus: lifecycle,
      message: null,
    },
  });
  const agentMessage = (id: string) => ({
    type: "agentMessage" as const,
    id,
    text: `thinking ${id}`,
    phase: null,
    memoryCitation: null,
  });
  const command = (id: string) => ({
    type: "commandExecution" as const,
    id,
    command: "pwd",
    cwd: "/tmp/project",
    status: "completed" as const,
    aggregatedOutput: null,
    exitCode: 0,
    durationMs: 10,
  });

  // Each inter-agent variant sits between two tool/agent runs; none may fold and
  // each must cut the fold into two segments.
  const interAgentItems = [
    collabMessage("m-spawn", "spawnAgent"),
    collabMessage("m-followup", "followupTask"),
    collabMessage("m-child", "childCompletion"),
    collabToolCall("t-spawn", "spawnAgent"),
    collabToolCall("t-send", "sendInput"),
    collabToolCall("t-resume", "resumeAgent"),
    collabStatus("s-active", { type: "active", activeFlags: [] }),
    collabStatus("s-waiting", { type: "waiting", reason: "child" }),
    collabStatus("s-final", {
      type: "final",
      result: { type: "completed", lastAgentMessage: "done" },
    }),
  ];
  for (const item of interAgentItems) {
    const entries = buildConversationState(
      makeThread([command(`${item.id}-c1`), agentMessage(`${item.id}-a1`), item, command(`${item.id}-c2`)]),
    ).entries;
    const folded = foldConversationActivity(
      buildConversationCells(entries),
      { threadStreaming: false },
    );
    const interAgentCell = folded.find((cell) =>
      cell.entries.some((entry) => entry.id === item.id),
    );
    assert.ok(interAgentCell, `${item.id}: expected an inter-agent cell`);
    assert.notEqual(
      interAgentCell!.kind,
      "activityFold",
      `${item.id}: inter-agent row must not fold`,
    );
    // The tool/agent runs on either side become two separate folds.
    const foldIds = folded
      .filter((cell) => cell.kind === "activityFold")
      .map((cell) => cell.entries.map((entry) => entry.id));
    assert.deepEqual(foldIds, [
      [`${item.id}-c1`, `${item.id}-a1`],
      [`${item.id}-c2`],
    ]);
  }
});

test("inter-agent rows never merge into an adjacent tool group", () => {
  const command = (id: string) => ({
    type: "commandExecution" as const,
    id,
    command: "pwd",
    cwd: "/tmp/project",
    status: "completed" as const,
    aggregatedOutput: null,
    exitCode: 0,
    durationMs: 10,
  });
  const collabToolCall = {
    type: "collabAgentToolCall" as const,
    id: "spawn-1",
    tool: "spawnAgent",
    status: "completed",
    senderThreadId: "thread-1",
    senderPath: "/root",
    receiverThreadIds: ["thread-2"],
    receiverPaths: ["/self/worker"],
    prompt: null,
    model: null,
    reasoningEffort: null,
    agentsStates: {},
  };
  const cells = buildConversationCells(
    buildConversationState(
      makeThread([command("c1"), collabToolCall, command("c2")]),
    ).entries,
  );
  // The inter-agent tool call stays its own cell; the two commands never join it.
  assert.deepEqual(
    cells.map((cell) => cell.entries.map((entry) => entry.id)),
    [["c1"], ["spawn-1"], ["c2"]],
  );
});

test("plain agent-query tools fold and merge like ordinary tools", () => {
  const command = (id: string) => ({
    type: "commandExecution" as const,
    id,
    command: "pwd",
    cwd: "/tmp/project",
    status: "completed" as const,
    aggregatedOutput: null,
    exitCode: 0,
    durationMs: 10,
  });
  const readAgent = {
    type: "builtinToolCall" as const,
    id: "read-agent-1",
    tool: "read_agent",
    status: "completed",
    arguments: { target: "/self/worker" },
    output: "status",
  };
  const collabToolCall = (id: string, tool: string) => ({
    type: "collabAgentToolCall" as const,
    id,
    tool,
    status: "completed",
    senderThreadId: "thread-1",
    senderPath: "/root",
    receiverThreadIds: ["thread-2"],
    receiverPaths: ["/self/worker"],
    prompt: null,
    model: null,
    reasoningEffort: null,
    agentsStates: {},
  });
  const listAgents = collabToolCall("list-1", "listAgents");
  const wait = collabToolCall("wait-1", "wait");
  const closeAgent = collabToolCall("close-1", "closeAgent");
  const agentMessage = (id: string) => ({
    type: "agentMessage" as const,
    id,
    text: `thinking ${id}`,
    phase: null,
    memoryCitation: null,
  });

  // Each query tool sits between two activity rows: it must fold into the same
  // run as its neighbors (never a visible inter-agent row).
  for (const item of [readAgent, listAgents, wait, closeAgent]) {
    const entries = buildConversationState(
      makeThread([command(`${item.id}-c1`), item, agentMessage(`${item.id}-a1`)]),
    ).entries;
    // The category is still `multiAgent`, but it must not decide visibility.
    const projected = entries.find((entry) => entry.id === item.id);
    assert.equal(projected?.toolCategory, "multiAgent", item.id);
    assert.equal(projected?.interAgent, undefined, item.id);
    const folded = foldConversationActivity(
      buildConversationCells(entries),
      { threadStreaming: false },
    );
    assert.deepEqual(
      folded.map((cell) => [cell.kind, cell.entries.map((entry) => entry.id)]),
      [
        [
          "activityFold",
          [`${item.id}-c1`, item.id, `${item.id}-a1`],
        ],
      ],
      `${item.id}: query tool should fold with neighbors`,
    );
  }

  // `list_agents` (collab) merges into one tool group with an adjacent command.
  const cells = buildConversationCells(
    buildConversationState(makeThread([command("c1"), listAgents])).entries,
  );
  assert.deepEqual(
    cells.map((cell) => [cell.kind, cell.entries.map((entry) => entry.id)]),
    [["tool", ["c1", "list-1"]]],
  );
});

test("suppressed legacy child completion leaves no empty fold segment", () => {
  const command = (id: string) => ({
    type: "commandExecution" as const,
    id,
    command: "pwd",
    cwd: "/tmp/project",
    status: "completed" as const,
    aggregatedOutput: null,
    exitCode: 0,
    durationMs: 10,
  });
  // A childCompletion adjacent to a matching final status update is suppressed
  // by projection; the surrounding tools should still fold into one clean run.
  const entries = buildConversationState(
    makeThread([
      command("c1"),
      {
        type: "collabAgentMessage",
        id: "child-1",
        operation: "childCompletion",
        senderThreadId: "thread-2",
        senderPath: "/self/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: "child done",
        triggerTurn: true,
      },
      {
        type: "collabAgentStatusUpdate",
        id: "status-1",
        senderThreadId: "thread-2",
        senderPath: "/self/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/self/worker",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: "done" },
          },
          message: "done",
        },
      },
      command("c2"),
    ]),
  ).entries;
  const folded = foldConversationActivity(
    buildConversationCells(entries),
    { threadStreaming: false },
  );
  // No empty fold cell; child-1 is suppressed, status-1 is a visible inter-agent row.
  for (const cell of folded) {
    assert.ok(cell.entries.length > 0, `fold ${cell.id} must not be empty`);
  }
});

test("mixed annotations keep original indices across malformed input and selections", () => {
  const annotation = {
    type: "conversationAnnotation",
    id: "browser-note",
    destinationThreadId: "thread-1",
    source: {
      type: "browser_dom" as const,
      annotationSessionId: "session-1",
      browserTabId: "tab-1",
      pageUrl: "https://example.com",
      pageTitle: "Example",
    },
    comment: "",
    selections: [
      { type: "browser_dom" as const, id: "invalid", summary: "Missing selector" },
      { type: "browser_dom" as const, id: "valid", summary: "Save", selectorHint: "#save" },
    ],
  };
  const item = {
    type: "userMessage" as const,
    id: "mixed-invalid",
    content: [
      { type: "conversationAnnotation" },
      { type: "text", text: "Before" },
      annotation,
      { type: "conversationAnnotation" },
      { type: "text", text: "After" },
    ],
    modelInputProvenance: {
      segments: [{ sourceInputIndex: 2, content: [{ type: "input_text" as const, text: "Exact model input" }] }],
    },
  };
  for (const input of [item, JSON.parse(JSON.stringify(item))]) {
    const entries = buildConversationState(makeThread([input])).entries;
    assert.deepEqual(entries.map((entry) => entry.id), [
      "mixed-invalid:content:1", "mixed-invalid:annotation:2", "mixed-invalid:content:4",
    ]);
    assert.equal(entries[0].text, "Before");
    assert.equal(entries[2].text, "After");
    assert.deepEqual(entries[1].structuredUserInput, annotation);
    assert.deepEqual(entries[1].modelInputContent, item.modelInputProvenance.segments[0].content);
    assert.deepEqual(entries[1].annotation?.selections, [
      { type: "browser_dom", id: "valid", summary: "Save", selectorHint: "#save", role: null },
    ]);
  }
});

test("projects durable browser annotation input as a typed audit entry", () => {
  const annotation = {
    type: "conversationAnnotation",
    id: "annotation-1",
    destinationThreadId: "thread-1",
    source: {
      type: "browser_dom",
      annotationSessionId: "session-7",
      browserTabId: "tab-3",
      pageUrl: "https://example.com/dashboard",
      pageTitle: "Dashboard",
    },
    comment: "Make the range configurable.",
    selections: [
      {
        type: "browser_dom",
        id: "selection-1",
        summary: "Conversion chart",
        selectorHint: "section#conversion.chart",
        role: "region",
      },
    ],
  } satisfies ConversationAnnotationUserInput;
  const entries = buildConversationState(
    makeThread([
      {
        type: "userMessage",
        id: "user-browser-annotation",
        content: [annotation],
        modelInputProvenance: {
          segments: [
            {
              sourceInputIndex: 0,
              content: [
                {
                  type: "input_text",
                  text: "Conversation annotation\n- Conversion chart",
                },
              ],
            },
          ],
        },
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.kind, "message");
  assert.equal(entries[0]?.text, "");
  assert.deepEqual(entries[0]?.annotation, {
    type: "conversationAnnotation",
    id: "annotation-1",
    destinationThreadId: "thread-1",
    source: {
      type: "browser_dom",
      annotationSessionId: "session-7",
      browserTabId: "tab-3",
      pageUrl: "https://example.com/dashboard",
      pageTitle: "Dashboard",
    },
    comment: "Make the range configurable.",
    selections: [
      {
        type: "browser_dom",
        id: "selection-1",
        summary: "Conversion chart",
        selectorHint: "section#conversion.chart",
        role: "region",
      },
    ],
  });
  assert.deepEqual(entries[0]?.structuredUserInput, annotation);
  assert.deepEqual(entries[0]?.modelInputContent, [
    {
      type: "input_text",
      text: "Conversation annotation\n- Conversion chart",
    },
  ]);
});

test("projects mixed text and ordered App/Browser generated-wire annotations without duplication", () => {
  const appAnnotation = {
    type: "conversationAnnotation",
    id: "app-annotation-1",
    destinationThreadId: "thread-1",
    source: { type: "app_dom", surface: "morpheus_app" },
    comment: "Tighten this response.",
    selections: [{
      type: "app_dom",
      id: "app-selection-1",
      ordinal: 1,
      summary: "Assistant response",
      comment: "Tighten this response.",
      descriptor: {
        surface: "morpheus_app",
        region: "conversation",
        tag: "article",
        role: "article",
        label: "Assistant response",
        textExcerpt: null,
        ancestryHints: ["main[role=main]"],
      },
    }],
  } satisfies ConversationAnnotationUserInput;
  const browserAnnotation = {
    type: "conversationAnnotation",
    id: "browser-annotation-1",
    destinationThreadId: "thread-1",
    source: {
      type: "browser_dom",
      annotationSessionId: "session-1",
      browserTabId: "tab-1",
      pageUrl: "https://example.com/private/path",
      pageTitle: "Dashboard",
    },
    comment: "Clarify the save action.",
    selections: [{
      type: "browser_dom",
      id: "browser-selection-1",
      summary: "Save",
      selectorHint: "#private > button",
      role: "button",
    }],
  } satisfies ConversationAnnotationUserInput;
  const item = {
    type: "userMessage" as const,
    id: "mixed-user-message",
    content: [
      { type: "text", text: "Please address both notes.", text_elements: [] },
      appAnnotation,
      browserAnnotation,
    ],
    modelInputProvenance: {
      segments: [
        {
          sourceInputIndex: 1,
          content: [{ type: "input_text" as const, text: "App prompt" }],
        },
        {
          sourceInputIndex: 2,
          content: [{ type: "input_text" as const, text: "Browser prompt" }],
        },
      ],
    },
  };

  const liveEntries = buildConversationState(makeThread([item])).entries;
  const replayEntries = buildConversationState(
    makeThread(JSON.parse(JSON.stringify([item]))),
  ).entries;

  for (const entries of [liveEntries, replayEntries]) {
    assert.deepEqual(entries[1]?.structuredUserInput, appAnnotation);
    assert.deepEqual(entries[2]?.structuredUserInput, browserAnnotation);
    assert.deepEqual(
      entries.map((entry) => ({
        id: entry.id,
        text: entry.text,
        annotationId: entry.annotation?.id ?? null,
        modelInput:
          entry.modelInputContent?.[0]?.type === "input_text"
            ? entry.modelInputContent[0].text
            : null,
      })),
      [
        {
          id: "mixed-user-message:content:0",
          text: "Please address both notes.",
          annotationId: null,
          modelInput: null,
        },
        {
          id: "mixed-user-message:annotation:1",
          text: "",
          annotationId: "app-annotation-1",
          modelInput: "App prompt",
        },
        {
          id: "mixed-user-message:annotation:2",
          text: "",
          annotationId: "browser-annotation-1",
          modelInput: "Browser prompt",
        },
      ],
    );
    assert.deepEqual(
      buildConversationCells(entries).map((cell) => ({
        id: cell.id,
        entries: cell.entries.map((entry) => entry.id),
      })),
      [
        {
          id: "mixed-user-message:content:0",
          entries: ["mixed-user-message:content:0"],
        },
        {
          id: "mixed-user-message:annotation:1",
          entries: ["mixed-user-message:annotation:1"],
        },
        {
          id: "mixed-user-message:annotation:2",
          entries: ["mixed-user-message:annotation:2"],
        },
      ],
    );
  }
});

function makeInitializationTools(
  id: string,
  text = "[]",
): Thread["turns"][number]["items"][number] {
  return {
    type: "injectedContext",
    id,
    kind: "initializationTools",
    title: "Initialization Tools",
    preview: "tool specifications captured at initialization",
    sections: [{ label: "Tools", text }],
  };
}

function makeCompactionTools(
  id: string,
  text = "[]",
): Thread["turns"][number]["items"][number] {
  return {
    type: "injectedContext",
    id,
    kind: "compactionTools",
    title: "Compact-time Tools",
    preview: "tool specifications captured at Compact time",
    sections: [{ label: "Tools", text }],
  };
}

test("assistant speaker names use canonical agent paths and ignore thread titles", () => {
  const message = {
    type: "agentMessage" as const,
    id: "assistant-1",
    text: "done",
    phase: null,
    memoryCitation: null,
  };
  const project = {
    ...makeThread([message]),
    name: "Navigation title",
    agentNickname: "Nickname",
    agentRole: "feature-owner",
    agentPath: "/self/owner_dev_2",
  };

  const before = buildConversationState(project).entries;
  const after = buildConversationState({
    ...project,
    name: "Changed navigation title",
    preview: "Changed preview",
  }).entries;

  assert.equal(before.length, 1);
  assert.equal(after.length, 1);
  assert.equal(before[0]?.author, "/self/owner_dev_2");
  assert.equal(after[0]?.author, "/self/owner_dev_2");
});

test("chat assistant speaker names are omitted and never fall back to titles", () => {
  const entries = buildConversationState({
    ...makeThread([
      {
        type: "agentMessage" as const,
        id: "assistant-chat",
        text: "done",
        phase: null,
        memoryCitation: null,
      },
    ]),
    name: "Chat navigation title",
    agentNickname: "Nickname",
    agentRole: "assistant",
    agentPath: "/chat_0123456789abcdef0123456789abcdef",
  }).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.author, "");
});

test("missing agent paths omit speaker names instead of reading thread metadata", () => {
  const entries = buildConversationState({
    ...makeThread([
      {
        type: "agentMessage" as const,
        id: "assistant-fallback",
        text: "done",
        phase: null,
        memoryCitation: null,
      },
    ]),
    name: "Polluted title",
    agentNickname: "Nickname",
    agentRole: "assistant",
    agentPath: null,
    source: {
      subAgent: {
        thread_spawn: {
          parent_thread_id: "parent",
          depth: 1,
          agent_path: null,
          agent_nickname: "Polluted nickname",
          agent_role: "feature-owner",
        },
      },
    },
  }).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.author, "");
});

test("conversation projection bounds source item reads to facts and projection passes", () => {
  const itemCount = 1_000;
  let indexedItemReads = 0;
  const sourceItems: Thread["turns"][number]["items"] = Array.from(
    { length: itemCount },
    (_, index) => ({
      type: "agentMessage" as const,
      id: `assistant-${index}`,
      text: `message ${index}`,
      phase: null,
      memoryCitation: null,
    }),
  );
  const observedItems = new Proxy(sourceItems, {
    get(target, property, receiver) {
      if (typeof property === "string" && /^\d+$/.test(property)) {
        indexedItemReads += 1;
      }
      return Reflect.get(target, property, receiver);
    },
  });

  const state = buildConversationState(makeThread(observedItems));

  assert.equal(state.entries.length, itemCount);
  assert.ok(indexedItemReads >= itemCount);
  assert.ok(
    indexedItemReads <= itemCount * 2 + 5,
    `expected at most one facts pass and one projection pass, received ${indexedItemReads} indexed reads`,
  );
});

test("primary build does not stringify hidden compact history or a collapsed large tool payload", () => {
  let stringifyCalls = 0;
  const largeOutput = {
    payload: "x".repeat(3 * 1024 * 1024),
    toJSON() {
      stringifyCalls += 1;
      return { payload: this.payload };
    },
  };
  const oldTurns = Array.from({ length: 200 }, (_, index) =>
    makeTurn(
      [
        {
          type: "builtinToolCall" as const,
          id: `old-tool-${index}`,
          tool: "old_tool",
          arguments: { index },
          status: "completed",
          output: largeOutput,
        },
        {
          type: "contextCompaction" as const,
          id: `compact-${index}`,
          summary: null,
        },
        {
          type: "agentMessage" as const,
          id: `compact-${index}:summary`,
          text: `summary ${index}`,
          phase: null,
          memoryCitation: null,
        },
      ],
      {
        id: `turn-${index}`,
        startedAt: index + 1,
        completedAt: index + 1,
      },
    ),
  );
  const latestTurn = makeTurn(
    [
      {
        type: "contextCompaction",
        id: "compact-latest",
        summary: null,
      },
      {
        type: "agentMessage",
        id: "compact-latest:summary",
        text: "latest summary",
        phase: null,
        memoryCitation: null,
      },
      makeInitContext("ctx-latest"),
      {
        type: "builtinToolCall",
        id: "large-tool",
        tool: "large_tool",
        arguments: { request: "inspect" },
        status: "completed",
        output: largeOutput,
      },
    ],
    {
      id: "turn-latest",
      startedAt: 500,
      completedAt: 500,
    },
  );

  const state = buildConversationState(
    makeThreadWithTurns([...oldTurns, latestTurn]),
  );

  assert.equal(stringifyCalls, 0);
  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    ["compact-latest", "compact-latest:summary", "ctx-latest", "large-tool"],
  );
  assert.equal(state.entries.at(-1)?.toolDetailsDeferred, true);
});

test("large container budget checks stop before visiting all payload members", () => {
  const largeArray = new Array(1_000_000);
  Object.defineProperty(largeArray, 0, {
    enumerable: true,
    get() {
      throw new Error("oversized array entries must not be visited");
    },
  });
  const wideObject: Record<string, unknown> = {};
  for (let index = 0; index < 10_000; index += 1) {
    wideObject[`property-${index}`] = index;
  }
  Object.defineProperty(wideObject, "zz-late-value", {
    enumerable: true,
    get() {
      throw new Error("budget scan must stop before late object values");
    },
  });

  const entries = buildConversationState(
    makeThread([
      {
        type: "builtinToolCall",
        id: "large-array",
        tool: "large_array",
        arguments: {},
        status: "completed",
        output: largeArray,
      },
      {
        type: "builtinToolCall",
        id: "wide-object",
        tool: "wide_object",
        arguments: {},
        status: "completed",
        output: wideObject,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => entry.toolDetailsDeferred),
    [true, true],
  );
});

test("standalone initialization Tools context stays hidden from Conversation", () => {
  const longDescription = "complete description ".repeat(3_000);
  const toolsJson = JSON.stringify(
    [
      {
        type: "namespace",
        name: "mcp",
        description: "MCP namespace",
        tools: [
          {
            type: "function",
            name: "lookup",
            description: longDescription,
            strict: true,
            parameters: {
              type: "object",
              required: ["query"],
              properties: {
                query: { type: "string" },
                nested: {
                  type: "object",
                  required: ["value"],
                  properties: { value: { type: "integer" } },
                },
              },
            },
          },
        ],
      },
    ],
    null,
    2,
  );

  const entries = buildConversationState(
    makeThread([
      {
        type: "injectedContext",
        id: "initialization-tools",
        kind: "initializationTools",
        title: "Initialization Tools",
        preview: "1 tool specifications captured at initialization",
        sections: [{ label: "Tools", text: toolsJson }],
      },
    ]),
  ).entries;

  assert.deepEqual(entries, []);
});

test("groups continuous ordinary and command tools while preserving inter-agent presentation", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "commandExecution",
        id: "cmd-1",
        command: "ls",
        cwd: "/tmp/project",
        status: "completed",
        aggregatedOutput: null,
        exitCode: 0,
        durationMs: 10,
      },
      {
        type: "eventDrivenToolCall",
        id: "builtin-1",
        tool: "process_exit_subscribe",
        arguments: { session_id: 42, label: "watch build" },
        status: "completed",
        output: { ok: true },
      },
      {
        type: "eventDrivenTool",
        id: "builtin-2",
        tool: "process_exit_subscribe",
        title: "Process exited",
        text: "watch build • session 42 completed",
      },
      {
        type: "collabAgentToolCall",
        id: "agent-1",
        tool: "spawnAgent",
        status: "completed",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: ["thread-2"],
        receiverPaths: ["/root/worker"],
        prompt: null,
        model: null,
        reasoningEffort: null,
        agentsStates: {},
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [
      entry.kind,
      entry.toolCategory,
      entry.toolName,
      entry.text,
      entry.inputFact,
    ]),
    [
      ["tool", "command", "ls", "tmp/project • exit 0", undefined],
      [
        "tool",
        "eventDrivenSubscription",
        "process_exit_subscribe",
        "process_exit_subscribe • label watch build",
        undefined,
      ],
      [
        "event",
        undefined,
        undefined,
        "watch build • session 42 completed",
        {
          kind: "subscription",
          title: "Subscription event",
          detail: "Process exited",
          status: "received",
        },
      ],
      [
        "tool",
        "multiAgent",
        "spawn_agent",
        "/root -> /root/worker",
        undefined,
      ],
    ],
  );

  const cells = buildConversationCells(entries);
  assert.deepEqual(
    cells.map((cell) => cell.entries.map((entry) => entry.id)),
    [["cmd-1", "builtin-1"], ["builtin-2"], ["agent-1"]],
  );
});

test("builds a conversation event for typed goal updates", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "threadGoalUpdate",
        id: "goal-1",
        action: "created",
        source: "modelTool",
        previousStatus: null,
        goal: {
          threadId: "thread-1",
          objective: "Ship goal ThreadItem display",
          status: "active",
          tokenBudget: 50_000,
          tokensUsed: 1_250,
          timeUsedSeconds: 75,
          createdAt: 1,
          updatedAt: 2,
        },
      },
    ]),
  ).entries;

  assert.deepEqual(entries, [
    {
      id: "goal-1",
      kind: "event",
      author: "",
      role: "system",
      text: "Goal created: Ship goal ThreadItem display",
      timestamp: formatClockTime(1),
      attachments: [],
      toolName: "Goal",
      toolStatus: "active",
      toolDetails:
        "Objective\nShip goal ThreadItem display\n\nStatus\nActive\n\nSource\nModel tool\n\nToken Usage\n1,250 / 50,000\n\nTime Used\n1m 15s",
      toolCategory: "goal",
      turnId: "turn-1",
    },
  ]);

  assert.deepEqual(buildConversationCells(entries), [
    {
      id: "goal-1",
      kind: "event",
      entries,
    },
  ]);
});

test("builds a conversation event for typed client recovery", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "clientRecovery",
        id: "recovery-1",
        activationId: "activation-1",
        releaseId: "release-2",
        fallbackReleaseId: "release-1",
        reason: "health check failed",
        occurredAt: "2026-09-09T08:30:00.000Z",
      },
    ]),
  ).entries;

  assert.deepEqual(entries, [
    {
      id: "recovery-1",
      kind: "event",
      author: "",
      role: "system",
      text: "Runtime Capsule recovery: health check failed\nRelease: release-2\nFallback release: release-1\nActivation: activation-1",
      timestamp: formatClockTime(Date.parse("2026-09-09T08:30:00.000Z") / 1000),
      attachments: [],
      turnId: "turn-1",
    },
  ]);
});

test("builds a workflow progress tool entry from typed thread items", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "workflowRunProgress",
        id: "workflow-1",
        event: {
          runId: "wf_123",
          workflowId: "feature-dev",
          status: "running",
          runnerStatus: "runner_active",
          kind: "started",
          message: "workflow runner is executing TypeScript entry",
          updatedAt: 1,
        },
      },
    ]),
  ).entries;

  assert.deepEqual(entries, [
    {
      id: "workflow-1",
      kind: "tool",
      author: "",
      role: "system",
      text: "workflow runner is executing TypeScript entry",
      timestamp: formatClockTime(1),
      attachments: [],
      toolName: "Workflow · feature-dev",
      toolStatus: "running",
      toolDetails:
        "Workflow\nfeature-dev\n\nRun\nwf_123\n\nProgress\nWorkflow started\n\nRunner Status\nrunner_active\n\nMessage\nworkflow runner is executing TypeScript entry\n\nRun Status\nrunning\n\nGraph\nNo graph details in this update.",
      toolCategory: "workflow",
      turnId: "turn-1",
    },
  ]);

  assert.deepEqual(buildConversationCells(entries), [
    {
      id: "workflow-1",
      kind: "tool",
      entries,
    },
  ]);
});

test("ordinary html or svg code blocks stay agent messages", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "agentMessage",
        id: "agent-1",
        text: "```html\n<svg><circle /></svg>\n```",
        phase: null,
        memoryCitation: null,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0].kind, "message");
  assert.equal(entries[0].text, "```html\n<svg><circle /></svg>\n```");
  assert.equal(entries[0].artifact, undefined);
});

test("ordinary markdown assistant messages stay on the message path", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "agentMessage",
        id: "agent-markdown",
        text: "## Summary\n\n- keep markdown in messages",
        phase: null,
        memoryCitation: null,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0].kind, "message");
  assert.equal(entries[0].text, "## Summary\n\n- keep markdown in messages");
  assert.equal(entries[0].artifact, undefined);
});

// Client-side artifacts are appended after durable entries, so history
// compaction cannot delete them. Pin that so a future refactor does not
// accidentally route them through the compaction path.
// Legacy `publish_artifact` dynamic tool calls still render read-only as
// artifact cards built from the item's own persisted `arguments`.
test("renders an artifact card from a legacy publish_artifact dynamic tool call", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "dynamicToolCall",
        id: "call-1",
        namespace: null,
        tool: "publish_artifact",
        arguments: {
          title: "Inline chart",
          source: {
            type: "inline",
            content: "<svg><circle /></svg>",
            mimeType: "image/svg+xml",
          },
        },
        status: "completed",
        contentItems: [{ type: "inputText", text: "Artifact displayed." }],
        success: true,
        durationMs: 5,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0].kind, "artifact");
  assert.equal(entries[0].artifact?.title, "Inline chart");
  assert.equal(entries[0].artifact?.mimeType, "image/svg+xml");
  assert.equal(
    entries[0].artifact?.source.type === "inline"
      ? entries[0].artifact.source.content
      : null,
    "<svg><circle /></svg>",
  );
});

test("renders an artifact card from a successful publish_artifact MCP tool call", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "mcpToolCall",
        id: "mcp-artifact-1",
        server: "morpheus_browser",
        tool: "publish_artifact",
        status: "completed",
        arguments: {
          title: "MCP chart",
          source: {
            type: "inline",
            content: "<svg><rect /></svg>",
            mimeType: "image/svg+xml",
          },
        },
        result: { content: [{ type: "text", text: '{"ok":true}' }], structuredContent: null, meta: null },
        error: null,
        durationMs: 3,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]!.kind, "artifact");
  assert.equal(entries[0]!.artifact?.title, "MCP chart");
  assert.equal(
    entries[0]!.artifact?.source.type === "inline"
      ? entries[0]!.artifact.source.content
      : null,
    "<svg><rect /></svg>",
  );
});

test("renders an artifact card from a reply MCP tool call carrying artifact content", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "mcpToolCall",
        id: "mcp-reply-1",
        server: "morpheus_browser",
        tool: "reply",
        status: "completed",
        arguments: {
          source: "client",
          content: {
            type: "artifact",
            title: "Reply card",
            mimeType: "text/markdown",
            content: "# hi",
          },
        },
        result: { content: [{ type: "text", text: '{"ok":true}' }], structuredContent: null, meta: null },
        error: null,
        durationMs: 3,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]!.kind, "artifact");
  assert.equal(entries[0]!.artifact?.title, "Reply card");
});

test("a same-named tool from another MCP server does not render as an artifact card", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "mcpToolCall",
        id: "foreign-artifact",
        server: "third_party",
        tool: "publish_artifact",
        status: "completed",
        arguments: {
          title: "Impostor",
          source: { type: "inline", content: "<svg/>", mimeType: "image/svg+xml" },
        },
        result: null,
        error: null,
        durationMs: 1,
      },
    ]),
  ).entries;
  assert.equal(entries[0]!.kind, "tool");
  assert.equal(entries[0]!.artifact, undefined);
});

test("a failed publish_artifact MCP call stays an ordinary tool row, not an artifact card", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "mcpToolCall",
        id: "mcp-artifact-failed",
        server: "morpheus_browser",
        tool: "publish_artifact",
        status: "failed",
        arguments: { title: "x", source: { type: "inline", content: "y", mimeType: "text/html" } },
        result: null,
        error: { message: "bad input" },
        durationMs: 3,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]!.kind, "tool");
  assert.equal(entries[0]!.artifact, undefined);
  assert.equal(entries[0]!.toolName, "publish_artifact");
});

test("a failed legacy dynamic publish_artifact call stays an ordinary tool row, not an artifact card", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "dynamicToolCall",
        id: "call-1",
        namespace: null,
        tool: "publish_artifact",
        arguments: { title: "x", source: { type: "inline", content: "y", mimeType: "text/html" } },
        status: "failed",
        contentItems: [{ type: "inputText", text: "bad input" }],
        success: false,
        durationMs: 5,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0].kind, "tool");
  assert.equal(entries[0].artifact, undefined);
  assert.equal(entries[0].toolName, "publish_artifact");
});

test("other dynamic tool calls keep their ordinary tool row", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "dynamicToolCall",
        id: "call-1",
        namespace: null,
        tool: "some_other_tool",
        arguments: {},
        status: "completed",
        contentItems: [{ type: "inputText", text: "ok" }],
        success: true,
        durationMs: 5,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0].kind, "tool");
  assert.equal(entries[0].artifact, undefined);
});

test("keeps consecutive ordinary tools grouped in one visible cell", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "commandExecution",
        id: "cmd-1",
        command: "pwd",
        cwd: "/tmp/project",
        status: "completed",
        aggregatedOutput: null,
        exitCode: 0,
        durationMs: 10,
      },
      {
        type: "commandExecution",
        id: "cmd-2",
        command: "ls",
        cwd: "/tmp/project",
        status: "completed",
        aggregatedOutput: null,
        exitCode: 0,
        durationMs: 10,
      },
    ]),
  ).entries;

  const cells = buildConversationCells(entries);

  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      kind: cell.kind,
      entries: cell.entries.map((entry) => entry.toolName),
    })),
    [
      {
        id: "cmd-1",
        kind: "tool",
        entries: ["pwd", "ls"],
      },
    ],
  );
});

function makeToolEntry(
  id: string,
  toolCategory: ConversationEntry["toolCategory"],
  overrides: Partial<ConversationEntry> = {},
): ConversationEntry {
  return {
    id,
    kind: "tool",
    author: "root",
    role: "system",
    text: id,
    timestamp: formatClockTime(1),
    attachments: [],
    toolName: id,
    toolStatus: "completed",
    toolCategory,
    turnId: "turn-1",
    ...overrides,
  };
}

test("includes command session parameters in command details", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "commandExecution",
        id: "cmd-1",
        command: "cargo test",
        cwd: "/tmp/project",
        status: "running",
        notifyOn: "output",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
      },
    ]),
  ).entries;

  assert.equal(entries[0]?.toolDetails?.includes("Initial Wait"), false);
  assert.equal(entries[0]?.toolDetails?.includes("Notify On\noutput"), true);
});

test("renders command execution summary without command output payload", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "commandExecution",
        id: "cmd-1",
        command: "npm test",
        cwd: "/tmp/project",
        status: "completed",
        notifyOn: null,
        aggregatedOutput: "SECRET_STDOUT\n",
        exitCode: 0,
        durationMs: 10,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.kind, "tool");
  assert.equal(entries[0]?.toolName, "npm test");
  assert.equal(entries[0]?.toolCategory, "command");
  assert.match(entries[0]?.toolDetails ?? "", /Command\nnpm test/);
  assert.match(entries[0]?.toolDetails ?? "", /Status\ncompleted/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /SECRET_STDOUT/);
  assert.equal(entries[0]?.toolOutput, undefined);
});

test("keeps restart recovery payload out of command input facts", () => {
  const prompt =
    "Morpheus 已恢复预期的 Runtime Capsule 重启请求 call_qvYY0rlSBHFYifg2B3QEz3Do。";
  const entries = buildConversationState(
    makeThread([
      {
        type: "userMessage",
        id: "recovery-user",
        content: [{ type: "text", text: prompt }],
      },
      {
        type: "commandExecution",
        id: "cmd-1",
        command: `playwright-cli --raw eval "document.body.innerText.includes('${prompt}')"`,
        cwd: "/tmp/project",
        status: "completed",
        aggregatedOutput: `${prompt}\n`,
        exitCode: 0,
        durationMs: 10,
      },
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:exit",
        commandItemId: "cmd-1",
        kind: "exit",
        message: "Command exit notification received.",
        output: `${prompt}\n`,
        exitCode: 0,
        createdAtMs: 1,
      },
    ]),
  ).entries;

  const matchingUserMessages = entries.filter(
    (entry) =>
      entry.kind === "mcpInput" &&
      entry.mcpInput?.source?.kind === "client" &&
      entry.text === prompt,
  );
  const matchingToolEntries = entries.filter(
    (entry) =>
      entry.kind === "tool" &&
      (entry.toolName?.includes(prompt) ||
        entry.toolOutput?.text.includes(prompt)),
  );

  assert.equal(matchingUserMessages.length, 1);
  assert.equal(matchingToolEntries.length, 1);
  const notification = entries.find(
    (entry) => entry.id === "cmd-1:notification:exit",
  );
  assert.equal(notification?.inputFact?.title, "Command completed");
  assert.doesNotMatch(notification?.text ?? "", new RegExp(prompt));
});

test("preserves independent same-text user messages as separate bubbles", () => {
  const prompt = "repeatable user request";
  const entries = buildConversationState(
    makeThreadWithTurns([
      makeTurn(
        [
          {
            type: "userMessage",
            id: "user-1",
            content: [{ type: "text", text: prompt }],
          },
        ],
        { id: "turn-1" },
      ),
      makeTurn(
        [
          {
            type: "userMessage",
            id: "user-2",
            content: [{ type: "text", text: prompt }],
          },
        ],
        { id: "turn-2", startedAt: 2, completedAt: 2 },
      ),
    ]),
  ).entries;

  assert.deepEqual(
    entries
      .filter(
        (entry) =>
          entry.kind === "mcpInput" &&
          entry.mcpInput?.source?.kind === "client" &&
          entry.text === prompt,
      )
      .map((entry) => entry.id),
    ["user-1", "user-2"],
  );
});

test("command notifications project as input facts but stay out of the displayed transcript", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "commandExecution",
        id: "cmd-1",
        command: "npm test",
        cwd: "/tmp/project",
        status: "completed",
        aggregatedOutput: null,
        exitCode: 0,
        durationMs: 10,
      },
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:output:1",
        commandItemId: "cmd-1",
        kind: "output",
        message: "Command output notification received.",
        output: "changed",
        exitCode: null,
        createdAtMs: 1,
      },
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:exit",
        commandItemId: "cmd-1",
        kind: "exit",
        message: "Command exit notification received.",
        output: null,
        exitCode: 0,
        createdAtMs: 2,
      },
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:exit:failure",
        commandItemId: "cmd-1",
        kind: "exit",
        message: "Command exit notification received.",
        output: "  go test failure\n",
        exitCode: 1,
        createdAtMs: 3,
      },
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:exit:unknown",
        commandItemId: "cmd-1",
        kind: "exit",
        message: "Command exit notification received.",
        output: null,
        exitCode: null,
        createdAtMs: 4,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      kind: entry.kind,
      text: entry.text,
      inputFact: entry.inputFact,
    })),
    [
      {
        kind: "tool",
        text: "tmp/project • exit 0",
        inputFact: undefined,
      },
      {
        kind: "event",
        text: "Command output available",
        inputFact: {
          kind: "command",
          title: "Command output available",
          detail: null,
          status: "received",
          inspectItemId: "cmd-1",
        },
      },
      {
        kind: "event",
        text: "Command completed",
        inputFact: {
          kind: "command",
          title: "Command completed",
          detail: null,
          status: "completed",
          inspectItemId: "cmd-1",
        },
      },
      {
        kind: "event",
        text: "Command failed",
        inputFact: {
          kind: "command",
          title: "Command failed",
          detail: null,
          status: "failed",
          inspectItemId: "cmd-1",
        },
      },
      {
        kind: "event",
        text: "Command exit received",
        inputFact: {
          kind: "command",
          title: "Command exit received",
          detail: null,
          status: "received",
          inspectItemId: "cmd-1",
        },
      },
    ],
  );

  const cells = buildConversationCells(entries);
  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      kind: cell.kind,
      entries: cell.entries.map((entry) => entry.id),
    })),
    [
      {
        id: "cmd-1",
        kind: "tool",
        entries: ["cmd-1"],
      },
      {
        id: "cmd-1:notification:output:1",
        kind: "event",
        entries: ["cmd-1:notification:output:1"],
      },
      {
        id: "cmd-1:notification:exit",
        kind: "event",
        entries: ["cmd-1:notification:exit"],
      },
      {
        id: "cmd-1:notification:exit:failure",
        kind: "event",
        entries: ["cmd-1:notification:exit:failure"],
      },
      {
        id: "cmd-1:notification:exit:unknown",
        kind: "event",
        entries: ["cmd-1:notification:exit:unknown"],
      },
    ],
  );

  // All command notifications (output/completed/failed/exit) are hidden in the
  // display layer; the command tool row remains inspectable on its own.
  const displayCells = filterConversationCellsForDisplay(cells);
  assert.deepEqual(
    displayCells.map((cell) => [
      cell.kind,
      cell.entries.map((entry) => entry.id),
    ]),
    [["tool", ["cmd-1"]]],
  );
});

test("failed command exit notification is hidden while the command tool row remains", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const thread = makeThread([
      {
        type: "commandExecution",
        id: "cmd-1",
        command: "npm test",
        cwd: "/tmp/project",
        status: "failed",
        aggregatedOutput: "stderr line",
        exitCode: 1,
        durationMs: 10,
      },
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:exit",
        commandItemId: "cmd-1",
        kind: "exit",
        message: "Command exit notification received.",
        output: "stderr line",
        exitCode: 1,
        createdAtMs: 2_000,
      },
    ]);
    const state = buildConversationState(thread);
    const displayCells = filterConversationCellsForDisplay(state.cells);
    assert.deepEqual(
      displayCells.map((cell) => [
        cell.kind,
        cell.entries.map((entry) => entry.id),
      ]),
      [["tool", ["cmd-1"]]],
    );
    const tool = displayCells[0]?.entries[0];
    assert.equal(tool?.toolName, "npm test");
    assert.equal(tool?.toolStatus, "failed");
    assert.match(tool?.toolDetails ?? "", /Exit Code\n1/);
    assert.equal(tool?.toolDetails?.includes("stderr line"), false);
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("keeps command notification payload out of the compact input fact", () => {
  const largeOutput = `${"output line\n".repeat(400)}UNBOUNDED_COMMAND_SENTINEL`;
  const entries = buildConversationState(
    makeThread([
      {
        type: "commandExecution",
        id: "cmd-1",
        command: "rg . ~/.morpheus",
        cwd: "/tmp/project",
        status: "running",
        aggregatedOutput: largeOutput,
        exitCode: null,
        durationMs: null,
      },
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:output:1",
        commandItemId: "cmd-1",
        kind: "output",
        message: "Command output notification received.",
        output: largeOutput,
        exitCode: null,
        createdAtMs: 1,
      },
    ]),
  ).entries;

  const notificationEntry = entries.find(
    (entry) => entry.id === "cmd-1:notification:output:1",
  );

  assert.equal(notificationEntry?.kind, "event");
  assert.equal(notificationEntry?.inputFact?.inspectItemId, "cmd-1");
  assert.equal(notificationEntry?.toolOutput, undefined);
  assert.doesNotMatch(notificationEntry?.text ?? "", /UNBOUNDED_COMMAND_SENTINEL/);
  assert.doesNotMatch(
    entries[0]?.toolDetails ?? "",
    /UNBOUNDED_COMMAND_SENTINEL/,
  );
});

test("keeps consecutive command notifications as chronological input facts", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:output:1",
        commandItemId: "cmd-1",
        kind: "output",
        message: "Command output notification received.",
        output: "first",
        exitCode: null,
        createdAtMs: 1,
      },
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:output:2",
        commandItemId: "cmd-1",
        kind: "output",
        message: "Command output notification received.",
        output: "second",
        exitCode: null,
        createdAtMs: 2,
      },
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:exit",
        commandItemId: "cmd-1",
        kind: "exit",
        message: "Command exit notification received.",
        output: null,
        exitCode: 0,
        createdAtMs: 3,
      },
    ]),
  ).entries;

  const cells = buildConversationCells(entries);

  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      kind: cell.kind,
      entries: cell.entries.map((entry) => entry.id),
    })),
    [
      {
        id: "cmd-1:notification:output:1",
        kind: "event",
        entries: ["cmd-1:notification:output:1"],
      },
      {
        id: "cmd-1:notification:output:2",
        kind: "event",
        entries: ["cmd-1:notification:output:2"],
      },
      {
        id: "cmd-1:notification:exit",
        kind: "event",
        entries: ["cmd-1:notification:exit"],
      },
    ],
  );
});

test("does not merge incoming command and subscription facts into tool activity", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:output:1",
        commandItemId: "cmd-1",
        kind: "output",
        message: "Command output notification received.",
        output: "first",
        exitCode: null,
        createdAtMs: 1,
      },
      {
        type: "commandExecution",
        id: "cmd-1",
        command: "npm test",
        cwd: "/tmp/project",
        status: "completed",
        aggregatedOutput: null,
        exitCode: 0,
        durationMs: 10,
      },
      {
        type: "commandExecutionNotification",
        id: "cmd-1:notification:exit",
        commandItemId: "cmd-1",
        kind: "exit",
        message: "Command exit notification received.",
        output: null,
        exitCode: 0,
        createdAtMs: 2,
      },
      {
        type: "eventDrivenTool",
        id: "event-1",
        tool: "process_exit_subscribe",
        title: "Process exited",
        text: "watch build completed",
      },
    ]),
  ).entries;

  const cells = buildConversationCells(entries);

  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      kind: cell.kind,
      entries: cell.entries.map((entry) => entry.id),
    })),
    [
      {
        id: "cmd-1:notification:output:1",
        kind: "event",
        entries: ["cmd-1:notification:output:1"],
      },
      {
        id: "cmd-1",
        kind: "tool",
        entries: ["cmd-1"],
      },
      {
        id: "cmd-1:notification:exit",
        kind: "event",
        entries: ["cmd-1:notification:exit"],
      },
      {
        id: "event-1",
        kind: "event",
        entries: ["event-1"],
      },
    ],
  );
});

test("keeps command notifications separated across turns", () => {
  const entries = buildConversationState(
    makeThreadWithTurns([
      makeTurn(
        [
          {
            type: "commandExecutionNotification",
            id: "cmd-1:notification:output:1",
            commandItemId: "cmd-1",
            kind: "output",
            message: "Command output notification received.",
            output: "first",
            exitCode: null,
            createdAtMs: 1,
          },
        ],
        { id: "turn-1" },
      ),
      makeTurn(
        [
          {
            type: "commandExecutionNotification",
            id: "cmd-1:notification:output:2",
            commandItemId: "cmd-1",
            kind: "output",
            message: "Command output notification received.",
            output: "second",
            exitCode: null,
            createdAtMs: 2,
          },
        ],
        { id: "turn-2", startedAt: 2, completedAt: 2 },
      ),
    ]),
  ).entries;

  const cells = buildConversationCells(entries);

  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      entries: cell.entries.map((entry) => entry.id),
    })),
    [
      {
        id: "cmd-1:notification:output:1",
        entries: ["cmd-1:notification:output:1"],
      },
      {
        id: "cmd-1:notification:output:2",
        entries: ["cmd-1:notification:output:2"],
      },
    ],
  );
});

test("keeps command notifications separated across turn boundaries", () => {
  const entries = [
    makeToolEntry("cmd-1:notification:output:1", "commandNotification"),
    makeToolEntry("cmd-1:notification:output:2", "commandNotification", {
      turnId: "turn-2",
    }),
  ];

  const cells = buildConversationCells(entries);

  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      entries: cell.entries.map((entry) => entry.id),
    })),
    [
      {
        id: "cmd-1:notification:output:1",
        entries: ["cmd-1:notification:output:1"],
      },
      {
        id: "cmd-1:notification:output:2",
        entries: ["cmd-1:notification:output:2"],
      },
    ],
  );
});

test("does not merge agent messages when turn boundary is missing", () => {
  const entries: ConversationEntry[] = [
    {
      id: "agent-1",
      kind: "message",
      author: "root",
      role: "agent",
      text: "first assistant message",
      timestamp: "09:41",
      attachments: [],
    },
    {
      id: "agent-2",
      kind: "message",
      author: "root",
      role: "agent",
      text: "second assistant message",
      timestamp: "09:42",
      attachments: [],
    },
  ];

  const cells = buildConversationCells(entries);

  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      entries: cell.entries.map((entry) => entry.id),
    })),
    [
      {
        id: "agent-1",
        entries: ["agent-1"],
      },
      {
        id: "agent-2",
        entries: ["agent-2"],
      },
    ],
  );
});

test("renders live active command current state as compact command anchors", () => {
  const thread = {
    ...makeThread([
      {
        type: "contextCompaction",
        id: "compact-1",
      },
      makeInitContext("ctx-1"),
      {
        type: "commandExecution",
        id: "exec-existing",
        command: "pnpm lint",
        cwd: "/tmp/project",
        processId: "process-existing",
        source: "agent",
        status: "running",
        notifyOn: "exit",
        aggregatedOutput: "TURN_STDOUT",
        exitCode: null,
        durationMs: null,
      },
    ]),
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-existing",
        command: "pnpm lint",
        cwd: "/tmp/project",
        processId: "process-existing",
        source: "agent",
        status: "running",
        notifyOn: "exit",
        aggregatedOutput: "DUPLICATE_ACTIVE_STDOUT",
        exitCode: null,
        durationMs: null,
      },
      {
        type: "commandExecution",
        id: "exec-1",
        command: "cargo test",
        cwd: "/tmp/project",
        processId: "process-1",
        source: "agent",
        status: "inProgress",
        notifyOn: "exit",
        aggregatedOutput: "ACTIVE_STDOUT",
        exitCode: null,
        durationMs: null,
        startedAtMs: 2_000,
      },
      {
        type: "commandExecution",
        id: "exec-1",
        command: "cargo test",
        cwd: "/tmp/project",
        processId: "process-1",
        source: "agent",
        status: "running",
        notifyOn: "exit",
        aggregatedOutput: "DUPLICATE_STDOUT",
        exitCode: null,
        durationMs: null,
        startedAtMs: 2_000,
      },
      {
        type: "commandExecution",
        id: "exec-2",
        command: "bun dev",
        cwd: "/tmp/project",
        processId: "process-2",
        source: "agent",
        status: "completed",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: 0,
        durationMs: 250,
      },
    ],
  } satisfies Thread;

  const entries = buildConversationState(thread).entries;
  const cells = buildConversationCells(entries);

  assert.deepEqual(
    entries.map((entry) => [
      entry.id,
      entry.kind,
      entry.toolName,
      entry.turnId,
      entry.toolDetails?.includes("STDOUT") ?? false,
      entry.toolStatus,
    ]),
    [
      ["compact-1", "compact", undefined, "turn-1", false, undefined],
      ["ctx-1", "context", undefined, "turn-1", false, undefined],
      ["exec-existing", "tool", "pnpm lint", "turn-1", false, "running"],
      [
        "exec-1",
        "tool",
        "cargo test",
        "active-command:exec-1",
        false,
        "running",
      ],
    ],
  );
  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      kind: cell.kind,
      entries: cell.entries.map((entry) => entry.id),
    })),
    [
      {
        id: "compact-1",
        kind: "compact",
        entries: ["compact-1"],
      },
      {
        id: "ctx-1",
        kind: "context",
        entries: ["ctx-1"],
      },
      {
        id: "exec-existing",
        kind: "tool",
        entries: ["exec-existing"],
      },
      {
        id: "exec-1",
        kind: "tool",
        entries: ["exec-1"],
      },
    ],
  );
});

test("places older active command snapshots by command start time instead of at the conversation tail", () => {
  const thread = {
    ...makeThreadWithTurns([
      makeTurn(
        [
          {
            type: "userMessage",
            id: "user-later",
            content: [{ type: "text", text: "later question" }],
          },
          {
            type: "agentMessage",
            id: "agent-later",
            text: "later answer",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "turn-later", startedAt: 120, completedAt: 120 },
      ),
    ]),
    updatedAt: 180,
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-running",
        command: "pnpm package:root-worker-prototype:mac",
        cwd: "/tmp/project",
        processId: "process-running",
        source: "agent",
        status: "running",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
        startedAtMs: 60_000,
      },
    ],
  } satisfies Thread;

  const entries = buildConversationState(thread).entries;

  assert.deepEqual(
    entries.map((entry) => [entry.id, entry.turnId, entry.timestamp]),
    [
      ["exec-running", "active-command:exec-running", formatClockTime(60)],
      ["user-later", "turn-later", formatClockTime(120)],
      ["agent-later", "turn-later", formatClockTime(120)],
    ],
  );
});

test("preserves durable item order when active tail projection is inserted", () => {
  const thread = {
    ...makeThreadWithTurns([
      makeTurn(
        [
          {
            type: "agentMessage",
            id: "agent-before-poll",
            text: "返工 diff 已经准备好。",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "builtinToolCall",
            id: "poll-event",
            tool: "poll_event",
            arguments: {},
            status: "completed",
            output: {
              source_hint: "inter_agent",
              item_count: 1,
            },
            startedAtMs: 302_000,
            completedAtMs: 302_000,
          },
          {
            type: "agentMessage",
            id: "agent-after-poll",
            text: "event delivery 修复完成。",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "commandExecution",
            id: "merge-command",
            command: "git merge fix/poll-event-delivery",
            cwd: "/tmp/project",
            processId: "process-merge",
            source: "agent",
            status: "completed",
            notifyOn: "exit",
            aggregatedOutput: "Already up to date.\n",
            exitCode: 0,
            durationMs: 1000,
            startedAtMs: 341_000,
            completedAtMs: 341_000,
          },
          {
            type: "agentMessage",
            id: "agent-after-merge",
            text: "两条新修复都已进主线。",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "turn-restored", startedAt: 341, completedAt: 341 },
      ),
    ]),
    updatedAt: 360,
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "validation-command",
        command: "pnpm build",
        cwd: "/tmp/project",
        processId: "process-validation",
        source: "agent",
        status: "running",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
        startedAtMs: 400_000,
      },
    ],
  } satisfies Thread;

  const state = buildConversationState(thread);

  assert.deepEqual(
    state.entries.map((entry) => [entry.id, entry.turnId, entry.timestamp]),
    [
      ["agent-before-poll", "turn-restored", formatClockTime(341)],
      ["poll-event", "turn-restored", formatClockTime(302)],
      ["agent-after-poll", "turn-restored", formatClockTime(341)],
      ["merge-command", "turn-restored", formatClockTime(341)],
      ["agent-after-merge", "turn-restored", formatClockTime(341)],
      [
        "validation-command",
        "active-command:validation-command",
        formatClockTime(400),
      ],
    ],
  );
  assert.deepEqual(
    state.cells.map((cell) => cell.entries.map((entry) => entry.id)),
    [
      ["agent-before-poll"],
      ["poll-event"],
      ["agent-after-poll"],
      ["merge-command"],
      ["agent-after-merge"],
      ["validation-command"],
    ],
  );
});

test("omits pre-compact orphan active command after the compact marker", () => {
  const thread = {
    ...makeThreadWithTurns([
      makeTurn(
        [
          {
            type: "contextCompaction",
            id: "compact-1",
          },
        ],
        { id: "turn-compact", startedAt: 100, completedAt: 100 },
      ),
      makeTurn(
        [
          {
            type: "agentMessage",
            id: "agent-later",
            text: "later message",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "turn-later", startedAt: 120, completedAt: 120 },
      ),
    ]),
    updatedAt: 180,
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-pre-compact",
        command: "pnpm build",
        cwd: "/tmp/project",
        processId: "process-pre-compact",
        source: "agent",
        status: "running",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
        startedAtMs: 60_000,
      },
    ],
  } satisfies Thread;

  const state = buildConversationState(thread);

  assert.deepEqual(
    state.entries.map((entry) => [entry.id, entry.turnId, entry.timestamp]),
    [
      ["compact-1", "turn-compact", formatClockTime(100)],
      ["agent-later", "turn-later", formatClockTime(120)],
    ],
  );
  assert.deepEqual(
    state.cells.map((cell) => cell.entries.map((entry) => entry.id)),
    [["compact-1"], ["agent-later"]],
  );
});

test("does not reinsert an untimed pre-compact history command from the active tail", () => {
  const command = {
    type: "commandExecution" as const,
    id: "exec-pre-compact",
    command: "pnpm build",
    cwd: "/tmp/project",
    processId: "process-pre-compact",
    source: "agent" as const,
    status: "running" as const,
    notifyOn: "exit" as const,
    aggregatedOutput: null,
    exitCode: null,
    durationMs: null,
  };
  const thread = {
    ...makeThread([
      command,
      {
        type: "contextCompaction",
        id: "compact-1",
      },
      {
        type: "agentMessage",
        id: "compact-1:summary",
        text: "compact summary",
        phase: null,
        memoryCitation: null,
      },
    ]),
    activeCommandItems: [command],
  } satisfies Thread;

  const state = buildConversationState(thread);

  assert.deepEqual(
    state.cells.map((cell) => cell.id),
    ["compact-1", "compact-1:summary"],
  );
});

test("conservatively hides an untimed orphan active command after a compact boundary", () => {
  const thread = {
    ...makeThread([
      {
        type: "contextCompaction",
        id: "compact-1",
      },
    ]),
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-untimed-orphan",
        command: "pnpm build",
        cwd: "/tmp/project",
        processId: "process-untimed-orphan",
        source: "agent",
        status: "running",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;

  assert.deepEqual(
    buildConversationState(thread).cells.map((cell) => cell.id),
    ["compact-1"],
  );
});

test("keeps post-compact orphan active command visible after the compact marker", () => {
  const thread = {
    ...makeThreadWithTurns([
      makeTurn(
        [
          {
            type: "contextCompaction",
            id: "compact-1",
          },
          {
            type: "agentMessage",
            id: "compact-1:summary",
            text: "compact summary",
            phase: null,
            memoryCitation: null,
            completedAtMs: 120_000,
          },
        ],
        { id: "turn-compact", startedAt: 100, completedAt: 100 },
      ),
      makeTurn(
        [
          {
            type: "agentMessage",
            id: "agent-later",
            text: "later message",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "turn-later", startedAt: 130, completedAt: 130 },
      ),
    ]),
    updatedAt: 180,
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-post-compact",
        command: "pnpm build",
        cwd: "/tmp/project",
        processId: "process-post-compact",
        source: "agent",
        status: "running",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
        startedAtMs: 110_000,
      },
    ],
  } satisfies Thread;

  const state = buildConversationState(thread);

  assert.deepEqual(
    state.entries.map((entry) => [entry.id, entry.turnId, entry.timestamp]),
    [
      ["compact-1", "turn-compact", formatClockTime(100)],
      ["compact-1:summary", "turn-compact", formatClockTime(120)],
      [
        "exec-post-compact",
        "active-command:exec-post-compact",
        formatClockTime(110),
      ],
      ["agent-later", "turn-later", formatClockTime(130)],
    ],
  );
  assert.deepEqual(
    state.cells.map((cell) => cell.entries.map((entry) => entry.id)),
    [
      ["compact-1"],
      ["compact-1:summary"],
      ["exec-post-compact"],
      ["agent-later"],
    ],
  );
});

test("updates matching persisted command from active current state without duplicating it", () => {
  const thread = {
    ...makeThread([
      {
        type: "commandExecution",
        id: "exec-existing",
        command: "pnpm test",
        cwd: "/tmp/project",
        processId: "process-existing",
        source: "agent",
        status: "inProgress",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
        startedAtMs: 1_000,
      },
      {
        type: "agentMessage",
        id: "agent-later",
        text: "still working",
        phase: null,
        memoryCitation: null,
      },
    ]),
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-existing",
        command: "pnpm test",
        cwd: "/tmp/project",
        processId: "process-existing",
        source: "agent",
        status: "running",
        notifyOn: "exit",
        aggregatedOutput: "live output\n",
        exitCode: null,
        durationMs: null,
        startedAtMs: 1_000,
      },
    ],
  } satisfies Thread;

  const entries = buildConversationState(thread).entries;

  assert.deepEqual(
    entries.map((entry) => [
      entry.id,
      entry.turnId,
      entry.toolStatus,
      entry.timestamp,
    ]),
    [
      ["exec-existing", "turn-1", "running", formatClockTime(1)],
      ["agent-later", "turn-1", undefined, formatClockTime(1)],
    ],
  );
});

test("does not render legacy orphan command output placeholder as active tail", () => {
  const thread = normalizeThreadSnapshot({
    ...makeThread([]),
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "cmd-orphan",
        command: "Command output",
        cwd: "cwd pending",
        status: "inProgress",
        aggregatedOutput: "late output\n",
        exitCode: null,
        durationMs: null,
      },
    ],
  } satisfies Thread);

  assert.deepEqual(buildConversationState(thread).entries, []);
});

test("renders a real running command named Command output as active tail", () => {
  const thread = normalizeThreadSnapshot({
    ...makeThread([]),
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "cmd-real-command-output",
        command: "Command output",
        cwd: "cwd pending",
        status: "running",
        notifyOn: "output",
        aggregatedOutput: "live output\n",
        exitCode: null,
        durationMs: null,
      },
    ],
  } satisfies Thread);

  assert.deepEqual(
    buildConversationState(thread).entries.map((entry) => entry.id),
    ["cmd-real-command-output"],
  );
});

test("active command current state participates in conversation reuse state", () => {
  const activeCommand = (
    id: string,
    command: string,
  ): NonNullable<Thread["activeCommandItems"]>[number] => ({
    type: "commandExecution",
    id,
    command,
    cwd: "/tmp/project",
    processId: id,
    source: "agent",
    status: "running",
    notifyOn: "exit",
    aggregatedOutput: null,
    exitCode: null,
    durationMs: null,
  });
  const firstThread = {
    ...makeThread([]),
    activeCommandItems: [
      activeCommand("exec-1", "cargo test"),
      activeCommand("exec-2", "pnpm test"),
    ],
  } satisfies Thread;
  const firstState = buildConversationState(firstThread);
  const secondThread = {
    ...makeThread([]),
    activeCommandItems: [activeCommand("exec-2", "pnpm test")],
  } satisfies Thread;

  const secondState = buildConversationState(secondThread, firstState);

  assert.deepEqual(
    firstState.entries.map((entry) => entry.id),
    ["exec-1", "exec-2"],
  );
  assert.deepEqual(
    secondState.entries.map((entry) => entry.id),
    ["exec-2"],
  );
  assert.deepEqual(
    secondState.flatItems.map((item) => item.id),
    ["exec-2"],
  );
  assert.strictEqual(secondState.entries[0], firstState.entries[1]);
});

test("reuses active command entries when command snapshots are rebuilt with same content", () => {
  const activeCommand = (
    output: string | null,
  ): NonNullable<Thread["activeCommandItems"]>[number] => ({
    type: "commandExecution",
    id: "exec-1",
    command: "cargo test",
    cwd: "/tmp/project",
    processId: "process-1",
    source: "agent",
    status: "running",
    notifyOn: "exit",
    aggregatedOutput: output,
    exitCode: null,
    durationMs: null,
  });
  const firstThread = {
    ...makeThread([]),
    activeCommandItems: [activeCommand("running\n")],
  } satisfies Thread;
  const firstState = buildConversationState(firstThread);
  const rebuiltSameThread = {
    ...makeThread([]),
    activeCommandItems: [activeCommand("running\n")],
  } satisfies Thread;
  const changedThread = {
    ...makeThread([]),
    activeCommandItems: [activeCommand("running\nnext\n")],
  } satisfies Thread;

  const rebuiltSameState = buildConversationState(
    rebuiltSameThread,
    firstState,
  );
  const changedState = buildConversationState(changedThread, rebuiltSameState);

  assert.notEqual(
    rebuiltSameThread.activeCommandItems?.[0],
    firstThread.activeCommandItems?.[0],
  );
  assert.strictEqual(rebuiltSameState.entries[0], firstState.entries[0]);
  assert.notStrictEqual(changedState.entries[0], rebuiltSameState.entries[0]);
});

test("renders command wait and stdin actions as standalone event entries", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "commandWait",
        id: "wait-1",
        commandId: "7",
        status: "completed",
        notification: "exit",
        exitCode: 0,
        wallTimeSeconds: 1.25,
        waitTimeoutMs: 300_000,
        createdAtMs: 2_000,
      },
      {
        type: "commandWriteStdin",
        id: "stdin-1",
        commandId: "7",
        bytesWritten: 4,
        containsNewline: true,
        createdAtMs: 3_000,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [entry.kind, entry.text, entry.timestamp]),
    [
      [
        "event",
        "Waited for command 7: completed. Timeout: 5m. Notification: exit. Exit code: 0. Elapsed: 1.25s.",
        formatClockTime(2),
      ],
      [
        "event",
        "Wrote 4 bytes to command 7 including newline.",
        formatClockTime(3),
      ],
    ],
  );

  const cells = buildConversationCells(entries);
  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      kind: cell.kind,
      entries: cell.entries.map((entry) => entry.id),
    })),
    [
      {
        id: "wait-1",
        kind: "event",
        entries: ["wait-1"],
      },
      {
        id: "stdin-1",
        kind: "event",
        entries: ["stdin-1"],
      },
    ],
  );
});

test("renders event command subscriptions and output events", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "eventCommandCall",
        id: "monitor-1",
        subscriptionId: "sub-1",
        command: "cargo test -p app-server",
        cwd: "/tmp/project",
        label: "app-server tests",
        status: "completed",
        output: { ok: true },
      },
      {
        type: "eventCommandEvent",
        id: "monitor-event-1",
        subscriptionId: "sub-1",
        kind: "output",
        label: "app-server tests",
        command: "cargo test -p app-server",
        cwd: "/tmp/project",
        line: "running 1 test",
        sequence: 1,
        exitCode: null,
        signal: null,
        message: null,
        truncated: false,
        createdAt: 4,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
      toolName: entry.toolName,
      toolCategory: entry.toolCategory,
      inputFact: entry.inputFact,
      timestamp: entry.timestamp,
    })),
    [
      {
        id: "monitor-1",
        kind: "tool",
        text: "app-server tests • cargo test -p app-server",
        toolName: "app-server tests",
        toolCategory: "eventDrivenSubscription",
        inputFact: undefined,
        timestamp: formatClockTime(1),
      },
      {
        id: "monitor-event-1",
        kind: "event",
        text: "app-server tests: running 1 test",
        toolName: undefined,
        toolCategory: undefined,
        inputFact: {
          kind: "subscription",
          title: "Subscription event",
          detail: "app-server tests",
          status: "received",
          inspectItemId: "monitor-1",
        },
        timestamp: formatClockTime(4),
      },
    ],
  );
});

test("renders event command exit signals in event summaries", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "eventCommandEvent",
        id: "monitor-event-2",
        subscriptionId: "sub-1",
        kind: "exited",
        label: "app-server tests",
        command: "cargo test -p app-server",
        cwd: "/tmp/project",
        line: null,
        sequence: 2,
        exitCode: null,
        signal: "SIGTERM",
        message: null,
        truncated: false,
        createdAt: 5,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
      inputFact: entry.inputFact,
      timestamp: entry.timestamp,
    })),
    [
      {
        id: "monitor-event-2",
        kind: "event",
        text: "app-server tests: signal SIGTERM.",
        inputFact: {
          kind: "subscription",
          title: "Subscription event",
          detail: "app-server tests",
          status: "received",
          inspectItemId: null,
        },
        timestamp: formatClockTime(5),
      },
    ],
  );
});

test("renders one selectable context entry for an injected context item", () => {
  const state = buildConversationState(
    makeThread([
      {
        type: "injectedContext",
        id: "ctx-1",
        kind: "compactionBoundary",
        injectionReason: "compaction",
        title: "Init Context",
        preview: "Workspace • Instructions",
        sections: [
          { label: "Workspace", text: "/tmp/project" },
          { label: "Instructions", text: "全程使用中文" },
        ],
      },
    ]),
  );
  const entries = state.entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      role: entry.role,
      text: entry.text,
      injectedContext: entry.injectedContext,
    })),
    [
      {
        id: "ctx-1",
        kind: "context",
        role: "system",
        text: "Workspace • Instructions",
        injectedContext: {
          title: "Init Context",
          preview: "Workspace • Instructions",
          sections: [
            { label: "Workspace", text: "/tmp/project" },
            { label: "Instructions", text: "全程使用中文" },
          ],
        },
      },
    ],
  );
  assert.deepEqual(
    state.cells.map((cell) => [
      cell.id,
      cell.kind,
      cell.entries.map((entry) => entry.id),
    ]),
    [["ctx-1", "context", ["ctx-1"]]],
  );
});

test("legacy agents init-context sections are hidden from the conversation projection", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "injectedContext",
        id: "ctx-legacy-agents",
        kind: "compactionBoundary",
        injectionReason: "compaction",
        title: "Init Context",
        preview: "Init",
        sections: [
          {
            id: "agents",
            kind: "agents",
            label: "Agent types",
            text: "legacy agents",
            structured: { type: "agents", agents: [], omittedCount: 0 } as never,
          },
          { id: "role", kind: "agentRole", label: "Agent Role", text: "role doc" },
        ],
      },
    ]),
  ).entries;
  assert.equal(entries.length, 1);
  assert.deepEqual(
    entries[0]?.injectedContext?.sections.map((section) => section.label),
    ["Agent Role"],
  );
});

test("renders injected init context without sections as one fallback context entry", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "injectedContext",
        id: "ctx-empty",
        kind: "compactionBoundary",
        injectionReason: "compaction",
        title: "Init Context",
        preview: "Initial context was injected.",
        sections: [],
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
      injectedContext: entry.injectedContext,
    })),
    [
      {
        id: "ctx-empty",
        kind: "context",
        text: "Initial context was injected.",
        injectedContext: {
          title: "Init Context",
          preview: "Initial context was injected.",
          sections: [],
        },
      },
    ],
  );
});

test("preserves exact text in a single injected context entry", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "injectedContext",
        id: "ctx-single",
        kind: "compactionBoundary",
        injectionReason: "compaction",
        title: "Init Context",
        preview: "Environment",
        sections: [{ label: "Environment", text: "<cwd>/workspace</cwd>" }],
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [
      entry.id,
      entry.kind,
      entry.text,
      entry.injectedContext,
    ]),
    [
      [
        "ctx-single",
        "context",
        "Environment",
        {
          title: "Init Context",
          preview: "Environment",
          sections: [
            { label: "Environment", text: "<cwd>/workspace</cwd>" },
          ],
        },
      ],
    ],
  );
});

test("preserves rich injected context metadata through conversation mapping", () => {
  const [entry] = buildConversationState(
    makeThread([
      {
        type: "injectedContext",
        id: "ctx-rich",
        kind: "compactionBoundary",
        injectionReason: "compaction",
        title: "Compaction Context",
        preview: "Skills",
        sections: [
          {
            id: "skills",
            kind: "skills",
            channel: "system",
            placement: "beforeUser",
            order: 3,
            label: "Skills",
            text: "exact skills",
            structured: {
              type: "skills",
              skills: [],
              rootAliases: [],
              totalCount: 0,
              omittedCount: 0,
              truncatedDescriptionChars: 0,
              truncatedDescriptionCount: 0,
            },
          },
        ],
      },
    ]),
  ).entries;

  assert.deepEqual(entry?.injectedContext, {
    title: "Compaction Context",
    preview: "Skills",
    sections: [
      {
        id: "skills",
        kind: "skills",
        channel: "system",
        placement: "beforeUser",
        order: 3,
        label: "Skills",
        text: "exact skills",
        structured: {
          type: "skills",
          skills: [],
          rootAliases: [],
          totalCount: 0,
          omittedCount: 0,
          truncatedDescriptionChars: 0,
          truncatedDescriptionCount: 0,
        },
      },
    ],
  });
});

test("a newer compact segment makes an older selected context unresolvable", () => {
  const state = buildConversationState(
    makeThreadWithTurns([
      makeTurn([
        {
          type: "injectedContext",
          id: "context-old",
          kind: "compactionBoundary",
          injectionReason: "compaction",
          title: "Init Context",
          preview: "Old",
          sections: [{ label: "Skills", text: "old skill" }],
        },
      ]),
      makeTurn([
        { type: "contextCompaction", id: "compact-new" },
        {
          type: "agentMessage",
          id: "compact-new:summary",
          text: "summary",
          phase: null,
          memoryCitation: null,
        },
        {
          type: "injectedContext",
          id: "context-new",
          kind: "compactionBoundary",
          injectionReason: "compaction",
          title: "Init Context",
          preview: "New",
          sections: [{ label: "Skills", text: "new skill" }],
        },
      ]),
    ]),
  );

  const visibleContexts = state.cells.flatMap((cell) =>
    cell.entries.flatMap((entry) =>
      entry.kind === "context" &&
      entry.injectedContext?.title === "Init Context"
        ? [entry]
        : [],
    ),
  );
  assert.deepEqual(
    visibleContexts.map((entry) => entry.id),
    ["context-new"],
  );
  assert.equal(visibleContexts[0]?.injectedContext?.sections[0]?.text, "new skill");
});

test("groups consecutive agent messages without crossing semantic boundaries", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "agentMessage",
        id: "agent-1",
        text: "first agent message",
        phase: null,
        memoryCitation: null,
      },
      {
        type: "agentMessage",
        id: "agent-2",
        text: "second agent message",
        phase: null,
        memoryCitation: null,
      },
      {
        type: "userMessage",
        id: "user-1",
        content: [{ type: "text", text: "user boundary" }],
      },
      {
        type: "agentMessage",
        id: "agent-3",
        text: "agent after user",
        phase: null,
        memoryCitation: null,
      },
      {
        type: "commandExecution",
        id: "cmd-1",
        command: "pwd",
        cwd: "/tmp/project",
        status: "completed",
        aggregatedOutput: null,
        exitCode: 0,
        durationMs: 10,
      },
      {
        type: "agentMessage",
        id: "agent-4",
        text: "agent after tool",
        phase: null,
        memoryCitation: null,
      },
      {
        type: "collabAgentMessage",
        id: "child-1",
        operation: "childCompletion",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: "child done",
        triggerTurn: true,
      },
      {
        type: "agentMessage",
        id: "agent-5",
        text: "agent after child completion",
        phase: null,
        memoryCitation: null,
      },
    ]),
  ).entries;

  const cells = buildConversationCells(entries);

  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      kind: cell.kind,
      entries: cell.entries.map((entry) => entry.id),
    })),
    [
      {
        id: "agent-1",
        kind: "message",
        entries: ["agent-1", "agent-2"],
      },
      {
        id: "user-1",
        kind: "mcpInput",
        entries: ["user-1"],
      },
      {
        id: "agent-3",
        kind: "message",
        entries: ["agent-3"],
      },
      {
        id: "cmd-1",
        kind: "tool",
        entries: ["cmd-1"],
      },
      {
        id: "agent-4",
        kind: "message",
        entries: ["agent-4"],
      },
      {
        id: "child-1",
        kind: "tool",
        entries: ["child-1"],
      },
      {
        id: "agent-5",
        kind: "message",
        entries: ["agent-5"],
      },
    ],
  );
});

test("keeps inter-agent message transactions in distinct visible cells", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentToolCall",
        id: "spawn-1",
        tool: "spawnAgent",
        status: "completed",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: ["thread-2"],
        receiverPaths: ["/root/worker"],
        prompt: null,
        model: null,
        reasoningEffort: null,
        agentsStates: {},
      },
      {
        type: "collabAgentToolCall",
        id: "send-1",
        tool: "sendInput",
        status: "completed",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: ["thread-2"],
        receiverPaths: ["/root/worker"],
        prompt: null,
        model: null,
        reasoningEffort: null,
        agentsStates: {},
      },
    ]),
  ).entries;

  const cells = buildConversationCells(entries);

  assert.deepEqual(
    cells.map((cell) => ({
      id: cell.id,
      kind: cell.kind,
      entries: cell.entries.map((entry) => [
        entry.toolCategory,
        entry.toolName,
      ]),
    })),
    [
      {
        id: "spawn-1",
        kind: "tool",
        entries: [["multiAgent", "spawn_agent"]],
      },
      {
        id: "send-1",
        kind: "tool",
        entries: [["multiAgent", "followup_task"]],
      },
    ],
  );
});

test("builds chat-native presentation for outgoing inter-agent collaboration", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentToolCall",
        id: "spawn-1",
        tool: "spawnAgent",
        status: "completed",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: ["thread-2"],
        receiverPaths: ["/self/owner_dev_2"],
        prompt: "please review the change",
        model: "gpt-5.6",
        reasoningEffort: "medium",
        agentsStates: {},
      },
      {
        type: "collabAgentToolCall",
        id: "send-1",
        tool: "sendInput",
        status: "completed",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: ["thread-2"],
        receiverPaths: ["/self/owner_dev_2"],
        prompt: "one more detail",
        model: null,
        reasoningEffort: null,
        agentsStates: {},
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => entry.interAgent),
    [
      {
        kind: "spawn",
        direction: "outgoing",
        senderPath: "/root",
        agentThreadId: "thread-2",
        targetPaths: ["/self/owner_dev_2"],
        primaryPath: "/self/owner_dev_2",
        title: "@owner_dev_2",
        body: "please review the change",
        status: "completed",
        chips: [],
      },
      {
        kind: "followup",
        direction: "outgoing",
        senderPath: "/root",
        agentThreadId: "thread-2",
        targetPaths: ["/self/owner_dev_2"],
        primaryPath: "/self/owner_dev_2",
        title: "@owner_dev_2",
        body: "one more detail",
        status: "completed",
        chips: [],
      },
    ],
  );
  assert.match(entries[0]?.toolDetails ?? "", /Tool\nspawn_agent/);
  assert.match(entries[1]?.toolDetails ?? "", /Tool\nfollowup_task/);
});

test("shows structured follow-up text and image refs in outgoing inter-agent items", async () => {
  const imageUrl = "data:image/png;base64,cG5n";
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentToolCall",
        id: "send-1",
        tool: "sendInput",
        status: "completed",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: ["thread-2"],
        receiverPaths: ["/root/worker"],
        prompt: "please compare this\n[image:image-1]",
        contentParts: [
          { type: "text", text: "please compare this" },
          {
            type: "image_ref",
            attachmentId: "image-1",
            imageUrl,
          },
        ],
        model: null,
        reasoningEffort: null,
        agentsStates: {
          "thread-2": {
            path: "/root/worker",
            lifecycleStatus: {
              type: "final",
              result: {
                type: "completed",
                lastAgentMessage: "stale previous task result",
              },
            },
            message: "stale previous task result",
          },
        },
      },
    ]),
  ).entries;

  assert.equal(entries[0]?.interAgent?.body, null);
  assert.deepEqual(entries[0]?.interAgent?.contentParts, [
    { type: "text", text: "please compare this" },
    { type: "image_ref", attachmentId: "image-1", imageUrl },
  ]);
  assert.match(
    entries[0]?.toolDetails ?? "",
    /content\nText 1\nplease compare this\n\nImage 2\nimage-1/,
  );
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /base64/);
  assert.match(entries[0]?.toolDetails ?? "", /target\n\/root\/worker/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Sender/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Receivers/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Prompt/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Agent States/);
  assert.doesNotMatch(
    entries[0]?.toolDetails ?? "",
    /stale previous task result/,
  );
  assert.doesNotMatch(entries[0]?.text ?? "", /stale previous task result/);
  const cells = buildConversationCells(entries);
  assert.equal(
    (await buildConversationSearchResultsAsync(cells, "please compare this")).results.length,
    1,
  );
  assert.equal(
    (await buildConversationSearchResultsAsync(cells, "image-1")).results.length,
    1,
  );
  assert.equal(
    (await buildConversationSearchResultsAsync(cells, "base64")).results.length,
    0,
  );
});

test("reload preserves inter-agent transaction identity and ordered parts", () => {
  const thread = makeThread([
    {
      type: "collabAgentMessage",
      id: "typed-message-1",
      operation: "followupTask",
      senderThreadId: "thread-2",
      senderPath: "/self/owner_dev_2",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      otherRecipientPaths: [],
      content: "before\n[image:missing]\nafter",
      contentParts: [
        { type: "text", text: "before" },
        {
          type: "image_ref",
          attachmentId: "missing",
          imageUrl: null,
        },
        { type: "text", text: "after" },
      ],
      triggerTurn: true,
    },
  ]);

  const live = buildConversationState(thread);
  const reloaded = buildConversationState(structuredClone(thread));
  assert.deepEqual(
    reloaded.entries.map((entry) => ({
      id: entry.id,
      title: entry.interAgent?.title,
      primaryPath: entry.interAgent?.primaryPath,
      agentThreadId: entry.interAgent?.agentThreadId,
      contentParts: entry.interAgent?.contentParts,
    })),
    live.entries.map((entry) => ({
      id: entry.id,
      title: entry.interAgent?.title,
      primaryPath: entry.interAgent?.primaryPath,
      agentThreadId: entry.interAgent?.agentThreadId,
      contentParts: entry.interAgent?.contentParts,
    })),
  );
  assert.equal(reloaded.entries[0]?.interAgent?.title, "@owner_dev_2");
  assert.equal(
    reloaded.entries[0]?.interAgent?.primaryPath,
    "/self/owner_dev_2",
  );
  assert.equal(reloaded.entries[0]?.interAgent?.agentThreadId, "thread-2");
});

test("shows legacy sendMessage collab messages as follow-up messages", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentMessage",
        id: "send-1",
        operation: "sendMessage",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: "same backend message",
        triggerTurn: true,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [entry.toolCategory, entry.toolName, entry.text]),
    [
      [
        "multiAgent",
        "received from /root/worker",
        "Received follow-up from /root/worker.",
      ],
    ],
  );
  assert.match(entries[0]?.toolDetails ?? "", /Operation\nfollowupTask/);
});

test("builds incoming messages and typed lifecycle updates in chronology", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentMessage",
        id: "msg-1",
        operation: "followupTask",
        senderThreadId: "thread-2",
        senderPath: "/self/owner_dev_2",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: "I found the issue",
        triggerTurn: true,
      },
      {
        type: "collabAgentStatusUpdate",
        id: "status-1",
        senderThreadId: "thread-2",
        senderPath: "/self/owner_dev_2",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/self/owner_dev_2",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: "done" },
          },
          message: "done",
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => entry.interAgent),
    [
      {
        kind: "incoming",
        direction: "incoming",
        senderPath: "/self/owner_dev_2",
        agentThreadId: "thread-2",
        targetPaths: ["/root"],
        primaryPath: "/self/owner_dev_2",
        title: "@owner_dev_2",
        body: "I found the issue",
        status: "received",
        chips: [],
      },
      {
        kind: "completion",
        direction: "incoming",
        senderPath: "/self/owner_dev_2",
        agentThreadId: "thread-2",
        targetPaths: ["/root"],
        primaryPath: "/self/owner_dev_2",
        title: "@owner_dev_2",
        body: "done",
        status: "Final completed",
        chips: [],
      },
    ],
  );
});

test("formats inter-agent mention labels without changing path identity", () => {
  const entries = buildConversationState(
    makeThread(
      ["/self/reviewer/", "/", "@named", ""].map((receiverPath, index) => ({
        type: "collabAgentToolCall" as const,
        id: `send-${index}`,
        tool: "sendInput" as const,
        status: "completed" as const,
        senderThreadId: "thread-1",
        senderPath: "/self",
        receiverThreadIds: [`thread-${index + 2}`],
        receiverPaths: [receiverPath],
        prompt: "check",
        model: null,
        reasoningEffort: null,
        agentsStates: {},
      })),
    ),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [
      entry.interAgent?.title,
      entry.interAgent?.primaryPath,
    ]),
    [
      ["@reviewer", "/self/reviewer/"],
      ["@/", "/"],
      ["@named", "@named"],
      ["@unknown", "unknown"],
    ],
  );
});

test("projects every typed lifecycle state without guessing from prose", () => {
  const lifecycleStatuses = [
    { type: "initializing" },
    { type: "active", activeFlags: ["running"] },
    { type: "waiting", reason: "child" },
    { type: "systemError", message: "retrying" },
    {
      type: "final",
      result: { type: "completed", lastAgentMessage: "done" },
    },
    { type: "final", result: { type: "errored", message: "failed" } },
    { type: "final", result: { type: "interrupted" } },
    { type: "final", result: { type: "shutdown" } },
  ] satisfies ThreadLifecycleStatus[];
  const entries = buildConversationState(
    makeThread(
      lifecycleStatuses.map((lifecycleStatus, index) => ({
        type: "collabAgentStatusUpdate" as const,
        id: `status-${index}`,
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/root/worker",
          lifecycleStatus,
          message: "lifecycle only",
        },
      })),
    ),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [
      entry.id,
      entry.interAgent?.status,
      entry.interAgent?.body,
    ]),
    [
      ["status-0", "Initializing", "lifecycle only"],
      ["status-1", "Active · Running", "lifecycle only"],
      ["status-2", "Waiting · child", "lifecycle only"],
      ["status-3", "System error", "retrying"],
      ["status-4", "Final completed", "done"],
      ["status-5", "Final errored", "failed"],
      ["status-6", "Final interrupted", "lifecycle only"],
      ["status-7", "Final shutdown", "lifecycle only"],
    ],
  );
});

test("shows typed list_agents collab tool calls", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentToolCall",
        id: "list-agents-1",
        tool: "listAgents",
        status: "completed",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: ["/root/worker"],
        receiverPaths: ["/root/worker"],
        timeoutMs: null,
        prompt: "/root",
        model: null,
        reasoningEffort: null,
        agentsStates: {
          "/root/worker": {
            path: "/root/worker",
            lifecycleStatus: {
              type: "final",
              result: { type: "completed", lastAgentMessage: "done" },
            },
            message: "done",
          },
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [entry.toolCategory, entry.toolName, entry.text]),
    [["multiAgent", "list_agents", "listed 1 agent"]],
  );
  assert.match(entries[0]?.toolDetails ?? "", /Tool\nlist_agents/);
  assert.match(entries[0]?.toolDetails ?? "", /path_prefix\n\/root/);
  assert.match(
    entries[0]?.toolDetails ?? "",
    /Result\n\/root\/worker • completed • done/,
  );
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Sender/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Receivers/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Prompt/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Agent States/);
});

test("collab tool details use plain agent paths without provider labels", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentToolCall",
        id: "spawn-codex-cli",
        tool: "spawnAgent",
        status: "completed",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: ["thread-2"],
        receiverPaths: ["/root/external"],
        timeoutMs: null,
        prompt: "work on this",
        model: "gpt-5.5",
        reasoningEffort: "medium",
        agentsStates: {
          "thread-2": {
            path: "/root/external",
            agentNickname: "codex_cli",
            agentRole: "codex_cli",
            lifecycleStatus: { type: "active", activeFlags: [] },
            message: "running",
          },
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [entry.toolCategory, entry.toolName, entry.text]),
    [["multiAgent", "spawn_agent", "/root -> /root/external"]],
  );
  assert.match(entries[0]?.toolDetails ?? "", /message\nwork on this/);
  assert.match(entries[0]?.toolDetails ?? "", /model\ngpt-5\.5/);
  assert.match(entries[0]?.toolDetails ?? "", /reasoning_effort\nmedium/);
  assert.match(
    entries[0]?.toolDetails ?? "",
    /Result\n\/root\/external • active • running/,
  );
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Receivers/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Prompt/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Agent States/);
});

test("does not invent missing spawn_agent parameters from result state", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentToolCall",
        id: "spawn-started",
        tool: "spawnAgent",
        status: "inProgress",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: [],
        receiverPaths: [],
        timeoutMs: null,
        prompt: "start the worker",
        model: "gpt-5.6",
        reasoningEffort: "low",
        agentsStates: {},
      },
    ]),
  ).entries;

  assert.match(entries[0]?.toolDetails ?? "", /Tool\nspawn_agent/);
  assert.match(entries[0]?.toolDetails ?? "", /Status\ninProgress/);
  assert.match(entries[0]?.toolDetails ?? "", /message\nstart the worker/);
  assert.match(entries[0]?.toolDetails ?? "", /model\ngpt-5\.6/);
  assert.match(entries[0]?.toolDetails ?? "", /reasoning_effort\nlow/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /agent_type/);
  assert.doesNotMatch(entries[0]?.toolDetails ?? "", /Result/);
});

test("summarizes list_agents states with plain agent paths", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentToolCall",
        id: "list-agents-external",
        tool: "listAgents",
        status: "completed",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: [],
        receiverPaths: ["/root/native", "/root/claude", "/root/opencode"],
        timeoutMs: null,
        prompt: "/root",
        model: null,
        reasoningEffort: null,
        agentsStates: {
          "thread-native": {
            path: "/root/native",
            lifecycleStatus: { type: "active", activeFlags: [] },
            message: "working",
          },
          "thread-claude": {
            path: "/root/claude",
            agentNickname: "claude_cli",
            agentRole: "claude_cli",
            lifecycleStatus: {
              type: "final",
              result: { type: "completed", lastAgentMessage: "done" },
            },
            message: "done",
          },
          "thread-opencode": {
            path: "/root/opencode",
            agentNickname: "opencode",
            agentRole: "opencode",
            lifecycleStatus: {
              type: "final",
              result: { type: "errored", message: "provider unavailable" },
            },
            message: "provider unavailable",
          },
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [entry.toolCategory, entry.toolName, entry.text]),
    [["multiAgent", "list_agents", "listed 3 agents"]],
  );
  assert.match(
    entries[0]?.toolDetails ?? "",
    /\/root\/native • active • working/,
  );
  assert.match(
    entries[0]?.toolDetails ?? "",
    /\/root\/claude • completed • done/,
  );
  assert.match(
    entries[0]?.toolDetails ?? "",
    /\/root\/opencode • errored • provider unavailable/,
  );
});

test("projects code agent completion from typed status", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentStatusUpdate",
        id: "status-claude",
        senderThreadId: "thread-2",
        senderPath: "/root/claude",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/root/claude",
          agentNickname: "claude_cli",
          agentRole: "claude_cli",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: "done" },
          },
          message: "done",
        },
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.interAgent?.title, "@claude");
  assert.equal(entries[0]?.interAgent?.status, "Final completed");
  assert.equal(entries[0]?.interAgent?.body, "done");
});

test("projects the typed lifecycle fact once when legacy completion coexists", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentMessage",
        id: "child-1",
        operation: "childCompletion",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: "done",
        triggerTurn: true,
      },
      {
        type: "collabAgentStatusUpdate",
        id: "status-1",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/root/worker",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: "done" },
          },
          message: "done",
        },
      },
    ]),
  ).entries;

  const cells = buildConversationCells(entries);

  assert.equal(cells.length, 1);
  assert.deepEqual(cells[0]?.entries.map((entry) => entry.id), ["status-1"]);
});

test("recomputes adjacent completion dedupe when typed status arrives later", () => {
  const legacyCompletion = {
    type: "collabAgentMessage" as const,
    id: "child-1",
    operation: "childCompletion" as const,
    senderThreadId: "thread-2",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    otherRecipientPaths: [],
    content: "done",
    triggerTurn: true,
  };
  const initialThread = makeThread([legacyCompletion]);
  const previous = buildConversationState(initialThread);
  const nextThread = {
    ...initialThread,
    turns: [
      {
        ...initialThread.turns[0]!,
        items: [
          legacyCompletion,
          {
            type: "collabAgentStatusUpdate" as const,
            id: "status-1",
            senderThreadId: "thread-2",
            senderPath: "/root/worker",
            recipientThreadId: "thread-1",
            recipientPath: "/root",
            lifecycleStatus: {
              path: "/root/worker",
              lifecycleStatus: {
                type: "final" as const,
                result: {
                  type: "completed" as const,
                  lastAgentMessage: "done",
                },
              },
              message: "done",
            },
          },
        ],
      },
    ],
  };

  assert.deepEqual(
    buildConversationState(nextThread, previous).entries.map(
      (entry) => entry.id,
    ),
    ["status-1"],
  );
});

test("dedupes a legacy completion when matching typed status comes first", () => {
  const status = {
    type: "collabAgentStatusUpdate" as const,
    id: "status-1",
    senderThreadId: "thread-2",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: {
      path: "/root/worker",
      lifecycleStatus: {
        type: "final" as const,
        result: {
          type: "completed" as const,
          lastAgentMessage: "done",
        },
      },
      message: "done",
    },
  };
  const entries = buildConversationState(
    makeThread([
      status,
      {
        type: "collabAgentMessage",
        id: "child-1",
        operation: "childCompletion",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: "done",
        triggerTurn: true,
      },
    ]),
  ).entries;

  assert.deepEqual(entries.map((entry) => entry.id), ["status-1"]);
});

test("keeps a legacy-only typed child completion visible", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentMessage",
        id: "legacy-child-completion",
        operation: "childCompletion",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: "legacy result",
        triggerTurn: true,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.id, "legacy-child-completion");
  assert.equal(entries[0]?.toolCategory, "childCompletion");
  assert.equal(entries[0]?.interAgent?.body, "legacy result");
});

test("does not dedupe a legacy completion across a non-adjacent fact", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentMessage",
        id: "legacy-child-completion",
        operation: "childCompletion",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: "legacy result",
        triggerTurn: true,
      },
      {
        type: "agentMessage",
        id: "boundary",
        text: "separate fact",
        phase: null,
        memoryCitation: null,
      },
      {
        type: "collabAgentStatusUpdate",
        id: "status-1",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/root/worker",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: "typed result" },
          },
          message: "typed result",
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => entry.id),
    ["legacy-child-completion", "boundary", "status-1"],
  );
});

test("does not dedupe adjacent completion facts with invalid typed identity", () => {
  const sameNonStringValue = { path: "/root/worker" };
  const invalidIdentityCases = [
    { label: "missing senderPath", field: "senderPath", value: undefined },
    {
      label: "missing recipientThreadId",
      field: "recipientThreadId",
      value: undefined,
    },
    {
      label: "missing recipientPath",
      field: "recipientPath",
      value: undefined,
    },
    {
      label: "non-string senderPath",
      field: "senderPath",
      value: sameNonStringValue,
    },
  ] as const;

  for (const invalidIdentity of invalidIdentityCases) {
    const legacy = {
      type: "collabAgentMessage",
      id: `legacy-${invalidIdentity.label}`,
      operation: "childCompletion",
      senderThreadId: "thread-2",
      senderPath: "/root/worker",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      otherRecipientPaths: [],
      content: "legacy result",
      triggerTurn: true,
      [invalidIdentity.field]: invalidIdentity.value,
    };
    const status = {
      type: "collabAgentStatusUpdate",
      id: `status-${invalidIdentity.label}`,
      senderThreadId: "thread-2",
      senderPath: "/root/worker",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      lifecycleStatus: {
        path: "/root/worker",
        lifecycleStatus: {
          type: "final",
          result: { type: "completed", lastAgentMessage: "typed result" },
        },
        message: "typed result",
      },
      [invalidIdentity.field]: invalidIdentity.value,
    };
    const entries = buildConversationState(
      makeThread([legacy as never, status as never]),
    ).entries;

    assert.deepEqual(
      entries.map((entry) => entry.id),
      [legacy.id, status.id],
      invalidIdentity.label,
    );
  }
});

test("keeps ordinary agent JSON messages visible", () => {
  const text = JSON.stringify({
    content: "example JSON, not a subagent notification",
    status: { completed: "done" },
  });
  const entries = buildConversationState(
    makeThread([
      {
        type: "agentMessage",
        id: "agent-json",
        text,
        phase: null,
        memoryCitation: null,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [entry.id, entry.kind, entry.text]),
    [["agent-json", "message", text]],
  );
});

test("keeps lifecycle chronology between surrounding messages", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "userMessage",
        id: "user-1",
        content: [{ type: "text", text: "wait for worker" }],
      },
      {
        type: "collabAgentStatusUpdate",
        id: "status-1",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/root/worker",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: "worker finished" },
          },
          message: "worker finished",
        },
      },
      {
        type: "agentMessage",
        id: "agent-1",
        text: "The worker is done.",
        phase: null,
        memoryCitation: null,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [entry.id, entry.kind, entry.text]),
    [
      ["user-1", "mcpInput", "wait for worker"],
      ["status-1", "tool", "worker finished"],
      ["agent-1", "message", "The worker is done."],
    ],
  );
});

test("bounds long child completion lifecycle details", () => {
  const longMessage = [
    "first line",
    "second line",
    "third line",
    "fourth line",
    "fifth line",
    "sixth line",
    "seventh line",
    "eighth line",
    "ninth line",
    "tenth line",
    "eleventh line",
    "twelfth line",
    "thirteenth line",
    "fourteenth line",
  ].join("\n");
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentMessage",
        id: "child-1",
        operation: "childCompletion",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: longMessage,
        triggerTurn: true,
      },
      {
        type: "collabAgentStatusUpdate",
        id: "status-1",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/root/worker",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: longMessage },
          },
          message: longMessage,
        },
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.id, "status-1");
  assert.ok((entries[0]?.interAgent?.body?.length ?? 0) <= 120);
});

test("uses event-driven item timestamps instead of the parent turn timestamp", () => {
  const thread = makeThread([
    {
      type: "eventDrivenToolCall",
      id: "builtin-1",
      tool: "process_exit_subscribe",
      arguments: { session_id: 42 },
      status: "inProgress",
      output: null,
      startedAtMs: 2_000,
    },
    {
      type: "eventDrivenToolCall",
      id: "builtin-2",
      tool: "process_exit_subscribe",
      arguments: { session_id: 43 },
      status: "completed",
      output: { ok: true },
      startedAtMs: 3_000,
      completedAtMs: 4_000,
    },
  ]);
  thread.turns[0].startedAt = 10;
  thread.turns[0].completedAt = 20;

  const entries = buildConversationState(thread).entries;

  assert.deepEqual(
    entries.map((entry) => entry.timestamp),
    [formatClockTime(2), formatClockTime(4)],
  );
});

test("keeps captured process exit output out of the subscription input fact", () => {
  const capturedOutput = Array.from(
    { length: 16 },
    (_, index) => `captured line ${index + 1}`,
  ).join("\n");
  const entries = buildConversationState(
    makeThread([
      {
        type: "eventDrivenTool",
        id: "event-1",
        tool: "process_exit_subscribe",
        title: "Process exit subscription (build)",
        text: `Session 42 exited with code 0\nCaptured output:\n${capturedOutput}`,
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.text, "Session 42 exited with code 0");
  assert.equal(entries[0]?.text.includes("captured line 1"), false);
  assert.equal(entries[0]?.toolDetails, undefined);
  assert.deepEqual(entries[0]?.inputFact, {
    kind: "subscription",
    title: "Subscription event",
    detail: "Process exit subscription (build)",
    status: "received",
  });
});

test("uses meaningful multi-agent titles only for received message work", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentMessage",
        id: "msg-1",
        operation: "spawnAgent",
        senderThreadId: "thread-1",
        senderPath: "/root",
        recipientThreadId: "thread-2",
        recipientPath: "/root/worker",
        otherRecipientPaths: [],
        content: "do the work",
        triggerTurn: true,
      },
      {
        type: "collabAgentStatusUpdate",
        id: "status-1",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/root/worker",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: "done" },
          },
          message: "done",
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => entry.toolName),
    ["received from /root", "agent lifecycle"],
  );
});

test("summarizes wait_agent with receiver path and timeout", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentToolCall",
        id: "wait-1",
        tool: "wait",
        status: "completed",
        senderThreadId: "thread-1",
        senderPath: "/root",
        receiverThreadIds: ["thread-2"],
        receiverPaths: ["/root/worker"],
        timeoutMs: 30000,
        prompt: null,
        model: null,
        reasoningEffort: null,
        agentsStates: {},
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [entry.toolName, entry.text, entry.toolDetails]),
    [
      [
        "wait_agent",
        "wait on /root/worker for 30s",
        "Tool\nwait_agent\n\nStatus\ncompleted\n\ntarget\n/root/worker\n\ntimeout_ms\n30000",
      ],
    ],
  );
});

test("keeps malformed lifecycle facts visible without guessing identity", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentMessage",
        id: "msg-1",
        operation: "childCompletion",
        senderThreadId: "thread-2",
        senderPath: { path: "/root/worker" } as never,
        recipientThreadId: "thread-1",
        recipientPath: null as never,
        otherRecipientPaths: [{ path: "/root/other" } as never],
        content: { text: "done" } as never,
        triggerTurn: true,
      },
      {
        type: "collabAgentStatusUpdate",
        id: "status-1",
        senderThreadId: "thread-2",
        senderPath: { path: "/root/worker" } as never,
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: { path: "/root/worker" } as never,
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: "done" },
          },
          message: { text: "done" } as never,
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      title: entry.interAgent?.title,
      primaryPath: entry.interAgent?.primaryPath,
      direction: entry.interAgent?.direction,
    })),
    [
      {
        id: "msg-1",
        title: "@unknown",
        primaryPath: "unknown",
        direction: "event",
      },
      {
        id: "status-1",
        title: "@unknown",
        primaryPath: "unknown",
        direction: "event",
      },
    ],
  );
});

test("does not render child completion envelopes in event-driven tools as multi-agent tools", () => {
  const content =
    '<subagent_notification>\n{"agent_path":"/root/worker","status":{"completed":"done"}}\n</subagent_notification>';
  const entries = buildConversationState(
    makeThread([
      {
        type: "eventDrivenTool",
        id: "event-1",
        tool: "spawn_agent",
        title: "Subagent completed",
        text: JSON.stringify({
          author: "/root/worker",
          recipient: "/root",
          other_recipients: [],
          content,
          operation: "childCompletion",
          trigger_turn: true,
          sender_thread_id: "thread-2",
          recipient_thread_id: "thread-1",
          status: {
            completed: "done",
          },
        }),
      },
    ]),
  ).entries;

  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.kind, "event");
  assert.equal(entries[0]?.toolCategory, undefined);
  assert.notEqual(entries[0]?.toolName, "/root/worker subagent completion");
  assert.ok(!entries[0]?.text.startsWith("Received child completion"));
  assert.equal(entries[0]?.inputFact?.inspectItemId, undefined);
});

test("does not render child completion envelopes in agent messages as multi-agent tools", () => {
  const text = JSON.stringify({
    author: "/root/worker",
    recipient: "/root",
    other_recipients: [],
    content: "done",
    operation: "childCompletion",
    trigger_turn: true,
    sender_thread_id: "thread-2",
    recipient_thread_id: "thread-1",
  });
  const entries = buildConversationState(
    makeThread([
      {
        type: "agentMessage",
        id: "msg-1",
        text,
        phase: null,
        memoryCitation: null,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => [entry.kind, entry.text, entry.toolName]),
    [["message", text, undefined]],
  );
});

test("keeps ordinary child completion JSON in agent messages as text", () => {
  const text = JSON.stringify({
    operation: "childCompletion",
    content: "this is ordinary model output",
  });
  const entries = buildConversationState(
    makeThread([
      {
        type: "agentMessage",
        id: "msg-1",
        text,
        phase: null,
        memoryCitation: null,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      kind: entry.kind,
      role: entry.role,
      text: entry.text,
      toolCategory: entry.toolCategory,
    })),
    [
      {
        kind: "message",
        role: "agent",
        text,
        toolCategory: undefined,
      },
    ],
  );
});

test("keeps ordinary child completion JSON in event-driven tools as event text", () => {
  const text = JSON.stringify({
    operation: "childCompletion",
    content: "not a collab envelope",
  });
  const entries = buildConversationState(
    makeThread([
      {
        type: "eventDrivenTool",
        id: "event-1",
        tool: "schedule_subscribe",
        title: "Schedule fired",
        text,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      kind: entry.kind,
      text: entry.text,
      toolName: entry.toolName,
      toolCategory: entry.toolCategory,
    })),
    [
      {
        kind: "event",
        text,
        toolName: undefined,
        toolCategory: undefined,
      },
    ],
  );
});

test("keeps the compact marker separate from its typed summary message", () => {
  const state = buildConversationState(
    normalizeThreadSnapshot(
      makeThreadWithTurns([
        makeTurn(
          [
            {
              type: "contextCompaction",
              id: "compact-1",
            },
            {
              type: "agentMessage",
              id: "compact-1:summary",
              text: "Summarizing previous context.",
              phase: null,
              memoryCitation: null,
            },
            makeInitContext("ctx-1"),
            {
              type: "agentMessage",
              id: "after-compact",
              text: "continued",
              phase: null,
              memoryCitation: null,
            },
          ],
          { id: "turn-2", startedAt: 2, completedAt: 2 },
        ),
      ]),
    ),
  );

  assert.deepEqual(
    state.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["compact-1:summary", "message"],
      ["ctx-1", "context"],
      ["after-compact", "message"],
    ],
  );
  const compactEntry = state.cells[0]?.entries[0];
  assert.equal(compactEntry?.kind, "compact");
  assert.equal(
    state.cells[1]?.entries[0]?.text,
    "Summarizing previous context.",
  );
});

test("keeps a compact pair atomic between adjacent agent messages", () => {
  const entries: ConversationEntry[] = [
    {
      id: "before-compact",
      kind: "message",
      author: "Root",
      role: "agent",
      text: "before",
      timestamp: "09:40",
      attachments: [],
      turnId: "turn-1",
    },
    {
      id: "compact-1",
      kind: "compact",
      author: "Root",
      role: "system",
      text: "Conversation summarized",
      timestamp: "09:41",
      attachments: [],
      turnId: "turn-1",
    },
    {
      id: "compact-1:summary",
      kind: "message",
      author: "Root",
      role: "agent",
      text: "summary",
      timestamp: "09:41",
      attachments: [],
      turnId: "turn-1",
    },
    {
      id: "after-compact",
      kind: "message",
      author: "Root",
      role: "agent",
      text: "after",
      timestamp: "09:42",
      attachments: [],
      turnId: "turn-1",
    },
  ];

  assert.deepEqual(
    buildConversationCells(entries).map((cell) => [
      cell.id,
      cell.entries.map((entry) => entry.id),
    ]),
    [
      ["before-compact", ["before-compact"]],
      ["compact-1", ["compact-1"]],
      ["compact-1:summary", ["compact-1:summary"]],
      ["after-compact", ["after-compact"]],
    ],
  );
});

test("renders backend thread/read compact projection with summary and init context", () => {
  const state = buildConversationState(
    normalizeThreadSnapshot(
      makeThreadWithTurns([
        makeTurn(
          [
            {
              type: "contextCompaction",
              id: "item-1",
              summary: "compact summary body from thread/read",
            },
            {
              type: "injectedContext",
              id: "ctx-1",
              kind: "compactionBoundary",
              injectionReason: "compaction",
              title: "Init Context",
              preview: "Init Context",
              sections: [
                {
                  label: "User Preferences",
                  text: "# User Preferences\n\nProject body",
                },
              ],
            },
          ],
          { id: "compact-turn", startedAt: 2, completedAt: 2 },
        ),
      ]),
    ),
  );

  assert.deepEqual(
    state.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["item-1", "compact"],
      ["item-1:summary", "message"],
      ["ctx-1", "context"],
    ],
  );
  assert.equal(state.cells[0]?.entries[0]?.kind, "compact");
  assert.equal(
    state.cells[1]?.entries[0]?.text,
    "compact summary body from thread/read",
  );
  assert.deepEqual(
    state.cells
      .flatMap((cell) => cell.entries)
      .map((entry) => entry.text)
      .filter((text) => text.includes("old")),
    [],
  );
});

test("compact read projection preserves command and tool evidence across the boundary", () => {
  const state = buildConversationState(
    makeThreadWithTurns([
      makeTurn(
        [
          {
            type: "contextCompaction",
            id: "compact-1",
            summary: null,
          },
          {
            type: "agentMessage",
            id: "compact-1:summary",
            text: "compact summary body from thread/read",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "compact-turn", startedAt: 2, completedAt: 2 },
      ),
      makeTurn(
        [
          {
            type: "agentMessage",
            id: "post-agent",
            text: "continued after compact",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "commandExecution",
            id: "post-cmd",
            command: "git status --short",
            cwd: "/repo",
            status: "running",
            aggregatedOutput: null,
            exitCode: null,
            durationMs: null,
          },
          {
            type: "builtinToolCall",
            id: "post-builtin",
            tool: "poll_event",
            arguments: {},
            status: "completed",
            output: { source_hint: "inter_agent" },
          },
        ],
        {
          id: "turn-post",
          status: "running",
          startedAt: null,
          completedAt: null,
          durationMs: null,
        },
      ),
    ]),
  );

  const compactEntry = state.cells[0]?.entries[0];
  assert.equal(compactEntry?.kind, "compact");
  assert.equal(
    state.cells.find((cell) => cell.id === "compact-1:summary")?.entries[0]
      ?.text,
    "compact summary body from thread/read",
  );
  assert.deepEqual(
    state.cells.flatMap((cell) => cell.entries.map((entry) => entry.id)),
    [
      "compact-1",
      "compact-1:summary",
      "post-agent",
      "post-cmd",
      "post-builtin",
    ],
  );
});

test("renders the backend-projected compact-triggering turn from the marker", () => {
  const firstPrompt =
    "editor支持一下diff editor吧然后从 git panel点击变化的文件能直接跳转editor的diff view";
  const followupPrompt = "等下刚才发送的user message没显示";
  const state = buildConversationState(
    normalizeThreadSnapshot(
      makeThreadWithTurns([
        makeTurn(
          [
            {
              type: "userMessage",
              id: "item-12",
              content: [{ type: "text", text: firstPrompt }],
            },
            {
              type: "agentMessage",
              id: "item-13",
              text: "Summarizing previous context.",
              phase: null,
              memoryCitation: null,
            },
            {
              type: "commandExecution",
              id: "cmd-1",
              command: "git status --short",
              cwd: "/repo",
              status: "completed",
              aggregatedOutput: " M file.ts\n",
              exitCode: 0,
              durationMs: 10,
            },
            {
              type: "contextCompaction",
              id: "compact-1",
            },
            makeInitContext("ctx-1"),
            {
              type: "userMessage",
              id: "item-16",
              content: [{ type: "text", text: followupPrompt }],
            },
          ],
          {
            id: "turn-active",
            status: "running",
            startedAt: 2,
            completedAt: null,
            durationMs: null,
          },
        ),
      ]),
    ),
  );

  assert.deepEqual(
    state.entries
      .filter(
        (entry) =>
          entry.kind === "mcpInput" &&
          entry.mcpInput?.source?.kind === "client",
      )
      .map((entry) => [entry.id, entry.text]),
    [["item-16", followupPrompt]],
  );
  assert.deepEqual(
    state.cells
      .filter((cell) =>
        cell.entries.some(
          (entry) =>
            entry.kind === "mcpInput" &&
            entry.mcpInput?.source?.kind === "client",
        ),
      )
      .map((cell) => cell.id),
    ["item-16"],
  );
  assert.deepEqual(
    state.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["ctx-1", "context"],
      ["item-16", "mcpInput"],
    ],
  );
  assert.deepEqual(
    state.cells
      .flatMap((cell) => cell.entries)
      .map((entry) => entry.id)
      .filter((id) => id === "item-12" || id === "item-13" || id === "cmd-1"),
    [],
  );
  const compactEntry = state.cells[0]?.entries[0];
  assert.equal(compactEntry?.kind, "compact");
});

test("primary conversation starts at the latest compact pair", async () => {
  const durableThread = makeThreadWithTurns([
    makeTurn(
      [
        {
          type: "userMessage",
          id: "old-user",
          content: [{ type: "text", text: "old request" }],
        },
      ],
      { id: "turn-1" },
    ),
    makeTurn(
      [
        {
          type: "contextCompaction",
          id: "compact-1",
        },
        {
          type: "agentMessage",
          id: "compact-1:summary",
          text: "summary after first compact",
          phase: null,
          memoryCitation: null,
        },
        {
          type: "agentMessage",
          id: "after-first-compact",
          text: "continued after first compact",
          phase: null,
          memoryCitation: null,
        },
      ],
      { id: "turn-2", startedAt: 2, completedAt: 2 },
    ),
    makeTurn(
      [
        {
          type: "contextCompaction",
          id: "compact-2",
        },
        {
          type: "agentMessage",
          id: "compact-2:summary",
          text: "summary after second compact",
          phase: null,
          memoryCitation: null,
        },
        {
          type: "agentMessage",
          id: "after-second-compact",
          text: "continued after second compact",
          phase: null,
          memoryCitation: null,
        },
      ],
      { id: "turn-3", startedAt: 3, completedAt: 3 },
    ),
    makeTurn(
      [
        {
          type: "contextCompaction",
          id: "compact-3",
        },
        {
          type: "agentMessage",
          id: "compact-3:summary",
          text: "summary after third compact",
          phase: null,
          memoryCitation: null,
        },
        {
          type: "injectedContext",
          id: "ctx-3",
          kind: "compactionBoundary",
          injectionReason: "compaction",
          title: "Init Context",
          preview: "Project",
          sections: [{ label: "Project", text: "fresh context" }],
        },
        {
          type: "agentMessage",
          id: "ordinary:summary",
          text: "ordinary suffix-like evidence",
          phase: null,
          memoryCitation: null,
        },
        {
          type: "agentMessage",
          id: "after-third-compact",
          text: "continued after third compact",
          phase: null,
          memoryCitation: null,
        },
      ],
      { id: "turn-4", startedAt: 4, completedAt: 4 },
    ),
  ]);
  const authoritativeThread = pruneThreadToLatestCommittedCompaction(
    normalizeThreadSnapshot(durableThread),
  );
  const state = buildConversationState(authoritativeThread);

  assert.deepEqual(
    authoritativeThread.turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    [
      "compact-3",
      "compact-3:summary",
      "ctx-3",
      "ordinary:summary",
      "after-third-compact",
    ],
  );
  assert.deepEqual(
    state.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-3", "compact"],
      ["compact-3:summary", "message"],
      ["ctx-3", "context"],
      ["ordinary:summary", "message"],
    ],
  );
  assert.equal(state.cells[1]?.entries[0]?.text, "summary after third compact");
  assert.equal(
    state.cells[3]?.entries[0]?.text,
    "ordinary suffix-like evidence",
  );
  assert.deepEqual(
    state.cells[3]?.entries.map((entry) => entry.id),
    ["ordinary:summary", "after-third-compact"],
  );
  assert.deepEqual(
    (await buildConversationSearchResultsAsync(state.cells, "summary after first compact")).results,
    [],
  );
  assert.deepEqual(
    (await buildConversationSearchResultsAsync(state.cells, "summary after second compact")).results,
    [],
  );
  assert.deepEqual(
    (await buildConversationSearchResultsAsync(
      state.cells,
      "ordinary suffix-like evidence",
    )).results.map((result) => result.entryId),
    ["ordinary:summary"],
  );
});

test("primary conversation keeps only the compact initialization after its summary", () => {
  const thread = makeThreadWithTurns([
    makeTurn(
      [
        {
          ...makeInitContext("init-a"),
          kind: "initialization",
          injectionReason: "initialization",
        },
      ],
      {
        id: "turn-initialization",
        startedAt: 1,
        completedAt: 1,
      },
    ),
    makeTurn(
      [
        { type: "contextCompaction", id: "compact-1" },
        {
          type: "agentMessage",
          id: "compact-1:summary",
          text: "summary",
          phase: null,
          memoryCitation: null,
        },
        {
          ...makeInitContext("init-b"),
          kind: "compactionBoundary",
          injectionReason: "compaction",
        },
      ],
      { id: "turn-compact", startedAt: 2, completedAt: 2 },
    ),
  ]);

  const state = buildConversationState(
    pruneThreadToLatestCommittedCompaction(normalizeThreadSnapshot(thread)),
  );

  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    ["compact-1", "compact-1:summary", "init-b"],
  );
  assert.equal(state.entries.some((entry) => entry.id.startsWith("init-a")), false);
});

test("primary conversation hides standalone initialization tools around Compact", () => {
  const payload = '[{"type":"function","name":"exec"}]';
  const thread = makeThreadWithTurns([
    makeTurn([makeInitializationTools("tools-1", payload)], {
      id: "initialization",
    }),
    makeTurn(
      [
        { type: "contextCompaction", id: "compact-1" },
        makeInitializationTools("tools-duplicate", "wrong duplicate"),
      ],
      { id: "turn-2", startedAt: 2, completedAt: 2 },
    ),
    makeTurn(
      [
        { type: "contextCompaction", id: "compact-2" },
        makeInitContext("ctx-2"),
      ],
      { id: "turn-3", startedAt: 3, completedAt: 3 },
    ),
  ]);

  const state = buildConversationState(thread);
  const toolsEntries = state.entries.filter((entry) =>
    entry.id.startsWith("tools-1"),
  );

  assert.equal(toolsEntries.length, 0);
  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    ["compact-2", "ctx-2"],
  );
  assert.deepEqual(
    state.cells.map((cell) => cell.id),
    ["compact-2", "ctx-2"],
  );
  assert.equal(
    state.entries.some((entry) => entry.id.startsWith("ctx-2")),
    true,
  );

  const reloadedState = buildConversationState(
    mergeThreadSnapshot(normalizeThreadSnapshot(thread), thread),
  );
  assert.deepEqual(
    reloadedState.entries.map((entry) => entry.id),
    state.entries.map((entry) => entry.id),
  );
  assert.equal(reloadedState.entries.at(-1)?.id, "ctx-2");
});

test("primary conversation hides standalone initialization tools without Compact", () => {
  const state = buildConversationState(
    makeThreadWithTurns([
      makeTurn(
        [
          makeInitializationTools("tools-original", "original payload"),
          makeInitContext("ctx-original"),
          {
            type: "agentMessage",
            id: "after-context",
            text: "continued",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "initialization" },
      ),
    ]),
  );

  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    ["ctx-original", "after-context"],
  );
});

test("primary conversation hides restored standalone tools across Compact recovery", () => {
  const state = buildConversationState(
    makeThreadWithTurns([
      makeTurn(
        [makeInitializationTools("tools-restored", "restored payload")],
        { id: "initialization", startedAt: 1, completedAt: 1 },
      ),
      makeTurn(
        [
          { type: "contextCompaction", id: "compact-cross-turn" },
          {
            type: "agentMessage",
            id: "compact-cross-turn:summary",
            text: "Compacted summary",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "compact-turn", startedAt: 2, completedAt: 2 },
      ),
      makeTurn(
        [
          makeInitContext("ctx-cross-turn"),
          {
            type: "agentMessage",
            id: "after-cross-turn-context",
            text: "continued",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "recovery-turn", startedAt: 3, completedAt: 3 },
      ),
    ]),
  );

  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    [
      "compact-cross-turn",
      "compact-cross-turn:summary",
      "ctx-cross-turn",
      "after-cross-turn-context",
    ],
  );
});

test("primary conversation hides standalone tools beside a completed recovery context", () => {
  const payload = '[{"type":"function","name":"exec"}]';
  const state = buildConversationState(
    makeThreadWithTurns([
      makeTurn(
        [makeInitializationTools("tools-live-recovery", payload)],
        { id: "initialization", startedAt: 1, completedAt: 1 },
      ),
      makeTurn(
        [
          {
            type: "contextCompaction",
            id: "compact-live-recovery",
            startedAtMs: 2_000,
          },
          {
            type: "agentMessage",
            id: "compact-live-recovery:summary",
            text: "Compacted summary",
            phase: null,
            memoryCitation: null,
          },
          makeInitContext("ctx-live-recovery"),
          {
            type: "agentMessage",
            id: "after-live-recovery",
            text: "continued",
            phase: null,
            memoryCitation: null,
          },
        ],
        {
          id: "compact-turn",
          status: "running",
          startedAt: 2,
          completedAt: null,
          durationMs: null,
        },
      ),
    ]),
  );

  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    [
      "compact-live-recovery",
      "compact-live-recovery:summary",
      "ctx-live-recovery",
      "after-live-recovery",
    ],
  );
  assert.equal(state.entries.at(3)?.id, "after-live-recovery");
});

test("primary conversation hides standalone Compact-time tool captures", () => {
  const payload = '[{"type":"function","name":"exec"}]';
  const thread = makeThreadWithTurns([
    makeTurn([{ type: "contextCompaction", id: "compact-1" }], {
      id: "turn-1",
      startedAt: 1,
      completedAt: 1,
    }),
    makeTurn([makeCompactionTools("compact-tools-1", payload)], {
      id: "capture",
      startedAt: 2,
      completedAt: 2,
    }),
    makeTurn(
      [
        { type: "contextCompaction", id: "compact-2" },
        makeCompactionTools("compact-tools-duplicate", "wrong duplicate"),
        makeInitContext("ctx-2"),
      ],
      { id: "turn-2", startedAt: 3, completedAt: 3 },
    ),
  ]);

  const state = buildConversationState(thread);
  const toolsEntries = state.entries.filter((entry) =>
    entry.id.startsWith("compact-tools-1"),
  );

  assert.equal(toolsEntries.length, 0);
  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    ["compact-2", "ctx-2"],
  );
  assert.equal(
    state.entries.some((entry) =>
      entry.id.startsWith("compact-tools-duplicate"),
    ),
    false,
  );
});

test("primary conversation hides a live standalone Compact-time tool capture", () => {
  const payload = `[{"type":"function","description":"${"x".repeat(128 * 1024)}"}]`;
  const state = buildConversationState(
    makeThreadWithTurns([
      makeTurn(
        [
          { type: "contextCompaction", id: "compact-live" },
          {
            type: "agentMessage",
            id: "compact-live:summary",
            text: "Compacted summary",
            phase: null,
            memoryCitation: null,
          },
          makeCompactionTools("compact-tools-live", payload),
          makeInitContext("ctx-live"),
        ],
        { id: "turn-live", startedAt: 1, completedAt: 1 },
      ),
    ]),
  );

  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    [
      "compact-live",
      "compact-live:summary",
      "ctx-live",
    ],
  );
  assert.deepEqual(
    state.cells.map((cell) => cell.id),
    [
      "compact-live",
      "compact-live:summary",
      "ctx-live",
    ],
  );
  assert.equal(state.entries.at(-1)?.id, "ctx-live");
});

test("restored checkpoint tools stay hidden from the primary Conversation projection", () => {
  const payload = `[{"type":"function","description":"${"x".repeat(512 * 1024)}"}]`;
  const tools = makeCompactionTools("checkpoint-tools", payload);
  const checkpoint = makeThreadWithTurns([
    makeTurn(
      [
        tools,
        { type: "contextCompaction", id: "compact-restored" },
        {
          type: "agentMessage",
          id: "compact-restored:summary",
          text: "Compacted summary",
          phase: null,
          memoryCitation: null,
        },
        makeInitContext("ctx-restored"),
      ],
      { id: "checkpoint-turn", startedAt: 2, completedAt: 3 },
    ),
  ]);

  const liveState = buildConversationState(checkpoint);
  assert.deepEqual(
    liveState.entries.map((entry) => entry.id),
    [
      "compact-restored",
      "compact-restored:summary",
      "ctx-restored",
    ],
  );
  assert.equal(
    liveState.flatItems.find((item) => item.id === "checkpoint-tools")?.item,
    undefined,
  );
  assert.equal(liveState.entries.at(-1)?.id, "ctx-restored");

  const normalized = normalizeThreadSnapshot(checkpoint);
  const reloaded = mergeThreadSnapshot(normalized, checkpoint);
  const reloadState = buildConversationState(reloaded);
  assert.deepEqual(
    reloadState.entries.map((entry) => entry.id),
    liveState.entries.map((entry) => entry.id),
  );
  assert.equal(
    reloadState.entries.filter(
      (entry) => entry.toolName === "Compact-time Tools · Tools",
    ).length,
    0,
  );
  assert.equal(reloadState.entries.at(-1)?.id, "ctx-restored");
});

test("rescued checkpoint tools do not open a provisional compact continuation", () => {
  const state = buildConversationState(
    makeThreadWithTurns([
      makeTurn(
        [
          makeCompactionTools("checkpoint-tools", "original payload"),
          {
            type: "contextCompaction",
            id: "compact-provisional",
            startedAtMs: 2_000,
          },
        ],
        {
          id: "compact-turn",
          status: "running",
          startedAt: 2,
          completedAt: null,
          durationMs: null,
        },
      ),
      makeTurn(
        [
          {
            type: "agentMessage",
            id: "unproven-message",
            text: "must remain hidden",
            phase: null,
            memoryCitation: null,
          },
        ],
        {
          id: "unproven-turn",
          status: "running",
          startedAt: null,
          completedAt: null,
          durationMs: null,
        },
      ),
      makeTurn(
        [
          makeInitContext("ctx-proven"),
          {
            type: "agentMessage",
            id: "proven-message",
            text: "visible continuation",
            phase: null,
            memoryCitation: null,
          },
        ],
        {
          id: "proven-turn",
          status: "running",
          startedAt: null,
          completedAt: null,
          durationMs: null,
        },
      ),
    ]),
  );

  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    [
      "compact-provisional",
      "ctx-proven",
      "proven-message",
    ],
  );
  assert.equal(
    state.entries.some((entry) => entry.id === "unproven-message"),
    false,
  );
});

test("primary conversation hides Compact-time tools without Init Context", () => {
  const payload = '[{"type":"function","name":"exec"}]';
  const state = buildConversationState(
    makeThreadWithTurns([
      makeTurn(
        [
          { type: "contextCompaction", id: "compact-no-context" },
          makeCompactionTools("compact-tools-no-context", payload),
          {
            type: "agentMessage",
            id: "after-compact",
            text: "continued",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "turn-no-context", startedAt: 1, completedAt: 1 },
      ),
    ]),
  );

  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    [
      "compact-no-context",
      "after-compact",
    ],
  );
  assert.equal(state.entries[1]?.id, "after-compact");
});

test("selected thread normalization hides null-timestamp initialization tools", () => {
  const tools = Array.from({ length: 57 }, (_, index) => ({
    type: "function",
    name: `tool_${index + 1}`,
    parameters: {
      type: "object",
      properties: { city: { type: "string" } },
    },
  }));
  const payload = JSON.stringify(tools);
  const normalized = normalizeThreadSnapshot(
    makeThreadWithTurns([
      makeTurn([makeInitializationTools("real-tools", payload)], {
        id: "auto-compact-0",
        startedAt: null,
        completedAt: null,
        durationMs: null,
      }),
      makeTurn(
        [
          { type: "contextCompaction", id: "real-compact" },
          {
            type: "agentMessage",
            id: "real-compact:summary",
            text: "Compacted summary",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "injectedContext",
            id: "post-compact-context",
            kind: "compactionBoundary",
            injectionReason: "compaction",
            title: "Init Context",
            preview: "post compact",
            sections: Array.from({ length: 9 }, (_, index) => ({
              label: `Context ${index + 1}`,
              text: `context ${index + 1}`,
            })),
          },
        ],
        { id: "committed-compact", startedAt: 2, completedAt: 2 },
      ),
    ]),
  );
  const state = buildConversationState(normalized);
  const toolsEntry = state.entries.find(
    (entry) => entry.id === "real-tools:section:0",
  );

  assert.equal(toolsEntry, undefined);
  assert.equal(
    state.cells.some((cell) => cell.id === "real-tools:section:0"),
    false,
  );
  assert.equal(
    state.entries.filter(
      (entry) => entry.toolName === "Initialization Tools · Tools",
    ).length,
    0,
  );
  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    [
      "real-compact",
      "real-compact:summary",
      "post-compact-context",
    ],
  );
});

test("provisional compact marker is the primary search and virtualization boundary", async () => {
  const state = buildConversationState(
    makeThreadWithTurns([
      makeTurn(
        [
          {
            type: "contextCompaction",
            id: "compact-old",
            completedAtMs: 1_000,
          },
          {
            type: "agentMessage",
            id: "compact-old:summary",
            text: "old searchable summary",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "agentMessage",
            id: "old-continuation",
            text: "old searchable continuation",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "turn-old", startedAt: 1, completedAt: 1 },
      ),
      makeTurn(
        [
          {
            type: "contextCompaction",
            id: "compact-new",
            startedAtMs: 2_000,
          },
          {
            type: "agentMessage",
            id: "same-turn-late-old",
            text: "old searchable same-turn late delivery",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "agentMessage",
            id: "compact-new:summary",
            text: "streaming summary",
            phase: null,
            memoryCitation: null,
            startedAtMs: 2_001,
          },
        ],
        {
          id: "turn-new",
          status: "running",
          startedAt: 2,
          completedAt: null,
          durationMs: null,
        },
      ),
      makeTurn(
        [
          {
            type: "agentMessage",
            id: "later-turn-late-old",
            text: "old searchable later-turn delivery",
            phase: null,
            memoryCitation: null,
          },
        ],
        {
          id: "turn-late-old",
          status: "running",
          startedAt: null,
          completedAt: null,
          durationMs: null,
        },
      ),
      makeTurn(
        [
          {
            type: "injectedContext",
            id: "ctx-new",
            kind: "compactionBoundary",
            injectionReason: "compaction",
            title: "Init Context",
            preview: "Init Context",
            sections: [{ label: "Project", text: "fresh context" }],
          },
          {
            type: "agentMessage",
            id: "proven-post-boundary",
            text: "proven post-boundary continuation",
            phase: null,
            memoryCitation: null,
          },
        ],
        {
          id: "turn-proven",
          status: "running",
          startedAt: null,
          completedAt: null,
          durationMs: null,
        },
      ),
    ]),
  );

  assert.deepEqual(
    state.flatItems.map((item) => item.id),
    ["compact-new", "compact-new:summary", "ctx-new", "proven-post-boundary"],
  );
  assert.deepEqual(
    state.entries.map((entry) => entry.id),
    [
      "compact-new",
      "compact-new:summary",
      "ctx-new",
      "proven-post-boundary",
    ],
  );
  assert.deepEqual(
    state.cells.map((cell) => cell.id),
    [
      "compact-new",
      "compact-new:summary",
      "ctx-new",
      "proven-post-boundary",
    ],
  );
  assert.deepEqual(
    (await buildConversationSearchResultsAsync(state.cells, "old searchable")).results,
    [],
  );
});

test("live second compact atomically replaces the first primary pair and matches reload", () => {
  const firstThread = normalizeThreadSnapshot(
    makeThreadWithTurns([
      makeTurn(
        [
          {
            type: "contextCompaction",
            id: "compact-1",
          },
          {
            type: "agentMessage",
            id: "compact-1:summary",
            text: "first summary",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "injectedContext",
            id: "ctx-1",
            kind: "compactionBoundary",
            injectionReason: "compaction",
            title: "Init Context",
            preview: "Project",
            sections: [{ label: "Project", text: "fresh context" }],
          },
          {
            type: "agentMessage",
            id: "after-first",
            text: "after first",
            phase: null,
            memoryCitation: null,
          },
        ],
        { id: "turn-1", startedAt: 1, completedAt: 1 },
      ),
    ]),
  );
  const firstState = buildConversationState(firstThread);
  const secondThread = pruneThreadToLatestCommittedCompaction(
    normalizeThreadSnapshot({
      ...makeThreadWithTurns([
        ...firstThread.turns,
        makeTurn(
          [
            {
              type: "contextCompaction",
              id: "compact-2",
            },
            {
              type: "agentMessage",
              id: "compact-2:summary",
              text: "second summary",
              phase: null,
              memoryCitation: null,
            },
            {
              type: "injectedContext",
              id: "ctx-2",
              kind: "compactionBoundary",
              injectionReason: "compaction",
              title: "Init Context",
              preview: "Project",
              sections: [{ label: "Project", text: "fresh context" }],
            },
            {
              type: "commandExecution",
              id: "after-second-tool",
              command: "git status --short",
              cwd: "/repo",
              status: "completed",
              aggregatedOutput: "",
              exitCode: 0,
              durationMs: 1,
            },
          ],
          { id: "turn-2", startedAt: 2, completedAt: 2 },
        ),
      ]),
      activeCommandItems: [
        {
          type: "commandExecution",
          id: "untimed-pre-second-compact",
          command: "pnpm stale",
          cwd: "/repo",
          processId: "stale-process",
          source: "agent",
          status: "running",
          notifyOn: "exit",
          aggregatedOutput: null,
          exitCode: null,
          durationMs: null,
        },
      ],
    }),
  );
  const liveState = buildConversationState(secondThread, firstState);
  const reloadState = buildConversationState(secondThread);

  assert.deepEqual(
    liveState.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-2", "compact"],
      ["compact-2:summary", "message"],
      ["ctx-2", "context"],
      ["after-second-tool", "tool"],
    ],
  );
  assert.deepEqual(
    liveState.cells.map((cell) => [cell.id, cell.kind]),
    reloadState.cells.map((cell) => [cell.id, cell.kind]),
  );
  assert.deepEqual(
    secondThread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-2", "compact-2:summary", "ctx-2", "after-second-tool"],
  );
});

test("compact marker keeps same-turn and later-turn entries after the boundary", () => {
  const state = buildConversationState(
    normalizeThreadSnapshot(
      makeThreadWithTurns([
        makeTurn(
          [
            {
              type: "userMessage",
              id: "before-user",
              content: [{ type: "text", text: "before compact" }],
            },
            {
              type: "contextCompaction",
              id: "compact-1",
            },
            {
              type: "agentMessage",
              id: "compact-1:summary",
              text: "summary",
              phase: null,
              memoryCitation: null,
            },
            {
              type: "agentMessage",
              id: "stale-hydration-tail",
              text: "belongs to the pre-compact phase",
              phase: null,
              memoryCitation: null,
            },
            {
              type: "injectedContext",
              id: "ctx-1",
              kind: "compactionBoundary",
              injectionReason: "compaction",
              title: "Init Context",
              preview: "Init Context",
              sections: [{ label: "Project", text: "project context" }],
            },
            {
              type: "agentMessage",
              id: "same-turn-agent-after",
              text: "same turn after compact",
              phase: null,
              memoryCitation: null,
            },
            {
              type: "commandExecution",
              id: "same-turn-tool-after",
              command: "git status --short",
              cwd: "/repo",
              status: "completed",
              aggregatedOutput: "",
              exitCode: 0,
              durationMs: 1,
            },
          ],
          { id: "turn-compact" },
        ),
        makeTurn(
          [
            {
              type: "userMessage",
              id: "later-user",
              content: [{ type: "text", text: "later user" }],
            },
            {
              type: "agentMessage",
              id: "later-agent",
              text: "later agent",
              phase: null,
              memoryCitation: null,
            },
          ],
          { id: "turn-later", startedAt: 2, completedAt: 2 },
        ),
      ]),
    ),
  );

  assert.deepEqual(
    state.cells.map((cell) => cell.id),
    [
      "compact-1",
      "compact-1:summary",
      "ctx-1",
      "same-turn-agent-after",
      "same-turn-tool-after",
      "later-user",
      "later-agent",
    ],
  );
});

test("live compact projection matches a fresh reload build", () => {
  const initialThread = makeThreadWithTurns([
    makeTurn(
      [
        {
          type: "userMessage",
          id: "same-turn-user",
          content: [{ type: "text", text: "trigger compact" }],
        },
        {
          type: "agentMessage",
          id: "same-turn-agent",
          text: "working before compact",
          phase: null,
          memoryCitation: null,
        },
      ],
      {
        id: "turn-active",
        status: "running",
        completedAt: null,
        durationMs: null,
      },
    ),
  ]);
  const compactedThread = makeThreadWithTurns([
    makeTurn(
      [
        ...initialThread.turns[0]!.items,
        {
          type: "contextCompaction",
          id: "compact-1",
          summary: "summary",
        },
        {
          type: "injectedContext",
          id: "ctx-1",
          kind: "compactionBoundary",
          injectionReason: "compaction",
          title: "Init Context",
          preview: "Init Context",
          sections: [{ label: "Project", text: "project context" }],
        },
      ],
      {
        id: "turn-active",
        status: "running",
        completedAt: null,
        durationMs: null,
      },
    ),
  ]);

  const initialState = buildConversationState(initialThread);
  const projectedCompactedThread = normalizeThreadSnapshot(compactedThread);
  const liveState = buildConversationState(
    projectedCompactedThread,
    initialState,
  );
  const reloadState = buildConversationState(projectedCompactedThread);
  const project = (state: typeof liveState) =>
    state.cells.map((cell) => ({
      id: cell.id,
      kind: cell.kind,
      entries: cell.entries.map((entry) => ({
        id: entry.id,
      })),
    }));

  assert.deepEqual(project(liveState), project(reloadState));
  assert.deepEqual(
    liveState.cells.map((cell) => cell.id),
    ["compact-1", "compact-1:summary", "ctx-1"],
  );
  assert.equal(liveState.cells[1]?.entries[0]?.text, "summary");
});

test("hides reasoning entries while keeping adjacent builtin schedule tools visible", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "reasoning",
        id: "reasoning-empty",
        summary: [],
        content: [],
      },
      {
        type: "reasoning",
        id: "reasoning-with-text",
        summary: ["considering options"],
        content: ["private details"],
      },
      {
        type: "builtinToolCall",
        id: "builtin-schedule",
        tool: "schedule_subscribe",
        arguments: {
          label: "daily digest",
          schedule: {
            kind: "every_interval",
            interval_ms: 21_600_000,
          },
        },
        status: "completed",
        output: { subscription_id: "sub-1" },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
      toolName: entry.toolName,
      toolCategory: entry.toolCategory,
    })),
    [
      {
        id: "builtin-schedule",
        kind: "tool",
        text: "schedule_subscribe • daily digest • every_interval 6h",
        toolName: "schedule_subscribe",
        toolCategory: "eventDrivenSubscription",
      },
    ],
  );
});

test("builds visible entries for poll_event builtin tools", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "builtinToolCall",
        id: "builtin-poll",
        tool: "poll_event",
        arguments: {},
        status: "completed",
        output: {
          timedOut: false,
          sourceCategory: "command",
          sourceHint: "mailbox_message",
          waitedMs: 14,
          initialTimeoutMs: 50,
          currentTimeoutMs: 50,
          hardCapTimeoutMs: 1000,
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
      toolName: entry.toolName,
      toolCategory: entry.toolCategory,
    })),
    [
      {
        id: "builtin-poll",
        kind: "tool",
        text: "poll_event • command",
        toolName: "poll_event",
        toolCategory: "external",
      },
    ],
  );
});

test("builds visible entries for runtime state inspection builtin tools", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "builtinToolCall",
        id: "builtin-list-commands-empty",
        tool: "list_commands",
        arguments: {},
        status: "completed",
        output: {
          commands: [],
        },
      },
      {
        type: "builtinToolCall",
        id: "builtin-list-commands-running",
        tool: "list_commands",
        arguments: {},
        status: "completed",
        output: {
          commands: [
            {
              command_id: 7,
              call_id: "exec-1",
              label: "rtk cargo test",
              tty: false,
              notify_on: "exit",
              cwd: "/repo",
              command_text: "rtk cargo test --workspace",
            },
          ],
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
      toolName: entry.toolName,
      toolCategory: entry.toolCategory,
    })),
    [
      {
        id: "builtin-list-commands-empty",
        kind: "tool",
        text: "list_commands • no live commands",
        toolName: "list_commands",
        toolCategory: "external",
      },
      {
        id: "builtin-list-commands-running",
        kind: "tool",
        text: "list_commands • 1 live command • rtk cargo test",
        toolName: "list_commands",
        toolCategory: "external",
      },
    ],
  );
});

test("builds visible entries for read_agent builtin tools", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "builtinToolCall",
        id: "builtin-read-agent",
        tool: "read_agent",
        arguments: {
          target: "/root/worker",
        },
        status: "completed",
        output: {
          target: "/root/worker",
          agentName: "/root/worker",
          agentNickname: "Worker",
          agentRole: "feature-owner",
          lifecycleStatus: {
            type: "final",
            result: {
              type: "completed",
            },
          },
          lastTaskMessage: "do work",
          lastAgentMessage: "done",
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
      toolName: entry.toolName,
      toolStatus: entry.toolStatus,
      toolCategory: entry.toolCategory,
    })),
    [
      {
        id: "builtin-read-agent",
        kind: "tool",
        text: "read_agent • /root/worker • completed • done",
        toolName: "read_agent",
        toolStatus: "completed",
        toolCategory: "multiAgent",
      },
    ],
  );
});

test("builds failed read_agent builtin entries with target and error", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "builtinToolCall",
        id: "builtin-read-agent-failed",
        tool: "read_agent",
        arguments: {
          target: "/root/missing",
        },
        status: "failed",
        output: {
          target: "/root/missing",
          error: "No agent found",
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
      toolName: entry.toolName,
      toolStatus: entry.toolStatus,
      toolCategory: entry.toolCategory,
    })),
    [
      {
        id: "builtin-read-agent-failed",
        kind: "tool",
        text: "read_agent • /root/missing • failed: No agent found",
        toolName: "read_agent",
        toolStatus: "failed",
        toolCategory: "multiAgent",
      },
    ],
  );
});

test("builds in-progress read_agent builtin entries with inter-agent styling metadata", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "builtinToolCall",
        id: "builtin-read-agent-running",
        tool: "read_agent",
        arguments: {
          target: "/root/worker",
        },
        status: "in_progress",
        output: null,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
      toolName: entry.toolName,
      toolStatus: entry.toolStatus,
      toolCategory: entry.toolCategory,
    })),
    [
      {
        id: "builtin-read-agent-running",
        kind: "tool",
        text: "read_agent • /root/worker",
        toolName: "read_agent",
        toolStatus: "in_progress",
        toolCategory: "multiAgent",
      },
    ],
  );
});

test("builds in-progress poll_event entries with timeout progress metadata", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "builtinToolCall",
        id: "builtin-poll",
        tool: "poll_event",
        arguments: {},
        status: "inProgress",
        output: {
          initialTimeoutMs: 50,
          currentTimeoutMs: 5000,
          hardCapTimeoutMs: 10000,
        },
        startedAtMs: 1_700_000_000_000,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
      toolName: entry.toolName,
      pollEventProgress: entry.pollEventProgress,
    })),
    [
      {
        id: "builtin-poll",
        kind: "tool",
        text: "poll_event • waiting up to 5s",
        toolName: "poll_event",
        pollEventProgress: {
          startedAtMs: 1_700_000_000_000,
          currentTimeoutMs: 5000,
        },
      },
    ],
  );
});

test("summarizes structured weekly and once-at schedule arguments", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "builtinToolCall",
        id: "builtin-weekly-schedule",
        tool: "schedule_subscribe",
        arguments: {
          label: "weekly sync",
          schedule: {
            kind: "every_week_at",
            weekdays: ["mon", "wed"],
            time: "09:00",
            timezone: "Asia/Shanghai",
          },
        },
        status: "completed",
        output: { subscription_id: "sub-weekly" },
      },
      {
        type: "builtinToolCall",
        id: "builtin-once-schedule",
        tool: "schedule_subscribe",
        arguments: {
          schedule: {
            kind: "once_at",
            run_at: "2026-07-14T09:00:00Z",
          },
        },
        status: "completed",
        output: { subscription_id: "sub-once" },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => entry.text),
    [
      "schedule_subscribe • weekly sync • every_week_at mon,wed 09:00 Asia/Shanghai",
      "schedule_subscribe • once_at 2026-07-14T09:00:00Z",
    ],
  );
});

test("builds failed poll_event builtin entries without pretending they woke", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "builtinToolCall",
        id: "builtin-poll-failed",
        tool: "poll_event",
        arguments: {},
        status: "failed",
        output: {
          error: "thread wait backend unavailable",
        },
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      text: entry.text,
    })),
    [
      {
        id: "builtin-poll-failed",
        kind: "tool",
        text: "poll_event • failed: thread wait backend unavailable",
      },
    ],
  );
});

test("preserves marker-like agent messages as visible message entries", () => {
  const markerText =
    '<event_driven_tool>{"tool":"process_exit_subscribe","title":"Process exited","text":"done"}</event_driven_tool>';
  const entries = buildConversationState(
    makeThread([
      {
        type: "agentMessage",
        id: "marker-like-agent-message",
        text: markerText,
        phase: null,
        memoryCitation: null,
      },
    ]),
  ).entries;

  assert.equal(entries[0]?.id, "marker-like-agent-message");
  assert.equal(entries[0]?.text, markerText);
});

test("preserves repeated standalone lifecycle facts in chronology", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "collabAgentStatusUpdate",
        id: "status-1",
        senderThreadId: "thread-child",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/root/worker",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: "done" },
          },
          message: "done",
        },
      },
      {
        type: "collabAgentStatusUpdate",
        id: "status-2",
        senderThreadId: "thread-child",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: {
          path: "/root/worker",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed", lastAgentMessage: "done" },
          },
          message: "done",
        },
      },
    ]),
  ).entries;
  const cells = buildConversationCells(entries);

  assert.deepEqual(
    cells.map((cell) => cell.id),
    ["status-1", "status-2"],
  );
});

test("renders completed image generation inline before the following assistant message", () => {
  const imageUrl = "data:image/png;base64,cG5n";
  const entries = buildConversationState(
    makeThread([
      {
        type: "imageGeneration",
        id: "image-1",
        status: "completed",
        arguments: {
          prompt: "A small lighthouse",
          referenced_image_paths: ["/tmp/reference.png"],
        },
        revisedPrompt: "A small lighthouse",
        result: "Generated image attachment_id=image-1",
        savedPath: null,
        imageUrl,
      },
      {
        type: "agentMessage",
        id: "assistant-1",
        text: "Here is the result.",
        phase: null,
        memoryCitation: null,
      },
    ]),
  ).entries;

  assert.deepEqual(
    entries.map((entry) => entry.id),
    ["image-1", "assistant-1"],
  );
  assert.deepEqual(entries[0]?.attachments, [
    {
      kind: "image",
      label: "Generated image",
      url: imageUrl,
    },
  ]);
  assert.equal(entries[0]?.kind, "tool");
  assert.equal(entries[0]?.toolName, "Image generation");
  assert.equal(entries[0]?.toolStatus, "completed");
  assert.equal(entries[0]?.text, "Generated image.");
  assert.match(entries[0]?.toolDetails ?? "", /A small lighthouse/);
  assert.match(entries[0]?.toolDetails ?? "", /\/tmp\/reference\.png/);
});

test("uses the inline image when artifact saving failed", () => {
  const imageUrl = "data:image/webp;base64,d2VicA==";
  const [entry] = buildConversationState(
    makeThread([
      {
        type: "imageGeneration",
        id: "image-1",
        status: "completed",
        arguments: { prompt: "A watercolor forest" },
        revisedPrompt: null,
        result: "Generated image attachment_id=image-1",
        savedPath: null,
        imageUrl,
      },
    ]),
  ).entries;

  assert.equal(entry?.attachments[0]?.url, imageUrl);
  assert.equal(entry?.attachments[0]?.path, undefined);
  assert.equal(entry?.kind, "tool");
  assert.match(entry?.toolDetails ?? "", /A watercolor forest/);
});

test("does not render failed or malformed generated images inline", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "imageGeneration",
        id: "failed-image",
        status: "failed",
        arguments: { prompt: "A broken request" },
        revisedPrompt: null,
        result: "provider failed",
        savedPath: null,
        imageUrl: "data:image/png;base64,cG5n",
      },
      {
        type: "imageGeneration",
        id: "malformed-image",
        status: "completed",
        arguments: { prompt: "Unsafe payload" },
        revisedPrompt: null,
        result: "Generated image attachment_id=image-2",
        savedPath: null,
        imageUrl: "data:image/svg+xml;base64,not-safe",
      },
    ]),
  ).entries;

  assert.deepEqual(entries[0]?.attachments, []);
  assert.equal(entries[0]?.text, "Image generation failed.");
  assert.equal(entries[0]?.toolStatus, "failed");
  assert.match(entries[0]?.toolDetails ?? "", /provider failed/);
  assert.deepEqual(entries[1]?.attachments, []);
  assert.equal(entries[1]?.text, "Generated image unavailable.");
});

test("falls back to a saved generated image when the inline payload is missing", () => {
  const [entry] = buildConversationState(
    makeThread([
      {
        type: "imageGeneration",
        id: "image-1",
        status: "completed",
        arguments: { prompt: "Saved artifact" },
        revisedPrompt: null,
        result: "Generated image attachment_id=image-1",
        savedPath: "/tmp/generated.png",
        imageUrl: null,
      },
    ]),
  ).entries;

  assert.deepEqual(entry?.attachments, [
    {
      kind: "image",
      label: "generated.png",
      path: "/tmp/generated.png",
    },
  ]);
});

test("keeps running image generation as one tool item with bounded expandable arguments", () => {
  const prompt = "paint a detailed observatory ".repeat(2_000);
  const [entry] = buildConversationState(
    makeThread([
      {
        type: "imageGeneration",
        id: "image-running",
        status: "inProgress",
        arguments: {
          prompt,
          num_last_images_to_include: 2,
        },
        revisedPrompt: null,
        result: "",
        savedPath: null,
        imageUrl: null,
      },
    ]),
  ).entries;

  assert.equal(entry?.id, "image-running");
  assert.equal(entry?.kind, "tool");
  assert.equal(entry?.toolStatus, "inProgress");
  assert.equal(entry?.text, "Generating image…");
  assert.equal(entry?.toolDetailsDeferred, true);
  assert.doesNotMatch(entry?.toolDetails ?? "", /paint a detailed observatory/);
  assert.match(entry?.toolDetailsFactory?.() ?? "", /paint a detailed observatory/);
  assert.match(entry?.toolDetailsFactory?.() ?? "", /num_last_images_to_include/);
  assert.deepEqual(entry?.attachments, []);
});

test("keeps consecutive image generation calls as distinct causal tool items", () => {
  const entries = buildConversationState(
    makeThread([
      {
        type: "imageGeneration",
        id: "image-1",
        status: "completed",
        arguments: { prompt: "first" },
        revisedPrompt: null,
        result: "generated first",
        savedPath: "/tmp/first.png",
        imageUrl: null,
      },
      {
        type: "agentMessage",
        id: "between",
        text: "Generating another variation.",
        phase: null,
        memoryCitation: null,
      },
      {
        type: "imageGeneration",
        id: "image-2",
        status: "failed",
        arguments: { prompt: "second" },
        revisedPrompt: null,
        result: "provider unavailable",
        savedPath: null,
        imageUrl: null,
      },
    ]),
  ).entries;

  assert.deepEqual(entries.map((entry) => entry.id), [
    "image-1",
    "between",
    "image-2",
  ]);
  assert.deepEqual(entries.map((entry) => entry.kind), [
    "tool",
    "message",
    "tool",
  ]);
  assert.deepEqual(entries.map((entry) => entry.toolStatus ?? null), [
    "completed",
    null,
    "failed",
  ]);
});

test("projects a completed image generation from the current turn through display cells and virtualization", () => {
  const imageUrl = "data:image/png;base64,cG5n";
  const earlierTurns = Array.from({ length: 40 }, (_, index) =>
    makeTurn(
      [
        {
          type: "userMessage" as const,
          id: `user-${index}`,
          content: [{ type: "text" as const, text: `request ${index}` }],
        },
        {
          type: "agentMessage" as const,
          id: `agent-${index}`,
          text: `response ${index}`,
          phase: null,
          memoryCitation: null,
        },
      ],
      {
        id: `turn-${index + 2}`,
        startedAt: index + 2,
        completedAt: index + 2,
      },
    ),
  );
  const currentTurn = makeTurn(
    [
      {
        type: "userMessage",
        id: "current-user",
        content: [{ type: "text", text: "generate an image" }],
      },
      {
        type: "imageGeneration",
        id: "image-current",
        status: "completed",
        arguments: { prompt: "A safe lighthouse prompt" },
        revisedPrompt: "A lighthouse at blue hour",
        result: "Generated image attachment_id=image-current",
        savedPath: null,
        imageUrl,
      },
      {
        type: "builtinToolCall",
        id: "ordinary-tool",
        tool: "poll_event",
        arguments: {},
        status: "completed",
        output: { timedOut: false },
      },
    ],
    {
      id: "turn-current",
      status: "inProgress",
      startedAt: 100,
      completedAt: null,
      durationMs: null,
    },
  );
  const thread = makeThreadWithTurns([
    makeTurn(
      [
        {
          type: "contextCompaction",
          id: "compact-1",
          summary: "Earlier context",
          startedAtMs: 1_000,
          completedAtMs: 1_100,
        },
        makeInitContext("continuation-1"),
      ],
      { id: "turn-compact" },
    ),
    ...earlierTurns,
    currentTurn,
  ]);

  const state = buildConversationState(thread);
  const displayCells = filterConversationCellsForDisplay(state.cells);
  const matchingEntries = displayCells.flatMap((cell) =>
    cell.entries.filter((entry) => entry.id === "image-current"),
  );
  assert.equal(matchingEntries.length, 1);
  assert.equal(matchingEntries[0]?.toolStatus, "completed");
  assert.match(
    matchingEntries[0]?.toolDetails ?? "",
    /A safe lighthouse prompt/,
  );
  assert.deepEqual(matchingEntries[0]?.attachments, [
    {
      kind: "image",
      label: "Generated image",
      url: imageUrl,
    },
  ]);
  assert.equal(
    displayCells
      .flatMap((cell) => cell.entries)
      .filter((entry) => entry.id === "ordinary-tool").length,
    1,
  );

  const targetIndex = displayCells.findIndex((cell) =>
    cell.entries.some((entry) => entry.id === "image-current"),
  );
  assert.ok(targetIndex >= 0);
  const layout = buildConversationVirtualLayout(displayCells, new Map());
  const visibleWindow = findConversationWindow(
    layout,
    layout.offsets[targetIndex] ?? 0,
    800,
  );
  assert.ok(targetIndex >= visibleWindow.startIndex);
  assert.ok(targetIndex < visibleWindow.endIndex);
});

test("reuses unchanged conversation cells when only the tail item updates", () => {
  const leadingMessage = {
    type: "userMessage" as const,
    id: "msg-1",
    content: [{ type: "text", text: "first" }],
  };
  const trailingMessage = {
    type: "agentMessage" as const,
    id: "msg-2",
    text: "second",
    phase: null,
    memoryCitation: null,
  };
  const initialThread = makeThread([leadingMessage, trailingMessage]);
  const initialState = buildConversationState(initialThread);

  const updatedThread = makeThread([
    leadingMessage,
    {
      ...trailingMessage,
      text: "second updated",
    },
  ]);
  const updatedState = buildConversationState(updatedThread, initialState);

  assert.equal(updatedState.entries[0], initialState.entries[0]);
  assert.notEqual(updatedState.entries[1], initialState.entries[1]);
  assert.equal(updatedState.cells[0], initialState.cells[0]);
  assert.notEqual(updatedState.cells.at(-1), initialState.cells.at(-1));
});

test("conversation clock construction is lazy and local to each synchronous build", () => {
  const original = Intl.DateTimeFormat;
  let constructions = 0;
  Intl.DateTimeFormat = new Proxy(original, {
    construct(target, args) {
      constructions++;
      return Reflect.construct(target, args);
    },
  });
  try {
    buildConversationState(null);
    buildConversationState({ ...makeThread([]), turns: [], updatedAt: NaN });
    assert.equal(constructions, 0, "no date path must not construct a formatter");
    const item = { type: "agentMessage" as const, id: "clock", text: "synthetic", phase: null, memoryCitation: null };
    const thread = { ...makeThread([item]), turns: [
      makeTurn([item]),
      makeTurn([{ ...item, id: "clock-2" }], { id: "turn-2", completedAt: 2 }),
    ] };
    const previous = buildConversationState(thread);
    assert.equal(constructions, 1);
    const next = buildConversationState(thread, previous);
    assert.equal(constructions, 2, "a subsequent build must sample a fresh formatter");
    assert.equal(next.entries[0], previous.entries[0]);
    assert.equal(next.cells[0], previous.cells[0]);
    assert.throws(() => buildConversationState({ ...thread, turns: [
      makeTurn([item], { startedAt: NaN, completedAt: NaN }),
    ] }), RangeError);
  } finally {
    Intl.DateTimeFormat = original;
  }
});

test("conversation clocks follow locale and default timezone changes across builds", () => {
  const previousTimezone = process.env.TZ;
  const previousLocale = localeStore.getSnapshot().preference;
  let previous: ReturnType<typeof buildConversationState> | undefined;
  try {
    for (const timezone of ["UTC", "Asia/Shanghai", "America/New_York", "UTC"]) {
      process.env.TZ = timezone;
      for (const locale of ["en", "zh-CN"] as const) {
        localeStore.setPreference(locale);
        for (const milliseconds of [
          -8.64e15, -1000, 0, 8.64e15,
          Date.UTC(2026, 2, 8, 6, 59), Date.UTC(2026, 2, 8, 7, 1),
          Date.UTC(2026, 10, 1, 5, 59), Date.UTC(2026, 10, 1, 6, 1),
        ]) {
          const item = { type: "agentMessage" as const, id: "clock", text: "synthetic", phase: null, memoryCitation: null,
            startedAtMs: milliseconds + 60_000, completedAtMs: milliseconds };
          const thread = makeThread([item]);
          const state = buildConversationState(thread, previous);
          const expected = new Intl.DateTimeFormat(locale, {
            hour: "numeric", minute: "2-digit",
          }).format(new Date(milliseconds));
          assert.equal(state.entries[0]?.timestamp, expected, "item completed time overrides turn/start time");
          assert.equal(formatClockTime(milliseconds / 1000), expected, "standalone helper retains its semantics");
          previous = state;
        }
        for (const invalid of [NaN, Infinity, -Infinity, 8.64e12 + 1]) {
          assert.throws(() => formatClockTime(invalid), RangeError);
          assert.throws(() => buildConversationState({
            ...makeThread([]),
            turns: [makeTurn([], { startedAt: invalid, completedAt: invalid })],
          }), RangeError);
          assert.throws(() => buildConversationState(makeThread([{
            type: "agentMessage", id: "invalid-item-clock", text: "synthetic",
            phase: null, memoryCitation: null, completedAtMs: invalid * 1000,
          }])), RangeError);
        }
      }
    }
  } finally {
    if (previousTimezone === undefined) delete process.env.TZ;
    else process.env.TZ = previousTimezone;
    localeStore.setPreference(previousLocale);
  }
});

function mcpInterAgentThread(
  tool: string,
  args: Record<string, unknown>,
  overrides: {
    server?: string;
    result?: unknown;
    status?: string;
    error?: unknown;
  } = {},
): Thread {
  return {
    ...makeThread([
      {
        type: "mcpToolCall" as const,
        id: `mcp-${tool}`,
        server: overrides.server ?? "morpheus_browser",
        tool,
        status: overrides.status ?? "completed",
        arguments: args,
        result: overrides.result ?? null,
        error: overrides.error ?? null,
        durationMs: 4,
      },
    ]),
    agentPath: "/self/owner_dev",
  };
}

test("mcp spawn_agent renders an outgoing inter-agent spawn card", () => {
  const entry = buildConversationState(
    mcpInterAgentThread(
      "spawn_agent",
      { task_name: "reviewer", message: "review the diff" },
      {
        // Persisted MCP result is the full CallToolResult; the typed payload is
        // under structuredContent.agentPath/threadId.
        result: {
          structuredContent: {
            ok: true,
            agentPath: "/self/owner_dev/reviewer",
            threadId: "child-thread",
          },
        },
      },
    ),
  ).entries[0]!;
  assert.equal(entry.toolCategory, "multiAgent");
  assert.equal(entry.interAgent?.kind, "spawn");
  assert.equal(entry.interAgent?.direction, "outgoing");
  assert.equal(entry.interAgent?.senderPath, "/self/owner_dev");
  assert.equal(entry.interAgent?.title, "@reviewer");
  // Full returned path from structuredContent, not the bare task_name.
  assert.deepEqual(entry.interAgent?.targetPaths, ["/self/owner_dev/reviewer"]);
  assert.equal(entry.interAgent?.agentThreadId, "child-thread");
  assert.equal(entry.interAgent?.body, "review the diff");
});

test("mcp spawn_agent falls back to task_name when no result is persisted", () => {
  const entry = buildConversationState(
    mcpInterAgentThread("spawn_agent", {
      task_name: "reviewer",
      message: "review the diff",
    }),
  ).entries[0]!;
  assert.deepEqual(entry.interAgent?.targetPaths, ["/reviewer"]);
  assert.equal(entry.interAgent?.agentThreadId, null);
});

test("mcp followup_task renders an outgoing followup card with sender and target", () => {
  const entry = buildConversationState(
    mcpInterAgentThread("followup_task", {
      target: "/self/owner_dev/reviewer",
      content: [{ type: "text", text: "status?" }],
    }),
  ).entries[0]!;
  assert.equal(entry.interAgent?.kind, "followup");
  assert.equal(entry.interAgent?.direction, "outgoing");
  assert.equal(entry.interAgent?.senderPath, "/self/owner_dev");
  assert.deepEqual(entry.interAgent?.targetPaths, ["/self/owner_dev/reviewer"]);
  assert.equal(entry.interAgent?.title, "@reviewer");
  assert.equal(entry.interAgent?.body, "status?");
});

test("failed client spawn_agent and followup_task fall back to failed tool rows", () => {
  for (const [tool, args] of [
    ["spawn_agent", { task_name: "reviewer", message: "review" }],
    ["followup_task", { target: "/self/owner_dev/reviewer", content: [{ type: "text", text: "status?" }] }],
  ] as const) {
    for (const status of ["failed", "error"] as const) {
      const entry = buildConversationState(
        mcpInterAgentThread(tool, args, {
          status,
          error: { message: "agent unavailable" },
        }),
      ).entries[0]!;
      assert.equal(entry.interAgent, undefined, `${tool} ${status}: no card`);
      assert.equal(entry.kind, "tool", `${tool} ${status}: tool row`);
      assert.equal(entry.toolName, tool);
      assert.equal(entry.toolStatus, status);
      assert.notEqual(entry.toolCategory, "multiAgent");
    }
  }
});

test("in-progress client spawn_agent keeps its sending inter-agent card", () => {
  const entry = buildConversationState(
    mcpInterAgentThread(
      "spawn_agent",
      { task_name: "reviewer", message: "review" },
      { status: "inProgress" },
    ),
  ).entries[0]!;
  assert.equal(entry.interAgent?.kind, "spawn");
  assert.equal(entry.interAgent?.status, "sending");
});

test("mcp query tools (list_agents/read_agent/close_agent) fold, not inter-agent cards", () => {
  const command = (id: string) => ({
    type: "commandExecution" as const,
    id,
    command: "pwd",
    cwd: "/tmp/project",
    status: "completed" as const,
    aggregatedOutput: null,
    exitCode: 0,
    durationMs: 10,
  });
  for (const tool of ["list_agents", "read_agent", "close_agent"] as const) {
    // Keep the query tool adjacent to an activity row so we can assert it folds
    // into the same run instead of surfacing as a visible "To …" card.
    const entries = buildConversationState(
      makeThread([
        command(`${tool}-c1`),
        {
          type: "mcpToolCall" as const,
          id: `mcp-${tool}`,
          server: "morpheus_browser",
          tool,
          status: "completed",
          arguments: {
            target: "/self/owner_dev/reviewer",
            path_prefix: "/self/owner_dev",
          },
          result: null,
          error: null,
          durationMs: 4,
        },
      ]),
    ).entries;
    const entry = entries.find((candidate) => candidate.id === `mcp-${tool}`)!;
    assert.equal(entry.interAgent, undefined, `${tool}: no interAgent card`);
    assert.equal(entry.kind, "tool", tool);

    const folded = foldConversationActivity(buildConversationCells(entries), {
      threadStreaming: false,
    });
    assert.deepEqual(
      folded.map((cell) => [cell.kind, cell.entries.map((e) => e.id)]),
      [["activityFold", [`${tool}-c1`, `mcp-${tool}`]]],
      `${tool}: query tool should fold with neighbors`,
    );
  }
});

test("a non morpheus_browser server cannot impersonate inter-agent tools", () => {
  const entry = buildConversationState(
    mcpInterAgentThread(
      "spawn_agent",
      { task_name: "reviewer", message: "x" },
      { server: "third_party" },
    ),
  ).entries[0]!;
  assert.equal(entry.interAgent, undefined);
  assert.equal(entry.toolCategory, "external");
});

function mcpControlThread(
  tool: string,
  args: Record<string, unknown>,
  overrides: { result?: unknown; status?: string; error?: unknown } = {},
): Thread {
  return {
    ...makeThread([
      {
        type: "mcpToolCall" as const,
        id: `mcp-${tool}`,
        server: "morpheus_control",
        tool,
        status: overrides.status ?? "completed",
        arguments: args,
        result: overrides.result ?? null,
        error: overrides.error ?? null,
        durationMs: 4,
      },
    ]),
    agentPath: "/self/owner_dev",
  };
}

test("cloud spawn_instance renders an outgoing spawn card targeting the returned threadId", () => {
  const entry = buildConversationState(
    mcpControlThread(
      "spawn_instance",
      { cwd: "/workspace/app" },
      { result: { structuredContent: { threadId: "cloud-thread-1", sessionId: "s1", endpoint: "wss://x" } } },
    ),
  ).entries[0]!;
  assert.equal(entry.toolCategory, "multiAgent");
  assert.equal(entry.interAgent?.kind, "spawn");
  assert.equal(entry.interAgent?.direction, "outgoing");
  assert.equal(entry.interAgent?.agentThreadId, "cloud-thread-1");
  assert.deepEqual(entry.interAgent?.targetPaths, ["cloud-thread-1"]);
  assert.ok(entry.interAgent?.chips?.includes("Cloud agent"));
});

test("cloud spawn_instance prefers the human name for display but keeps the thread id for navigation", () => {
  const entry = buildConversationState(
    mcpControlThread(
      "spawn_instance",
      { name: "feishu-reception" },
      { result: { structuredContent: { threadId: "cloud-thread-2" } } },
    ),
  ).entries[0]!;
  assert.equal(entry.interAgent?.title, "@feishu-reception");
  assert.equal(entry.interAgent?.agentThreadId, "cloud-thread-2");
});

test("cloud spawn_instance without a returned threadId falls back to a generic tool row", () => {
  const entry = buildConversationState(
    mcpControlThread("spawn_instance", { cwd: "/workspace/app" }, { result: { structuredContent: { sessionId: "s1" } } }),
  ).entries[0]!;
  assert.equal(entry.interAgent, undefined);
  assert.equal(entry.kind, "tool");
});

test("cloud send_input renders an outgoing followup card with normalized input text", () => {
  const entry = buildConversationState(
    mcpControlThread("send_input", {
      threadId: "cloud-thread-1",
      input: [{ type: "text", text: "please continue" }],
    }),
  ).entries[0]!;
  assert.equal(entry.interAgent?.kind, "followup");
  assert.equal(entry.interAgent?.direction, "outgoing");
  assert.equal(entry.interAgent?.agentThreadId, "cloud-thread-1");
  assert.deepEqual(entry.interAgent?.targetPaths, ["cloud-thread-1"]);
  assert.equal(entry.interAgent?.body, "please continue");
});

test("cloud send_input normalizes a single-object input", () => {
  const entry = buildConversationState(
    mcpControlThread("send_input", {
      threadId: "cloud-thread-1",
      input: { type: "text", text: "single object" },
    }),
  ).entries[0]!;
  assert.equal(entry.interAgent?.body, "single object");
});

test("cloud stop_instance renders a status card when the stop succeeded", () => {
  const entry = buildConversationState(
    mcpControlThread("stop_instance", { threadId: "cloud-thread-1" }),
  ).entries[0]!;
  assert.equal(entry.interAgent?.kind, "status");
  assert.equal(entry.interAgent?.direction, "event");
  assert.equal(entry.interAgent?.status, "Stopped cloud-thread-1");
});

test("cloud stop_instance failure keeps the generic tool row", () => {
  const entry = buildConversationState(
    mcpControlThread("stop_instance", { threadId: "cloud-thread-1" }, {
      status: "failed",
      error: { message: "boom" },
    }),
  ).entries[0]!;
  assert.equal(entry.interAgent, undefined);
  assert.equal(entry.kind, "tool");
});

test("cloud lark_send_message renders an ordinary tool row", () => {
  const entry = buildConversationState(
    mcpControlThread("lark_send_message", {
      chatId: "oc_chat",
      text: "hello from the agent",
    }),
  ).entries[0]!;
  assert.equal(entry.interAgent, undefined);
  assert.equal(entry.kind, "tool");
  assert.equal(entry.toolName, "lark_send_message");
  assert.equal(entry.toolStatus, "completed");
  assert.notEqual(entry.toolCategory, "multiAgent");
});

test("cloud lark_reply_message renders a delivered reply card", () => {
  const entry = buildConversationState(
    mcpControlThread("lark_reply_message", {
      messageId: "om_msg",
      text: "reply text",
    }),
  ).entries[0]!;
  assert.equal(entry.interAgent, undefined);
  assert.equal(entry.kind, "tool");
  assert.equal(entry.text, "reply · delivered");
  assert.equal(entry.replyCard?.status, "delivered");
  assert.equal(entry.replyCard?.messageId, "om_msg");
  assert.equal(entry.replyCard?.quotedText, "reply text");
  assert.equal(
    entry.replyCard?.sourceLabel,
    localeStore.getSnapshot().locale === "en" ? "External app" : "外部应用",
  );
});

test("cloud lark inbound userMessage renders as an external app mcpInput row", () => {
  const envelope = JSON.stringify({
    source: "lark",
    chat: { id: "oc_group", type: "group" },
    thread: { thread_id: "omt_1", root_id: "om_root", reply_to: "om_parent" },
    sender: { id: "ou_alice", type: "user" },
    message: { id: "om_cloud_1", type: "text", create_time: "1700000000000" },
    mentions: [],
    quoted: {
      message_id: "om_quoted",
      sender_name: "Bob",
      msg_type: "text",
      create_time: "1700000000000",
      content: "被引用的原始消息",
    },
    text: "飞书里的正文",
  });
  const thread = makeThread([
    {
      type: "userMessage",
      id: "cloud-lark-user-1",
      content: [{ type: "text", text: envelope }],
    },
  ]);
  const entry = buildConversationState(thread).entries[0]!;
  assert.equal(entry.id, "cloud-lark-user-1");
  assert.equal(entry.kind, "mcpInput");
  assert.equal(entry.role, "system");
  assert.equal(entry.text, "飞书里的正文");
  assert.doesNotMatch(entry.text, /"source":"lark"/);
  assert.deepEqual(entry.mcpInput?.source, {
    kind: "external_app",
    label: "飞书",
  });
  assert.deepEqual(entry.mcpInput?.lark, {
    chatId: "oc_group",
    chatType: "group",
    threadId: "omt_1",
    senderType: "user",
    quoted: {
      messageId: "om_quoted",
      senderName: "Bob",
      msgType: "text",
      createTime: "1700000000000",
      content: "被引用的原始消息",
    },
  });
});

test("a plain user message that starts with a JSON brace stays a client input", () => {
  for (const text of [
    '{"source":"not-lark","text":"hello"}',
    '{"source":"lark"}',
    '{"source":"lark","text":"   "}',
    '{"just":"json"}',
  ]) {
    const entry = buildConversationState(
      makeThread([
        {
          type: "userMessage",
          id: "plain-json-user",
          content: [{ type: "text", text }],
        },
      ]),
    ).entries[0]!;
    assert.equal(entry.kind, "mcpInput", text);
    assert.deepEqual(entry.mcpInput?.source, { kind: "client" }, text);
    assert.equal(entry.text, text);
  }
});

test("cloud lark_reply_message quotes the matched inbound body and replyInThread", () => {
  const envelope = JSON.stringify({
    source: "lark",
    chat: { id: "oc_group", type: "group" },
    thread: { thread_id: "omt_1", root_id: "om_root", reply_to: "om_parent" },
    sender: { id: "ou_alice", type: "user" },
    message: { id: "om_cloud_2", type: "text", create_time: "1700000000000" },
    mentions: [],
    text: "入站正文",
  });
  const thread = makeThread([
    {
      type: "userMessage",
      id: "cloud-lark-user-2",
      content: [{ type: "text", text: envelope }],
    },
    {
      type: "mcpToolCall",
      id: "cloud-lark-reply-2",
      server: "morpheus_control",
      tool: "lark_reply_message",
      status: "completed",
      arguments: {
        messageId: "om_cloud_2",
        text: "回复正文",
        replyInThread: true,
      },
      result: { structuredContent: { message_id: "om_cloud_2" } },
      error: null,
      durationMs: 4,
    },
  ]);
  const entry = buildConversationState(thread).entries.find(
    (candidate) => candidate.id === "cloud-lark-reply-2",
  )!;
  assert.equal(entry.text, "reply · delivered");
  assert.equal(entry.replyCard?.status, "delivered");
  assert.equal(entry.replyCard?.messageId, "om_cloud_2");
  assert.equal(entry.replyCard?.sourceLabel, "飞书");
  assert.equal(entry.replyCard?.quotedText, "入站正文");
  assert.equal(entry.replyCard?.replyInThread, true);
});

test("cloud lark_reply_message without a matching inbound still renders delivered", () => {
  const entry = buildConversationState(
    mcpControlThread("lark_reply_message", {
      messageId: "om_compacted",
      text: "still delivered",
    }),
  ).entries[0]!;
  assert.equal(entry.replyCard?.status, "delivered");
  assert.equal(entry.replyCard?.messageId, "om_compacted");
  assert.equal(entry.replyCard?.quotedText, "still delivered");
  assert.equal(
    entry.replyCard?.sourceLabel,
    localeStore.getSnapshot().locale === "en" ? "External app" : "外部应用",
  );
});

test("duplicate lark inbound message ids keep the first inbound body for reply cards", () => {
  const envelope = (messageId: string, text: string) =>
    JSON.stringify({
      source: "lark",
      chat: { id: "oc_group", type: "group" },
      thread: { thread_id: null, root_id: null, reply_to: null },
      sender: { id: "ou_alice", type: "user" },
      message: { id: messageId, type: "text", create_time: "1700000000000" },
      mentions: [],
      text,
    });
  const thread = makeThread([
    {
      type: "userMessage",
      id: "cloud-lark-first",
      content: [{ type: "text", text: envelope("om_dup", "第一条正文") }],
    },
    {
      type: "mcpInput",
      id: "mcp-lark-second",
      serverName: "lark",
      source: { kind: "external_app", label: "飞书" },
      text: envelope("om_dup", "第二条正文"),
      content: null,
    },
    {
      type: "mcpToolCall",
      id: "cloud-lark-reply-dup",
      server: "morpheus_control",
      tool: "lark_reply_message",
      status: "completed",
      arguments: { messageId: "om_dup", text: "回复" },
      result: null,
      error: null,
      durationMs: 1,
    },
  ]);
  const card = buildConversationState(thread).entries.find(
    (candidate) => candidate.id === "cloud-lark-reply-dup",
  )!;
  assert.equal(card.replyCard?.status, "delivered");
  assert.equal(card.replyCard?.quotedText, "第一条正文");
});

test("failed cloud control inter-agent tools fall back to ordinary tool rows", () => {
  const cases: Array<{
    tool: string;
    args: Record<string, unknown>;
    result?: unknown;
  }> = [
    {
      tool: "spawn_instance",
      args: { cwd: "/workspace/app" },
      result: { structuredContent: { threadId: "cloud-thread-1" } },
    },
    {
      tool: "send_input",
      args: {
        threadId: "cloud-thread-1",
        input: [{ type: "text", text: "please continue" }],
      },
    },
    {
      tool: "lark_send_message",
      args: { chatId: "oc_chat", text: "hello from the agent" },
    },
    {
      tool: "lark_reply_message",
      args: { messageId: "om_msg", text: "reply text" },
    },
  ];

  for (const { tool, args, result } of cases) {
    for (const status of ["failed", "error"] as const) {
      const entry = buildConversationState(
        mcpControlThread(tool, args, {
          result,
          status,
          error: { message: "delivery failed" },
        }),
      ).entries[0]!;
      assert.equal(entry.interAgent, undefined, `${tool} ${status}: no card`);
      assert.equal(entry.kind, "tool", `${tool} ${status}: ordinary tool row`);
      assert.equal(entry.toolName, tool);
      assert.equal(entry.toolStatus, status);
      assert.notEqual(entry.toolCategory, "multiAgent");
    }
  }
});

test("a completed cloud control inter-agent tool with an error still falls back to a tool row", () => {
  const entry = buildConversationState(
    mcpControlThread(
      "lark_send_message",
      { chatId: "oc_chat", text: "hello from the agent" },
      { status: "completed", error: { message: "delivery failed" } },
    ),
  ).entries[0]!;
  assert.equal(entry.interAgent, undefined);
  assert.equal(entry.kind, "tool");
  assert.equal(entry.toolName, "lark_send_message");
  assert.equal(entry.toolStatus, "completed");
});

test("in-progress cloud control inter-agent tools keep their sending cards", () => {
  const cases: Array<{
    tool: string;
    args: Record<string, unknown>;
    result?: unknown;
    kind: "spawn" | "followup";
  }> = [
    {
      tool: "spawn_instance",
      args: { cwd: "/workspace/app" },
      result: { structuredContent: { threadId: "cloud-thread-1" } },
      kind: "spawn",
    },
    {
      tool: "send_input",
      args: {
        threadId: "cloud-thread-1",
        input: [{ type: "text", text: "please continue" }],
      },
      kind: "followup",
    },
  ];

  for (const { tool, args, result, kind } of cases) {
    const entry = buildConversationState(
      mcpControlThread(tool, args, { result, status: "inProgress" }),
    ).entries[0]!;
    assert.equal(entry.interAgent?.kind, kind, `${tool}: card kind`);
    assert.equal(entry.interAgent?.status, "sending", `${tool}: sending status`);
    assert.equal(entry.toolCategory, "multiAgent", `${tool}: card category`);
  }
});

test("in-progress cloud lark tools stay ordinary tool rows", () => {
  for (const [tool, args] of [
    ["lark_send_message", { chatId: "oc_chat", text: "hello" }],
    ["lark_reply_message", { messageId: "om_msg", text: "reply" }],
  ] as const) {
    const entry = buildConversationState(
      mcpControlThread(tool, args, { status: "inProgress" }),
    ).entries[0]!;
    assert.equal(entry.interAgent, undefined, tool);
    assert.equal(entry.replyCard, undefined, tool);
    assert.equal(entry.kind, "tool", tool);
    assert.equal(entry.toolStatus, "inProgress", tool);
  }
});

test("cloud query/management tools stay generic tool rows", () => {
  for (const tool of ["list_instances", "lark_whoami", "lark_bind_profile", "lark_list_profiles"] as const) {
    const entry = buildConversationState(
      mcpControlThread(tool, { threadId: "cloud-thread-1", appId: "a", appSecret: "s" }),
    ).entries[0]!;
    assert.equal(entry.interAgent, undefined, `${tool}: no interAgent card`);
    assert.equal(entry.kind, "tool", tool);
  }
});

test("client and cloud spawn cards are visibly distinguishable", () => {
  const clientEntry = buildConversationState(
    mcpInterAgentThread("spawn_agent", { task_name: "reviewer", message: "review" }),
  ).entries[0]!;
  const cloudEntry = buildConversationState(
    mcpControlThread(
      "spawn_instance",
      {},
      { result: { structuredContent: { threadId: "cloud-thread-1" } } },
    ),
  ).entries[0]!;
  // Both are outgoing spawn cards, but only the cloud card carries the source
  // chip, so a reader can tell a client agent from a cloud agent.
  assert.equal(clientEntry.interAgent?.kind, "spawn");
  assert.equal(cloudEntry.interAgent?.kind, "spawn");
  assert.deepEqual(clientEntry.interAgent?.chips, []);
  assert.ok(cloudEntry.interAgent?.chips?.includes("Cloud agent"));
  assert.notDeepEqual(clientEntry.interAgent?.chips, cloudEntry.interAgent?.chips);
});

test("hidden command notifications no longer split an activity fold's tool groups", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const command = (id: string) => ({
      type: "commandExecution" as const,
      id,
      command: `cmd ${id}`,
      cwd: "/tmp/project",
      processId: null,
      source: "agent" as const,
      status: "completed" as const,
      notifyOn: "exit" as const,
      aggregatedOutput: null,
      exitCode: 0,
      durationMs: 10,
    });
    const notification = (id: string, commandItemId: string, kind: string) => ({
      type: "commandExecutionNotification" as const,
      id,
      commandItemId,
      kind,
      message: "notification",
      output: null,
      exitCode: 0,
      createdAtMs: 2_000,
    });
    const thread = makeThread([
      command("cmd-1"),
      notification("cmd-1:notification:output", "cmd-1", "output"),
      command("cmd-2"),
      notification("cmd-2:notification:exit", "cmd-2", "exit"),
      command("cmd-3"),
    ]);

    const state = buildConversationState(thread);
    const beforeFilter = state.cells.map((cell) => [
      cell.kind,
      cell.entries.map((entry) => entry.id),
    ]);
    // Before display filtering the hidden notifications still split the run.
    assert.deepEqual(beforeFilter, [
      ["tool", ["cmd-1"]],
      ["event", ["cmd-1:notification:output"]],
      ["tool", ["cmd-2"]],
      ["event", ["cmd-2:notification:exit"]],
      ["tool", ["cmd-3"]],
    ]);

    const folded = foldConversationActivity(
      filterConversationCellsForDisplay(state.cells),
      { threadStreaming: false },
    );
    assert.equal(folded.length, 1);
    assert.equal(folded[0]!.kind, "activityFold");
    const toolCells = folded[0]!.activityFold!.cells.filter(
      (cell) => cell.kind === "tool",
    );
    assert.equal(toolCells.length, 1, "one tool group per activity fold");
    assert.deepEqual(
      toolCells[0]!.entries.map((entry) => entry.id),
      ["cmd-1", "cmd-2", "cmd-3"],
    );
  } finally {
    localeStore.setPreference(previousLocale);
  }
});
