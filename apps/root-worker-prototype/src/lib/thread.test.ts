import test from "node:test";
import assert from "node:assert/strict";
import { localeStore, assertCatalogParity } from "../i18n";
import { en as threadEn, zhCN as threadZh } from "../i18n/catalogs/thread";
import { syncConversationWorkspaceTabs, resolveActiveWorkspaceTabId, type WorkspaceObjectTab } from "./workspaceTabs";

import {
  buildConversationEntries,
  buildConversationState,
} from "./conversation";
import { filterConversationCellsForDisplay } from "./conversationPresentation";
import { buildThreadAnalysis } from "./threadAnalysis";
import {
  acceptAuthoritativeThreadSnapshot,
  timestampMsFromSeconds,
  appendAgentDelta,
  appendCommandExecutionDelta,
  applyInitializedThreadUpdate,
  applyOrQueueInitializedThreadUpdate,
  applyPendingThreadUpdates,
  buildAgentTree,
  buildProjectAgentSidebar,
  buildSidebarNavigationIndex,
  buildSidebarStructureKey,
  buildCurrentThreadTodoItems,
  formatUpdatedLabel,
  findProjectByRootIdentity,
  getAgentRoleLabel,
  getInterruptibleTurn,
  getPresenceLabel,
  getParentThreadId,
  getRootThreadConversationTitle,
  getThreadPresenceLabel,
  getThreadItemNotificationSyntheticTurnStatus,
  getThreadItemNotificationTargetThreadIds,
  getThreadAncestorIds,
  getThreadLabel,
  getThreadPath,
  getThreadSubtreeIdsChildrenFirst,
  shouldNotifyProjectThreadCompleted,
  isThreadThinking,
  isActiveTurnMismatchError,
  markThreadCommandExecutionRunning,
  mergeDefaultCollapsedProjectIds,
  mergeThreadLifecycleStatus,
  mergeThreadSnapshot,
  normalizeThreadSnapshot,
  orderSidebarProjectsStable,
  pickBootstrapInitialProjectThread,
  pickInitialProjectThread,
  preserveTerminalLifecycleStatus,
  pruneThreadToLatestCommittedCompaction,
  queuePendingThreadUpdate,
  resolveSelectedThread,
  retractThreadItems,
  selectThreadTreeSession,
  threadSidebarSelectionReveal,
  threadItemsEqual,
  rootAgentPathFromTaskName,
  threadDisplayStatusClass,
  threadStatusClass,
  treeThreadLifecycleStatusClass,
  treeThreadLifecycleStatusLabel,
  treeThreadLifecycleStatusLabelForNode,
  updateThreadItem,
  updateThreadItemNotification,
  updateThreadLifecycleStatusFromNotification,
  updateThreadSkills,
  updateThreadTurn,
  updateThreadTurnNotification,
  updateThreadTurnSnapshot,
  updateThreadTurnLifecycle,
  upsertThread,
  upsertThreadMetadataPreservingTurns,
  upsertThreadSubscriptionMetadataPreservingTurns,
  type ThreadUpdate,
} from "./thread";
import { CHAT_COMPAT_CWD_BASENAME } from "./chatCompat";
import type {
  Thread,
  ThreadItem,
  TreeNode,
  Turn,
} from "../types";

test("timestampMsFromSeconds preserves nullish, nonfinite, signed and overflow boundaries", () => {
  for (const value of [null, undefined, Number.NaN, Infinity, -Infinity]) {
    assert.equal(timestampMsFromSeconds(value), null);
  }
  assert.equal(timestampMsFromSeconds(1.5), 1500);
  assert.equal(timestampMsFromSeconds(-1.5), -1500);
  assert.ok(Object.is(timestampMsFromSeconds(0), 0));
  assert.ok(Object.is(timestampMsFromSeconds(-0), -0));
  assert.equal(timestampMsFromSeconds(Number.MAX_VALUE), Infinity);
  assert.equal(timestampMsFromSeconds(-Number.MAX_VALUE), -Infinity);
});

test("tree consumer status helpers project every typed branch in the current locale without changing authority", () => {
  const labels = [
    ["doing", "Active", "活跃"], ["waiting-subagent", "Waiting on subagent", "等待子 Agent"],
    ["waiting-eventtool", "Waiting on event tool", "等待事件 Tool"],
    ["waiting-subscription", "Waiting on subscription", "等待订阅"],
    ["waiting-approval", "Waiting on approval", "等待批准"], ["waiting-input", "Waiting on input", "等待输入"],
    ["blocked", "System error", "系统错误"], ["done", "Done", "已完成"], ["todo", "Done", "已完成"],
  ] as const;
  const thread = { ...makeThread(), lifecycleStatus: {
    type: "final", result: { type: "errored", message: "RAW_FAILURE" },
  } } satisfies Thread;
  const node = makeTreeNode(thread);
  const original = structuredClone(node);
  try {
    for (const locale of ["en", "zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      for (const [status, en, zh] of labels) {
        assert.equal(treeThreadLifecycleStatusLabel(status), locale === "en" ? en : zh);
      }
      assert.equal(treeThreadLifecycleStatusLabelForNode(node), locale === "en" ? "Failed" : "失败");
      assert.equal(treeThreadLifecycleStatusClass(node), "blocked");
      assert.deepEqual(node, original);
    }
  } finally { localeStore.setPreference("en"); }
});

test("Thread presentation reprojects locale without changing lifecycle, names or role facts", () => {
  assertCatalogParity(threadEn, threadZh);
  const thread = {
    ...makeThread(), name: "RAW_THREAD_NAME", agentRole: "RAW_ROLE", cwd: `/tmp/${CHAT_COMPAT_CWD_BASENAME}`,
    lifecycleStatus: { type: "active", activeFlags: ["waitingOnApproval"] },
  } satisfies Thread;
  const original = structuredClone(thread);
  try {
    localeStore.setPreference("en");
    const statusClass = threadDisplayStatusClass(thread);
    assert.equal(getThreadPresenceLabel(thread), "Waiting on Approval");
    localeStore.setPreference("zh-CN");
    assert.equal(getThreadPresenceLabel(thread), "等待批准");
    assert.equal(treeThreadLifecycleStatusLabel("waiting-input"), "等待输入");
    assert.equal(threadDisplayStatusClass(thread), statusClass);
    assert.equal(getThreadLabel(thread), "RAW_THREAD_NAME");
    assert.equal(getAgentRoleLabel(thread), "RAW_ROLE");
    assert.match(formatUpdatedLabel(Date.now() / 1000), /^更新于 /);
    assert.deepEqual(thread, original);
  } finally { localeStore.setPreference("en"); }
});

test("conversation tab presentation sync preserves active and inactive tab identities and order", () => {
  const threads = [
    { ...makeThread(), id: "active", cwd: `/tmp/${CHAT_COMPAT_CWD_BASENAME}` },
    { ...makeThread(), id: "inactive", agentRole: "RAW_ROLE", name: "RAW_NAME", cwd: `/tmp/${CHAT_COMPAT_CWD_BASENAME}` },
  ];
  const project = () => new Map(threads.map(thread => [thread.id, {
    id: `conversation:${thread.id}`, kind: "conversation" as const,
    threadId: thread.id, title: getThreadLabel(thread), subtitle: getAgentRoleLabel(thread),
  }]));
  try {
    localeStore.setPreference("en");
    const tabs: WorkspaceObjectTab[] = [...project().values(), { id: "file:/raw", kind: "file", title: "/raw/Provider_ID" }];
    localeStore.setPreference("zh-CN");
    const next = syncConversationWorkspaceTabs(tabs, project());
    assert.equal(next[0]!.title, "对话");
    assert.equal(next[1]!.title, "RAW_NAME");
    assert.equal(next[1]!.subtitle, "RAW_ROLE");
    assert.deepEqual(next.map(tab => tab.id), tabs.map(tab => tab.id));
    assert.equal(next[2], tabs[2]);
    assert.equal(resolveActiveWorkspaceTabId(next, "conversation:active"), "conversation:active");
    assert.equal(resolveActiveWorkspaceTabId(next, "file:/raw"), "file:/raw");
  } finally { localeStore.setPreference("en"); }
});

test("thread item equality is exact without serializing large payloads", () => {
  const left = {
    type: "builtinToolCall" as const,
    id: "tool-1",
    tool: "example",
    arguments: { path: "/tmp" },
    status: "completed",
    output: { payload: "x".repeat(3 * 1024 * 1024) },
  };
  Object.defineProperty(left, "toJSON", {
    enumerable: false,
    value() {
      throw new Error("thread item equality must not stringify");
    },
  });
  const right = {
    type: "builtinToolCall" as const,
    id: "tool-1",
    tool: "example",
    arguments: { path: "/tmp" },
    status: "completed",
    output: { payload: "x".repeat(3 * 1024 * 1024) },
  };
  Object.defineProperty(right, "toJSON", {
    enumerable: false,
    value() {
      throw new Error("thread item equality must not stringify");
    },
  });

  assert.equal(threadItemsEqual(left, right), true);
  assert.equal(
    threadItemsEqual(left, {
      ...right,
      status: "failed",
    }),
    false,
  );
});

function makeThread(): Thread {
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
    lifecycleStatus: { type: "final", result: { type: "completed" } },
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
    turns: [],
    threadUsage: {
      tokenUsage: {
        total: {
          totalTokens: 1200,
          inputTokens: 800,
          cachedInputTokens: 100,
          outputTokens: 400,
          reasoningOutputTokens: 50,
        },
        last: {
          totalTokens: 200,
          inputTokens: 120,
          cachedInputTokens: 20,
          outputTokens: 80,
          reasoningOutputTokens: 10,
        },
        modelContextWindow: 200000,
      },
      contextUsage: {
        totalBytes: 1234,
        budgetUsedPercent: 12,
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
          totalCount: 0,
          skills: [],
        },
      },
    },
    tokenUsage: {
      total: {
        totalTokens: 1200,
        inputTokens: 800,
        cachedInputTokens: 100,
        outputTokens: 400,
        reasoningOutputTokens: 50,
      },
      last: {
        totalTokens: 200,
        inputTokens: 120,
        cachedInputTokens: 20,
        outputTokens: 80,
        reasoningOutputTokens: 10,
      },
      modelContextWindow: 200000,
    },
    contextUsage: {
      totalBytes: 1234,
      budgetUsedPercent: 12,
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
        totalCount: 0,
        skills: [],
      },
    },
  };
}

function makeTurn(id: string, items: ThreadItem[]): Turn {
  return {
    id,
    items,
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
}

function makeUserMessage(id: string, text: string): ThreadItem {
  return {
    type: "userMessage",
    id,
    content: [{ type: "text", text }],
  };
}

function makeAgentMessage(id: string, text: string): ThreadItem {
  return {
    type: "agentMessage",
    id,
    text,
    phase: null,
    memoryCitation: null,
  };
}

function freezeSnapshotMergeInput(thread: Thread): Thread {
  for (const turn of thread.turns) {
    for (const item of turn.items) Object.freeze(item);
    Object.freeze(turn.items);
    Object.freeze(turn);
  }
  Object.freeze(thread.turns);
  return Object.freeze(thread);
}

for (const entry of ["merge", "accept"] as const) {
  const merge = (existing: Thread, next: Thread) => entry === "merge"
    ? mergeThreadSnapshot(existing, next)
    : acceptAuthoritativeThreadSnapshot(existing, next, new Map());

  test(`${entry} matching completed snapshot borrows frozen inputs but owns output array`, () => {
    const stable: ThreadItem = { type: "builtinToolCall", id: "stable", tool: "lookup",
      arguments: {}, status: "completed", output: null };
    const existing = freezeSnapshotMergeInput({
      ...makeThread(), turns: [makeTurn("same", [
        stable, makeAgentMessage("message", "complete answer"), makeAgentMessage("absent", "old"),
      ])],
    });
    const next = freezeSnapshotMergeInput({
      ...makeThread(), turns: [makeTurn("same", [
        makeAgentMessage("message", "complete"),
        { ...stable, status: "inProgress" },
      ])],
    });
    const before = structuredClone([existing, next]);
    const result = merge(existing, next);
    const items = result.turns[0]!.items;
    assert.deepEqual(items.map(item => item.id), ["message", "stable"]);
    assert.equal((items[0] as Extract<ThreadItem, { type: "agentMessage" }>).text, "complete answer");
    assert.equal(items[1], stable, "terminal tool retains existing item object alias");
    assert.notEqual(items, existing.turns[0]!.items);
    assert.notEqual(items, next.turns[0]!.items);
    items.push(makeAgentMessage("output-only", "new"));
    assert.deepEqual([existing, next], before);
  });

  test(`${entry} matching inflight snapshot inserts missing frozen items by timestamp`, () => {
    const retained = { ...makeAgentMessage("retained", "retained"), startedAtMs: 20 };
    const existing = freezeSnapshotMergeInput({
      ...makeThread(), turns: [{ ...makeTurn("same", [
        { ...makeAgentMessage("late", "late"), startedAtMs: 30 }, retained,
      ]), status: "running", completedAt: null }],
    });
    const next = freezeSnapshotMergeInput({
      ...makeThread(), turns: [{ ...makeTurn("same", [
        { ...makeAgentMessage("early", "early"), startedAtMs: 10 },
      ]), status: "running", completedAt: null }],
    });
    const before = structuredClone([existing, next]);
    const result = merge(existing, next);
    assert.deepEqual(result.turns[0]!.items.map(item => item.id), ["early", "retained", "late"]);
    assert.equal(result.turns[0]!.items[1], retained);
    assert.notEqual(result.turns[0]!.items, existing.turns[0]!.items);
    assert.notEqual(result.turns[0]!.items, next.turns[0]!.items);
    assert.deepEqual([existing, next], before);
  });

  test(`${entry} matching snapshot with shared input arrays still creates independent output`, () => {
    const item = makeAgentMessage("shared", "answer");
    const input = freezeSnapshotMergeInput({
      ...makeThread(), turns: [makeTurn("same", [item])],
    });
    const before = structuredClone(input);
    const result = merge(input, input);
    assert.notEqual(result.turns[0]!.items, input.turns[0]!.items);
    assert.deepEqual(result.turns[0]!.items, input.turns[0]!.items);
    result.turns[0]!.items.push(makeAgentMessage("new", "new"));
    assert.deepEqual(input, before);
    assert.equal(input.turns[0]!.items[0], item);
  });
}

function makeCompactItem(id: string, summary?: string): ThreadItem {
  return {
    type: "contextCompaction",
    id,
    ...(summary === undefined ? {} : { summary }),
  };
}

test("compaction no-marker delta preserves dense history and orphan legacy summaries", () => {
  const orphan = makeAgentMessage("orphan:summary", "first");
  const repeatedOrphan = makeAgentMessage("orphan:summary", "second");
  const history = makeTurn("history", [
    makeAgentMessage("ordinary", "unchanged"), orphan, repeatedOrphan,
  ]);
  const empty = makeTurn("empty", []);
  const active = makeTurn("active", [makeAgentMessage("stream", "hello")]);
  const thread = { ...makeThread(), turns: [history, empty, active] };

  const updated = appendAgentDelta(thread, "active", "stream", " world");
  assert.equal(updated.turns[0], history);
  assert.equal(updated.turns[1], empty);
  assert.equal(updated.turns[0]!.items[1], orphan);
  assert.equal(updated.turns[0]!.items[2], repeatedOrphan);
  const streamed = updated.turns[2]!.items[0]!;
  const original = active.items[0]!;
  assert.ok(streamed.type === "agentMessage" && original.type === "agentMessage");
  assert.equal(streamed.text, "hello world");
  assert.equal(original.text, "hello");
});

test("compaction delta retains cross-turn marker deduplication and summary placement", () => {
  const marker = makeCompactItem("compact");
  const summary = makeAgentMessage("compact:summary", "summary");
  const thread = {
    ...makeThread(),
    turns: [
      makeTurn("old", [marker]),
      makeTurn("latest", [marker]),
      makeTurn("legacy", [summary]),
    ],
  };
  const updated = appendAgentDelta(thread, "latest", "compact:summary", " plus");
  const markers = updated.turns.flatMap((turn) =>
    turn.items.filter((item) => item.type === "contextCompaction"));
  assert.equal(markers.length, 1);
  const markerTurn = updated.turns.find((turn) =>
    turn.items.some((item) => item.type === "contextCompaction"))!;
  assert.equal(markerTurn.id, "latest");
  assert.deepEqual(markerTurn.items.map((item) => item.id), ["compact", "compact:summary"]);
  assert.ok(updated.turns.every((turn) =>
    turn === markerTurn || turn.items.every((item) => item.id !== "compact:summary")));
});

test("compaction public delta path retains rejection of sparse item arrays", () => {
  // Wire JSON arrays are dense. The public normalizer already rejects holes;
  // the private no-marker shortcut must not become a hole-normalization policy.
  const sparse = makeTurn("sparse", Array<ThreadItem>(1));
  assert.throws(() => appendAgentDelta(
    { ...makeThread(), turns: [sparse] }, "new", "message", "delta"), TypeError);
});

test("appendAgentDelta compaction batch retains last synthetic active state and history order", () => {
  const subscription = [makeUserMessage("latest-subscription", "latest")];
  const commands = [makeCommandExecution({ id: "latest-command" })];
  const history = makeTurn("history", [makeAgentMessage("history-item", "history")]);
  const active = makeTurn("active", [makeAgentMessage("stream", "start")]);
  const thread = {
    ...makeThread(),
    turns: [
      makeTurn("active-subscriptions", [makeUserMessage("old-subscription", "old")]),
      history,
      makeTurn("active-commands", [makeCommandExecution({ id: "old-command" })]),
      makeTurn("active-subscriptions", subscription),
      active,
      makeTurn("active-commands", commands),
    ],
  };
  const updated = appendAgentDelta(thread, "active", "stream", " more");
  assert.deepEqual(updated.turns.map((turn) => turn.id), ["history", "active"]);
  assert.equal(updated.turns[0], history);
  assert.equal(updated.activeSubscriptionItems, subscription);
  assert.deepEqual(updated.activeCommandItems, commands);
  assert.deepEqual(thread.turns.map((turn) => turn.id), [
    "active-subscriptions", "history", "active-commands",
    "active-subscriptions", "active", "active-commands",
  ]);
});

test("appendAgentDelta compaction batch preserves last empty synthetic state", () => {
  const emptySubscription: ThreadItem[] = [];
  const emptyCommands: ThreadItem[] = [];
  const thread = {
    ...makeThread(),
    activeSubscriptionItems: [makeUserMessage("fallback", "fallback")],
    activeCommandItems: [makeCommandExecution()],
    turns: [
      makeTurn("active-subscriptions", emptySubscription),
      makeTurn("active-commands", emptyCommands),
      makeTurn("active", [makeAgentMessage("stream", "start")]),
    ],
  };
  const updated = appendAgentDelta(thread, "active", "stream", "");
  assert.equal(updated.activeSubscriptionItems, emptySubscription);
  assert.deepEqual(updated.activeCommandItems, emptyCommands);
  assert.deepEqual(updated.turns.map((turn) => turn.id), ["active"]);
});

test("appendAgentDelta target item copy preserves unrelated identities and sparse flattening", () => {
  const unrelated = makeUserMessage("user", "unchanged");
  const items = Array<ThreadItem>(1);
  items.push(unrelated, makeAgentMessage("stream", "start"));
  const thread = { ...makeThread(), turns: [makeTurn("active", items)] };
  const updated = appendAgentDelta(thread, "active", "stream", " more");
  assert.equal(updated.turns[0]!.items.length, 2);
  assert.equal(updated.turns[0]!.items[0], unrelated);
  const streamed = updated.turns[0]!.items[1]!;
  assert.ok(streamed.type === "agentMessage");
  assert.equal(streamed.text, "start more");
  assert.equal(items.length, 3);
  assert.equal(0 in items, false);
});

test("compaction batch last nullish synthetic items restore original fallback", () => {
  for (const items of [null, undefined]) {
    const subscription = [makeUserMessage("fallback", "fallback")];
    const commands = [makeCommandExecution({ id: "fallback-command" })];
    const active = makeTurn("active", [makeAgentMessage("stream", "start")]);
    const thread = {
      ...makeThread(),
      activeSubscriptionItems: subscription,
      activeCommandItems: commands,
      turns: [
        makeTurn("active-subscriptions", [makeUserMessage("previous", "previous")]),
        makeTurn("active-commands", [makeCommandExecution({ id: "previous-command" })]),
        makeTurn("active-subscriptions", items as unknown as ThreadItem[]),
        makeTurn("active-commands", items as unknown as ThreadItem[]),
        active,
      ],
    };
    const updated = updateThreadTurnLifecycle(thread, active);
    assert.equal(updated.activeSubscriptionItems, subscription);
    assert.deepEqual(updated.activeCommandItems, commands);
    assert.deepEqual(updated.turns.map((turn) => turn.id), ["active"]);
  }
});

type CommandExecutionItem = Extract<ThreadItem, { type: "commandExecution" }>;
type CommandNotificationItem = Extract<
  ThreadItem,
  { type: "commandExecutionNotification" }
>;
type BuiltinToolCallItem = Extract<ThreadItem, { type: "builtinToolCall" }>;
type DynamicToolCallItem = Extract<ThreadItem, { type: "dynamicToolCall" }>;

function makeCommandExecution(
  overrides: Partial<CommandExecutionItem> = {},
): CommandExecutionItem {
  return {
    type: "commandExecution",
    id: "cmd-1",
    command: "rtk sleep 100",
    cwd: "/repo",
    status: "running",
    notifyOn: "exit",
    aggregatedOutput: null,
    exitCode: null,
    durationMs: null,
    ...overrides,
  };
}

function makeCommandNotification(
  overrides: Partial<CommandNotificationItem> = {},
): CommandNotificationItem {
  return {
    type: "commandExecutionNotification",
    id: "cmd-1:notification:exit",
    commandItemId: "cmd-1",
    kind: "exit",
    message: "Command cmd-1 has exited with code 0.",
    output: "889b416d\n",
    exitCode: 0,
    createdAtMs: 3_000,
    ...overrides,
  };
}

function makeScheduleSubscribe(
  overrides: Partial<BuiltinToolCallItem> = {},
): BuiltinToolCallItem {
  return {
    type: "builtinToolCall",
    id: "active-subscription:sub-schedule",
    tool: "schedule_subscribe",
    arguments: {
      label: "daily digest",
      schedule: { kind: "every_interval", interval_ms: 21_600_000 },
    },
    status: "completed",
    output: {
      subscription_id: "sub-schedule",
      schedule_summary: "every 21600000 ms",
    },
    ...overrides,
  };
}

function makeScheduleUnsubscribe(
  overrides: Partial<BuiltinToolCallItem> = {},
): BuiltinToolCallItem {
  return {
    type: "builtinToolCall",
    id: "active-subscription:sub-schedule:inactive",
    tool: "schedule_unsubscribe",
    arguments: {
      subscription_id: "sub-schedule",
    },
    status: "completed",
    output: {
      subscription_id: "sub-schedule",
      unsubscribed: true,
    },
    ...overrides,
  };
}

function makeDynamicToolCall(
  overrides: Partial<DynamicToolCallItem> = {},
): DynamicToolCallItem {
  return {
    type: "dynamicToolCall",
    id: "dynamic-tool-1",
    namespace: "functions",
    tool: "read",
    arguments: { path: "/tmp/file" },
    status: "completed",
    contentItems: [{ text: "same output" }],
    success: true,
    durationMs: 10,
    ...overrides,
  };
}

function makeCollabStatusItem(id: string): ThreadItem {
  return {
    type: "collabAgentStatusUpdate",
    id,
    senderThreadId: "child-thread",
    senderPath: "/root/child",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };
}

function collabAgentLifecycleState(
  status: "completed" | "errored" | "shutdown" | "notFound",
  message: string | null = "done",
  path: string | null = "/root/worker",
): Extract<ThreadItem, { type: "collabAgentStatusUpdate" }>["lifecycleStatus"] {
  const lifecycleStatus =
    status === "completed"
      ? {
          type: "final" as const,
          result: { type: "completed" as const, lastAgentMessage: message },
        }
      : status === "errored"
        ? {
            type: "final" as const,
            result: { type: "errored" as const, message },
          }
        : status === "shutdown"
          ? { type: "final" as const, result: { type: "shutdown" as const } }
          : {
              type: "final" as const,
              result: { type: "completed" as const },
            };

  return {
    path,
    lifecycleStatus,
    message,
  };
}

function makeInitContextItem(
  id: string,
): Extract<ThreadItem, { type: "injectedContext" }> {
  return {
    type: "injectedContext",
    id,
    title: "Init Context",
    preview: "Workspace • Instructions",
    sections: [
      { label: "Workspace", text: "/tmp/project" },
      { label: "Instructions", text: "全程使用中文" },
    ],
  };
}

test("snapshot matchers retain private reasoning consumption across repeated index reads", () => {
  const first: ThreadItem = { type: "reasoning", id: "first", summary: ["shared"], content: [] };
  const second: ThreadItem = { ...first, id: "second" };
  const incoming: ThreadItem = { ...first, id: "incoming" };
  const thread: Thread = {
    ...makeThread(),
    turns: [
      { ...makeTurn("live", [first, second]), status: "running", completedAt: null },
      makeTurn("snapshot", [incoming]),
      makeTurn("continuation", [makeAgentMessage("answer", "synthetic")]),
    ],
  };
  const normalized = normalizeThreadSnapshot(thread);
  assert.deepEqual(normalized.turns.map(turn => [turn.id, turn.items.map(item => item.id)]), [
    ["live", ["second"]], ["continuation", ["answer"]],
  ]);
  assert.equal(normalized.turns[0]?.items[0], second);
  assert.deepEqual(thread.turns[0]?.items, [first, second], "matching must not mutate source items");
  assert.equal(normalized.threadUsage, thread.threadUsage);
});

test("snapshot matcher laziness preserves completed, moved, alias and duplicate-turn branches", () => {
  const shared = makeAgentMessage("shared", "synthetic");
  const running = (turn: Turn): Turn => ({ ...turn, status: "running", completedAt: null });
  const cases: Array<{ turns: Turn[]; expected: Array<[string, string[]]> }> = [
    {
      turns: [makeTurn("a", [shared]), makeTurn("b", [{ ...shared }])],
      expected: [["a", ["shared"]], ["b", ["shared"]]],
    },
    {
      turns: [running(makeTurn("a", [shared])), running(makeTurn("b", [{ ...shared }]))],
      expected: [["b", ["shared"]]],
    },
    {
      turns: [
        running(makeTurn("a", [makeInitContextItem("init-a")])),
        running(makeTurn("b", [makeInitContextItem("init-b")])),
      ],
      expected: [["b", ["init-b"]]],
    },
    {
      turns: [
        makeTurn("a", [makeAgentMessage("first", "first")]),
        makeTurn("a", [makeAgentMessage("second", "second")]),
      ],
      // Completed full snapshots replace absent items; only in-flight turns retain them.
      expected: [["a", ["second"]]],
    },
    {
      turns: [
        { ...makeTurn("a", [shared]), itemsView: "partial" },
        makeTurn("b", [{ ...shared }]),
      ],
      expected: [["b", ["shared"]]],
    },
  ];
  for (const { turns, expected } of cases) {
    const normalized = normalizeThreadSnapshot({ ...makeThread(), turns });
    assert.deepEqual(normalized.turns.map(turn => [turn.id, turn.items.map(item => item.id)]), expected);
  }
  assert.deepEqual(normalizeThreadSnapshot(makeThread()).turns, []);
});

function makeEmptyInitContextItem(
  id: string,
): Extract<ThreadItem, { type: "injectedContext" }> {
  return {
    type: "injectedContext",
    id,
    title: "Init Context",
    preview: "Environment",
    sections: [],
  };
}

function makeCompactionInitContextItem(
  id: string,
): Extract<ThreadItem, { type: "injectedContext" }> {
  return {
    ...makeInitContextItem(id),
    kind: "compactionBoundary",
    injectionReason: "compaction",
  };
}

function makeEmptyCompactionInitContextItem(
  id: string,
): Extract<ThreadItem, { type: "injectedContext" }> {
  return {
    ...makeEmptyInitContextItem(id),
    kind: "compactionBoundary",
    injectionReason: "compaction",
  };
}

function makeInitializationToolsItem(
  id: string,
  text = "[]",
): Extract<ThreadItem, { type: "injectedContext" }> {
  return {
    type: "injectedContext",
    id,
    kind: "initializationTools",
    title: "Initialization Tools",
    preview: "tool specifications captured at initialization",
    sections: [{ label: "Tools", text }],
  };
}

function makeSidebarThread(overrides: Partial<Thread>): Thread {
  return {
    ...makeThread(),
    ...overrides,
    turns: overrides.turns ?? [],
    skills: overrides.skills ?? [],
  };
}

function makeSubagentThread(
  id: string,
  parentThreadId: string,
  agentPath: string,
  overrides: Partial<Thread> = {},
): Thread {
  return makeSidebarThread({
    id,
    sessionId: `session-${id}`,
    cwd: overrides.cwd ?? "/other/cwd/that/should/not/group",
    createdAt: overrides.createdAt ?? 10,
    updatedAt: overrides.updatedAt ?? 10,
    // Server spawn edges are gone; parentage and identity are client-owned.
    agentParentThreadId: parentThreadId,
    agentPath,
    threadSource: "subagent",
    agentRole: overrides.agentRole ?? "worker",
    ...overrides,
  });
}

function makeTreeNode(
  thread: Thread | null,
  children: TreeNode[] = [],
): TreeNode {
  return {
    key: thread?.id ?? "placeholder",
    label: thread?.name ?? thread?.id ?? "placeholder",
    path: thread?.path ?? "/root",
    thread,
    threadId: thread?.id ?? "placeholder",
    isPlaceholder: thread === null,
    descendantCount: children.reduce(
      (count, child) => count + 1 + child.descendantCount,
      0,
    ),
    children,
  };
}

test("buildSidebarStructureKey ignores turn content but tracks structure", () => {
  const base = makeSidebarThread({ id: "a", cwd: "/work/alpha", name: "Alpha" });
  const key = buildSidebarStructureKey(base);

  // Turn-content-only change keeps the key stable so the sidebar can reuse it.
  const contentOnly: Thread = {
    ...base,
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "agentMessage",
            id: "msg-1",
            text: "streamed content that grows",
            phase: null,
            memoryCitation: null,
          },
        ],
        itemsView: "full",
        status: "running",
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: 0,
      },
    ],
  };
  assert.equal(buildSidebarStructureKey(contentOnly), key);

  // Every structural field the sidebar reads must invalidate the key.
  assert.notEqual(buildSidebarStructureKey({ ...base, name: "Renamed" }), key);
  assert.notEqual(buildSidebarStructureKey({ ...base, updatedAt: 99 }), key);
  assert.notEqual(buildSidebarStructureKey({ ...base, preview: "new preview" }), key);
  assert.notEqual(
    buildSidebarStructureKey({
      ...base,
      lifecycleStatus: { type: "systemError", message: "boom" },
    }),
    key,
  );
  assert.notEqual(buildSidebarStructureKey({ ...base, cwd: "/work/beta" }), key);
  assert.notEqual(
    buildSidebarStructureKey({ ...base, agentPath: "/root/agent" }),
    key,
  );
  assert.notEqual(buildSidebarStructureKey({ ...base, path: "/self" }), key);
  assert.notEqual(
    buildSidebarStructureKey(makeSubagentThread("child", "a", "/root/child")),
    key,
  );
  // Spawn parent change must invalidate (parentage drives tree grouping).
  assert.notEqual(
    buildSidebarStructureKey(
      makeSubagentThread("child", "other-parent", "/root/child"),
    ),
    buildSidebarStructureKey(makeSubagentThread("child", "a", "/root/child")),
  );
});

test("buildProjectAgentSidebar groups parentless project chat roots by cwd", () => {
  const projectA = makeSidebarThread({
    id: "project-a",
    name: "Alpha chat",
    cwd: "/work/alpha",
    createdAt: 1,
    updatedAt: 4,
  });
  const projectB = makeSidebarThread({
    id: "project-b",
    name: "Beta chat",
    cwd: "/work/beta",
    createdAt: 2,
    updatedAt: 8,
  });
  const owner = makeSubagentThread("owner-a", "project-a", "/root/owner");

  const sidebar = buildProjectAgentSidebar([projectA, projectB, owner]);

  assert.deepEqual(
    sidebar.projects.map((project) => project.label),
    ["alpha", "beta"],
  );
  const alpha = sidebar.projects.find(
    (project) => project.cwd === "/work/alpha",
  );
  assert.equal(alpha?.subtitle, "Default Agent");
  assert.notEqual(alpha?.subtitle, "/work/alpha");
  assert.equal(alpha?.tree.threadId, "project-a");
  assert.equal(alpha?.tree.label, "alpha");
  assert.equal(alpha?.tree.path, "Default Agent");
  assert.equal(alpha?.tree.children[0]?.threadId, "owner-a");
  assert.equal(alpha?.descendantCount, 1);
});

test("buildProjectAgentSidebar orders projects by the newest descendant update", () => {
  const olderAlphaRoot = makeSidebarThread({
    id: "alpha-root",
    cwd: "/work/alpha",
    updatedAt: 1,
  });
  const newestAlphaChild = makeSubagentThread(
    "alpha-child",
    olderAlphaRoot.id,
    "/root/alpha-child",
    { updatedAt: 100 },
  );
  const newerBetaRoot = makeSidebarThread({
    id: "beta-root",
    cwd: "/work/beta",
    updatedAt: 50,
  });

  const sidebar = buildProjectAgentSidebar([
    olderAlphaRoot,
    newerBetaRoot,
    newestAlphaChild,
  ]);

  assert.deepEqual(
    sidebar.projects.map((project) => [project.label, project.updatedAt]),
    [
      ["alpha", 100],
      ["beta", 50],
    ],
  );
});

test("buildProjectAgentSidebar hides identity-less legacy subagents instead of fabricating projects", () => {
  const project = makeSidebarThread({
    id: "project-root",
    cwd: "/work/psm-analysis",
    createdAt: 1,
    updatedAt: 4,
  });
  // Legacy spawn recorded in the server source before identity moved into the
  // desktop client: no `agentPath` and no `agentParentThreadId`, so the client
  // cannot place it anywhere in the tree.
  const legacyChild = makeSidebarThread({
    id: "legacy-child",
    sessionId: "session-legacy-child",
    cwd: "/work/psm-analysis",
    threadSource: "subagent",
    agentRole: "perf-reviewer",
    agentNickname: "Curie",
    agentPath: null,
    agentParentThreadId: null,
    createdAt: 10,
    updatedAt: 10,
  });
  const liveChild = makeSubagentThread("live-child", project.id, "/psm_analysis/worker");

  const sidebar = buildProjectAgentSidebar([project, legacyChild, liveChild]);

  assert.deepEqual(
    sidebar.projects.map((item) => item.label),
    ["psm-analysis"],
  );
  const root = sidebar.projects[0]!;
  assert.equal(root.tree.threadId, "project-root");
  assert.deepEqual(
    root.tree.children.map((child) => child.threadId),
    ["live-child"],
  );
  assert.equal(root.descendantCount, 1);
  assert.equal(sidebar.chat.conversations.length, 0);
});

test("buildProjectAgentSidebar shows self command roots in ordinary project navigation", () => {
  const selfRoot = makeSidebarThread({
    id: "self-root",
    name: "/self",
    path: "/self",
    cwd: "/Users/example/.morpheus/source_workspace",
    agentPath: null,
    createdAt: 2,
    updatedAt: 10,
  });
  const project = makeSidebarThread({
    id: "project-root",
    name: "Project chat",
    cwd: "/Users/example/.morpheus/source_workspace",
    createdAt: 1,
    updatedAt: 4,
  });

  const sidebar = buildProjectAgentSidebar([selfRoot, project]);

  const selfProject = sidebar.projects.find(
    (item) => item.tree.threadId === "self-root",
  );
  assert.ok(selfProject);
  assert.equal(
    selfProject.id,
    "project:/Users/example/.morpheus/source_workspace|path:/self",
  );
  assert.equal(selfProject.label, "/self");
  assert.equal(selfProject.tree.label, "/self");
  assert.deepEqual(
    sidebar.projects.map((item) => item.tree.threadId),
    ["self-root", "project-root"],
  );
  assert.equal(sidebar.chat.conversations.length, 0);
});

test("orderSidebarProjectsStable pins self before existing project order", () => {
  const selfRoot = makeSidebarThread({
    id: "self-root",
    name: "/self",
    path: "/self",
    cwd: "/work/source",
    createdAt: 2,
    updatedAt: 2,
  });
  const alpha = makeSidebarThread({
    id: "alpha",
    cwd: "/work/alpha",
    createdAt: 1,
    updatedAt: 100,
  });
  const beta = makeSidebarThread({
    id: "beta",
    cwd: "/work/beta",
    createdAt: 3,
    updatedAt: 3,
  });

  const sidebar = buildProjectAgentSidebar([alpha, beta, selfRoot]);
  const ordered = orderSidebarProjectsStable(sidebar.projects, [
    "project:/work/beta",
    "project:/work/alpha",
  ]);

  assert.deepEqual(
    ordered.map((project) => project.id),
    [
      "project:/work/source|path:/self",
      "project:/work/beta",
      "project:/work/alpha",
    ],
  );
});

test("orderSidebarProjectsStable preserves project order across backend and activity changes", () => {
  const first = buildProjectAgentSidebar([
    makeSidebarThread({
      id: "alpha",
      cwd: "/work/alpha",
      createdAt: 1,
      updatedAt: 1,
    }),
    makeSidebarThread({
      id: "beta",
      cwd: "/work/beta",
      createdAt: 2,
      updatedAt: 2,
    }),
  ]);
  const firstOrdered = orderSidebarProjectsStable(first.projects, []);
  const previousProjectIds = firstOrdered.map((project) => project.id);

  const refreshed = buildProjectAgentSidebar([
    makeSidebarThread({
      id: "beta",
      cwd: "/work/beta",
      createdAt: 2,
      updatedAt: 200,
    }),
    makeSidebarThread({
      id: "alpha",
      cwd: "/work/alpha",
      createdAt: 1,
      updatedAt: 1,
    }),
  ]);
  const refreshedOrdered = orderSidebarProjectsStable(
    refreshed.projects,
    previousProjectIds,
  );

  assert.deepEqual(
    refreshedOrdered.map((project) => project.id),
    ["project:/work/alpha", "project:/work/beta"],
  );
  assert.equal(refreshedOrdered[1]?.updatedAt, 200);
});

test("orderSidebarProjectsStable appends new projects deterministically", () => {
  const sidebar = buildProjectAgentSidebar([
    makeSidebarThread({
      id: "gamma",
      cwd: "/work/gamma",
      createdAt: 3,
      updatedAt: 30,
    }),
    makeSidebarThread({
      id: "alpha",
      cwd: "/work/alpha",
      createdAt: 1,
      updatedAt: 1,
    }),
    makeSidebarThread({
      id: "beta",
      cwd: "/work/beta",
      createdAt: 2,
      updatedAt: 20,
    }),
  ]);
  const ordered = orderSidebarProjectsStable(sidebar.projects, [
    "project:/work/beta",
    "project:/work/alpha",
  ]);

  assert.deepEqual(
    ordered.map((project) => project.id),
    ["project:/work/beta", "project:/work/alpha", "project:/work/gamma"],
  );
});

test("mergeDefaultCollapsedProjectIds collapses untouched projects by default", () => {
  const collapsedProjectIds = mergeDefaultCollapsedProjectIds(
    [],
    ["project:/work/alpha", "project:/work/beta"],
    new Set(),
  );

  assert.deepEqual(collapsedProjectIds, [
    "project:/work/alpha",
    "project:/work/beta",
  ]);
});

test("mergeDefaultCollapsedProjectIds preserves touched project state across updates", () => {
  const touchedProjectIds = new Set(["project:/work/alpha"]);
  const openedProjectIds = mergeDefaultCollapsedProjectIds(
    [],
    ["project:/work/alpha"],
    touchedProjectIds,
  );
  const collapsedProjectIds = mergeDefaultCollapsedProjectIds(
    ["project:/work/alpha"],
    ["project:/work/alpha"],
    touchedProjectIds,
  );

  assert.deepEqual(openedProjectIds, []);
  assert.deepEqual(collapsedProjectIds, ["project:/work/alpha"]);
});

test("mergeDefaultCollapsedProjectIds collapses new untouched projects", () => {
  const collapsedProjectIds = mergeDefaultCollapsedProjectIds(
    [],
    ["project:/work/alpha", "project:/work/beta"],
    new Set(["project:/work/alpha"]),
  );

  assert.deepEqual(collapsedProjectIds, ["project:/work/beta"]);
});

test("buildProjectAgentSidebar places no-cwd parentless threads in Chat", () => {
  const project = makeSidebarThread({ id: "pm", cwd: "/work/project" });
  const chatA = makeSidebarThread({
    id: "chat-a",
    name: "API question",
    cwd: "",
    updatedAt: 4,
  });
  const chatB = makeSidebarThread({
    id: "chat-b",
    name: "General Q&A",
    cwd: "   ",
    updatedAt: 7,
  });

  const sidebar = buildProjectAgentSidebar([project, chatA, chatB]);

  assert.equal(sidebar.projects.length, 1);
  assert.deepEqual(
    sidebar.chat.conversations.map((node) => node.threadId),
    ["chat-b", "chat-a"],
  );
  assert.equal(sidebar.chat.conversations[0]?.label, "General Q&A");
});

test("buildProjectAgentSidebar uses the persisted Chat title instead of deriving from history", () => {
  const chat = makeSidebarThread({
    id: "chat",
    name: "Explain thread status updates",
    cwd: "",
    turns: [
      makeTurn("turn-1", [
        makeAgentMessage("agent-early", "Welcome"),
        makeUserMessage("user-1", "  Explain\n\nthread status updates  "),
      ]),
      makeTurn("turn-2", [
        makeUserMessage("user-2", "Do not use the second prompt"),
      ]),
    ],
  });

  const sidebar = buildProjectAgentSidebar([chat]);

  assert.equal(
    sidebar.chat.conversations[0]?.label,
    "Explain thread status updates",
  );
});

test("buildProjectAgentSidebar falls back to Chat while the persisted title is absent", () => {
  const chat = makeSidebarThread({
    id: "chat",
    name: null,
    cwd: "",
    turns: [
      makeTurn("turn-1", [
        makeUserMessage(
          "user-1",
          "Client history must not become the authoritative title",
        ),
      ]),
    ],
  });

  const sidebar = buildProjectAgentSidebar([chat]);

  assert.equal(sidebar.chat.conversations[0]?.label, "Chat");
});

test("buildProjectAgentSidebar derives project labels from canonical identity", () => {
  const project = makeSidebarThread({
    id: "pm",
    name: "Project chat",
    cwd: "/work/project",
    agentPath: "/project/telebot",
    turns: [
      makeTurn("turn-1", [
        makeUserMessage(
          "user-1",
          "This prompt should not rename the project root",
        ),
      ]),
    ],
  });

  const sidebar = buildProjectAgentSidebar([project]);

  assert.equal(sidebar.projects[0]?.label, "/project/telebot");
  assert.equal(sidebar.projects[0]?.tree.label, "/project/telebot");
});

test("buildProjectAgentSidebar treats chat compat cwd as Chat", () => {
  const project = makeSidebarThread({ id: "pm", cwd: "/work/project" });
  const chat = makeSidebarThread({
    id: "chat",
    name: "查看 Claude tools",
    cwd: `/tmp/root-worker/${CHAT_COMPAT_CWD_BASENAME}`,
    updatedAt: 9,
  });

  const sidebar = buildProjectAgentSidebar([project, chat]);

  assert.equal(sidebar.projects.length, 1);
  assert.equal(sidebar.projects[0]?.cwd, "/work/project");
  assert.deepEqual(
    sidebar.chat.conversations.map((node) => node.threadId),
    ["chat"],
  );
  assert.equal(sidebar.chat.conversations[0]?.label, "查看 Claude tools");
});

test("buildProjectAgentSidebar keeps Chat conversation subagents visible", () => {
  const chat = makeSidebarThread({
    id: "chat",
    name: "General Q&A",
    cwd: "",
  });
  const helper = makeSubagentThread("chat-helper", "chat", "/root/helper", {
    cwd: "/work/project",
  });

  const sidebar = buildProjectAgentSidebar([chat, helper]);

  assert.equal(sidebar.projects.length, 0);
  assert.equal(sidebar.chat.conversations[0]?.threadId, "chat");
  assert.equal(
    sidebar.chat.conversations[0]?.children[0]?.threadId,
    "chat-helper",
  );
});

test("root thread labels distinguish project roots from no-project chats", () => {
  const project = makeSidebarThread({
    id: "project",
    name: "Project chat",
    cwd: "/work/project",
    agentPath: "/my_codex",
    agentRole: "project-pm",
  });
  const defaultProject = makeSidebarThread({
    id: "default-project",
    name: "Default project",
    cwd: "/work/default-project",
    agentPath: "/default_project",
  });
  const chat = makeSidebarThread({
    id: "chat",
    name: "General Q&A",
    cwd: "",
  });
  const unnamedChat = makeSidebarThread({
    id: "unnamed-chat",
    name: null,
    cwd: "",
    agentPath: "/chat_0199f26a",
  });
  const compatChat = makeSidebarThread({
    id: "compat-chat",
    name: "查看 TAE managed agent API",
    cwd: `/tmp/root-worker/${CHAT_COMPAT_CWD_BASENAME}`,
    agentPath: "/my_codex",
  });
  const cwdFallbackProject = makeSidebarThread({
    id: "cwd-fallback-project",
    name: "stale restart recovery prompt",
    cwd: "/work/cwd-fallback",
    agentPath: null,
  });
  const normalizedPathProject = makeSidebarThread({
    id: "normalized-path-project",
    name: "stale restart recovery prompt",
    cwd: "/work/normalized",
    agentPath: "/root/worker/",
  });
  const telebotProject = makeSidebarThread({
    id: "telebot-project",
    name: "stale restart recovery prompt",
    cwd: "/work/telebot",
    agentPath: "/telebot",
  });

  assert.equal(getRootThreadConversationTitle(project), "/my_codex");
  assert.equal(getAgentRoleLabel(project), "project-pm");
  assert.equal(
    getRootThreadConversationTitle(defaultProject),
    "/default_project",
  );
  assert.equal(getAgentRoleLabel(defaultProject), "Default Agent");
  assert.equal(getRootThreadConversationTitle(chat), "General Q&A");
  assert.equal(getRootThreadConversationTitle(unnamedChat), "Chat");
  assert.equal(getThreadLabel(unnamedChat), "Chat");
  assert.equal(
    getThreadLabel(
      makeSidebarThread({
        id: "whitespace-chat",
        name: "   ",
        cwd: "",
        agentPath: "/chat_0199f26a",
      }),
    ),
    "Chat",
  );
  assert.equal(getAgentRoleLabel(chat), "Chat");
  assert.equal(
    getRootThreadConversationTitle(compatChat),
    "查看 TAE managed agent API",
  );
  assert.equal(getAgentRoleLabel(compatChat), "Chat");
  assert.equal(
    getRootThreadConversationTitle(cwdFallbackProject),
    "cwd-fallback",
  );
  assert.equal(
    getRootThreadConversationTitle(normalizedPathProject),
    "/root/worker",
  );
  assert.equal(getRootThreadConversationTitle(telebotProject), "/telebot");
});

test("project subagent labels ignore persisted names and use canonical paths", () => {
  const root = makeSidebarThread({
    id: "project-root",
    name: "stale restart recovery prompt",
    cwd: "/work/project",
    agentPath: "/project",
  });
  const worker = makeSubagentThread(
    "project-worker",
    root.id,
    "/project/worker",
    {
      name: "another stale prompt",
    },
  );

  const sidebar = buildProjectAgentSidebar([root, worker]);

  assert.equal(sidebar.projects[0]?.tree.label, "/project");
  assert.equal(
    sidebar.projects[0]?.tree.children[0]?.label,
    "/project/worker",
  );
  assert.equal(getThreadLabel(worker), "/project/worker");
});

test("getThreadAncestorIds returns ancestors for selected Chat subagents", () => {
  const chat = makeSidebarThread({
    id: "chat",
    name: "General Q&A",
    cwd: "",
  });
  const helper = makeSubagentThread("chat-helper", "chat", "/root/helper");
  const reviewer = makeSubagentThread(
    "chat-reviewer",
    "chat-helper",
    "/root/helper/reviewer",
  );

  assert.deepEqual(
    getThreadAncestorIds([chat, helper, reviewer], "chat-reviewer"),
    ["chat-helper", "chat"],
  );
});

test("selectThreadTreeSession preserves ancestry membership and input order", () => {
  const root = makeSidebarThread({
    id: "root",
    cwd: "/work/project",
  });
  const child = makeSubagentThread("child", root.id, "/root/child");
  const grandchild = makeSubagentThread(
    "grandchild",
    child.id,
    "/root/child/grandchild",
  );
  const otherRoot = makeSidebarThread({
    id: "other-root",
    cwd: "/work/other",
  });

  const session = selectThreadTreeSession(
    [grandchild, otherRoot, root, child],
    child.id,
  );

  assert.equal(session.rootId, root.id);
  assert.deepEqual(
    session.threads.map((thread) => thread.id),
    [grandchild.id, root.id, child.id],
  );
});

test("selectThreadTreeSession preserves missing-parent and duplicate-id semantics", () => {
  const root = makeSidebarThread({
    id: "root",
    cwd: "/work/project",
  });
  const firstDuplicate = makeSidebarThread({
    id: "duplicate",
    cwd: "/work/duplicate",
  });
  const orphan = makeSubagentThread(
    "orphan",
    "missing-parent",
    "/root/orphan",
  );
  const lastDuplicate = makeSubagentThread(
    firstDuplicate.id,
    root.id,
    "/root/duplicate",
  );

  const duplicateSession = selectThreadTreeSession(
    [firstDuplicate, orphan, root, lastDuplicate],
    firstDuplicate.id,
  );
  assert.equal(duplicateSession.rootId, root.id);
  assert.deepEqual(
    duplicateSession.threads.map((thread) => thread.id),
    [firstDuplicate.id, root.id, lastDuplicate.id],
  );

  const orphanSession = selectThreadTreeSession(
    [firstDuplicate, orphan, root, lastDuplicate],
    orphan.id,
  );
  assert.equal(orphanSession.rootId, orphan.id);
  assert.deepEqual(orphanSession.threads, [orphan]);
});

test("selectThreadTreeSession isolates cyclic metadata", () => {
  const root = makeSidebarThread({
    id: "root",
    cwd: "/work/project",
  });
  const cycleA = makeSubagentThread("cycle-a", "cycle-b", "/root/cycle-a");
  const cycleB = makeSubagentThread("cycle-b", "cycle-a", "/root/cycle-b");

  const ordinarySession = selectThreadTreeSession(
    [cycleA, root, cycleB],
    root.id,
  );
  assert.equal(ordinarySession.rootId, root.id);
  assert.deepEqual(ordinarySession.threads, [root]);

  const cyclicSession = selectThreadTreeSession(
    [cycleA, root, cycleB],
    cycleA.id,
  );
  assert.equal(cyclicSession.rootId, cycleA.id);
  assert.deepEqual(cyclicSession.threads, [cycleA]);
});

test("selectThreadTreeSession falls back for missing selection and empty input", () => {
  const older = makeSidebarThread({
    id: "older",
    updatedAt: 1,
  });
  const newer = makeSidebarThread({
    id: "newer",
    updatedAt: 2,
  });

  const fallback = selectThreadTreeSession([older, newer], "missing");
  assert.equal(fallback.rootId, newer.id);
  assert.deepEqual(fallback.threads, [newer]);
  assert.deepEqual(selectThreadTreeSession([], "missing"), {
    rootId: null,
    threads: [],
  });
});

test("selectThreadTreeSession resolves a deep ancestry chain once", () => {
  let sourceReads = 0;
  const threads = Array.from({ length: 200 }, (_, index) => {
    const thread =
      index === 0
        ? makeSidebarThread({
            id: "thread-0",
            cwd: "/work/project",
          })
        : makeSubagentThread(
            `thread-${index}`,
            `thread-${index - 1}`,
            `/root/thread-${index}`,
          );
    const source = thread.source;
    Object.defineProperty(thread, "source", {
      configurable: true,
      enumerable: true,
      get() {
        sourceReads += 1;
        return source;
      },
    });
    return thread;
  });

  const session = selectThreadTreeSession(threads, "thread-199");

  assert.equal(session.rootId, "thread-0");
  assert.deepEqual(session.threads, threads);
  assert.ok(
    sourceReads < threads.length * 5,
    `expected one linear ancestry walk, received ${sourceReads} source reads`,
  );
});

test("threadSidebarSelectionReveal leaves project roots under project collapse ownership", () => {
  const root = makeSidebarThread({ id: "root", cwd: "/work/alpha" });
  const child = makeSubagentThread("child", "root", "/root/child");
  const sidebar = buildProjectAgentSidebar([root, child]);
  const navigationIndex = buildSidebarNavigationIndex(sidebar, [root, child]);

  const state = threadSidebarSelectionReveal({
    navigationIndex,
    threadId: "root",
  });

  assert.deepEqual(state.threadIds, []);
  assert.equal(state.projectId, null);
});

test("threadSidebarSelectionReveal does not expand the target or descendants", () => {
  const root = makeSidebarThread({ id: "root", cwd: "/work/alpha" });
  const child = makeSubagentThread("child", "root", "/root/child");
  const grandchild = makeSubagentThread(
    "grandchild",
    "child",
    "/root/child/grandchild",
  );
  const sidebar = buildProjectAgentSidebar([root, child, grandchild]);
  const navigationIndex = buildSidebarNavigationIndex(sidebar, [
    root,
    child,
    grandchild,
  ]);

  const state = threadSidebarSelectionReveal({
    navigationIndex,
    threadId: "child",
  });

  assert.deepEqual(state.threadIds, []);
  assert.equal(state.projectId, "project:/work/alpha");
});

test("threadSidebarSelectionReveal returns only the ancestor chain needed for a child", () => {
  const root = makeSidebarThread({ id: "root", cwd: "/work/alpha" });
  const child = makeSubagentThread("child", "root", "/root/child");
  const grandchild = makeSubagentThread(
    "grandchild",
    "child",
    "/root/child/grandchild",
  );
  const sibling = makeSubagentThread("sibling", "root", "/root/sibling");
  const sidebar = buildProjectAgentSidebar([root, child, grandchild, sibling]);
  const navigationIndex = buildSidebarNavigationIndex(sidebar, [
    root,
    child,
    grandchild,
    sibling,
  ]);

  const state = threadSidebarSelectionReveal({
    navigationIndex,
    threadId: "grandchild",
  });

  assert.deepEqual(state.threadIds, ["child"]);
  assert.equal(state.projectId, "project:/work/alpha");
});

test("buildSidebarNavigationIndex includes expandable parents only and ignores input order", () => {
  const root = makeSidebarThread({ id: "root", cwd: "/work/alpha" });
  const child = makeSubagentThread("child", "root", "/root/child");
  const grandchild = makeSubagentThread(
    "grandchild",
    "child",
    "/root/child/grandchild",
  );
  const sibling = makeSubagentThread("sibling", "root", "/root/sibling");

  const threads = [grandchild, sibling, root, child];
  assert.deepEqual(
    buildSidebarNavigationIndex(
      buildProjectAgentSidebar(threads),
      threads,
    ).expandableThreadIds,
    ["child"],
  );
});

test("buildSidebarNavigationIndex follows final duplicate-root project membership", () => {
  const olderRoot = makeSidebarThread({
    id: "older-root",
    cwd: "/work/project",
    updatedAt: 2,
  });
  const activeRoot = makeSidebarThread({
    id: "active-root",
    cwd: "/work/project",
    updatedAt: 1,
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
  });
  const child = makeSubagentThread(
    "duplicate-child",
    olderRoot.id,
    "/root/duplicate-child",
  );
  const threads = [olderRoot, activeRoot, child];
  const sidebar = buildProjectAgentSidebar(threads);
  const navigationIndex = buildSidebarNavigationIndex(sidebar, threads);

  assert.equal(
    navigationIndex.parentThreadIdByThreadId.get(olderRoot.id),
    activeRoot.id,
  );
  assert.equal(
    navigationIndex.projectIdByThreadId.get(olderRoot.id),
    sidebar.projects[0]?.id,
  );
  assert.deepEqual(
    threadSidebarSelectionReveal({
      navigationIndex,
      threadId: child.id,
    }),
    {
      threadIds: [olderRoot.id],
      projectId: sidebar.projects[0]?.id,
    },
  );
});

test("buildSidebarNavigationIndex ignores hidden orphan, cycle, and missing selections", () => {
  const root = makeSidebarThread({ id: "root", cwd: "/work/project" });
  const orphan = makeSubagentThread(
    "orphan",
    "missing-parent",
    "/root/orphan",
  );
  const cycleA = makeSubagentThread("cycle-a", "cycle-b", "/root/cycle-a");
  const cycleB = makeSubagentThread("cycle-b", "cycle-a", "/root/cycle-b");
  const threads = [root, orphan, cycleA, cycleB];
  const navigationIndex = buildSidebarNavigationIndex(
    buildProjectAgentSidebar(threads),
    threads,
  );

  for (const threadId of [orphan.id, cycleA.id, cycleB.id, "missing"]) {
    assert.deepEqual(
      threadSidebarSelectionReveal({ navigationIndex, threadId }),
      { threadIds: [], projectId: null },
    );
    assert.equal(
      navigationIndex.projectIdByThreadId.has(threadId),
      false,
    );
  }
});

test("SidebarNavigationIndex consumers do not traverse projected trees", () => {
  const root = makeSidebarThread({ id: "root", cwd: "/work/project" });
  const child = makeSubagentThread("child", root.id, "/root/child");
  const grandchild = makeSubagentThread(
    "grandchild",
    child.id,
    "/root/child/grandchild",
  );
  const threads = [root, child, grandchild];
  const sidebar = buildProjectAgentSidebar(threads);
  let childrenReads = 0;
  const trackChildrenReads = (node: TreeNode) => {
    const children = node.children;
    Object.defineProperty(node, "children", {
      configurable: true,
      enumerable: true,
      get() {
        childrenReads += 1;
        return children;
      },
    });
    children.forEach(trackChildrenReads);
  };
  sidebar.projects.forEach((project) => trackChildrenReads(project.tree));

  const navigationIndex = buildSidebarNavigationIndex(sidebar, threads);
  assert.ok(childrenReads > 0);
  childrenReads = 0;

  assert.deepEqual(navigationIndex.expandableThreadIds, [child.id]);
  assert.equal(
    navigationIndex.projectIdByThreadId.get(grandchild.id),
    sidebar.projects[0]?.id,
  );
  assert.deepEqual(
    threadSidebarSelectionReveal({
      navigationIndex,
      threadId: grandchild.id,
    }),
    {
      threadIds: [child.id],
      projectId: sidebar.projects[0]?.id,
    },
  );
  assert.equal(childrenReads, 0);
});

test("buildProjectAgentSidebar keeps duplicate parentless roots visible in the same project", () => {
  const olderRoot = makeSidebarThread({
    id: "older-root",
    name: "Older chat",
    cwd: "/work/project",
    agentRole: "research-owner",
    preview: "Complete",
    updatedAt: 2,
  });
  const activeRoot = makeSidebarThread({
    id: "active-root",
    cwd: "/work/project/",
    updatedAt: 1,
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
  });

  const sidebar = buildProjectAgentSidebar([olderRoot, activeRoot]);

  assert.equal(sidebar.projects.length, 1);
  assert.equal(sidebar.projects[0]?.tree.threadId, "active-root");
  assert.deepEqual(
    sidebar.projects[0]?.tree.children.map((child) => child.threadId),
    ["older-root"],
  );
  assert.equal(sidebar.projects[0]?.tree.children[0]?.label, "project");
  assert.equal(sidebar.projects[0]?.tree.children[0]?.path, "research-owner");
  assert.equal(sidebar.projects[0]?.descendantCount, 1);
});

test("buildProjectAgentSidebar aggregates canonical and duplicate root subtrees once", () => {
  const canonicalRoot = makeSidebarThread({
    id: "canonical-root",
    cwd: "/work/project",
    createdAt: 2,
    updatedAt: 10,
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
  });
  const duplicateRoot = makeSidebarThread({
    id: "duplicate-root",
    cwd: "/work/project",
    createdAt: 1,
    updatedAt: 20,
    lifecycleStatus: {
      type: "final",
      result: { type: "completed" },
    },
  });
  const canonicalChild = makeSubagentThread(
    "canonical-child",
    canonicalRoot.id,
    "/root/canonical-child",
    {
      updatedAt: 30,
      lifecycleStatus: { type: "waiting", reason: "child" },
    },
  );
  const duplicateChild = makeSubagentThread(
    "duplicate-child",
    duplicateRoot.id,
    "/root/duplicate-child",
    {
      updatedAt: 40,
      lifecycleStatus: { type: "systemError" },
    },
  );

  const project = buildProjectAgentSidebar([
    canonicalChild,
    duplicateChild,
    duplicateRoot,
    canonicalRoot,
  ]).projects[0];

  assert.equal(project?.tree.threadId, canonicalRoot.id);
  assert.deepEqual(
    project?.tree.children.map((child) => child.threadId),
    [canonicalChild.id, duplicateRoot.id],
  );
  assert.equal(project?.activeCount, 1);
  assert.equal(project?.waitingCount, 1);
  assert.equal(project?.failedCount, 1);
  assert.equal(project?.updatedAt, 40);
});

test("buildProjectAgentSidebar indexes parent relationships once for many roots", () => {
  let sourceReads = 0;
  const roots = Array.from({ length: 200 }, (_, index) => {
    const thread = makeSidebarThread({
      id: `root-${index}`,
      cwd: `/work/project-${index}`,
      createdAt: index,
      updatedAt: index,
    });
    const source = thread.source;
    Object.defineProperty(thread, "source", {
      configurable: true,
      enumerable: true,
      get() {
        sourceReads += 1;
        return source;
      },
    });
    return thread;
  });

  const sidebar = buildProjectAgentSidebar(roots);

  assert.equal(sidebar.projects.length, roots.length);
  assert.ok(
    sourceReads < roots.length * 20,
    `expected linear parent metadata reads, received ${sourceReads}`,
  );
});

test("buildProjectAgentSidebar stores descendant counts for deep and wide trees", () => {
  const deepRoot = makeSidebarThread({
    id: "deep-0",
    cwd: "/work/deep",
    createdAt: 0,
    updatedAt: 0,
  });
  const deepThreads = [deepRoot];
  for (let index = 1; index < 1_000; index += 1) {
    deepThreads.push(
      makeSubagentThread(
        `deep-${index}`,
        `deep-${index - 1}`,
        `/deep/${index}`,
        { createdAt: index, updatedAt: index },
      ),
    );
  }

  const deepTree = buildProjectAgentSidebar(deepThreads).projects[0]?.tree;
  assert.ok(deepTree);
  let deepNode: TreeNode | undefined = deepTree;
  let deepMetricReads = 0;
  while (deepNode) {
    assert.equal(deepNode.descendantCount, 999 - deepMetricReads);
    deepMetricReads += 1;
    deepNode = deepNode.children[0];
  }
  assert.equal(deepMetricReads, 1_000);

  const wideRoot = makeSidebarThread({
    id: "wide-root",
    cwd: "/work/wide",
    createdAt: 0,
    updatedAt: 0,
  });
  const wideChildren = Array.from({ length: 5_000 }, (_, index) =>
    makeSubagentThread(
      `wide-${index}`,
      wideRoot.id,
      `/wide/${index}`,
      { createdAt: index + 1, updatedAt: index + 1 },
    ),
  );
  const wideTree = buildProjectAgentSidebar([
    wideRoot,
    ...wideChildren,
  ]).projects[0]?.tree;

  assert.ok(wideTree);
  assert.equal(wideTree.descendantCount, 5_000);
  assert.equal(wideTree.children.length, 5_000);
  assert.ok(wideTree.children.every((child) => child.descendantCount === 0));
});

test("buildAgentTree stores placeholder descendant counts", () => {
  const child = makeSubagentThread(
    "placeholder-child",
    "missing-root",
    "/missing/child",
  );

  const tree = buildAgentTree([child], "missing-root");

  assert.equal(tree.length, 1);
  assert.equal(tree[0]?.isPlaceholder, true);
  assert.equal(tree[0]?.descendantCount, 1);
  assert.equal(tree[0]?.children[0]?.threadId, child.id);
  assert.equal(tree[0]?.children[0]?.descendantCount, 0);
});

test("buildAgentTree nests by agentPath prefix without spawn parentage", () => {
  const root = makeSidebarThread({
    id: "path-root",
    agentPath: "/self",
    createdAt: 1,
  });
  const child = makeSidebarThread({
    id: "path-child",
    agentPath: "/self/alpha",
    createdAt: 2,
  });
  const grandchild = makeSidebarThread({
    id: "path-grandchild",
    agentPath: "/self/alpha/beta",
    createdAt: 3,
  });

  const tree = buildAgentTree([grandchild, child, root], null);

  assert.equal(tree.length, 1);
  assert.equal(tree[0]?.threadId, root.id);
  assert.equal(tree[0]?.descendantCount, 2);
  assert.deepEqual(
    tree[0]?.children.map((node) => node.threadId),
    [child.id],
  );
  assert.deepEqual(
    tree[0]?.children[0]?.children.map((node) => node.threadId),
    [grandchild.id],
  );
});

test("buildAgentTree matches agentPath prefixes on whole segments only", () => {
  const parent = makeSidebarThread({
    id: "segment-parent",
    agentPath: "/self/a",
    createdAt: 1,
  });
  const sibling = makeSidebarThread({
    id: "segment-sibling",
    agentPath: "/self/abc",
    createdAt: 2,
  });

  const tree = buildAgentTree([parent, sibling], null);

  assert.deepEqual(
    tree.map((node) => node.threadId),
    [parent.id, sibling.id],
  );
  assert.deepEqual(tree[1]?.children, []);
});

test("buildAgentTree promotes a thread to root when its path parent is missing", () => {
  const root = makeSidebarThread({
    id: "orphan-root",
    agentPath: "/self",
    createdAt: 1,
  });
  const orphan = makeSidebarThread({
    id: "orphan-grandchild",
    agentPath: "/self/missing/leaf",
    createdAt: 2,
  });

  const tree = buildAgentTree([root, orphan], null);

  assert.deepEqual(
    tree.map((node) => node.threadId),
    [root.id, orphan.id],
  );
});

test("buildAgentTree falls back to the client parent for a malformed agentPath", () => {
  const root = makeSidebarThread({
    id: "warn-root",
    agentPath: "/self",
    createdAt: 1,
  });
  const malformed = makeSidebarThread({
    id: "warn-child",
    agentPath: "self/relative",
    createdAt: 2,
    agentParentThreadId: root.id,
    threadSource: "subagent",
  });

  const warnings: string[] = [];
  const originalWarn = console.warn;
  console.warn = (...args: unknown[]) => {
    warnings.push(args.map(String).join(" "));
  };
  try {
    const tree = buildAgentTree([root, malformed], null);
    assert.equal(tree.length, 1);
    assert.equal(tree[0]?.threadId, root.id);
    assert.deepEqual(
      tree[0]?.children.map((node) => node.threadId),
      [malformed.id],
    );
    // Rebuilding the index on a hot path must not repeat the same warning.
    buildAgentTree([root, malformed], null);
    getThreadSubtreeIdsChildrenFirst([root, malformed], root.id);
  } finally {
    console.warn = originalWarn;
  }

  assert.equal(warnings.length, 1);
  assert.match(warnings[0] ?? "", /malformed agentPath/);
  assert.match(warnings[0] ?? "", /warn-child/);
});

test("buildAgentTree treats a bare slash agentPath as missing, not malformed", () => {
  const root = makeSidebarThread({
    id: "slash-root",
    agentPath: "/",
    createdAt: 1,
  });
  const child = makeSidebarThread({
    id: "slash-child",
    agentPath: "/self/slash-child",
    createdAt: 2,
    agentParentThreadId: root.id,
    threadSource: "subagent",
  });

  const warnings: string[] = [];
  const originalWarn = console.warn;
  console.warn = (...args: unknown[]) => {
    warnings.push(args.map(String).join(" "));
  };
  try {
    const tree = buildAgentTree([root, child], null);
    assert.equal(tree.length, 1);
    assert.equal(tree[0]?.threadId, root.id);
    assert.deepEqual(
      tree[0]?.children.map((node) => node.threadId),
      [child.id],
    );
  } finally {
    console.warn = originalWarn;
  }

  assert.deepEqual(warnings, []);
});

test("buildProjectAgentSidebar preserves child ordering across duplicate roots", () => {
  const primaryRoot = makeSidebarThread({
    id: "primary-root",
    cwd: "/work/project",
    createdAt: 1,
    updatedAt: 5,
  });
  const duplicateRoot = makeSidebarThread({
    id: "duplicate-root",
    cwd: "/work/project",
    createdAt: 2,
    updatedAt: 4,
  });
  const laterChild = makeSubagentThread(
    "later-child",
    primaryRoot.id,
    "/root/later",
    { createdAt: 20 },
  );
  const earlierChild = makeSubagentThread(
    "earlier-child",
    primaryRoot.id,
    "/root/earlier",
    { createdAt: 10 },
  );
  const duplicateChild = makeSubagentThread(
    "duplicate-child",
    duplicateRoot.id,
    "/root/duplicate",
  );

  const sidebar = buildProjectAgentSidebar([
    laterChild,
    duplicateChild,
    duplicateRoot,
    earlierChild,
    primaryRoot,
  ]);

  assert.deepEqual(
    sidebar.projects[0]?.tree.children.map((child) => child.threadId),
    ["earlier-child", "later-child", "duplicate-root"],
  );
  assert.deepEqual(
    sidebar.projects[0]?.tree.children[2]?.children.map(
      (child) => child.threadId,
    ),
    ["duplicate-child"],
  );
});

test("buildProjectAgentSidebar preserves root selection for conflicting duplicate ids", () => {
  const root = makeSidebarThread({
    id: "root",
    cwd: "/work/project",
    createdAt: 10,
    updatedAt: 10,
  });
  const childRecord = makeSubagentThread("duplicate", root.id, "/root/child", {
    createdAt: 20,
  });
  const parentlessRecord = makeSidebarThread({
    id: childRecord.id,
    cwd: "",
    createdAt: 1,
    updatedAt: 1,
  });

  const sidebar = buildProjectAgentSidebar([
    root,
    childRecord,
    parentlessRecord,
  ]);

  assert.equal(sidebar.projects[0]?.tree.threadId, parentlessRecord.id);
  assert.equal(sidebar.projects[0]?.tree.thread, parentlessRecord);
  assert.equal(sidebar.chat.conversations[0]?.threadId, parentlessRecord.id);
});

test("buildProjectAgentSidebar keeps DFS-first root selection for invalid numeric ties", () => {
  const root = makeSidebarThread({
    id: "root",
    cwd: "/work/project",
    createdAt: 10,
  });
  const earlierReference = makeSubagentThread(
    "earlier-reference",
    root.id,
    "/root/earlier",
  );
  const laterReference = makeSubagentThread(
    "later-reference",
    root.id,
    "/root/later",
  );
  const earlierParentless = makeSidebarThread({
    id: earlierReference.id,
    cwd: "",
    createdAt: Number.NaN,
  });
  const laterParentless = makeSidebarThread({
    id: laterReference.id,
    cwd: "",
    createdAt: 1,
  });
  const threads = [
    root,
    earlierReference,
    laterReference,
    earlierParentless,
    laterParentless,
  ];

  const sidebar = buildProjectAgentSidebar(threads);

  assert.equal(sidebar.projects[0]?.tree.threadId, laterParentless.id);
  assert.equal(sidebar.projects[0]?.tree.thread, laterParentless);
  assert.deepEqual(threads, [
    root,
    earlierReference,
    laterReference,
    earlierParentless,
    laterParentless,
  ]);
});

test("buildProjectAgentSidebar retains an empty supplied root id", () => {
  const emptyIdRoot = makeSidebarThread({
    id: "",
    cwd: "/work/project",
    createdAt: 1,
  });

  const sidebar = buildProjectAgentSidebar([emptyIdRoot]);

  assert.equal(sidebar.projects[0]?.tree.threadId, "");
  assert.equal(sidebar.projects[0]?.tree.thread, emptyIdRoot);
  assert.equal(sidebar.projects[0]?.descendantCount, 0);
});

test("buildProjectAgentSidebar keeps orphaned and cyclic metadata hidden", () => {
  const root = makeSidebarThread({
    id: "root",
    cwd: "/work/project",
  });
  const orphan = makeSubagentThread(
    "orphan",
    "missing-parent",
    "/root/orphan",
  );
  const cycleA = makeSubagentThread("cycle-a", "cycle-b", "/root/cycle-a");
  const cycleB = makeSubagentThread("cycle-b", "cycle-a", "/root/cycle-b");

  const sidebar = buildProjectAgentSidebar([root, orphan, cycleA, cycleB]);

  assert.equal(sidebar.projects.length, 1);
  assert.equal(sidebar.projects[0]?.tree.threadId, root.id);
  assert.deepEqual(sidebar.projects[0]?.tree.children, []);
  assert.deepEqual(sidebar.chat.conversations, []);
});

test("buildProjectAgentSidebar separates same-cwd roots by project path", () => {
  const alphaRoot = makeSidebarThread({
    id: "alpha-root",
    cwd: "/work/project",
    agentPath: "/alpha",
    updatedAt: 4,
  });
  const betaRoot = makeSidebarThread({
    id: "beta-root",
    cwd: "/work/project/",
    agentPath: "/beta",
    updatedAt: 8,
  });

  const sidebar = buildProjectAgentSidebar([alphaRoot, betaRoot]);

  assert.equal(sidebar.projects.length, 2);
  assert.deepEqual(
    sidebar.projects.map((project) => project.label),
    ["/beta", "/alpha"],
  );
  assert.deepEqual(
    sidebar.projects.map((project) => project.tree.threadId),
    ["beta-root", "alpha-root"],
  );
  assert.notEqual(sidebar.projects[0]?.id, sidebar.projects[1]?.id);
  assert.deepEqual(
    sidebar.projects.map((project) => project.cwd),
    ["/work/project", "/work/project"],
  );
});

test("findProjectByRootIdentity matches same-cwd cp_http_api roots by project path", () => {
  const cpHttpApiRoot = makeSidebarThread({
    id: "cp-http-api-root",
    cwd: "/work/project",
    agentPath: "/cp_http_api",
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    updatedAt: 12,
  });
  const otherRoot = makeSidebarThread({
    id: "other-api-root",
    cwd: "/work/project/",
    agentPath: "/other_api",
    updatedAt: 10,
  });
  const sidebar = buildProjectAgentSidebar([cpHttpApiRoot, otherRoot]);

  const cpProject = findProjectByRootIdentity(
    sidebar.projects,
    "/work/project/",
    rootAgentPathFromTaskName("cp_http_api"),
  );
  const otherProject = findProjectByRootIdentity(
    sidebar.projects,
    "/work/project",
    rootAgentPathFromTaskName("other_api"),
  );

  assert.equal(cpProject?.tree.threadId, "cp-http-api-root");
  assert.equal(otherProject?.tree.threadId, "other-api-root");
  assert.notEqual(cpProject?.id, otherProject?.id);
});

test("findProjectByRootIdentity does not route blank project identity to a named same-cwd root", () => {
  const namedRoot = makeSidebarThread({
    id: "cp-http-api-root",
    cwd: "/work/project",
    agentPath: "/cp_http_api",
    updatedAt: 12,
  });
  const sidebar = buildProjectAgentSidebar([namedRoot]);

  assert.equal(
    findProjectByRootIdentity(sidebar.projects, "/work/project", null),
    null,
  );
});

test("findProjectByRootIdentity routes workspace blank identity only to cwd-only roots", () => {
  const namedRoot = makeSidebarThread({
    id: "cp-http-api-root",
    cwd: "/work/project",
    agentPath: "/cp_http_api",
    updatedAt: 12,
  });
  const workspaceRoot = makeSidebarThread({
    id: "workspace-root",
    cwd: "/work/project/",
    agentPath: null,
    updatedAt: 10,
  });
  const sidebar = buildProjectAgentSidebar([namedRoot, workspaceRoot]);

  const workspaceProject = findProjectByRootIdentity(
    sidebar.projects,
    "/work/project",
    null,
  );

  assert.equal(workspaceProject?.tree.threadId, "workspace-root");
});

test("findProjectByRootIdentity matches self roots by self task identity", () => {
  const selfRoot = makeSidebarThread({
    id: "self-root",
    name: "/self",
    path: "/self",
    cwd: "/Users/example/.morpheus/source_workspace",
    agentPath: null,
    updatedAt: 12,
  });
  const workspaceRoot = makeSidebarThread({
    id: "workspace-root",
    cwd: "/Users/example/.morpheus/source_workspace",
    agentPath: null,
    updatedAt: 10,
  });
  const sidebar = buildProjectAgentSidebar([selfRoot, workspaceRoot]);

  const selfProject = findProjectByRootIdentity(
    sidebar.projects,
    "/Users/example/.morpheus/source_workspace",
    rootAgentPathFromTaskName("self"),
  );

  assert.equal(selfProject?.tree.threadId, "self-root");
});

test("rootAgentPathFromTaskName accepts segment and path-form root task names", () => {
  assert.equal(rootAgentPathFromTaskName("cp_http_api"), "/cp_http_api");
  assert.equal(rootAgentPathFromTaskName("/cp_http_api"), "/cp_http_api");
  assert.equal(rootAgentPathFromTaskName("/cp_http_api/"), "/cp_http_api");
  assert.equal(rootAgentPathFromTaskName("  "), null);
});

test("buildProjectAgentSidebar keeps same-cwd same-project-path roots together", () => {
  const olderRoot = makeSidebarThread({
    id: "older-root",
    name: "Older chat",
    cwd: "/work/project",
    agentPath: "/my_codex",
    updatedAt: 2,
  });
  const activeRoot = makeSidebarThread({
    id: "active-root",
    cwd: "/work/project/",
    agentPath: "/my_codex/",
    updatedAt: 1,
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
  });

  const sidebar = buildProjectAgentSidebar([olderRoot, activeRoot]);

  assert.equal(sidebar.projects.length, 1);
  assert.equal(sidebar.projects[0]?.id, "project:/work/project|path:/my_codex");
  assert.equal(sidebar.projects[0]?.label, "/my_codex");
  assert.equal(sidebar.projects[0]?.tree.threadId, "active-root");
  assert.deepEqual(
    sidebar.projects[0]?.tree.children.map((child) => child.threadId),
    ["older-root"],
  );
});

test("pickInitialProjectThread follows sidebar canonical project root selection", () => {
  const olderRoot = makeSidebarThread({
    id: "older-root",
    cwd: "/work/project",
    updatedAt: 9,
  });
  const activeRoot = makeSidebarThread({
    id: "active-root",
    cwd: "/work/project",
    updatedAt: 1,
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
  });

  const picked = pickInitialProjectThread([olderRoot, activeRoot]);

  assert.equal(picked?.id, "active-root");
});

test("pickInitialProjectThread keeps recency fallback independent from stable display order", () => {
  const alphaRoot = makeSidebarThread({
    id: "alpha-root",
    cwd: "/work/alpha",
    updatedAt: 1,
  });
  const zetaRoot = makeSidebarThread({
    id: "zeta-root",
    cwd: "/work/zeta",
    updatedAt: 20,
  });

  const picked = pickInitialProjectThread([alphaRoot, zetaRoot]);

  assert.equal(picked?.id, "zeta-root");
});

test("pickInitialProjectThread skips a freshly materialized self root when possible", () => {
  const selfRoot = makeSidebarThread({
    id: "self-root",
    name: "/self",
    path: "/self",
    cwd: "/Users/example/.morpheus/source_workspace",
    updatedAt: 20,
  });
  const projectRoot = makeSidebarThread({
    id: "project-root",
    cwd: "/work/project",
    updatedAt: 10,
  });

  const picked = pickInitialProjectThread([selfRoot, projectRoot], {
    excludedThreadIds: new Set(["self-root"]),
  });

  assert.equal(picked?.id, "project-root");
});

test("pickInitialProjectThread can fall back to an excluded self root", () => {
  const selfRoot = makeSidebarThread({
    id: "self-root",
    name: "/self",
    path: "/self",
    cwd: "/Users/example/.morpheus/source_workspace",
    updatedAt: 20,
  });

  const picked = pickInitialProjectThread([selfRoot], {
    excludedThreadIds: new Set(["self-root"]),
  });

  assert.equal(picked?.id, "self-root");
});

test("pickBootstrapInitialProjectThread prefers explicit restart focus", () => {
  const rememberedRoot = makeSidebarThread({
    id: "remembered-root",
    cwd: "/work/remembered",
    updatedAt: 20,
  });
  const focusedRoot = makeSidebarThread({
    id: "focused-root",
    cwd: "/work/focused",
    updatedAt: 1,
  });

  const picked = pickBootstrapInitialProjectThread(
    [rememberedRoot, focusedRoot],
    {
      focusThreadId: "focused-root",
      rememberedThreadId: "remembered-root",
    },
  );

  assert.equal(picked?.id, "focused-root");
});

test("pickBootstrapInitialProjectThread restores remembered thread before recency fallback", () => {
  const activeRoot = makeSidebarThread({
    id: "active-root",
    cwd: "/work/active",
    updatedAt: 30,
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
  });
  const rememberedRoot = makeSidebarThread({
    id: "remembered-root",
    name: "/self",
    path: "/self",
    cwd: "/Users/example/.morpheus/source_workspace",
    updatedAt: 10,
  });

  const picked = pickBootstrapInitialProjectThread(
    [activeRoot, rememberedRoot],
    {
      rememberedThreadId: "remembered-root",
    },
  );

  assert.equal(picked?.id, "remembered-root");
});

test("pickBootstrapInitialProjectThread falls back when remembered thread is stale", () => {
  const activeRoot = makeSidebarThread({
    id: "active-root",
    cwd: "/work/active",
    updatedAt: 30,
  });

  const picked = pickBootstrapInitialProjectThread([activeRoot], {
    rememberedThreadId: "missing-root",
  });

  assert.equal(picked?.id, "active-root");
});

test("buildProjectAgentSidebar makes subagents inherit their project root", () => {
  const root = makeSidebarThread({ id: "project-root", cwd: "/work/project" });
  const owner = makeSubagentThread("owner", "project-root", "/root/owner", {
    cwd: "/another/repo",
  });
  const reviewer = makeSubagentThread(
    "reviewer",
    "owner",
    "/root/owner/reviewer",
  );

  const sidebar = buildProjectAgentSidebar([root, owner, reviewer]);
  const project = sidebar.projects[0];

  assert.equal(project?.cwd, "/work/project");
  assert.equal(project?.tree.children[0]?.threadId, "owner");
  assert.equal(project?.tree.children[0]?.children[0]?.threadId, "reviewer");
  assert.equal(sidebar.projects.length, 1);
});

test("buildProjectAgentSidebar keeps live subagents under their parent", () => {
  const root = makeSidebarThread({ id: "project-root", cwd: "/work/project" });
  const external = makeSubagentThread(
    "external-codex",
    "project-root",
    "/root/codex_external_subagent",
    {
      agentRole: "codex_cli",
      agentNickname: "codex_cli",
      lifecycleStatus: {
        type: "final" as const,
        result: { type: "completed" as const, lastAgentMessage: "ready" },
      },
    },
  );

  const sidebar = buildProjectAgentSidebar([root, external]);
  const child = sidebar.projects[0]?.tree.children[0];

  assert.equal(child?.threadId, "external-codex");
  assert.equal(child?.label, "/root/codex_external_subagent");
  assert.deepEqual(child?.thread?.lifecycleStatus, {
    type: "final",
    result: { type: "completed", lastAgentMessage: "ready" },
  });
  assert.equal(sidebar.chat.conversations.length, 0);
});

test("getThreadSubtreeIdsChildrenFirst returns only a project subtree deepest first", () => {
  const root = makeSidebarThread({ id: "project-root", cwd: "/work/project" });
  const owner = makeSubagentThread("owner", "project-root", "/root/owner");
  const reviewer = makeSubagentThread(
    "reviewer",
    "owner",
    "/root/owner/reviewer",
  );
  const siblingProject = makeSidebarThread({
    id: "sibling-root",
    cwd: "/work/sibling",
  });
  const chat = makeSidebarThread({ id: "chat", cwd: "" });

  assert.deepEqual(
    getThreadSubtreeIdsChildrenFirst(
      [root, owner, reviewer, siblingProject, chat],
      "project-root",
    ),
    ["reviewer", "owner", "project-root"],
  );
});

test("buildProjectAgentSidebar uses root thread status and aggregates project counts", () => {
  const pm = makeSidebarThread({
    id: "pm",
    cwd: "/work/project",
    lifecycleStatus: { type: "waiting" as const, reason: "child" as const },
  });
  const activeOwner = makeSubagentThread("owner", "pm", "/root/owner", {
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
  });
  const waitingReviewer = makeSubagentThread(
    "reviewer",
    "pm",
    "/root/reviewer",
    {
      lifecycleStatus: { type: "waiting" as const, reason: "child" as const },
    },
  );
  const failedWorker = makeSubagentThread("worker", "pm", "/root/worker", {
    lifecycleStatus: { type: "systemError" as const },
  });

  const sidebar = buildProjectAgentSidebar([
    pm,
    activeOwner,
    waitingReviewer,
    failedWorker,
  ]);
  const project = sidebar.projects[0];

  assert.equal(project?.statusClass, "waiting-subagent");
  assert.equal(project?.activeCount, 1);
  assert.equal(project?.waitingCount, 2);
  assert.equal(project?.failedCount, 1);
});

test("buildProjectAgentSidebar keeps active owner child status aligned with project count", () => {
  const root = makeSidebarThread({
    id: "self-root",
    cwd: "/Users/bytedance/.morpheus/source_workspace",
    path: "/self",
    name: "/self",
    lifecycleStatus: { type: "final" as const, result: { type: "completed" } },
  });
  const activeOwner = makeSubagentThread(
    "owner-dev-3",
    "self-root",
    "/self/owner_dev_3",
    {
      agentRole: "feature-owner",
      lifecycleStatus: { type: "active" as const, activeFlags: [] },
    },
  );
  const completedReviewer = makeSubagentThread(
    "reviewer",
    "owner-dev-3",
    "/self/owner_dev_3/reviewer",
    {
      agentRole: "code-review",
      lifecycleStatus: {
        type: "final" as const,
        result: { type: "completed" as const },
      },
    },
  );

  const sidebar = buildProjectAgentSidebar([
    root,
    activeOwner,
    completedReviewer,
  ]);
  const project = sidebar.projects[0];
  const ownerNode = project?.tree.children[0];
  const reviewerNode = ownerNode?.children[0];

  assert.equal(project?.activeCount, 1);
  assert.ok(ownerNode);
  assert.equal(treeThreadLifecycleStatusClass(ownerNode), "doing");
  assert.equal(treeThreadLifecycleStatusLabel("doing"), "Active");
  assert.ok(reviewerNode);
  assert.equal(treeThreadLifecycleStatusClass(reviewerNode), "done");
  assert.equal(treeThreadLifecycleStatusLabel("done"), "Done");
});

test("buildProjectAgentSidebar keeps project status scoped to cp_http_api root", () => {
  const cpHttpApiRoot = makeSidebarThread({
    id: "cp-http-api-root",
    cwd: "/work/project",
    agentPath: "/cp_http_api",
    lifecycleStatus: { type: "final" as const, result: { type: "completed" } },
    updatedAt: 10,
  });
  const activeOwner = makeSubagentThread(
    "cp-http-api-owner",
    "cp-http-api-root",
    "/cp_http_api/owner",
    {
      lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
      updatedAt: 12,
    },
  );
  const idleOtherRoot = makeSidebarThread({
    id: "other-root",
    cwd: "/work/project",
    agentPath: "/other_api",
    lifecycleStatus: { type: "final" as const, result: { type: "completed" } },
    updatedAt: 11,
  });

  const sidebar = buildProjectAgentSidebar([
    cpHttpApiRoot,
    activeOwner,
    idleOtherRoot,
  ]);
  const cpProject = findProjectByRootIdentity(
    sidebar.projects,
    "/work/project",
    "/cp_http_api",
  );
  const otherProject = findProjectByRootIdentity(
    sidebar.projects,
    "/work/project",
    "/other_api",
  );

  assert.equal(cpProject?.tree.threadId, "cp-http-api-root");
  assert.equal(cpProject?.statusClass, "done");
  assert.equal(cpProject?.activeCount, 1);
  assert.equal(otherProject?.tree.threadId, "other-root");
  assert.equal(otherProject?.statusClass, "done");
  assert.equal(otherProject?.activeCount, 0);
});

test("mergeThreadSnapshot preserves typed effective Init Context when metadata updates omit it", () => {
  const existing = {
    ...makeThread(),
    effectiveInitContext: {
      id: "context-current",
      effectiveFromTurnId: "turn-1",
    },
  };
  const next = {
    ...makeThread(),
    preview: "fresh metadata",
  };

  assert.deepEqual(
    mergeThreadSnapshot(existing, next).effectiveInitContext,
    existing.effectiveInitContext,
  );
});

test("mergeThreadSnapshot preserves usage fields when thread/read omits them", () => {
  const existing = makeThread();
  const next = {
    ...makeThread(),
    preview: "fresh preview",
    turns: [
      {
        id: "turn-1",
        items: [],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1,
      },
    ],
  };
  delete next.tokenUsage;
  delete next.contextUsage;
  delete next.threadUsage;

  const merged = mergeThreadSnapshot(existing, next);

  assert.equal(merged.preview, "fresh preview");
  assert.equal(merged.turns.length, 1);
  assert.equal(merged.threadUsage?.tokenUsage?.total.totalTokens, 1200);
  assert.equal(merged.threadUsage?.contextUsage?.budgetUsedPercent, 12);
  assert.equal(merged.tokenUsage?.total.totalTokens, 1200);
  assert.equal(merged.contextUsage?.budgetUsedPercent, 12);
});

test("cache snapshots retain exact counts independently of token/context updates", () => {
  const cacheUsage = {
    epochId: "compact-epoch",
    reportedRequests: "9007199254740993",
    endedRequests: null,
    reportedUsage: { inputTokens: "18014398509481986", cachedInputTokens: "9007199254740993" },
    result: { status: "unknown" as const, reason: "unproven_transport" as const },
  };
  const existing = { ...makeThread(), cacheUsage };
  const tokenOnly = mergeThreadSnapshot(existing, {
    ...makeThread(),
    tokenUsage: {
      total: { totalTokens: 1, inputTokens: 1, cachedInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0 },
      last: { totalTokens: 1, inputTokens: 1, cachedInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0 },
      modelContextWindow: 100,
    },
  });
  assert.deepEqual(tokenOnly.cacheUsage, cacheUsage);
  const reset = {
    epochId: "next-compact",
    reportedRequests: "0",
    endedRequests: "0",
    result: { status: "empty" as const },
  };
  const cacheOnly = { ...makeThread(), cacheUsage: reset };
  delete cacheOnly.tokenUsage;
  delete cacheOnly.contextUsage;
  delete cacheOnly.threadUsage;
  const updated = mergeThreadSnapshot(tokenOnly, cacheOnly);
  assert.deepEqual(updated.cacheUsage, reset);
  assert.equal(updated.tokenUsage?.last.inputTokens, 1);
});

test("mergeThreadSnapshot refreshes stale selected conversation from thread read", () => {
  const stale = {
    ...makeThread(),
    turns: [
      makeTurn("turn-old", [
        makeUserMessage("old-user", "old followup request"),
        makeAgentMessage("old-agent", "old followup reply"),
      ]),
    ],
  };
  const latestRead = {
    ...makeThread(),
    turns: [
      makeTurn("turn-old", [
        makeUserMessage("old-user", "old followup request"),
        makeAgentMessage("old-agent", "old followup reply"),
      ]),
      makeTurn("turn-new", [
        makeUserMessage("new-user", "background followup request"),
        makeAgentMessage("new-agent", "background followup reply"),
      ]),
    ],
  };

  const merged = mergeThreadSnapshot(stale, latestRead);
  const displayEntries = filterConversationCellsForDisplay(
    buildConversationState(merged).cells,
  ).flatMap((cell) => cell.entries);

  assert.deepEqual(
    displayEntries.map((entry) => entry.text),
    [
      "old followup request",
      "old followup reply",
      "background followup request",
      "background followup reply",
    ],
  );
});

test("mergeThreadSnapshot consumes live reasoning fragments represented by thread/read", () => {
  const existing: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "reasoning",
            id: "live-reasoning-summary",
            summary: ["first summary"],
            content: [],
            completedAtMs: 2_000,
          },
          {
            type: "reasoning",
            id: "live-reasoning-content",
            summary: [],
            content: ["first content"],
            completedAtMs: 2_100,
          },
          {
            type: "agentMessage",
            id: "snapshot-agent",
            text: "interlude",
            phase: null,
            memoryCitation: null,
            completedAtMs: 2_200,
          },
          {
            type: "reasoning",
            id: "live-reasoning-second",
            summary: ["second summary"],
            content: [],
            completedAtMs: 2_300,
          },
        ],
        itemsView: "full",
        status: "running",
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };
  const snapshot: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "userMessage",
            id: "snapshot-user",
            content: [{ type: "text", text: "Turn start" }],
          },
          {
            type: "reasoning",
            id: "snapshot-reasoning-first",
            summary: ["first summary"],
            content: ["first content"],
          },
          {
            type: "agentMessage",
            id: "snapshot-agent",
            text: "interlude",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "reasoning",
            id: "snapshot-reasoning-second",
            summary: ["second summary"],
            content: [],
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 3,
        durationMs: 2_000,
      },
    ],
  };

  const merged = mergeThreadSnapshot(existing, snapshot);

  assert.deepEqual(
    merged.turns[0]?.items.map((item) => item.id),
    [
      "snapshot-user",
      "snapshot-reasoning-first",
      "snapshot-agent",
      "snapshot-reasoning-second",
    ],
  );
});

test("mergeThreadSnapshot preserves unmatched same-content reasoning fragments", () => {
  const existing: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "reasoning",
            id: "live-reasoning-first",
            summary: ["repeat"],
            content: [],
            completedAtMs: 2_000,
          },
          {
            type: "reasoning",
            id: "live-reasoning-second",
            summary: ["repeat"],
            content: [],
            completedAtMs: 2_100,
          },
        ],
        itemsView: "full",
        status: "running",
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };
  const snapshot: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "reasoning",
            id: "snapshot-reasoning",
            summary: ["repeat"],
            content: [],
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 3,
        durationMs: 2_000,
      },
    ],
  };

  const merged = mergeThreadSnapshot(existing, snapshot);

  assert.deepEqual(
    merged.turns[0]?.items.map((item) => item.id),
    ["snapshot-reasoning", "live-reasoning-second"],
  );
});

test("mergeThreadSnapshot consumes reasoning fragments for id-matched items", () => {
  const existing: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "reasoning",
            id: "snapshot-reasoning",
            summary: ["repeat"],
            content: [],
            completedAtMs: 2_000,
          },
          {
            type: "reasoning",
            id: "live-reasoning-second",
            summary: ["repeat"],
            content: [],
            completedAtMs: 2_100,
          },
        ],
        itemsView: "full",
        status: "running",
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };
  const snapshot: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "reasoning",
            id: "snapshot-reasoning",
            summary: ["repeat"],
            content: [],
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 3,
        durationMs: 2_000,
      },
    ],
  };

  const merged = mergeThreadSnapshot(existing, snapshot);

  assert.deepEqual(
    merged.turns[0]?.items.map((item) => item.id),
    ["snapshot-reasoning", "live-reasoning-second"],
  );
});

test("pending reasoning notifications already represented by thread/read are not replayed at the end", () => {
  const snapshot: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "userMessage",
            id: "snapshot-user",
            content: [{ type: "text", text: "Turn start" }],
          },
          {
            type: "reasoning",
            id: "snapshot-reasoning",
            summary: ["first summary"],
            content: [],
          },
          {
            type: "agentMessage",
            id: "snapshot-agent",
            text: "done",
            phase: null,
            memoryCitation: null,
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 3,
        durationMs: 2_000,
      },
    ],
  };
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItem(
      thread,
      "turn-1",
      {
        type: "reasoning",
        id: "live-reasoning",
        summary: ["first summary"],
        content: [],
      },
      { completedAtMs: 2_000 },
    ),
  );
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItem(
      thread,
      "turn-1",
      {
        type: "reasoning",
        id: "live-reasoning-second",
        summary: ["first summary"],
        content: [],
      },
      { completedAtMs: 2_100 },
    ),
  );

  const updated = applyPendingThreadUpdates(snapshot, pendingUpdates);

  assert.deepEqual(
    updated.turns[0]?.items.map((item) => item.id),
    [
      "snapshot-user",
      "snapshot-reasoning",
      "snapshot-agent",
      "live-reasoning-second",
    ],
  );
});

test("mergeThreadSnapshot preserves thread stats when later snapshots omit them", () => {
  const existing = {
    ...makeThread(),
    stats: { compactionCount: 3 },
  } satisfies Thread;
  const next = {
    ...makeThread(),
    preview: "fresh preview",
  };
  delete next.stats;

  const merged = mergeThreadSnapshot(existing, next);

  assert.equal(merged.preview, "fresh preview");
  assert.deepEqual(merged.stats, { compactionCount: 3 });
});

test("mergeThreadSnapshot keeps the highest compaction count", () => {
  const existing = {
    ...makeThread(),
    stats: { compactionCount: 4 },
  } satisfies Thread;
  const staleNext = {
    ...makeThread(),
    preview: "stale stats refresh",
    stats: { compactionCount: 2 },
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, staleNext);

  assert.equal(merged.preview, "stale stats refresh");
  assert.deepEqual(merged.stats, { compactionCount: 4 });
});

test("updateThreadSkills replaces stale skills with explicit empty list", () => {
  const thread = {
    ...makeThread(),
    skills: [
      {
        name: "old-skill",
        path: "/skills/old-skill/SKILL.md",
        kind: "explicit" as const,
      },
    ],
  } satisfies Thread;

  const updated = updateThreadSkills(thread, []);

  assert.deepEqual(updated.skills, []);
});

test("mergeThreadSnapshot accepts authoritative waiting lifecycle", () => {
  const existing = {
    ...makeThread(),
    lifecycleStatus: { type: "final", result: { type: "completed" } },
  } satisfies Thread;
  const staleWaiting = {
    ...makeThread(),
    lifecycleStatus: { type: "waiting", reason: "command" },
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, staleWaiting);

  assert.deepEqual(merged.lifecycleStatus, {
    type: "waiting",
    reason: "command",
  });
});

test("mergeThreadSnapshot reopens completed lifecycle from fresh active snapshot", () => {
  const existing = {
    ...makeThread(),
    preview: "old task",
    updatedAt: 10,
    gitInfo: { branch: "old-branch" },
    lifecycleStatus: { type: "final", result: { type: "completed" } },
  } satisfies Thread;
  const activeSnapshot = {
    ...makeThread(),
    preview: "new task",
    updatedAt: 20,
    gitInfo: { branch: "new-branch" },
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, activeSnapshot);

  assert.deepEqual(merged.lifecycleStatus, {
    type: "active",
    activeFlags: ["running"],
  });
  assert.equal(merged.preview, "new task");
  assert.equal(merged.updatedAt, 20);
  assert.deepEqual(merged.gitInfo, { branch: "new-branch" });
});

test("mergeThreadSnapshot accepts authoritative active lifecycle regardless of metadata timestamp", () => {
  const existing = {
    ...makeThread(),
    preview: "current completed task",
    updatedAt: 20,
    gitInfo: { branch: "current-branch" },
    lifecycleStatus: { type: "final", result: { type: "completed" } },
  } satisfies Thread;
  const staleActive = {
    ...makeThread(),
    preview: "older active task",
    updatedAt: 10,
    gitInfo: { branch: "older-branch" },
    lifecycleStatus: { type: "active", activeFlags: [] },
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, staleActive);

  assert.deepEqual(merged.lifecycleStatus, {
    type: "active",
    activeFlags: [],
  });
});

test("upsertThreadMetadataPreservingTurns accepts authoritative waiting lifecycle", () => {
  const existing = {
    ...makeThread(),
    lifecycleStatus: { type: "final", result: { type: "completed" } },
  } satisfies Thread;
  const staleWaiting = {
    ...makeThread(),
    lifecycleStatus: { type: "waiting", reason: "command" },
  } satisfies Thread;

  const threads = upsertThreadMetadataPreservingTurns([existing], staleWaiting);

  assert.deepEqual(threads[0]?.lifecycleStatus, {
    type: "waiting",
    reason: "command",
  });
});

test("upsertThreadMetadataPreservingTurns reopens completed lifecycle from fresh waiting metadata", () => {
  const existing = {
    ...makeThread(),
    preview: "old task",
    updatedAt: 10,
    gitInfo: { branch: "old-branch" },
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    turns: [
      {
        id: "turn-1",
        items: [],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1,
      },
    ],
  } satisfies Thread;
  const waitingMetadata = {
    ...makeThread(),
    preview: "new task",
    updatedAt: 20,
    gitInfo: { branch: "new-branch" },
    lifecycleStatus: { type: "waiting", reason: "child" },
    turns: [],
  } satisfies Thread;

  const threads = upsertThreadMetadataPreservingTurns(
    [existing],
    waitingMetadata,
  );

  assert.deepEqual(threads[0]?.lifecycleStatus, {
    type: "waiting",
    reason: "child",
  });
  assert.equal(threads[0]?.preview, "new task");
  assert.equal(threads[0]?.updatedAt, 20);
  assert.deepEqual(threads[0]?.gitInfo, { branch: "new-branch" });
  assert.equal(threads[0]?.turns.length, 1);
});

test("subscription metadata cannot overwrite a newer running status notification", () => {
  const lifecycleStatusAtRequestStart = {
    type: "final" as const,
    result: { type: "completed" as const },
  };
  const existing = {
    ...makeThread(),
    lifecycleStatus: {
      type: "active" as const,
      activeFlags: ["running" as const],
    },
    turns: [makeTurn("turn-live", [])],
  };
  const staleSubscription = {
    ...makeThread(),
    lifecycleStatus: {
      type: "final" as const,
      result: { type: "completed" as const },
    },
    preview: "fresh subscription metadata",
    turns: [],
  };

  const [merged] = upsertThreadSubscriptionMetadataPreservingTurns(
    [existing],
    staleSubscription,
    lifecycleStatusAtRequestStart,
  );

  assert.deepEqual(merged?.lifecycleStatus, existing.lifecycleStatus);
  assert.equal(merged?.preview, "fresh subscription metadata");
  assert.deepEqual(merged?.turns, existing.turns);
});

test("subscription metadata supplies lifecycle when no notification arrived during request", () => {
  const lifecycleStatusAtRequestStart = {
    type: "final" as const,
    result: { type: "completed" as const },
  };
  const existing = {
    ...makeThread(),
    lifecycleStatus: lifecycleStatusAtRequestStart,
  };
  const activeSubscription = {
    ...makeThread(),
    lifecycleStatus: {
      type: "active" as const,
      activeFlags: ["running" as const],
    },
  };

  const [merged] = upsertThreadSubscriptionMetadataPreservingTurns(
    [existing],
    activeSubscription,
    lifecycleStatusAtRequestStart,
  );

  assert.deepEqual(merged?.lifecycleStatus, activeSubscription.lifecycleStatus);
});

test("upsertThreadMetadataPreservingTurns preserves thread stats when omitted", () => {
  const existing = {
    ...makeThread(),
    stats: { compactionCount: 2 },
    turns: [
      {
        id: "turn-1",
        items: [],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1,
      },
    ],
  } satisfies Thread;
  const next = {
    ...makeThread(),
    preview: "metadata refresh",
  };
  delete next.stats;

  const threads = upsertThreadMetadataPreservingTurns([existing], next);

  assert.equal(threads[0]?.preview, "metadata refresh");
  assert.deepEqual(threads[0]?.stats, { compactionCount: 2 });
  assert.equal(threads[0]?.turns.length, 1);
});

test("upsertThreadMetadataPreservingTurns keeps the highest compaction count", () => {
  const existing = {
    ...makeThread(),
    stats: { compactionCount: 5 },
  } satisfies Thread;
  const staleNext = {
    ...makeThread(),
    stats: { compactionCount: 3 },
  } satisfies Thread;

  const threads = upsertThreadMetadataPreservingTurns([existing], staleNext);

  assert.deepEqual(threads[0]?.stats, { compactionCount: 5 });
});

test("preserveTerminalLifecycleStatus ignores stale waiting status notifications", () => {
  const completed = {
    type: "final" as const,
    result: { type: "completed" as const },
  };
  const staleWaiting = {
    type: "waiting" as const,
    reason: "eventSubscription" as const,
  };

  assert.deepEqual(
    preserveTerminalLifecycleStatus(completed, staleWaiting),
    completed,
  );
});

test("authoritative active status notification reopens completed lifecycle", () => {
  const completed = {
    type: "final" as const,
    result: { type: "completed" as const },
  };
  const liveActive = {
    type: "active" as const,
    activeFlags: ["running" as const],
  };

  assert.deepEqual(
    mergeThreadLifecycleStatus(completed, liveActive, {
      authoritative: true,
    }),
    liveActive,
  );
});

test("status broadcast can reopen completed lifecycle for running state", () => {
  const thread = {
    ...makeThread(),
    lifecycleStatus: {
      type: "final" as const,
      result: { type: "completed" as const },
    },
    turns: [],
  };
  const liveActive = {
    type: "active" as const,
    activeFlags: ["running" as const],
  };

  const updated = updateThreadLifecycleStatusFromNotification(
    thread,
    liveActive,
  );

  assert.deepEqual(updated.lifecycleStatus, liveActive);
  assert.deepEqual(updated.turns, []);
});

test("status notification updates a non-selected local thread without synthesizing turns", () => {
  const existing = {
    ...makeThread(),
    id: "thread-background",
    lifecycleStatus: {
      type: "final" as const,
      result: { type: "completed" as const },
    },
    turns: [],
  };
  const next = {
    ...updateThreadLifecycleStatusFromNotification(existing, {
      type: "waiting" as const,
      reason: "eventSubscription" as const,
    }),
  };

  const threads = upsertThreadMetadataPreservingTurns([existing], next);

  assert.deepEqual(threads[0]?.lifecycleStatus, {
    type: "waiting",
    reason: "eventSubscription",
  });
  assert.deepEqual(threads[0]?.turns, []);
  assert.equal(
    threadStatusClass(threads[0]!.lifecycleStatus),
    "waiting-subscription",
  );
});

test("authoritative completed notification clears stale system error from non-selected row and project counts", () => {
  const root = makeSidebarThread({ id: "project-root", cwd: "/work/project" });
  const staleChild = makeSubagentThread(
    "reviewer",
    "project-root",
    "/root/reviewer",
    {
      lifecycleStatus: {
        type: "systemError" as const,
        message: "stale failure",
      },
    },
  );
  const updatedChild = updateThreadLifecycleStatusFromNotification(staleChild, {
    type: "final",
    result: { type: "completed" },
  });
  const sidebar = buildProjectAgentSidebar([root, updatedChild]);
  const project = sidebar.projects[0];
  const child = project?.tree.children[0];

  assert.deepEqual(child?.thread?.lifecycleStatus, {
    type: "final",
    result: { type: "completed" },
  });
  assert.equal(treeThreadLifecycleStatusLabelForNode(child!), "Done");
  assert.equal(project?.activeCount, 0);
  assert.equal(project?.failedCount, 0);
});

test("project aggregates count only current activity, waits, and authoritative failures", () => {
  const root = makeSidebarThread({
    id: "project-root",
    cwd: "/work/project",
    lifecycleStatus: { type: "final", result: { type: "completed" } },
  });
  const statuses: Thread["lifecycleStatus"][] = [
    { type: "final", result: { type: "completed" } },
    { type: "final", result: { type: "interrupted" } },
    { type: "final", result: { type: "shutdown" } },
    { type: "initializing" },
    { type: "active", activeFlags: [] },
    { type: "waiting", reason: "command" },
    { type: "final", result: { type: "errored", message: "failed" } },
    { type: "systemError", message: "runtime failed" },
  ];
  const children = statuses.map((lifecycleStatus, index) =>
    makeSubagentThread(
      `worker-${index}`,
      "project-root",
      `/root/worker-${index}`,
      { lifecycleStatus },
    ),
  );

  const project = buildProjectAgentSidebar([root, ...children]).projects[0];

  assert.equal(project?.activeCount, 2);
  assert.equal(project?.waitingCount, 1);
  assert.equal(project?.failedCount, 2);
});

test("explicit live activity can reopen completed lifecycle", () => {
  const completedThread = {
    ...makeThread(),
    lifecycleStatus: {
      type: "final" as const,
      result: { type: "completed" as const },
    },
  };

  assert.deepEqual(
    markThreadCommandExecutionRunning(completedThread).lifecycleStatus,
    { type: "active", activeFlags: ["running"] },
  );
});

test("authoritative lifecycle updates replace stale strong terminal lifecycle", () => {
  const shutdown = {
    type: "final" as const,
    result: { type: "shutdown" as const },
  };
  const errored = {
    type: "final" as const,
    result: { type: "errored" as const, message: "failed" },
  };

  assert.deepEqual(
    mergeThreadLifecycleStatus(
      shutdown,
      { type: "final" as const, result: { type: "completed" as const } },
      { authoritative: true },
    ),
    { type: "final", result: { type: "completed" } },
  );
  assert.deepEqual(
    mergeThreadLifecycleStatus(
      errored,
      { type: "waiting" as const, reason: "eventSubscription" as const },
      { authoritative: true },
    ),
    { type: "waiting", reason: "eventSubscription" },
  );
  assert.deepEqual(
    mergeThreadLifecycleStatus(
      shutdown,
      { type: "final" as const, result: { type: "completed" as const } },
      { authoritative: true },
    ),
    { type: "final", result: { type: "completed" } },
  );
});

test("agent tree does not show waiting after completed status is preserved", () => {
  const root = makeSidebarThread({ id: "project-root", cwd: "/work/project" });
  const completedOwner = makeSubagentThread(
    "owner",
    "project-root",
    "/root/owner",
    {
      lifecycleStatus: {
        type: "final" as const,
        result: { type: "completed" as const },
      },
    },
  );
  const staleWaiting = {
    type: "waiting" as const,
    reason: "eventSubscription" as const,
  };
  const ownerAfterStaleStatus = {
    ...completedOwner,
    lifecycleStatus: preserveTerminalLifecycleStatus(
      completedOwner.lifecycleStatus,
      staleWaiting,
    ),
  };

  const sidebar = buildProjectAgentSidebar([root, ownerAfterStaleStatus]);
  const child = sidebar.projects[0]?.tree.children[0];

  assert.deepEqual(child?.thread?.lifecycleStatus, {
    type: "final",
    result: { type: "completed" },
  });
  assert.ok(child);
  const statusClass = treeThreadLifecycleStatusClass(child);
  assert.equal(treeThreadLifecycleStatusLabel(statusClass), "Done");
  assert.notEqual(statusClass, "waiting-subscription");
});

test("mergeThreadSnapshot lets authoritative waiting reopen interrupted lifecycle", () => {
  const existing = {
    ...makeThread(),
    lifecycleStatus: { type: "final", result: { type: "interrupted" } },
  } satisfies Thread;
  const staleWaiting = {
    ...makeThread(),
    lifecycleStatus: { type: "waiting", reason: "command" },
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, staleWaiting);

  assert.deepEqual(merged.lifecycleStatus, {
    type: "waiting",
    reason: "command",
  });
});

test("mergeThreadSnapshot lets authoritative active reopen errored lifecycle", () => {
  const existing = {
    ...makeThread(),
    updatedAt: 10,
    lifecycleStatus: {
      type: "final",
      result: { type: "errored", message: "failed" },
    },
  } satisfies Thread;
  const activeSnapshot = {
    ...makeThread(),
    updatedAt: 20,
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, activeSnapshot);

  assert.deepEqual(merged.lifecycleStatus, {
    type: "active",
    activeFlags: ["running"],
  });
});

test("updateThreadItem creates a running turn when item notifications arrive first", () => {
  const thread = makeThread();

  const updated = updateThreadItem(
    thread,
    "turn-1",
    {
      type: "eventDrivenToolCall",
      id: "item-1",
      tool: "process_exit_subscribe",
      arguments: { session_id: 42 },
      status: "inProgress",
      output: null,
    },
    { startedAtMs: 2_000 },
  );

  assert.deepEqual(updated.turns, [
    {
      id: "turn-1",
      items: [
        {
          type: "eventDrivenToolCall",
          id: "item-1",
          tool: "process_exit_subscribe",
          arguments: { session_id: 42 },
          status: "inProgress",
          output: null,
          startedAtMs: 2_000,
        },
      ],
      itemsView: "full",
      status: "running",
      error: null,
      startedAt: 2,
      completedAt: null,
      durationMs: null,
    },
  ]);
});

test("builtin terminal survives late start and accepts a real late result", () => {
  const started = makeScheduleSubscribe({ id: "call", tool: "create_goal", status: "inProgress", output: null });
  let thread = updateThreadItem(makeThread(), "turn-1", started);
  const interrupted = { ...started, status: "failed" as const, output: { code: "tool-call-interrupted" } };
  thread = updateThreadItem(thread, "turn-1", interrupted);
  thread = updateThreadItem(thread, "turn-1", started);
  assert.deepEqual(thread.turns[0]?.items[0], interrupted);
  const completed = { ...started, status: "completed" as const, output: { actual: true } };
  thread = updateThreadItem(thread, "turn-1", completed);
  assert.deepEqual(thread.turns[0]?.items[0], completed);
});

test("retractThreadItems removes only provisional ids from the target turn", () => {
  const thread = makeThread();
  thread.turns = [
    {
      id: "turn-0",
      itemsView: "full",
      status: "completed",
      error: null,
      startedAt: null,
      completedAt: null,
      durationMs: null,
      items: [
        {
          type: "agentMessage",
          id: "provisional",
          text: "same id from an older committed turn",
          phase: null,
          memoryCitation: null,
        },
      ],
    },
    {
      id: "turn-1",
      itemsView: "full",
      status: "running",
      error: null,
      startedAt: null,
      completedAt: null,
      durationMs: null,
      items: [
        {
          type: "agentMessage",
          id: "committed",
          text: "keep",
          phase: null,
          memoryCitation: null,
        },
        {
          type: "agentMessage",
          id: "provisional",
          text: "discard",
          phase: null,
          memoryCitation: null,
        },
      ],
    },
  ];

  const updated = retractThreadItems(thread, "turn-1", ["provisional"]);
  assert.deepEqual(
    updated.turns[0]?.items.map((item) => item.id),
    ["provisional"],
  );
  assert.deepEqual(
    updated.turns[1]?.items.map((item) => item.id),
    ["committed"],
  );
});

test("updateThreadItem preserves successful file changes from reused provider call ids across attempts", () => {
  const first = updateThreadItem(
    makeThread(),
    "turn-1",
    {
      type: "fileChange",
      id: "provider-call-attempt-first",
      changes: [{ path: "/tmp/first.ts", kind: "modified" }],
      status: "completed",
    },
    { syntheticTurnStatus: "completed" },
  );
  const second = updateThreadItem(
    first,
    "turn-1",
    {
      type: "fileChange",
      id: "provider-call-attempt-second",
      changes: [{ path: "/tmp/second.ts", kind: "modified" }],
      status: "completed",
    },
    { syntheticTurnStatus: "completed" },
  );

  assert.deepEqual(
    second.turns[0]?.items.map((item) => item.id),
    ["provider-call-attempt-first", "provider-call-attempt-second"],
  );
});

test("command item notifications create a visible running command and complete the same item", () => {
  const started = updateThreadItem(
    makeThread(),
    "turn-1",
    makeCommandExecution({
      command: "rtk sleep 1",
      cwd: "/tmp/project",
      status: "inProgress",
      notifyOn: "output",
    }),
    { startedAtMs: 2_000 },
  );

  assert.equal(started.turns.length, 1);
  assert.equal(started.turns[0]?.status, "running");
  assert.deepEqual(
    buildConversationEntries(started).map((entry) => [
      entry.id,
      entry.kind,
      entry.toolCategory,
      entry.toolStatus,
      entry.text,
    ]),
    [["cmd-1", "tool", "command", "inProgress", "tmp/project • running"]],
  );

  const withOutput = appendCommandExecutionDelta(
    started,
    "turn-1",
    "cmd-1",
    "running\n",
  );
  assert.equal(
    (
      withOutput.turns[0]?.items[0] as Extract<
        ThreadItem,
        { type: "commandExecution" }
      >
    ).aggregatedOutput,
    "running\n",
  );

  const completed = updateThreadItem(
    withOutput,
    "turn-1",
    makeCommandExecution({
      command: "rtk sleep 1",
      cwd: "/tmp/project",
      status: "completed",
      notifyOn: "output",
      aggregatedOutput: "running\n",
      exitCode: 0,
      durationMs: 1000,
    }),
    { completedAtMs: 3_000 },
  );

  assert.equal(completed.turns.length, 1);
  assert.equal(completed.turns[0]?.items.length, 1);
  assert.deepEqual(completed.turns[0]?.items[0], {
    type: "commandExecution",
    id: "cmd-1",
    command: "rtk sleep 1",
    cwd: "/tmp/project",
    status: "completed",
    notifyOn: "output",
    aggregatedOutput: "running\n",
    exitCode: 0,
    durationMs: 1000,
    startedAtMs: 2_000,
    completedAtMs: 3_000,
  });
});

test("image generation live notifications upsert one item and keep terminal state", () => {
  const runningItem: ThreadItem = {
    type: "imageGeneration",
    id: "image-call-1",
    status: "inProgress",
    arguments: { prompt: "A safe prompt" },
    revisedPrompt: null,
    result: "",
    savedPath: null,
    imageUrl: null,
  };
  const started = updateThreadItemNotification(
    makeThread(),
    "item/started",
    "turn-1",
    runningItem,
    { startedAtMs: 1_000 },
  );
  const completed = updateThreadItemNotification(
    started,
    "item/completed",
    "turn-1",
    {
      ...runningItem,
      status: "completed",
      revisedPrompt: "A refined safe prompt",
      result: "Generated image attachment_id=image-1",
      imageUrl: "data:image/png;base64,cG5n",
    },
    { completedAtMs: 2_000 },
  );
  const afterLateBegin = updateThreadItemNotification(
    completed,
    "item/started",
    "turn-1",
    runningItem,
    { startedAtMs: 1_500 },
  );
  const afterCompatibleCoreItem = updateThreadItemNotification(
    afterLateBegin,
    "item/completed",
    "turn-1",
    {
      ...runningItem,
      status: "completed",
      arguments: null,
      result: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB",
    },
    { completedAtMs: 2_100 },
  );

  assert.equal(afterCompatibleCoreItem.turns[0]?.items.length, 1);
  assert.deepEqual(afterCompatibleCoreItem.turns[0]?.items[0], {
    ...runningItem,
    status: "completed",
    revisedPrompt: "A refined safe prompt",
    result: "Generated image attachment_id=image-1",
    imageUrl: "data:image/png;base64,cG5n",
    startedAtMs: 1_000,
    completedAtMs: 2_100,
  });
  const entries = buildConversationEntries(afterCompatibleCoreItem);
  assert.equal(entries.length, 1);
  assert.equal(entries[0]?.toolStatus, "completed");
  assert.deepEqual(entries[0]?.attachments, [
    {
      kind: "image",
      label: "Generated image",
      url: "data:image/png;base64,cG5n",
    },
  ]);
});

test("command start notifications create new active command identity for live projections", () => {
  const thread = makeThread();
  const commandStart = makeCommandExecution({
    command: "pnpm package:root-worker-prototype:mac",
    cwd: "/tmp/project",
    status: "running",
    notifyOn: "output",
  });

  const updated = updateThreadItem(
    markThreadCommandExecutionRunning(thread),
    "turn-1",
    commandStart,
    { startedAtMs: 2_000 },
  );

  assert.notEqual(updated, thread);
  assert.notEqual(updated.activeCommandItems, thread.activeCommandItems);
  assert.deepEqual(updated.activeCommandItems, [
    { ...commandStart, startedAtMs: 2_000 },
  ]);
});

test("conversation display keeps exec command item and typed notification summaries", () => {
  const commandStart = makeCommandExecution({
    command: "git rev-parse --short HEAD",
    cwd: "/repo",
    status: "inProgress",
  });
  const commandEnd = {
    ...commandStart,
    status: "completed",
    aggregatedOutput: "889b416d\n",
    exitCode: 0,
    durationMs: 12,
  } satisfies CommandExecutionItem;
  const exitNotification = makeCommandNotification();

  const started = updateThreadItem(makeThread(), "turn-1", commandStart, {
    startedAtMs: 1_000,
  });
  const completed = updateThreadItem(started, "turn-1", commandEnd, {
    completedAtMs: 2_000,
  });
  const notified = updateThreadItem(completed, "turn-1", exitNotification, {
    completedAtMs: 3_000,
  });

  const displayCells = filterConversationCellsForDisplay(
    buildConversationState(notified).cells,
  );
  const entries = displayCells.flatMap((cell) => cell.entries);

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      inputFact: entry.inputFact,
      toolCategory: entry.toolCategory,
      toolName: entry.toolName,
      toolStatus: entry.toolStatus,
      text: entry.text,
      toolDetails: entry.toolDetails,
    })),
    [
      {
        id: "cmd-1",
        kind: "tool",
        inputFact: undefined,
        toolCategory: "command",
        toolName: "git rev-parse --short HEAD",
        toolStatus: "completed",
        text: "/repo • exit 0",
        toolDetails:
          "Command\ngit rev-parse --short HEAD\n\nCwd\n/repo\n\nStatus\ncompleted\n\nNotify On\nexit\n\nDuration\n12 ms\n\nExit Code\n0",
      },
      {
        id: "cmd-1:notification:exit",
        kind: "event",
        inputFact: {
          kind: "command", title: "Command completed", detail: null,
          status: "completed", inspectItemId: "cmd-1",
        },
        toolCategory: undefined,
        toolName: undefined,
        toolStatus: undefined,
        text: "Command completed",
        toolDetails: undefined,
      },
    ],
  );
  assert.equal(entries.find(entry => entry.id === entries[1]?.inputFact?.inspectItemId)?.kind, "tool");
  assert.equal(
    JSON.stringify(
      entries.map((entry) => ({
        text: entry.text,
        toolDetails: entry.toolDetails,
      })),
    ).includes("889b416d"),
    false,
  );
});

test("command exit notification completes matching cross-turn running command item", () => {
  const commandStart = makeCommandExecution({
    command: "git rev-parse --short HEAD",
    cwd: "/repo",
    status: "inProgress",
  });
  const exitNotification = makeCommandNotification();

  const started = updateThreadItem(makeThread(), "turn-1", commandStart, {
    startedAtMs: 1_000,
  });
  const notified = updateThreadItem(started, "turn-exit", exitNotification, {
    completedAtMs: 3_000,
  });

  assert.deepEqual(notified.activeCommandItems, []);
  assert.deepEqual(notified.turns[0]?.items, [
    {
      ...commandStart,
      status: "completed",
      aggregatedOutput: "889b416d\n",
      exitCode: 0,
      startedAtMs: 1_000,
      completedAtMs: 3_000,
    },
  ]);
  assert.deepEqual(notified.turns[1]?.items, [
    {
      ...exitNotification,
      completedAtMs: 3_000,
    },
  ]);
});

test("stale active command tail does not reorder command after later messages", () => {
  const commandStart = makeCommandExecution({
    command: "git rev-parse --short HEAD",
    cwd: "/repo",
    status: "inProgress",
  });
  const exitNotification = makeCommandNotification();
  const thread = normalizeThreadSnapshot({
    ...makeThread(),
    turns: [
      makeTurn("turn-command", [commandStart]),
      makeTurn("turn-exit", [
        exitNotification,
        makeUserMessage("user-after", "next request"),
        makeAgentMessage("agent-after", "next response"),
      ]),
    ],
    activeCommandItems: [commandStart],
  });

  const entries = buildConversationEntries(thread);

  assert.deepEqual(
    entries.map((entry) => [entry.id, entry.toolStatus ?? entry.inputFact?.status]),
    [
      ["cmd-1", "completed"],
      ["cmd-1:notification:exit", "completed"],
      ["user-after", undefined],
      ["agent-after", undefined],
    ],
  );
  assert.equal(entries[1]?.kind, "event");
  assert.equal(entries[1]?.inputFact?.inspectItemId, "cmd-1");
  assert.deepEqual(thread.activeCommandItems, []);
});

test("command output delta without command start does not create a visible placeholder", () => {
  const withOutput = appendCommandExecutionDelta(
    makeThread(),
    "turn-1",
    "cmd-1",
    "running\n",
  );

  assert.deepEqual(withOutput.turns, []);
  assert.deepEqual(withOutput.activeCommandItems, undefined);
  assert.deepEqual(buildConversationEntries(withOutput), []);

  const started = updateThreadItem(
    withOutput,
    "turn-1",
    makeCommandExecution({
      command: "rtk printf running",
      cwd: "/tmp/project",
      status: "inProgress",
      notifyOn: "output",
    }),
    { startedAtMs: 2_000 },
  );

  assert.deepEqual(started.turns[0]?.items, [
    {
      type: "commandExecution",
      id: "cmd-1",
      command: "rtk printf running",
      cwd: "/tmp/project",
      status: "inProgress",
      notifyOn: "output",
      aggregatedOutput: null,
      exitCode: null,
      durationMs: null,
      startedAtMs: 2_000,
    },
  ]);

  const completed = updateThreadItem(
    started,
    "turn-1",
    makeCommandExecution({
      command: "rtk printf running",
      cwd: "/tmp/project",
      status: "completed",
      notifyOn: "output",
      aggregatedOutput: "running\n",
      exitCode: 0,
      durationMs: 1000,
    }),
    { completedAtMs: 3_000 },
  );

  assert.deepEqual(completed.turns[0]?.items, [
    {
      type: "commandExecution",
      id: "cmd-1",
      command: "rtk printf running",
      cwd: "/tmp/project",
      status: "completed",
      notifyOn: "output",
      aggregatedOutput: "running\n",
      exitCode: 0,
      durationMs: 1000,
      startedAtMs: 2_000,
      completedAtMs: 3_000,
    },
  ]);
});

test("updateThreadItem preserves started time when completion updates the same item", () => {
  const thread = updateThreadItem(
    makeThread(),
    "turn-1",
    {
      type: "eventDrivenToolCall",
      id: "item-1",
      tool: "process_exit_subscribe",
      arguments: { session_id: 42 },
      status: "inProgress",
      output: null,
    },
    { startedAtMs: 2_000 },
  );

  const updated = updateThreadItem(
    thread,
    "turn-1",
    {
      type: "eventDrivenToolCall",
      id: "item-1",
      tool: "process_exit_subscribe",
      arguments: { session_id: 42 },
      status: "completed",
      output: { subscription_id: "sub-1" },
    },
    { completedAtMs: 3_000 },
  );

  assert.deepEqual(updated.turns[0]?.items[0], {
    type: "eventDrivenToolCall",
    id: "item-1",
    tool: "process_exit_subscribe",
    arguments: { session_id: 42 },
    status: "completed",
    output: { subscription_id: "sub-1" },
    startedAtMs: 2_000,
    completedAtMs: 3_000,
  });
});

test("command wait item notifications create visible conversation entries", (t) => {
  const previousLocale = localeStore.getSnapshot().preference;
  t.after(() => localeStore.setPreference(previousLocale));
  localeStore.setPreference("en");
  const updated = updateThreadItem(
    makeThread(),
    "turn-1",
    {
      type: "commandWait",
      id: "wait-1",
      commandId: "7",
      status: "completed",
      notification: "exit",
      exitCode: 0,
      wallTimeSeconds: 0.25,
      waitTimeoutMs: 1_000,
      createdAtMs: 2_000,
    },
    { completedAtMs: 2_000 },
  );

  const entries = buildConversationEntries(updated);

  assert.deepEqual(
    entries.map((entry) => [entry.id, entry.kind, entry.text]),
    [
      [
        "wait-1",
        "event",
        "Waited for command 7: completed. Timeout: 1s. Notification: exit. Exit code: 0. Elapsed: 250ms.",
      ],
    ],
  );
  localeStore.setPreference("zh-CN");
  assert.deepEqual(
    buildConversationEntries(updated).map(entry => [entry.id, entry.kind, entry.text]),
    [["wait-1", "event", "已等待命令 7：已完成。 超时：1秒。 通知：exit。 退出码：0。 已用时间：250毫秒。"]],
  );
});

test("project root item notifications keep assistant messages visible", () => {
  const externalProjectThread = makeSidebarThread({
    id: "external-project",
    sessionId: "session-external-project",
    modelProvider: "codex_cli",
    model: null,
    cwd: "/work/project",
    source: "appServer",
    threadSource: "user",
    agentPath: "/cp_http_api",
    agentNickname: "cp_http_api",
    agentRole: "codex_cli",
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
  });
  const turnId = "turn-external-project";
  const userItem = makeUserMessage("user-1", "status?");
  const agentItem = makeAgentMessage("agent-1", "External assistant done");

  assert.deepEqual(
    getThreadItemNotificationTargetThreadIds(
      externalProjectThread.id,
      agentItem,
    ),
    [externalProjectThread.id],
  );

  const withUser = updateThreadItem(externalProjectThread, turnId, userItem, {
    completedAtMs: 2_000,
    syntheticTurnStatus: getThreadItemNotificationSyntheticTurnStatus(
      "item/completed",
      userItem,
    ),
  });
  const withAssistant = updateThreadItem(withUser, turnId, agentItem, {
    completedAtMs: 3_000,
    syntheticTurnStatus: getThreadItemNotificationSyntheticTurnStatus(
      "item/completed",
      agentItem,
    ),
  });
  const completed = updateThreadTurnLifecycle(withAssistant, {
    id: turnId,
    items: [],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 2,
    completedAt: 3,
    durationMs: 1000,
  });

  assert.equal(completed.turns.length, 1);
  assert.equal(completed.turns[0]?.status, "completed");
  assert.deepEqual(
    completed.turns[0]?.items.map((item) => item.type),
    ["userMessage", "agentMessage"],
  );

  const entries = buildConversationEntries(completed);

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      role: entry.role,
      text: entry.text,
    })),
    [
      { id: "user-1", role: "system", text: "status?" },
      { id: "agent-1", role: "agent", text: "External assistant done" },
    ],
  );
});

test("injected initialization context notifications stay out of Conversation", () => {
  const updated = updateThreadItem(
    makeThread(),
    "turn-1",
    makeInitContextItem("ctx-1"),
    {
      completedAtMs: 2_000,
      syntheticTurnStatus: getThreadItemNotificationSyntheticTurnStatus(
        "item/completed",
        makeInitContextItem("ctx-1"),
      ),
    },
  );

  const entries = buildConversationEntries(updated);
  assert.equal(updated.turns[0]?.status, "completed");

  assert.deepEqual(updated.turns[0]?.items, [
    { ...makeInitContextItem("ctx-1"), completedAtMs: 2_000 },
  ]);
  assert.deepEqual(entries, []);
});

test("injected init context notification merges with existing init snapshot", () => {
  const existing = {
    ...makeThread(),
    turns: [
      {
        id: "turn-start",
        items: [makeInitContextItem("ctx-start")],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1000,
      },
    ],
  };

  const updated = updateThreadItem(
    existing,
    "turn-notification",
    makeInitContextItem("ctx-notification"),
    {
      completedAtMs: 2_000,
      syntheticTurnStatus: getThreadItemNotificationSyntheticTurnStatus(
        "item/completed",
        makeInitContextItem("ctx-notification"),
      ),
    },
  );

  assert.equal(updated.turns.length, 1);
  assert.equal(updated.turns[0]?.status, "completed");
  assert.deepEqual(updated.turns[0]?.items, [
    { ...makeInitContextItem("ctx-notification"), completedAtMs: 2_000 },
  ]);
  assert.deepEqual(buildConversationEntries(updated), []);
});

test("mergeThreadSnapshot drops equivalent init context from later snapshots", () => {
  const existing = {
    ...makeThread(),
    turns: [
      {
        id: "turn-start",
        items: [makeInitContextItem("ctx-start")],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1000,
      },
    ],
  };
  const nextTurn = {
    id: "turn-read",
    items: [makeInitContextItem("ctx-read")],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 1,
    completedAt: 2,
    durationMs: 1000,
  };

  const merged = mergeThreadSnapshot(existing, {
    ...makeThread(),
    turns: [nextTurn],
  });

  assert.deepEqual(merged.turns, [nextTurn]);
});

test("upsertThread merges start response and started notification init context snapshots", () => {
  const startResponseTurn: Turn = {
    id: "turn-start-response",
    items: [makeInitContextItem("ctx-start-response")],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 1,
    completedAt: 2,
    durationMs: 1000,
  };
  const startedNotificationTurn: Turn = {
    id: "turn-started-notification",
    items: [makeInitContextItem("ctx-started-notification")],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 3,
    completedAt: 4,
    durationMs: 1000,
  };

  let threads = upsertThread(
    [
      {
        ...makeThread(),
        turns: [startResponseTurn],
      },
    ],
    {
      ...makeThread(),
      updatedAt: 4,
      turns: [startedNotificationTurn],
    },
  );
  threads = upsertThread(threads, {
    ...makeThread(),
    updatedAt: 5,
    turns: [],
  });

  assert.deepEqual(threads[0]?.turns, [startedNotificationTurn]);
  assert.deepEqual(buildConversationEntries(threads[0] ?? null), []);
});

test("mergeThreadSnapshot drops stale duplicate init context already in thread state", () => {
  const canonicalTurn: Turn = {
    id: "turn-canonical",
    items: [makeInitContextItem("ctx-canonical")],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 1,
    completedAt: 2,
    durationMs: 1000,
  };
  const duplicateTurn: Turn = {
    id: "turn-duplicate",
    items: [makeInitContextItem("ctx-duplicate")],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 3,
    completedAt: 4,
    durationMs: 1000,
  };
  const existing = {
    ...makeThread(),
    turns: [canonicalTurn, duplicateTurn],
  };

  const merged = mergeThreadSnapshot(existing, {
    ...makeThread(),
    turns: [],
  });

  assert.deepEqual(merged.turns, [canonicalTurn]);
  assert.deepEqual(buildConversationEntries(merged), []);
});

test("mergeThreadSnapshot keeps one completed init context after first user turn", () => {
  const initContextTurn: Turn = {
    id: "turn-init",
    items: [makeInitContextItem("ctx-start")],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 1,
    completedAt: 2,
    durationMs: 1000,
  };
  const userTurn: Turn = {
    id: "turn-user",
    items: [
      makeInitContextItem("ctx-read"),
      {
        type: "userMessage",
        id: "user-1",
        content: [{ type: "text", text: "hello" }],
      },
    ],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 3,
    completedAt: 4,
    durationMs: 1000,
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [initContextTurn],
    },
    {
      ...makeThread(),
      turns: [userTurn],
    },
  );
  assert.deepEqual(
    buildConversationEntries(merged).map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      role: entry.role,
      text: entry.text,
    })),
    [{ id: "user-1", kind: "mcpInput", role: "system", text: "hello" }],
  );
  assert.deepEqual(
    merged.turns.flatMap((turn) =>
      turn.items
        .filter((item) => item.type === "injectedContext")
        .map(() => turn.status),
    ),
    ["completed"],
  );
});

test("mergeThreadSnapshot preserves distinct non-init injected contexts", () => {
  const existingContext: ThreadItem = {
    type: "injectedContext",
    id: "ctx-existing",
    title: "Runtime Context",
    preview: "Workspace",
    sections: [{ label: "Workspace", text: "/tmp/project" }],
  };
  const nextContext: ThreadItem = {
    ...existingContext,
    id: "ctx-next",
  };
  const existing = {
    ...makeThread(),
    turns: [
      {
        id: "turn-existing",
        items: [existingContext],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1000,
      },
    ],
  };
  const nextTurn = {
    id: "turn-next",
    items: [nextContext],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 3,
    completedAt: 4,
    durationMs: 1000,
  };

  const merged = mergeThreadSnapshot(existing, {
    ...makeThread(),
    turns: [nextTurn],
  });

  assert.deepEqual(merged.turns, [existing.turns[0], nextTurn]);
});

test("updateThreadTurn preserves item timestamps when a completed turn snapshot arrives", () => {
  const thread = updateThreadItem(
    makeThread(),
    "turn-1",
    {
      type: "eventDrivenToolCall",
      id: "item-1",
      tool: "process_exit_subscribe",
      arguments: { session_id: 42 },
      status: "completed",
      output: { subscription_id: "sub-1" },
    },
    { startedAtMs: 2_000, completedAtMs: 3_000 },
  );

  const updated = updateThreadTurn(thread, {
    id: "turn-1",
    items: [
      {
        type: "eventDrivenToolCall",
        id: "item-1",
        tool: "process_exit_subscribe",
        arguments: { session_id: 42 },
        status: "completed",
        output: { subscription_id: "sub-1" },
      },
    ],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 2,
    completedAt: 4,
    durationMs: 2_000,
  });

  assert.deepEqual(updated.turns[0]?.items[0], {
    type: "eventDrivenToolCall",
    id: "item-1",
    tool: "process_exit_subscribe",
    arguments: { session_id: 42 },
    status: "completed",
    output: { subscription_id: "sub-1" },
    startedAtMs: 2_000,
    completedAtMs: 3_000,
  });
});

test("mergeThreadSnapshot hydrates restored usage fields from thread/read", () => {
  const existing = {
    ...makeThread(),
    threadUsage: undefined,
    tokenUsage: undefined,
    contextUsage: undefined,
  };
  const merged = mergeThreadSnapshot(existing, makeThread());

  assert.equal(merged.threadUsage?.tokenUsage?.total.totalTokens, 1200);
  assert.equal(merged.threadUsage?.contextUsage?.budgetUsedPercent, 12);
  assert.equal(merged.tokenUsage?.total.totalTokens, 1200);
  assert.equal(merged.contextUsage?.budgetUsedPercent, 12);
});

test("mergeThreadSnapshot preserves restored usage when a later snapshot sends null fields", () => {
  const existing = makeThread();
  const next = {
    ...makeThread(),
    tokenUsage: null,
    contextUsage: null,
    threadUsage: {
      tokenUsage: null,
      contextUsage: null,
    },
  };

  const merged = mergeThreadSnapshot(existing, next);

  assert.equal(merged.threadUsage?.tokenUsage?.total.totalTokens, 1200);
  assert.equal(merged.threadUsage?.contextUsage?.budgetUsedPercent, 12);
  assert.equal(merged.tokenUsage?.total.totalTokens, 1200);
  assert.equal(merged.contextUsage?.budgetUsedPercent, 12);
});

test("mergeThreadSnapshot preserves same-content items with different ids", () => {
  const thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "agentMessage" as const,
            id: "item-1",
            text: "same response",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "agentMessage" as const,
            id: "item-2",
            text: "same response",
            phase: null,
            memoryCitation: null,
          },
        ],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 10,
        completedAt: 12,
        durationMs: 2000,
      },
    ],
  };

  const merged = mergeThreadSnapshot(null, thread);

  assert.deepEqual(merged.turns, thread.turns);
});

test("mergeThreadSnapshot keeps same-turn continuation with compact context evidence", () => {
  const firstPrompt =
    "editor支持一下diff editor吧然后从 git panel点击变化的文件能直接跳转editor的diff view";
  const followupPrompt = "等下刚才发送的user message没显示";
  const existing = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("turn-active", [makeUserMessage("item-12", firstPrompt)]),
        status: "running" as const,
        completedAt: null,
        durationMs: null,
      },
    ],
  };
  const snapshot = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("turn-active", [
          makeUserMessage("item-12", firstPrompt),
          makeAgentMessage("item-13", "Summarizing previous context."),
          {
            type: "contextCompaction" as const,
            id: "compact-1",
          },
          makeEmptyInitContextItem("ctx-1"),
          makeUserMessage("item-16", followupPrompt),
        ]),
        status: "running" as const,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  const merged = mergeThreadSnapshot(existing, snapshot);

  assert.deepEqual(
    merged.turns.flatMap((turn) =>
      turn.items.flatMap((item) =>
        item.type === "userMessage"
          ? [
              [
                item.id,
                item.content
                  .map((content) => ("text" in content ? content.text : ""))
                  .join("\n"),
              ],
            ]
          : [],
      ),
    ),
    [["item-16", followupPrompt]],
  );
  assert.deepEqual(
    buildConversationEntries(merged)
      .filter(
        (entry) =>
          entry.kind === "mcpInput" &&
          entry.mcpInput?.source?.kind === "client",
      )
      .map((entry) => [entry.id, entry.text]),
    [["item-16", followupPrompt]],
  );
});

test("mergeThreadSnapshot preserves prefix-compatible agent messages in the same snapshot", () => {
  const thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "agentMessage" as const,
            id: "item-1",
            text: "same",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "agentMessage" as const,
            id: "item-2",
            text: "same response",
            phase: null,
            memoryCitation: null,
          },
        ],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 10,
        completedAt: 12,
        durationMs: 2000,
      },
    ],
  };

  const merged = mergeThreadSnapshot(null, thread);

  assert.deepEqual(merged.turns, thread.turns);
});

test("upsertThread normalizes the first inserted snapshot", () => {
  const thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "agentMessage" as const,
            id: "item-1",
            text: "same response",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "agentMessage" as const,
            id: "item-2",
            text: "same response",
            phase: null,
            memoryCitation: null,
          },
        ],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 10,
        completedAt: 12,
        durationMs: 2000,
      },
    ],
  };

  const threads = upsertThread([], thread);

  assert.deepEqual(threads, [
    {
      ...thread,
      threadId: thread.id,
      runtimeSessionId: thread.sessionId,
    },
  ]);
});

test("mergeThreadSnapshot preserves live-derived turns with different item ids within next snapshot", () => {
  const liveTurn = {
    id: "live-turn",
    items: [
      {
        type: "agentMessage" as const,
        id: "live-item",
        text: "same response",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "notLoaded" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
  const readTurn = {
    ...liveTurn,
    id: "read-turn",
    items: [
      {
        ...liveTurn.items[0],
        id: "read-item",
      },
    ],
    itemsView: "full" as const,
  };

  const merged = mergeThreadSnapshot(null, {
    ...makeThread(),
    turns: [liveTurn, readTurn],
  });

  assert.deepEqual(merged.turns, [liveTurn, readTurn]);
});

test("mergeThreadSnapshot preserves completed full agent turns with matching content in one snapshot", () => {
  const firstTurn = {
    id: "first-turn",
    items: [
      {
        type: "agentMessage" as const,
        id: "first-item",
        text: "same response",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
  const secondTurn = {
    ...firstTurn,
    id: "second-turn",
    items: [
      {
        ...firstTurn.items[0],
        id: "second-item",
      },
    ],
  };

  const merged = mergeThreadSnapshot(null, {
    ...makeThread(),
    turns: [firstTurn, secondTurn],
  });

  assert.deepEqual(merged.turns, [firstTurn, secondTurn]);
});

test("mergeThreadSnapshot preserves duplicate dynamic tool calls in one snapshot", () => {
  const item = {
    type: "dynamicToolCall" as const,
    id: "item-1",
    namespace: "functions",
    tool: "read",
    arguments: { path: "/tmp/file" },
    status: "completed" as const,
    contentItems: [{ text: "same output" }],
    success: true,
    durationMs: 10,
  };
  const firstTurn = {
    id: "first-turn",
    items: [item],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
  const secondTurn = {
    ...firstTurn,
    id: "second-turn",
    items: [
      {
        ...item,
        id: "item-2",
      },
    ],
  };

  const merged = mergeThreadSnapshot(null, {
    ...makeThread(),
    turns: [firstTurn, secondTurn],
  });

  assert.deepEqual(merged.turns, [firstTurn, secondTurn]);
});

test("mergeThreadSnapshot preserves restored event-driven tool calls with distinct ids", () => {
  const liveTurn = {
    id: "live-turn",
    items: [
      {
        type: "eventDrivenToolCall" as const,
        id: "live-item",
        tool: "schedule_subscribe",
        arguments: {
          label: "daily digest",
          schedule: "every_day_at 09:00 Asia/Shanghai",
        },
        status: "completed" as const,
        output: { subscription_id: "sub-live" },
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
  const readTurn = {
    ...liveTurn,
    id: "read-turn",
    items: [
      {
        ...liveTurn.items[0],
        id: "read-item",
        output: { subscription_id: "sub-read" },
      },
    ],
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [liveTurn],
    },
    {
      ...makeThread(),
      turns: [readTurn],
    },
  );

  assert.deepEqual(merged.turns, [readTurn, liveTurn]);
});

test("mergeThreadSnapshot keeps older restored reasoning before newer live tool items", () => {
  const restoredReasoning: ThreadItem = {
    type: "reasoning",
    id: "reasoning-2-09",
    summary: ["Reasoning item received."],
    content: [],
    startedAtMs: 2_000,
  };
  const livePollEvent: ThreadItem = {
    type: "builtinToolCall",
    id: "poll-event-2-19",
    tool: "poll_event",
    arguments: {},
    status: "inProgress",
    output: null,
    startedAtMs: 3_000,
  };
  const restoredTurn = {
    ...makeTurn("turn-1", [restoredReasoning]),
    status: "running" as const,
    completedAt: null,
  };
  const liveTurn = {
    ...makeTurn("turn-1", [livePollEvent]),
    status: "running" as const,
    completedAt: null,
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [restoredTurn],
    },
    {
      ...makeThread(),
      turns: [liveTurn],
    },
  );

  assert.deepEqual(
    merged.turns[0]?.items.map((item) => item.id),
    ["reasoning-2-09", "poll-event-2-19"],
  );
});

test("upsertThread accepts source-proven compact snapshots", () => {
  const thread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("turn-old", [
          makeUserMessage("old-user", "old request"),
          makeAgentMessage("old-agent", "old answer"),
        ]),
        makeTurn("turn-compact", [
          makeCompactItem("compact-1"),
          makeCompactionInitContextItem("ctx-1"),
          makeAgentMessage("after-compact", "continued"),
        ]),
      ],
    }),
  )[0]!;

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "ctx-1", "after-compact"],
  );
  assert.deepEqual(
    buildConversationState(thread).cells.map((cell) => cell.id),
    ["compact-1", "ctx-1", "after-compact"],
  );
});

test("committed compact pruning preserves one canonical initialization tools item", () => {
  const tools = makeInitializationToolsItem(
    "tools-1",
    '[{"type":"function","name":"exec"}]',
  );
  const pruned = pruneThreadToLatestCommittedCompaction({
    ...makeThread(),
    turns: [
      makeTurn("initialization", [tools, makeInitContextItem("ordinary-old")]),
      makeTurn("compact-1-turn", [makeCompactItem("compact-1")]),
      makeTurn("duplicate", [
        makeInitializationToolsItem("tools-duplicate", "wrong duplicate"),
      ]),
      makeTurn("compact-2-turn", [
        makeCompactItem("compact-2"),
        makeInitContextItem("ctx-2"),
      ]),
    ],
  });
  const twice = pruneThreadToLatestCommittedCompaction(pruned);

  assert.equal(twice.turns[0]?.id, "compact-2-turn");
  assert.deepEqual(
    twice.turns[0]?.items.map((item) => item.id),
    ["compact-2", "ctx-2", "tools-1"],
  );
  assert.equal(
    twice.turns
      .flatMap((turn) => turn.items)
      .filter(
        (item) =>
          item.type === "injectedContext" &&
          item.kind === "initializationTools",
      ).length,
    1,
  );
  assert.equal(
    twice.turns
      .flatMap((turn) => turn.items)
      .some((item) => item.id === "ordinary-old"),
    false,
  );
});

test("compact pruning accepts a following recovery context as commit proof", () => {
  const tools = makeInitializationToolsItem(
    "tools-live-recovery",
    '[{"type":"function","name":"exec"}]',
  );
  const pruned = pruneThreadToLatestCommittedCompaction({
    ...makeThread(),
    turns: [
      makeTurn("initialization", [
        tools,
        makeAgentMessage("old-message", "old history"),
      ]),
      makeTurn("compact-turn", [
        {
          ...makeCompactItem("compact-live-recovery"),
          startedAtMs: 2_000,
        },
        makeAgentMessage(
          "compact-live-recovery:summary",
          "Compacted summary",
        ),
        makeInitContextItem("ctx-live-recovery"),
        makeAgentMessage("after-live-recovery", "continued"),
      ]),
    ],
  });

  assert.deepEqual(
    pruned.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    [
      "compact-live-recovery",
      "compact-live-recovery:summary",
      "ctx-live-recovery",
      "tools-live-recovery",
      "after-live-recovery",
    ],
  );
});

test("upsertThread preserves active subscriptions from source-proven compact snapshots", () => {
  const scheduleMonitor = makeScheduleSubscribe();
  const thread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction(
      normalizeThreadSnapshot({
        ...makeThread(),
        turns: [
          makeTurn("turn-old", [
            makeUserMessage("old-user", "old request"),
            makeAgentMessage("old-agent", "old answer"),
          ]),
          makeTurn("active-subscriptions", [scheduleMonitor]),
          makeTurn("turn-compact", [
            makeCompactItem("compact-1"),
            makeInitContextItem("ctx-1"),
            makeAgentMessage("after-compact", "continued"),
          ]),
        ],
      }),
    ),
  )[0]!;
  const analysis = buildThreadAnalysis(thread, 0);

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "ctx-1", "after-compact"],
  );
  assert.deepEqual(
    thread.activeSubscriptionItems?.map((item) => item.id),
    ["active-subscription:sub-schedule"],
  );
  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "schedule")
      ?.monitors,
    [
      {
        id: "active-subscription:sub-schedule",
        subscriptionId: "sub-schedule",
        kind: "schedule",
        label: "daily digest",
        detail: "every_interval 6h",
        status: "Listening",
        statusLabel: "Listening",
        eventCount: 0,
        latestEvent: null,
      },
    ],
  );
});

test("upsertThread preserves active commands in source-proven compact snapshots", () => {
  const command = makeCommandExecution({
    id: "exec-1",
    command: "cargo test",
    cwd: "/tmp",
    processId: "process-1",
    source: "agent",
    status: "inProgress",
  });
  const thread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction(
      normalizeThreadSnapshot({
        ...makeThread(),
        turns: [
          makeTurn("turn-old", [
            makeUserMessage("old-user", "old request"),
            makeAgentMessage("old-agent", "old answer"),
          ]),
          makeTurn("active-commands", [command]),
          makeTurn("turn-compact", [
            makeCompactItem("compact-1"),
            makeInitContextItem("ctx-1"),
            makeAgentMessage("after-compact", "continued"),
          ]),
        ],
      }),
    ),
  )[0]!;

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "ctx-1", "after-compact"],
  );
  assert.deepEqual(thread.activeCommandItems, [command]);
});

test("upsertThread does not revive pre-compact subscriptions after compact cleanup", () => {
  const scheduleMonitor = makeScheduleSubscribe();
  const scheduleCleanup = makeScheduleUnsubscribe();
  const thread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("active-subscriptions", [scheduleMonitor]),
        makeTurn("turn-compact", [
          makeCompactItem("compact-1"),
          makeInitContextItem("ctx-1"),
          makeAgentMessage("after-compact", "continued"),
        ]),
        makeTurn("active-subscriptions", [scheduleCleanup]),
      ],
    }),
  )[0]!;
  const analysis = buildThreadAnalysis(thread, 0);

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "ctx-1", "after-compact"],
  );
  assert.deepEqual(
    thread.activeSubscriptionItems?.map((item) => item.id),
    ["active-subscription:sub-schedule:inactive"],
  );
  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "schedule")
      ?.monitors,
    [],
  );
});

test("upsertThread does not revive pre-compact subscriptions after empty compact snapshot", () => {
  const scheduleMonitor = makeScheduleSubscribe();
  const thread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("active-subscriptions", [scheduleMonitor]),
        makeTurn("turn-compact", [
          makeCompactItem("compact-1"),
          makeInitContextItem("ctx-1"),
          makeAgentMessage("after-compact", "continued"),
        ]),
        makeTurn("active-subscriptions", []),
      ],
    }),
  )[0]!;
  const analysis = buildThreadAnalysis(thread, 0);

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "ctx-1", "after-compact"],
  );
  assert.deepEqual(thread.activeSubscriptionItems, []);
  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "schedule")
      ?.monitors,
    [],
  );
});

test("upsertThread normalizes source-proven compact snapshots at the marker", () => {
  const thread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("turn-compact", [
          makeAgentMessage("compact-summary", "summarizing old context"),
          makeCompactItem("compact-1"),
          makeCompactionInitContextItem("ctx-1"),
          makeAgentMessage("after-compact", "continued"),
        ]),
      ],
    }),
  )[0]!;

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "ctx-1", "after-compact"],
  );
  assert.deepEqual(
    buildConversationState(thread).cells.map((cell) => cell.id),
    ["compact-1", "ctx-1", "after-compact"],
  );
});

test("upsertThread normalizes display pairs in source-proven compact snapshots", () => {
  const thread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("turn-compact", [
          makeAgentMessage("old-agent", "old ordinary assistant output"),
          makeCompactItem("compact-1"),
          makeInitContextItem("ctx-1"),
          makeAgentMessage("after-compact", "continued"),
          makeAgentMessage("compact-1:summary", "summarizing old context"),
        ]),
      ],
    }),
  )[0]!;

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary", "ctx-1", "after-compact"],
  );
  assert.equal(
    thread.turns[0]?.items[0]?.type === "contextCompaction"
      ? (thread.turns[0].items[0].summary ?? null)
      : null,
    null,
  );
  assert.equal(
    thread.turns[0]?.items[1]?.type === "agentMessage"
      ? thread.turns[0].items[1].text
      : null,
    "summarizing old context",
  );
});

test("mergeThreadSnapshot accepts source-proven same-turn compact history", () => {
  const merged = mergeThreadSnapshot(
    null,
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("turn-compact", [
          makeUserMessage("user-compact", "trigger compact"),
          makeCompactItem("compact-1"),
          makeCompactionInitContextItem("ctx-1"),
          makeAgentMessage("assistant-after-compact", "visible after compact"),
          makeCommandExecution({
            id: "cmd-after-compact",
            command: "git status --short",
            status: "completed",
            exitCode: 0,
            durationMs: 12,
          }),
          makeCommandNotification({
            id: "cmd-after-compact:notification:exit",
            commandItemId: "cmd-after-compact",
            createdAtMs: 13_000,
          }),
        ]),
        makeTurn("turn-followup", [
          makeUserMessage("user-followup", "new turn also works"),
        ]),
      ],
      stats: { compactionCount: 1 },
    }),
  );
  const conversation = buildConversationState(merged);

  assert.deepEqual(
    merged.turns.map((turn) => [turn.id, turn.items.map((item) => item.id)]),
    [
      [
        "turn-compact",
        [
          "compact-1",
          "ctx-1",
          "assistant-after-compact",
          "cmd-after-compact",
          "cmd-after-compact:notification:exit",
        ],
      ],
      ["turn-followup", ["user-followup"]],
    ],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["ctx-1", "context"],
      ["assistant-after-compact", "message"],
      ["cmd-after-compact", "tool"],
      ["cmd-after-compact:notification:exit", "event"],
      ["user-followup", "mcpInput"],
    ],
  );
  assert.deepEqual(conversation.entries.find(entry => entry.id === "cmd-after-compact:notification:exit")?.inputFact, {
    kind: "command", title: "Command completed", detail: null,
    status: "completed", inspectItemId: "cmd-after-compact",
  });
});

test("mergeThreadSnapshot keeps generic distinct compact markers without source evidence", () => {
  const firstTurn = {
    id: "first-turn",
    items: [
      {
        type: "contextCompaction" as const,
        id: "first-item",
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
  const secondTurn = {
    ...firstTurn,
    id: "second-turn",
    items: [
      {
        ...firstTurn.items[0],
        id: "second-item",
      },
    ],
  };

  const merged = mergeThreadSnapshot(null, {
    ...makeThread(),
    turns: [firstTurn, secondTurn],
  });

  assert.deepEqual(merged.turns, [firstTurn, secondTurn]);
});

test("mergeThreadSnapshot deduplicates the same compact id into the latest turn", () => {
  const merged = mergeThreadSnapshot(null, {
    ...makeThread(),
    turns: [
      makeTurn("persisted-compact", [
        makeCompactItem("compact-1"),
        makeAgentMessage("compact-1:summary", "persisted summary"),
      ]),
      makeTurn("live-compact", [
        makeCompactItem("compact-1"),
        makeInitContextItem("ctx-1"),
        makeAgentMessage("live-after", "live suffix"),
      ]),
    ],
  });

  assert.deepEqual(
    merged.turns.map((turn) => [turn.id, turn.items.map((item) => item.id)]),
    [
      [
        "live-compact",
        ["compact-1", "compact-1:summary", "ctx-1", "live-after"],
      ],
    ],
  );
});

test("mergeThreadSnapshot keeps the complete summary when the latest duplicate is partial", () => {
  const persistedSummary = {
    ...makeAgentMessage(
      "compact-1:summary",
      "complete persisted compact summary",
    ),
    completedAtMs: 2_000,
  };
  const liveSummary = {
    ...makeAgentMessage("compact-1:summary", "complete persisted"),
    startedAtMs: 3_000,
  };
  const merged = mergeThreadSnapshot(null, {
    ...makeThread(),
    turns: [
      makeTurn("persisted-compact", [
        makeCompactItem("compact-1"),
        persistedSummary,
      ]),
      makeTurn("live-compact", [
        makeCompactItem("compact-1"),
        liveSummary,
        makeInitContextItem("ctx-1"),
        makeAgentMessage("live-after", "live suffix"),
      ]),
    ],
  });

  assert.deepEqual(
    merged.turns.map((turn) => [
      turn.id,
      turn.items.map((item) => [
        item.id,
        item.type === "agentMessage" ? item.text : null,
      ]),
    ]),
    [
      [
        "live-compact",
        [
          ["compact-1", null],
          ["compact-1:summary", "complete persisted compact summary"],
          ["ctx-1", null],
          ["live-after", "live suffix"],
        ],
      ],
    ],
  );
  assert.deepEqual(merged.turns[0]?.items[1], {
    ...liveSummary,
    text: "complete persisted compact summary",
    startedAtMs: 3_000,
    completedAtMs: 2_000,
  });
});

test("mergeThreadSnapshot lets the latest summary correct or extend prior text", () => {
  for (const [existingText, incomingText, expectedText] of [
    ["long but wrong wording", "corrected summary", "corrected summary"],
    ["partial summary", "partial summary extended", "partial summary extended"],
  ]) {
    const merged = mergeThreadSnapshot(null, {
      ...makeThread(),
      turns: [
        makeTurn("persisted-compact", [
          makeCompactItem("compact-1"),
          makeAgentMessage("compact-1:summary", existingText),
        ]),
        makeTurn("live-compact", [
          makeCompactItem("compact-1"),
          makeAgentMessage("compact-1:summary", incomingText),
        ]),
      ],
    });

    assert.deepEqual(
      merged.turns.flatMap((turn) =>
        turn.items.map((item) => [
          item.id,
          item.type === "agentMessage" ? item.text : null,
        ]),
      ),
      [
        ["compact-1", null],
        ["compact-1:summary", expectedText],
      ],
    );
  }
});

test("normalizeThreadSnapshot resolves legacy and typed summaries by authority and prefix", () => {
  for (const [markerText, typedText, expectedText] of [
    ["long but wrong wording", "corrected summary", "corrected summary"],
    ["complete summary", "complete", "complete summary"],
    ["partial summary", "partial summary extended", "partial summary extended"],
  ]) {
    const normalized = normalizeThreadSnapshot({
      ...makeThread(),
      turns: [
        makeTurn("compact-turn", [
          makeCompactItem("compact-1", markerText),
          makeAgentMessage("compact-1:summary", typedText),
        ]),
      ],
    });

    assert.deepEqual(
      normalized.turns[0]?.items.map((item) => [
        item.id,
        item.type === "agentMessage" ? item.text : null,
      ]),
      [
        ["compact-1", null],
        ["compact-1:summary", expectedText],
      ],
    );
  }
});

test("generic same-turn compact normalization preserves distinct boundaries", () => {
  const normalized = normalizeThreadSnapshot({
    ...makeThread(),
    turns: [
      makeTurn("compact-turn", [
        makeAgentMessage("old-agent", "old"),
        makeCompactItem("compact-1"),
        makeAgentMessage("between-compacts", "between"),
        makeAgentMessage("compact-1:summary", "first summary"),
        makeCompactItem("compact-2", "second summary"),
        makeAgentMessage("after-compact", "after"),
      ]),
    ],
  });

  assert.deepEqual(
    normalized.turns[0]?.items.map((item) => [
      item.id,
      item.type === "agentMessage" ? item.text : null,
    ]),
    [
      ["old-agent", "old"],
      ["compact-1", null],
      ["compact-1:summary", "first summary"],
      ["between-compacts", "between"],
      ["compact-2", null],
      ["compact-2:summary", "second summary"],
      ["after-compact", "after"],
    ],
  );
});

test("updateThreadItem projects compact markers without inferring committed stats", () => {
  const thread = updateThreadItem(
    {
      ...makeThread(),
      stats: { compactionCount: 2 },
      turns: [
        makeTurn("turn-old", [
          makeUserMessage("old-user", "old request"),
          makeAgentMessage("old-agent", "old answer"),
        ]),
        makeTurn("turn-compact", [
          makeAgentMessage("pre-compact-agent", "ordinary pre-compact output"),
          makeAgentMessage("compact-summary", "summarizing old context"),
        ]),
      ],
    },
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    [
      "old-user",
      "old-agent",
      "pre-compact-agent",
      "compact-summary",
      "compact-1",
    ],
  );
  assert.deepEqual(
    buildConversationState(thread).cells.map((cell) => cell.id),
    ["compact-1"],
  );
  assert.deepEqual(thread.stats, { compactionCount: 2 });
});

test("compact lifecycle preserves authoritative history and projects one stable boundary", () => {
  const original = {
    ...makeThread(),
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
    turns: [
      makeTurn("turn-old", [
        makeUserMessage("old-user", "old request"),
        makeAgentMessage("old-agent", "old answer"),
      ]),
      makeTurn("turn-compact", []),
    ],
  } satisfies Thread;

  const started = updateThreadItem(
    original,
    "turn-compact",
    makeCompactItem("compact-1"),
  );
  assert.deepEqual(
    started.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-user", "old-agent", "compact-1"],
  );
  assert.deepEqual(
    buildConversationState(started).cells.map((cell) => cell.id),
    ["compact-1"],
  );

  const summaryStarted = updateThreadItem(
    started,
    "turn-compact",
    makeAgentMessage("compact-1:summary", ""),
  );
  const streamed = appendAgentDelta(
    summaryStarted,
    "turn-compact",
    "compact-1:summary",
    "streamed summary",
  );
  assert.deepEqual(
    buildConversationState(streamed).cells.map((cell) => cell.id),
    ["compact-1", "compact-1:summary"],
  );

  const completed = updateThreadItem(
    updateThreadItem(
      streamed,
      "turn-compact",
      makeAgentMessage("compact-1:summary", "streamed summary"),
    ),
    "turn-compact",
    makeCompactItem("compact-1", "streamed summary"),
  );
  assert.deepEqual(
    buildConversationState(completed).cells.map((cell) => cell.id),
    ["compact-1", "compact-1:summary"],
  );
  assert.equal(
    buildConversationState(completed).cells[1]?.entries[0]?.text,
    "streamed summary",
  );

  const retracted = retractThreadItems(completed, "turn-compact", [
    "compact-1",
    "compact-1:summary",
  ]);
  assert.deepEqual(
    buildConversationState(retracted).cells.map((cell) => cell.id),
    ["old-user", "old-agent"],
  );
});

test("committed compact pruning removes primary history before the latest boundary", () => {
  const provisional = updateThreadItem(
    {
      ...makeThread(),
      turns: [
        makeTurn("turn-old", [
          makeUserMessage("old-user", "old request"),
          makeAgentMessage("old-agent", "old answer"),
        ]),
        makeTurn("turn-compact", [
          makeUserMessage("compact-user", "compact now"),
          makeAgentMessage("pre-compact", "before boundary"),
        ]),
      ],
    },
    "turn-compact",
    makeCompactItem("compact-1", "summary"),
  );

  assert.deepEqual(
    provisional.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    [
      "old-user",
      "old-agent",
      "compact-user",
      "pre-compact",
      "compact-1",
      "compact-1:summary",
    ],
  );

  const committed = pruneThreadToLatestCommittedCompaction(provisional);
  assert.deepEqual(
    committed.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary"],
  );
  assert.deepEqual(
    provisional.activeCommandItems,
    committed.activeCommandItems,
  );
});

test("typed compact notifications preserve durable history until item completion", () => {
  const original = {
    ...makeThread(),
    turns: [
      makeTurn("turn-old", [
        makeUserMessage("old-user", "old request"),
        makeAgentMessage("old-agent", "old answer"),
      ]),
      makeTurn("turn-compact", []),
    ],
  } satisfies Thread;
  const started = updateThreadItemNotification(
    original,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-1"),
    { startedAtMs: 1_000 },
  );
  assert.equal(started.stats?.compactionCount ?? 0, 0);
  assert.deepEqual(
    started.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-user", "old-agent", "compact-1", "compact-1:summary"],
  );
  assert.deepEqual(
    buildConversationState(started).cells.map((cell) => cell.id),
    ["compact-1", "compact-1:summary"],
  );
  assert.deepEqual(
    buildConversationState(started).entries.map((entry) => entry.id),
    ["compact-1", "compact-1:summary"],
  );

  const retracted = retractThreadItems(started, "turn-compact", ["compact-1"]);
  assert.deepEqual(
    retracted.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-user", "old-agent"],
  );

  const completed = updateThreadItemNotification(
    started,
    "item/completed",
    "turn-compact",
    makeCompactItem("compact-1", "summary"),
    { completedAtMs: 2_000 },
  );
  assert.deepEqual(
    completed.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary"],
  );
  assert.equal(completed.stats?.compactionCount, 1);
});

test("typed provisional compact summary streams before the first marker commits", () => {
  const original = {
    ...makeThread(),
    turns: [
      makeTurn("turn-old", [
        makeUserMessage("old-user", "old request"),
        makeAgentMessage("old-agent", "old answer"),
      ]),
      makeTurn("turn-compact", []),
    ],
  } satisfies Thread;
  const markerStarted = updateThreadItemNotification(
    original,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-1"),
    { startedAtMs: 1_000 },
  );
  assert.deepEqual(
    buildConversationState(markerStarted).cells.map((cell) => cell.id),
    ["compact-1", "compact-1:summary"],
  );
  const markerWithContinuation = updateThreadItem(
    markerStarted,
    "turn-tool",
    {
      type: "injectedContext",
      id: "compact-context",
      kind: "compactionBoundary",
      injectionReason: "compaction",
      title: "Compact Context",
      preview: "Compaction tools",
      sections: [{ label: "Tools", text: "[]" }],
    },
  );
  const markerWithTool = updateThreadItemNotification(
    markerWithContinuation,
    "item/started",
    "turn-tool",
    makeCommandExecution({ id: "compact-tool" }),
    { startedAtMs: 1_000.5 },
  );
  assert.deepEqual(
    buildConversationState(markerWithTool).cells.map((cell) => cell.id),
    [
      "compact-1",
      "compact-1:summary",
      "compact-context",
      "compact-tool",
    ],
  );
  const markerWithUntimedLateOld = updateThreadItem(
    markerWithTool,
    "turn-compact",
    makeAgentMessage("untimed-late-old", "untimed late old output"),
  );
  const summaryStarted = updateThreadItemNotification(
    markerWithUntimedLateOld,
    "item/started",
    "turn-compact",
    makeAgentMessage("compact-1:summary", ""),
    { startedAtMs: 1_001 },
  );
  assert.deepEqual(
    buildConversationState(summaryStarted).cells.map((cell) => cell.id),
    [
      "compact-1",
      "compact-1:summary",
      "compact-context",
      "compact-tool",
    ],
  );
  assert.deepEqual(
    buildConversationState(summaryStarted).entries.map((entry) => entry.id),
    [
      "compact-1",
      "compact-1:summary",
      "compact-context",
      "compact-tool",
    ],
  );
  const firstDelta = appendAgentDelta(
    summaryStarted,
    "turn-compact",
    "compact-1:summary",
    "streamed ",
  );
  assert.deepEqual(
    buildConversationState(firstDelta).cells.map((cell) => cell.id),
    [
      "compact-1",
      "compact-1:summary",
      "compact-context",
      "compact-tool",
    ],
  );
  assert.equal(
    buildConversationState(firstDelta).entries[1]?.text,
    "streamed ",
  );
  assert.equal(
    buildConversationState(firstDelta).entries.some(
      (entry) => entry.id === "untimed-late-old",
    ),
    false,
  );
  const withLateOldItem = updateThreadItemNotification(
    firstDelta,
    "item/completed",
    "turn-compact",
    makeAgentMessage("late-old-agent", "late old output"),
    { completedAtMs: 900 },
  );
  assert.deepEqual(
    buildConversationState(withLateOldItem).entries.map((entry) => entry.id),
    [
      "compact-1",
      "compact-1:summary",
      "compact-context",
      "compact-tool",
    ],
  );
  const secondDelta = appendAgentDelta(
    withLateOldItem,
    "turn-compact",
    "compact-1:summary",
    "summary",
  );

  assert.deepEqual(
    buildConversationState(secondDelta).cells.map((cell) => cell.id),
    [
      "compact-1",
      "compact-1:summary",
      "compact-context",
      "compact-tool",
    ],
  );
  assert.deepEqual(
    buildConversationState(secondDelta).entries.map((entry) => entry.id),
    [
      "compact-1",
      "compact-1:summary",
      "compact-context",
      "compact-tool",
    ],
  );
  assert.equal(
    buildConversationState(secondDelta).cells[1]?.entries[0]?.text,
    "streamed summary",
  );

  const summaryCompleted = updateThreadItemNotification(
    secondDelta,
    "item/completed",
    "turn-compact",
    makeAgentMessage("compact-1:summary", "streamed summary"),
    { completedAtMs: 1_002 },
  );
  const markerCompleted = updateThreadItemNotification(
    summaryCompleted,
    "item/completed",
    "turn-compact",
    makeCompactItem("compact-1", "streamed summary"),
    { completedAtMs: 1_003 },
  );

  assert.deepEqual(
    buildConversationState(markerCompleted).cells.map((cell) => cell.id),
    [
      "compact-1",
      "compact-1:summary",
      "compact-context",
      "compact-tool",
    ],
  );
  assert.equal(
    buildConversationState(markerCompleted).cells[1]?.entries[0]?.text,
    "streamed summary",
  );

  const withPostCompactContext = updateThreadItem(
    markerCompleted,
    "turn-compact",
    makeCompactionInitContextItem("post-compact-context"),
  );
  const withPostCompactMessage = updateThreadItem(
    withPostCompactContext,
    "turn-compact",
    makeAgentMessage("post-compact-agent", "continued"),
  );
  assert.deepEqual(
    buildConversationState(withPostCompactMessage).cells.map(
      (cell) => cell.id,
    ),
    [
      "compact-1",
      "compact-1:summary",
      "post-compact-context",
      "post-compact-agent",
      "compact-context",
      "compact-tool",
    ],
  );
  assert.deepEqual(
    buildConversationState(withPostCompactMessage).entries.map(
      (entry) => entry.id,
    ),
    [
      "compact-1",
      "compact-1:summary",
      "post-compact-context",
      "post-compact-agent",
      "compact-context",
      "compact-tool",
    ],
  );
});

test("typed compact start repairs a snapshot marker without duplicating its placeholder", () => {
  const snapshot = {
    ...makeThread(),
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
    turns: [
      makeTurn("turn-compact", [
        { ...makeCompactItem("compact-1"), startedAtMs: 1_000 },
      ]),
    ],
  } satisfies Thread;
  const repaired = updateThreadItemNotification(
    snapshot,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-1"),
    { startedAtMs: 1_000 },
  );
  assert.deepEqual(
    repaired.turns[0]?.items.map((item) => item.id),
    ["compact-1", "compact-1:summary"],
  );

  const duplicate = updateThreadItemNotification(
    repaired,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-1"),
    { startedAtMs: 1_000 },
  );
  assert.equal(duplicate, repaired);

  const withContinuation = updateThreadItem(
    duplicate,
    "turn-tool",
    {
      type: "injectedContext",
      id: "compact-context",
      kind: "compactionBoundary",
      injectionReason: "compaction",
      title: "Compact Context",
      preview: "Compaction tools",
      sections: [{ label: "Tools", text: "[]" }],
    },
  );
  const withTool = updateThreadItemNotification(
    withContinuation,
    "item/started",
    "turn-tool",
    makeCommandExecution({ id: "compact-tool" }),
    { startedAtMs: 1_001 },
  );
  assert.deepEqual(
    buildConversationState(withTool).cells.map((cell) => cell.id),
    [
      "compact-1",
      "compact-1:summary",
      "compact-context",
      "compact-tool",
    ],
  );
});

test("later provisional compact immediately replaces committed primary and retract restores it", () => {
  const committed = {
    ...makeThread(),
    turns: [
      makeTurn("turn-compact", [
        { ...makeCompactItem("compact-a"), completedAtMs: 1_000 },
        makeAgentMessage("compact-a:summary", "summary a"),
        makeCompactionInitContextItem("context-a"),
        makeAgentMessage("agent-a", "output a"),
      ]),
    ],
  } satisfies Thread;
  const started = updateThreadItemNotification(
    committed,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-b"),
    { startedAtMs: 2_000 },
  );
  assert.deepEqual(
    buildConversationState(started).cells.map((cell) => cell.id),
    ["compact-b", "compact-b:summary"],
  );
  assert.deepEqual(
    buildConversationState(started).entries.map((entry) => entry.id),
    ["compact-b", "compact-b:summary"],
  );
  const summaryStarted = updateThreadItemNotification(
    started,
    "item/started",
    "turn-compact",
    makeAgentMessage("compact-b:summary", ""),
    { startedAtMs: 2_001 },
  );
  const streamed = appendAgentDelta(
    appendAgentDelta(
      summaryStarted,
      "turn-compact",
      "compact-b:summary",
      "summary ",
    ),
    "turn-compact",
    "compact-b:summary",
    "b",
  );

  const streamedConversation = buildConversationState(streamed);
  assert.deepEqual(
    streamedConversation.cells.map((cell) => cell.id),
    ["compact-b", "compact-b:summary"],
  );
  assert.deepEqual(
    streamedConversation.entries.map((entry) => entry.id),
    ["compact-b", "compact-b:summary"],
  );
  assert.equal(
    streamedConversation.entries.at(-1)?.text,
    "summary b",
  );

  const retracted = retractThreadItems(streamed, "turn-compact", [
    "compact-b",
    "compact-b:summary",
  ]);
  assert.deepEqual(
    buildConversationState(retracted).cells.map((cell) => cell.id),
    [
      "compact-a",
      "compact-a:summary",
      "context-a",
      "agent-a",
    ],
  );
  assert.deepEqual(
    buildConversationState(retracted).entries.map((entry) => entry.id),
    [
      "compact-a",
      "compact-a:summary",
      "context-a",
      "agent-a",
    ],
  );
});

test("latest provisional compact hides an older provisional summary until rollback", () => {
  const original = {
    ...makeThread(),
    turns: [makeTurn("turn-compact", [])],
  } satisfies Thread;
  const firstStarted = updateThreadItemNotification(
    original,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-a"),
    { startedAtMs: 1_000 },
  );
  const secondStarted = updateThreadItemNotification(
    firstStarted,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-b"),
    { startedAtMs: 2_000 },
  );
  const secondSummaryStarted = updateThreadItemNotification(
    secondStarted,
    "item/started",
    "turn-compact",
    makeAgentMessage("compact-b:summary", ""),
    { startedAtMs: 2_001 },
  );
  const secondStreamed = appendAgentDelta(
    secondSummaryStarted,
    "turn-compact",
    "compact-b:summary",
    "summary b",
  );
  const withContinuation = updateThreadItem(
    secondStreamed,
    "turn-compact",
    makeCompactionInitContextItem("context-b"),
  );
  const withLateFirstSummary = updateThreadItem(
    withContinuation,
    "turn-compact",
    makeAgentMessage("compact-a:summary", "late summary a"),
  );

  assert.deepEqual(
    buildConversationState(withLateFirstSummary).cells.map((cell) => cell.id),
    [
      "compact-b",
      "compact-b:summary",
      "context-b",
    ],
  );
  assert.deepEqual(
    buildConversationState(withLateFirstSummary).entries.map(
      (entry) => entry.id,
    ),
    [
      "compact-b",
      "compact-b:summary",
      "context-b",
    ],
  );

  const rolledBack = retractThreadItems(
    withLateFirstSummary,
    "turn-compact",
    ["compact-b", "compact-b:summary", "context-b"],
  );
  assert.deepEqual(
    buildConversationState(rolledBack).cells.map((cell) => cell.id),
    ["compact-a", "compact-a:summary"],
  );
});

test("retracted provisional compact retries count only the committed attempt", () => {
  const original = {
    ...makeThread(),
    stats: { compactionCount: 4 },
    turns: [makeTurn("turn-compact", [])],
  } satisfies Thread;
  const firstStarted = updateThreadItemNotification(
    original,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-failed"),
    { startedAtMs: 1_000 },
  );
  const retracted = retractThreadItems(firstStarted, "turn-compact", [
    "compact-failed",
  ]);
  const retryStarted = updateThreadItemNotification(
    retracted,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-committed"),
    { startedAtMs: 2_000 },
  );
  const completed = updateThreadItemNotification(
    retryStarted,
    "item/completed",
    "turn-compact",
    makeCompactItem("compact-committed", "summary"),
    { completedAtMs: 3_000 },
  );
  const duplicateCompleted = updateThreadItemNotification(
    completed,
    "item/completed",
    "turn-compact",
    makeCompactItem("compact-committed", "summary"),
    { completedAtMs: 3_000 },
  );

  assert.equal(firstStarted.stats?.compactionCount, 4);
  assert.equal(retracted.stats?.compactionCount, 4);
  assert.equal(retryStarted.stats?.compactionCount, 4);
  assert.equal(completed.stats?.compactionCount, 5);
  assert.equal(duplicateCompleted.stats?.compactionCount, 5);
});

test("stale compact completion cannot replace a newer committed boundary", () => {
  const original = {
    ...makeThread(),
    turns: [makeTurn("turn-a", []), makeTurn("turn-b", [])],
  } satisfies Thread;
  const startedA = updateThreadItemNotification(
    original,
    "item/started",
    "turn-a",
    makeCompactItem("compact-a"),
    { startedAtMs: 500 },
  );
  const completedA = updateThreadItemNotification(
    startedA,
    "item/completed",
    "turn-a",
    makeCompactItem("compact-a", "summary a"),
    { completedAtMs: 1_000 },
  );
  const startedB = updateThreadItemNotification(
    completedA,
    "item/started",
    "turn-b",
    makeCompactItem("compact-b"),
    { startedAtMs: 1_500 },
  );
  const completedB = updateThreadItemNotification(
    startedB,
    "item/completed",
    "turn-b",
    makeCompactItem("compact-b", "summary b"),
    { completedAtMs: 2_000 },
  );
  const withSuffix = updateThreadItem(
    completedB,
    "turn-b",
    makeAgentMessage("after-b", "new suffix"),
    { startedAtMs: 2_001 },
  );
  const replayedA = updateThreadItemNotification(
    withSuffix,
    "item/completed",
    "turn-a",
    makeCompactItem("compact-a", "summary a"),
    { completedAtMs: 1_000 },
  );

  assert.equal(replayedA, withSuffix);
  assert.equal(replayedA.stats?.compactionCount, 2);
  assert.deepEqual(
    replayedA.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-b", "compact-b:summary", "after-b"],
  );
});

test("backend-shaped reload rejects replayed compact completion without a provisional marker", () => {
  const authoritativeReload = {
    ...makeThread(),
    stats: { compactionCount: 2 },
    turns: [
      makeTurn("turn-b", [
        makeCompactItem("compact-b"),
        makeAgentMessage("compact-b:summary", "summary b"),
        makeAgentMessage("after-b", "new suffix"),
      ]),
    ],
  } satisfies Thread;
  const replayedA = updateThreadItemNotification(
    authoritativeReload,
    "item/completed",
    "turn-a",
    makeCompactItem("compact-a", "summary a"),
    { completedAtMs: 1_000 },
  );

  assert.equal(replayedA, authoritativeReload);
  assert.equal(replayedA.stats?.compactionCount, 2);
  assert.deepEqual(
    replayedA.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-b", "compact-b:summary", "after-b"],
  );
});

test("newer completed-only compact notification hides tools but keeps the live display pair", () => {
  const compactTools = {
    ...makeInitializationToolsItem("compact-tools", '[{"name":"exec"}]'),
    kind: "compactionTools" as const,
    title: "Compact-time Tools",
  };
  const beforeCompletion = {
    ...makeThread(),
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
    stats: { compactionCount: 251 },
    turns: [
      makeTurn("turn-previous-compact", [
        compactTools,
        { ...makeCompactItem("compact-previous"), completedAtMs: 10_000 },
        makeAgentMessage("compact-previous:summary", "previous summary"),
      ]),
    ],
  } satisfies Thread;

  const completed = updateThreadItemNotification(
    beforeCompletion,
    "item/completed",
    "turn-current-compact",
    makeCompactItem("compact-current", "current summary"),
    { completedAtMs: 13_000 },
  );
  const duplicateCompleted = updateThreadItemNotification(
    completed,
    "item/completed",
    "turn-current-compact",
    makeCompactItem("compact-current", "current summary"),
    { completedAtMs: 13_000 },
  );
  const withFreshInitContext = updateThreadItem(
    duplicateCompleted,
    "turn-current-compact",
    makeCompactionInitContextItem("fresh-context"),
    { completedAtMs: 13_001 },
  );

  assert.equal(completed.stats?.compactionCount, 252);
  assert.equal(duplicateCompleted, completed);
  assert.equal(duplicateCompleted.stats?.compactionCount, 252);
  assert.deepEqual(
    completed.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-tools", "compact-current", "compact-current:summary"],
  );
  assert.deepEqual(
    buildConversationState(withFreshInitContext).cells.map((cell) => cell.id),
    ["compact-current", "compact-current:summary", "fresh-context"],
  );
  assert.equal(
    buildConversationState(withFreshInitContext).cells[1]?.entries[0]?.text,
    "current summary",
  );

  const reloaded = mergeThreadSnapshot(
    null,
    normalizeThreadSnapshot(withFreshInitContext),
  );
  assert.deepEqual(
    buildConversationState(reloaded).cells.map((cell) => cell.id),
    buildConversationState(withFreshInitContext).cells.map((cell) => cell.id),
  );
  assert.equal(
    buildConversationState(reloaded).cells[1]?.entries[0]?.text,
    "current summary",
  );
});

test("authoritative hydration discards queued stale compact event pairs", () => {
  const pendingUpdates = new Map<string, ThreadUpdate[]>();
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItemNotification(
      thread,
      "item/started",
      "turn-a",
      makeCompactItem("compact-a"),
      { startedAtMs: 500 },
    ),
  );
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItemNotification(
      thread,
      "item/completed",
      "turn-a",
      makeCompactItem("compact-a", "summary a"),
      { completedAtMs: 1_000 },
    ),
  );
  const authoritativeReload = {
    ...makeThread(),
    stats: { compactionCount: 2 },
    turns: [
      makeTurn("turn-b", [
        makeCompactItem("compact-b"),
        makeAgentMessage("compact-b:summary", "summary b"),
        makeAgentMessage("after-b", "new suffix"),
      ]),
    ],
  } satisfies Thread;

  const accepted = acceptAuthoritativeThreadSnapshot(
    null,
    authoritativeReload,
    pendingUpdates,
  );

  assert.equal(pendingUpdates.has("thread-1"), false);
  assert.equal(accepted.stats?.compactionCount, 2);
  assert.deepEqual(
    accepted.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-b", "compact-b:summary", "after-b"],
  );
});

test("authoritative compact hydration preserves a newer same-turn live suffix", () => {
  const pendingUpdates = new Map<string, ThreadUpdate[]>();
  const existing = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      {
        ...makeTurn("turn-compact", [
          {
            ...makeCompactItem("compact-1"),
            completedAtMs: 1_000,
          },
          makeAgentMessage("compact-1:summary", "summary"),
          makeInitContextItem("initialization"),
          {
            ...makeInitContextItem("boundary"),
            preview: "Compaction Boundary",
          },
          {
            ...makeAgentMessage("commentary", "continuing"),
            startedAtMs: 2_000,
          },
          {
            ...makeCommandExecution({
              id: "command",
              command: "pnpm test",
              status: "completed",
            }),
            startedAtMs: 3_000,
            completedAtMs: 4_000,
          },
        ]),
        status: "running" as const,
        completedAt: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;
  const earlierRead = {
    ...existing,
    turns: [
      {
        ...existing.turns[0],
        items: existing.turns[0]!.items.slice(0, 4),
      },
    ],
  } satisfies Thread;

  const accepted = acceptAuthoritativeThreadSnapshot(
    existing,
    earlierRead,
    pendingUpdates,
  );

  assert.deepEqual(
    accepted.turns[0]?.items.map((item) => item.id),
    [
      "compact-1",
      "compact-1:summary",
      "initialization",
      "boundary",
      "commentary",
      "command",
    ],
  );
});

test("authoritative compact hydration accepts a newer same-turn snapshot suffix", () => {
  const pendingUpdates = new Map<string, ThreadUpdate[]>();
  const snapshot = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      {
        ...makeTurn("turn-compact", [
          {
            ...makeCompactItem("compact-1"),
            completedAtMs: 1_000,
          },
          makeAgentMessage("compact-1:summary", "summary"),
          makeInitContextItem("initialization"),
          {
            ...makeInitContextItem("boundary"),
            preview: "Compaction Boundary",
          },
          {
            ...makeAgentMessage("commentary", "continuing"),
            startedAtMs: 2_000,
          },
        ]),
        status: "running" as const,
        completedAt: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;
  const existing = {
    ...snapshot,
    turns: [
      {
        ...snapshot.turns[0],
        items: snapshot.turns[0]!.items.slice(0, 3),
      },
    ],
  } satisfies Thread;

  const accepted = acceptAuthoritativeThreadSnapshot(
    existing,
    snapshot,
    pendingUpdates,
  );

  assert.deepEqual(
    accepted.turns[0]?.items.map((item) => item.id),
    [
      "compact-1",
      "compact-1:summary",
      "initialization",
      "boundary",
      "commentary",
    ],
  );
});

test("authoritative hydration does not roll back a newer compact lineage", () => {
  for (const sameTurn of [true, false]) {
    const pendingUpdates = new Map<string, ThreadUpdate[]>();
    const existing = {
      ...makeThread(),
      stats: { compactionCount: 2 },
      lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
      turns: [
        {
          ...makeTurn("turn-live", [
            {
              ...makeCompactItem("compact-2"),
              completedAtMs: 2_000,
            },
            makeAgentMessage("compact-2:summary", "new summary"),
            makeInitContextItem("initialization-2"),
            makeAgentMessage("suffix-2", "new suffix"),
          ]),
          status: "running" as const,
          completedAt: null,
          durationMs: null,
        },
      ],
    } satisfies Thread;
    const staleRead = {
      ...makeThread(),
      stats: { compactionCount: 1 },
      lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
      turns: [
        {
          ...makeTurn(sameTurn ? "turn-live" : "turn-stale", [
            {
              ...makeCompactItem("compact-1"),
              completedAtMs: 1_000,
            },
            makeAgentMessage("compact-1:summary", "old summary"),
            makeInitContextItem("initialization-1"),
          ]),
          status: "running" as const,
          completedAt: null,
          durationMs: null,
        },
      ],
    } satisfies Thread;

    const accepted = acceptAuthoritativeThreadSnapshot(
      existing,
      staleRead,
      pendingUpdates,
    );

    assert.deepEqual(
      accepted.turns.flatMap((turn) => turn.items.map((item) => item.id)),
      ["compact-2", "compact-2:summary", "initialization-2", "suffix-2"],
      sameTurn ? "same turn" : "different turns",
    );
  }
});

test("authoritative hydration uses compact timestamps when one count is missing", () => {
  const compactThread = (
    compactId: string,
    completedAtMs: number,
    compactionCount?: number,
  ) =>
    ({
      ...makeThread(),
      ...(compactionCount === undefined
        ? { stats: undefined }
        : { stats: { compactionCount } }),
      turns: [
        makeTurn("turn-compact", [
          { ...makeCompactItem(compactId), completedAtMs },
          makeAgentMessage(`${compactId}:summary`, compactId),
          makeInitContextItem(`initialization-${compactId}`),
        ]),
      ],
    }) satisfies Thread;

  const newerSnapshot = acceptAuthoritativeThreadSnapshot(
    compactThread("compact-2", 2_000, 2),
    compactThread("compact-3", 3_000),
    new Map(),
  );
  const olderSnapshot = acceptAuthoritativeThreadSnapshot(
    compactThread("compact-2", 2_000),
    compactThread("compact-1", 1_000, 1),
    new Map(),
  );

  assert.equal(newerSnapshot.turns[0]?.items[0]?.id, "compact-3");
  assert.equal(olderSnapshot.turns[0]?.items[0]?.id, "compact-2");
});

test("authoritative hydration keeps newer live active command state", () => {
  const liveCommand = makeCommandExecution({
    id: "command",
    aggregatedOutput: "first line\nsecond line\n",
  });
  const existing = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    activeCommandItems: [liveCommand],
  } satisfies Thread;
  const activeRead = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
  } satisfies Thread;
  const omittedRead = { ...activeRead, activeCommandItems: undefined };
  const emptyRead = { ...activeRead, activeCommandItems: [] };
  const olderRead = {
    ...activeRead,
    activeCommandItems: [
      {
        ...liveCommand,
        aggregatedOutput: "first line\n",
      },
    ],
  };

  for (const snapshot of [omittedRead, olderRead]) {
    const accepted = acceptAuthoritativeThreadSnapshot(
      existing,
      snapshot,
      new Map(),
    );
    assert.deepEqual(accepted.activeCommandItems, [liveCommand]);
  }

  const acceptedEmpty = acceptAuthoritativeThreadSnapshot(
    existing,
    emptyRead,
    new Map(),
  );
  assert.deepEqual(acceptedEmpty.activeCommandItems, []);
  assert.deepEqual(
    buildThreadAnalysis(acceptedEmpty, 0).monitors.sections[0]?.monitors,
    [],
  );
});

test("authoritative hydration treats explicit active commands as a complete set", () => {
  const existing = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    activeCommandItems: [
      makeCommandExecution({ id: "existing-command" }),
    ],
  } satisfies Thread;
  const snapshotCommand = makeCommandExecution({ id: "snapshot-command" });
  const snapshot = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    activeCommandItems: [snapshotCommand],
  } satisfies Thread;

  const accepted = acceptAuthoritativeThreadSnapshot(
    existing,
    snapshot,
    new Map(),
  );

  assert.deepEqual(accepted.activeCommandItems, [snapshotCommand]);
});

test("terminal authoritative hydration clears stale active commands", () => {
  const staleCommand = makeCommandExecution({ id: "stale-command" });
  const existing = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    activeCommandItems: [staleCommand],
  } satisfies Thread;
  const terminalSnapshot = {
    ...makeThread(),
    lifecycleStatus: {
      type: "final" as const,
      result: { type: "completed" as const },
    },
    activeCommandItems: [staleCommand],
  } satisfies Thread;

  const accepted = acceptAuthoritativeThreadSnapshot(
    existing,
    terminalSnapshot,
    new Map(),
  );

  assert.deepEqual(accepted.activeCommandItems, []);
});

test("authoritative hydration clears queued updates without replaying them onto live state", () => {
  const pendingUpdates = new Map<string, ThreadUpdate[]>();
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItem(
      thread,
      "turn-stale",
      makeAgentMessage("stale-pending", "must not replay"),
    ),
  );
  const existing = {
    ...makeThread(),
    turns: [makeTurn("turn-live", [makeAgentMessage("live", "live")])],
  };

  const accepted = acceptAuthoritativeThreadSnapshot(
    existing,
    makeThread(),
    pendingUpdates,
  );

  assert.equal(pendingUpdates.has("thread-1"), false);
  assert.equal(
    accepted.turns.some((turn) =>
      turn.items.some((item) => item.id === "stale-pending"),
    ),
    false,
  );
});

test("committed compact ids reject replayed started and completed notifications", () => {
  const authoritativeReload = {
    ...makeThread(),
    stats: { compactionCount: 2 },
    turns: [
      makeTurn("turn-b", [
        makeCompactItem("compact-b"),
        makeAgentMessage("compact-b:summary", "summary b"),
      ]),
    ],
  } satisfies Thread;
  const replayedStarted = updateThreadItemNotification(
    authoritativeReload,
    "item/started",
    "turn-b",
    makeCompactItem("compact-b"),
    { startedAtMs: 1_500 },
  );
  const replayedCompleted = updateThreadItemNotification(
    replayedStarted,
    "item/completed",
    "turn-b",
    makeCompactItem("compact-b", "summary b"),
    { completedAtMs: 2_000 },
  );

  assert.equal(replayedStarted, authoritativeReload);
  assert.equal(replayedCompleted, authoritativeReload);
  assert.equal(replayedCompleted.stats?.compactionCount, 2);
});

test("compact completion without a typed completion timestamp is non-destructive", () => {
  const started = updateThreadItemNotification(
    {
      ...makeThread(),
      turns: [
        makeTurn("turn-old", [makeAgentMessage("old-agent", "old answer")]),
        makeTurn("turn-compact", []),
      ],
    },
    "item/started",
    "turn-compact",
    makeCompactItem("compact-legacy"),
    { startedAtMs: 1_000 },
  );
  const missingTimestamp = updateThreadItemNotification(
    started,
    "item/completed",
    "turn-compact",
    makeCompactItem("compact-legacy", "summary"),
  );

  assert.equal(missingTimestamp, started);
  assert.equal(missingTimestamp.stats?.compactionCount, undefined);
  assert.deepEqual(
    missingTimestamp.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-agent", "compact-legacy", "compact-legacy:summary"],
  );
});

test("three committed compactions keep primary turn cardinality bounded", () => {
  let thread = {
    ...makeThread(),
    turns: [makeTurn("turn-0", [makeUserMessage("user-0", "start")])],
  } satisfies Thread;

  for (let index = 1; index <= 3; index += 1) {
    thread = {
      ...thread,
      turns: [
        ...thread.turns,
        makeTurn(`turn-${index}`, [
          makeAgentMessage(`before-${index}`, `before ${index}`),
        ]),
      ],
    };
    thread = updateThreadItemNotification(
      thread,
      "item/started",
      `turn-${index}`,
      makeCompactItem(`compact-${index}`),
      { startedAtMs: index * 1_000 - 1 },
    );
    thread = updateThreadItemNotification(
      thread,
      "item/completed",
      `turn-${index}`,
      makeCompactItem(`compact-${index}`, `summary ${index}`),
      { completedAtMs: index * 1_000 },
    );
    thread = {
      ...thread,
      turns: thread.turns.map((turn) =>
        turn.id === `turn-${index}`
          ? {
              ...turn,
              items: [
                ...turn.items,
                makeInitContextItem(`ctx-${index}`),
                makeAgentMessage(`after-${index}`, `after ${index}`),
              ],
            }
          : turn,
      ),
    };
  }

  assert.equal(thread.turns.length, 1);
  assert.deepEqual(
    thread.turns[0]?.items.map((item) => item.id),
    ["compact-3", "compact-3:summary", "ctx-3", "after-3"],
  );
  assert.equal(thread.stats?.compactionCount, 3);
});

test("generic compact snapshots preserve pre-boundary payloads without typed completion evidence", () => {
  const oldTurns = Array.from({ length: 250 }, (_, turnIndex) =>
    makeTurn(
      `old-turn-${turnIndex}`,
      Array.from({ length: 8 }, (_, itemIndex) =>
        makeAgentMessage(`old-${turnIndex}-${itemIndex}`, "x".repeat(1_024)),
      ),
    ),
  );
  const normalized = normalizeThreadSnapshot({
    ...makeThread(),
    turns: [
      ...oldTurns,
      makeTurn("turn-compact", [
        makeAgentMessage("same-turn-old", "old"),
        makeCompactItem("compact-large", "summary"),
        makeInitContextItem("ctx-large"),
        makeAgentMessage("after-large", "after"),
      ]),
    ],
  });

  assert.equal(normalized.turns.length, 251);
  assert.deepEqual(
    normalized.turns.at(-1)?.items.map((item) => item.id),
    [
      "same-turn-old",
      "compact-large",
      "compact-large:summary",
      "ctx-large",
      "after-large",
    ],
  );

  const completed = pruneThreadToLatestCommittedCompaction(normalized);
  assert.equal(completed.turns.length, 1);
  assert.deepEqual(
    completed.turns[0]?.items.map((item) => item.id),
    ["compact-large", "compact-large:summary", "ctx-large", "after-large"],
  );
});

test("snapshot normalization preserves cumulative compaction stats without inferring commit", () => {
  const distinct = normalizeThreadSnapshot({
    ...makeThread(),
    turns: [
      makeTurn("compact-1-turn", [makeCompactItem("compact-1")]),
      makeTurn("compact-2-turn", [makeCompactItem("compact-2")]),
      makeTurn("compact-3-turn", [makeCompactItem("compact-3")]),
    ],
  });
  assert.deepEqual(
    distinct.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-2", "compact-3"],
  );
  assert.equal(distinct.stats?.compactionCount, undefined);

  const duplicate = normalizeThreadSnapshot({
    ...makeThread(),
    turns: [
      makeTurn("persisted-compact", [makeCompactItem("compact-1")]),
      makeTurn("live-compact", [makeCompactItem("compact-1")]),
    ],
  });
  assert.equal(duplicate.stats?.compactionCount, undefined);

  const durableHigher = normalizeThreadSnapshot({
    ...makeThread(),
    stats: { compactionCount: 7 },
    turns: [makeTurn("compact-turn", [makeCompactItem("compact-1")])],
  });
  assert.equal(durableHigher.stats?.compactionCount, 7);
});

test("rapid live snapshot hydration preserves provisional compact rollback data", () => {
  const original = {
    ...makeThread(),
    turns: [
      makeTurn("turn-old", [
        makeUserMessage("old-user", "old request"),
        makeAgentMessage("old-agent", "old answer"),
      ]),
      makeTurn("turn-compact", []),
    ],
  } satisfies Thread;
  const started = updateThreadItemNotification(
    original,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-provisional"),
    { startedAtMs: 1_000 },
  );
  const liveReadDuringStreaming = {
    ...started,
    turns: started.turns.map((turn) =>
      turn.id === "turn-compact"
        ? {
            ...turn,
            status: "inProgress" as const,
            items: [
              ...turn.items,
              makeAgentMessage(
                "compact-provisional:summary",
                "streaming summary",
              ),
            ],
          }
        : turn,
    ),
  };

  const normalized = normalizeThreadSnapshot(liveReadDuringStreaming);
  const hydrated = mergeThreadSnapshot(started, normalized);
  const hydratedMarker = hydrated.turns
    .flatMap((turn) => turn.items)
    .find((item) => item.id === "compact-provisional");
  assert.equal(hydratedMarker?.startedAtMs, 1_000);
  assert.equal(hydratedMarker?.completedAtMs, undefined);
  assert.deepEqual(
    hydrated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    [
      "old-user",
      "old-agent",
      "compact-provisional",
      "compact-provisional:summary",
    ],
  );
  assert.deepEqual(
    buildConversationState(hydrated).cells.map((cell) => cell.id),
    ["compact-provisional", "compact-provisional:summary"],
  );
  assert.deepEqual(
    buildConversationState(hydrated).entries.map((entry) => entry.id),
    ["compact-provisional", "compact-provisional:summary"],
  );
  assert.equal(
    buildConversationState(hydrated).cells.at(-1)?.entries[0]?.text,
    "streaming summary",
  );

  const retracted = retractThreadItems(hydrated, "turn-compact", [
    "compact-provisional",
    "compact-provisional:summary",
  ]);
  assert.deepEqual(
    retracted.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-user", "old-agent"],
  );
  assert.deepEqual(
    buildConversationState(retracted).cells.map((cell) => cell.id),
    ["old-user", "old-agent"],
  );
});

test("source-proven completed compact snapshots remain bounded after normalization", () => {
  const completedAtSource = pruneThreadToLatestCommittedCompaction({
    ...makeThread(),
    turns: [
      makeTurn("turn-old", [
        makeUserMessage("old-user", "old request"),
        makeAgentMessage("old-agent", "old answer"),
      ]),
      makeTurn("turn-compact", [
        makeCompactItem("compact-committed", "summary"),
        makeInitContextItem("ctx-committed"),
        makeAgentMessage("after-compact", "new"),
      ]),
    ],
  });

  const normalized = normalizeThreadSnapshot(completedAtSource);
  assert.deepEqual(
    normalized.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    [
      "compact-committed",
      "compact-committed:summary",
      "ctx-committed",
      "after-compact",
    ],
  );
});

test("timestamp-free server snapshot commits a matching local provisional compact", () => {
  const original = {
    ...makeThread(),
    turns: [
      makeTurn("turn-old", [
        makeUserMessage("old-user", "old request"),
        makeAgentMessage("old-agent", "old answer"),
      ]),
      makeTurn("turn-compact", []),
    ],
  } satisfies Thread;
  const started = updateThreadItemNotification(
    original,
    "item/started",
    "turn-compact",
    makeCompactItem("compact-1"),
    { startedAtMs: 1_000 },
  );
  const authoritative = {
    ...makeThread(),
    turns: [
      makeTurn("turn-compact", [
        makeCompactItem("compact-1"),
        makeAgentMessage("compact-1:summary", "summary"),
        makeCompactionInitContextItem("ctx-1"),
        makeAgentMessage("after-compact", "continued"),
      ]),
    ],
  } satisfies Thread;

  const hydrated = mergeThreadSnapshot(started, authoritative);
  const marker = hydrated.turns
    .flatMap((turn) => turn.items)
    .find((item) => item.id === "compact-1");
  assert.equal(marker?.startedAtMs, undefined);
  assert.equal(marker?.completedAtMs, undefined);
  assert.deepEqual(
    buildConversationState(hydrated).cells.map((cell) => cell.id),
    [
      "compact-1",
      "compact-1:summary",
      "ctx-1",
      "after-compact",
    ],
  );
  assert.deepEqual(
    pruneThreadToLatestCommittedCompaction(hydrated).turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    ["compact-1", "compact-1:summary", "ctx-1", "after-compact"],
  );
});

test("stale compact snapshot keeps a position-proven untimed post-compact turn", () => {
  const compactTurn = makeTurn("turn-compact", [
    makeCompactItem("compact-1"),
    makeEmptyInitContextItem("ctx-1"),
  ]);
  const existing = {
    ...makeThread(),
    turns: [
      compactTurn,
      {
        ...makeTurn("turn-post", [makeUserMessage("user-post", "continue")]),
        status: "running" as const,
        startedAt: null,
        completedAt: null,
      },
    ],
  } satisfies Thread;
  const next = { ...makeThread(), turns: [compactTurn] } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(
    merged.turns.map((turn) => [turn.id, turn.items.map((item) => item.id)]),
    [
      ["turn-compact", ["compact-1", "ctx-1"]],
      ["turn-post", ["user-post"]],
    ],
  );
});

test("compact position rejects a pre-boundary turn newer than the compact turn start", () => {
  const existing = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("turn-pre", [makeAgentMessage("agent-pre", "old")]),
        startedAt: 5,
        completedAt: 5,
      },
      {
        ...makeTurn("turn-compact", [
          makeCompactItem("compact-1"),
          makeEmptyInitContextItem("ctx-1"),
        ]),
        status: "running" as const,
        startedAt: 1,
        completedAt: null,
      },
    ],
  } satisfies Thread;
  const next = {
    ...makeThread(),
    turns: [
      {
        ...existing.turns[1]!,
        items: [
          makeCompactItem("compact-1"),
          makeEmptyInitContextItem("ctx-1"),
        ],
      },
    ],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(
    merged.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "ctx-1"],
  );
});

test("compact snapshot drops a later-timestamp unmatched turn without boundary proof", () => {
  const existing = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("turn-unmatched", [
          makeAgentMessage("agent-unmatched", "stale hydration tail"),
        ]),
        startedAt: 5,
        completedAt: 5,
      },
    ],
  } satisfies Thread;
  const next = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("turn-compact", [
          { ...makeCompactItem("compact-1"), completedAtMs: 2_000 },
          makeEmptyInitContextItem("ctx-1"),
        ]),
        startedAt: 1,
        completedAt: 2,
      },
    ],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(
    merged.turns.map((turn) => [turn.id, turn.items.map((item) => item.id)]),
    [["turn-compact", ["compact-1", "ctx-1"]]],
  );
});

test("compact snapshot drops a prior same-turn boundary without matching-id proof", () => {
  const existing = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("turn-compact", [
          { ...makeCompactItem("compact-a"), completedAtMs: 3_000 },
          makeAgentMessage("compact-a:summary", "summary a"),
          makeInitContextItem("context-a"),
          makeAgentMessage("agent-a", "output a"),
        ]),
        status: "running" as const,
        completedAt: null,
      },
    ],
  } satisfies Thread;
  const next = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("turn-compact", [
          makeCompactItem("compact-b"),
          makeAgentMessage("compact-b:summary", "summary b"),
        ]),
        status: "running" as const,
        completedAt: null,
      },
    ],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(
    merged.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-b", "compact-b:summary"],
  );
});

test("compact position keeps a same-second post-boundary turn", () => {
  const compactTurn = {
    ...makeTurn("turn-compact", [
      { ...makeCompactItem("compact-1"), completedAtMs: 2_000 },
      makeEmptyInitContextItem("ctx-1"),
    ]),
    startedAt: 1,
    completedAt: 2,
  } satisfies Turn;
  const postTurn = {
    ...makeTurn("turn-post", [makeUserMessage("user-post", "continue")]),
    startedAt: 2,
    completedAt: null,
    status: "running" as const,
  } satisfies Turn;
  const existing = {
    ...makeThread(),
    turns: [compactTurn, postTurn],
  } satisfies Thread;
  const next = { ...makeThread(), turns: [compactTurn] } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(
    merged.turns.map((turn) => turn.id),
    ["turn-compact", "turn-post"],
  );
});

test("compact position keeps an earlier-timestamp post turn across turn-id rebind", () => {
  const existing = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("generated-compact-turn", [
          makeCompactItem("compact-1"),
          makeEmptyInitContextItem("ctx-1"),
        ]),
        startedAt: 10,
        completedAt: null,
        status: "running" as const,
      },
      {
        ...makeTurn("turn-post", [makeUserMessage("user-post", "continue")]),
        startedAt: 5,
        completedAt: null,
        status: "running" as const,
      },
    ],
  } satisfies Thread;
  const next = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("canonical-compact-turn", [
          makeCompactItem("compact-1"),
          makeEmptyInitContextItem("ctx-1"),
        ]),
        startedAt: 10,
        completedAt: null,
        status: "running" as const,
      },
    ],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(
    merged.turns.map((turn) => turn.id),
    ["canonical-compact-turn", "turn-post"],
  );
});

test("compact position inserts an unmatched turn after its retained predecessor", () => {
  const compactTurn = makeTurn("turn-compact", [
    makeCompactItem("compact-1"),
    makeEmptyInitContextItem("ctx-1"),
  ]);
  const turnA = makeTurn("turn-a", [makeUserMessage("user-a", "first")]);
  const turnB = makeTurn("turn-b", [makeAgentMessage("agent-b", "second")]);
  const existing = {
    ...makeThread(),
    turns: [compactTurn, turnA, turnB],
  } satisfies Thread;
  const next = {
    ...makeThread(),
    turns: [compactTurn, turnA],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(
    merged.turns.map((turn) => turn.id),
    ["turn-compact", "turn-a", "turn-b"],
  );
});

test("compact position keeps an unmatched turn before its retained successor", () => {
  const compactTurn = makeTurn("turn-compact", [
    makeCompactItem("compact-1"),
    makeEmptyInitContextItem("ctx-1"),
  ]);
  const turnA = makeTurn("turn-a", [makeUserMessage("user-a", "later")]);
  const turnB = makeTurn("turn-b", [makeAgentMessage("agent-b", "earlier")]);
  const existing = {
    ...makeThread(),
    turns: [compactTurn, turnB, turnA],
  } satisfies Thread;
  const next = {
    ...makeThread(),
    turns: [compactTurn, turnA],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(
    merged.turns.map((turn) => turn.id),
    ["turn-compact", "turn-b", "turn-a"],
  );
});

test("compact position keeps unmatched scan order across reversed next anchors", () => {
  const compactTurn = makeTurn("turn-compact", [
    makeCompactItem("compact-1"),
    makeEmptyInitContextItem("ctx-1"),
  ]);
  const turn = (id: string) =>
    makeTurn(id, [makeAgentMessage(`agent-${id}`, id)]);
  const existing = {
    ...makeThread(),
    turns: [
      compactTurn,
      turn("u1"),
      turn("a"),
      turn("u2"),
      turn("c"),
      turn("u3"),
    ],
  } satisfies Thread;
  const next = {
    ...makeThread(),
    turns: [compactTurn, turn("c"), turn("a")],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(
    merged.turns.map((candidate) => candidate.id),
    ["turn-compact", "u1", "c", "a", "u2", "u3"],
  );
  assert.deepEqual(
    merged.turns
      .filter((candidate) => candidate.id.startsWith("u"))
      .map((candidate) => candidate.id),
    ["u1", "u2", "u3"],
  );
});

test("completed turn snapshots cannot restore same-turn items before a committed compact", () => {
  const committed = pruneThreadToLatestCommittedCompaction({
    ...makeThread(),
    turns: [
      makeTurn("turn-compact", [
        makeUserMessage("compact-user", "compact"),
        makeAgentMessage("before-compact", "old"),
        makeCompactItem("compact-1"),
        makeInitContextItem("ctx-1"),
        makeAgentMessage("after-compact", "new"),
      ]),
    ],
  });

  const merged = updateThreadTurnNotification(
    committed,
    "turn/completed",
    makeTurn("turn-compact", [
      makeUserMessage("compact-user", "compact"),
      makeAgentMessage("before-compact", "old"),
      makeCompactItem("compact-1"),
      makeInitContextItem("ctx-1"),
      makeAgentMessage("after-compact", "new"),
    ]),
  );

  assert.deepEqual(
    merged.turns[0]?.items.map((item) => item.id),
    ["compact-1", "ctx-1", "after-compact"],
  );
});

test("updateThreadItem splits a live compact summary into a marker and typed message", () => {
  const thread = updateThreadItem(
    makeThread(),
    "turn-compact",
    makeCompactItem("compact-1", "live compact summary"),
  );

  assert.deepEqual(thread.turns[0]?.items, [
    {
      type: "contextCompaction",
      id: "compact-1",
      summary: null,
    },
    makeAgentMessage("compact-1:summary", "live compact summary"),
  ]);
});

test("completed compact without a summary drops the empty summary slot", () => {
  const started = updateThreadItemNotification(
    {
      ...makeThread(),
      turns: [makeTurn("turn-compact", [])],
    },
    "item/started",
    "turn-compact",
    makeCompactItem("compact-1"),
    { startedAtMs: 1_000 },
  );
  // The marker start fabricates an empty summary slot.
  assert.deepEqual(
    started.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary"],
  );

  const completed = updateThreadItemNotification(
    started,
    "item/completed",
    "turn-compact",
    makeCompactItem("compact-1"),
    { completedAtMs: 2_000 },
  );
  // A summary-less completion must not leave a placeholder assistant message.
  assert.deepEqual(
    completed.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1"],
  );
  assert.deepEqual(
    buildConversationState(completed).entries.map((entry) => entry.id),
    ["compact-1"],
  );
});

test("completed compact with a summary keeps the summary slot", () => {
  const started = updateThreadItemNotification(
    {
      ...makeThread(),
      turns: [makeTurn("turn-compact", [])],
    },
    "item/started",
    "turn-compact",
    makeCompactItem("compact-1"),
    { startedAtMs: 1_000 },
  );

  const summaryCompleted = updateThreadItemNotification(
    started,
    "item/completed",
    "turn-compact",
    makeAgentMessage("compact-1:summary", "usable handoff summary"),
    { completedAtMs: 1_500 },
  );
  const completed = updateThreadItemNotification(
    summaryCompleted,
    "item/completed",
    "turn-compact",
    makeCompactItem("compact-1", "usable handoff summary"),
    { completedAtMs: 2_000 },
  );
  // A real summary must survive completion; only empty summaries are dropped.
  assert.deepEqual(
    completed.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary"],
  );
  assert.deepEqual(
    buildConversationState(completed).entries.map((entry) => entry.id),
    ["compact-1", "compact-1:summary"],
  );
});

test("completed compact without a summary leaves unrelated empty agent items untouched", () => {
  const started = updateThreadItemNotification(
    {
      ...makeThread(),
      turns: [makeTurn("turn-compact", [])],
    },
    "item/started",
    "turn-compact",
    makeCompactItem("compact-1"),
    { startedAtMs: 1_000 },
  );
  // A continuation context after the marker plus an unrelated empty agent
  // message survive compaction pruning, isolating the id-scoped removal in
  // `removeEmptyCompactSummary`.
  const withContinuation = updateThreadItemNotification(
    updateThreadItemNotification(
      started,
      "item/completed",
      "turn-compact",
      makeCompactionInitContextItem("ctx-1"),
      { completedAtMs: 1_100 },
    ),
    "item/completed",
    "turn-compact",
    makeAgentMessage("other-empty", ""),
    { completedAtMs: 1_200 },
  );

  const completed = updateThreadItemNotification(
    withContinuation,
    "item/completed",
    "turn-compact",
    makeCompactItem("compact-1"),
    { completedAtMs: 2_000 },
  );
  // Only the fabricated compact summary slot is dropped; an empty agent
  // message with a different id must remain.
  assert.deepEqual(
    completed.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "ctx-1", "other-empty"],
  );
});

test("compact-triggering turn preserves pre-marker facts outside the visible projection", () => {
  const compacted = updateThreadItem(
    {
      ...makeThread(),
      lifecycleStatus: { type: "active", activeFlags: ["running"] },
      turns: [
        {
          ...makeTurn("turn-compact", [
            makeUserMessage("user-compact", "trigger compact and continue"),
            makeAgentMessage("assistant-stale", "old output before compact"),
            makeCommandExecution({
              id: "cmd-stale",
              command: "pnpm test",
              status: "completed",
              exitCode: 0,
              durationMs: 12,
            }),
          ]),
          status: "running",
          completedAt: null,
          durationMs: null,
        },
      ],
    },
    "turn-compact",
    makeCompactItem("compact-1"),
  );
  const conversation = buildConversationState(compacted);

  assert.deepEqual(
    compacted.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["user-compact", "assistant-stale", "cmd-stale", "compact-1"],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [["compact-1", "compact"]],
  );
});

test("compact-triggering turn keeps same-turn output after compact even when thread metadata is stale", () => {
  const recoveredCompactTurn = {
    ...makeThread(),
    lifecycleStatus: {
      type: "final",
      result: { type: "completed", lastAgentMessage: null },
    },
    turns: [
      {
        ...makeTurn("turn-compact", [
          makeUserMessage("user-compact", "trigger compact"),
          makeCompactItem("compact-1"),
          makeCompactionInitContextItem("ctx-1"),
        ]),
        status: "running" as const,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const withAssistant = appendAgentDelta(
    recoveredCompactTurn,
    "turn-compact",
    "assistant-after-compact",
    "visible after compact",
  );
  const withCommand = updateThreadItem(
    withAssistant,
    "turn-compact",
    makeCommandExecution({
      id: "cmd-after-compact",
      command: "git status --short",
    }),
  );
  const updated = updateThreadItem(
    withCommand,
    "turn-compact",
    makeCommandNotification({
      id: "cmd-after-compact:notification:exit",
      commandItemId: "cmd-after-compact",
      createdAtMs: 13_000,
    }),
  );
  const conversation = buildConversationState(updated);

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    [
      "user-compact",
      "compact-1",
      "ctx-1",
      "assistant-after-compact",
      "cmd-after-compact",
      "cmd-after-compact:notification:exit",
    ],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["ctx-1", "context"],
      ["assistant-after-compact", "message"],
      ["cmd-after-compact", "tool"],
      ["cmd-after-compact:notification:exit", "event"],
    ],
  );
  assert.deepEqual(conversation.entries.find(entry => entry.id === "cmd-after-compact:notification:exit")?.inputFact, {
    kind: "command", title: "Command completed", detail: null,
    status: "completed", inspectItemId: "cmd-after-compact",
  });
});

test("generic updateThreadItem does not count compact markers", () => {
  const thread = updateThreadItem(
    {
      ...makeThread(),
      stats: { compactionCount: 2 },
      turns: [
        makeTurn("turn-compact", [
          makeAgentMessage("compact-summary", "summarizing old context"),
        ]),
      ],
    },
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  const duplicate = updateThreadItem(
    thread,
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  assert.deepEqual(
    duplicate.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-summary", "compact-1"],
  );
  assert.deepEqual(duplicate.stats, { compactionCount: 2 });
});

test("updateThreadItem keeps explicit compact notifications after an existing marker", () => {
  const thread = {
    ...makeThread(),
    stats: { compactionCount: 2 },
    turns: [makeTurn("turn-compact", [makeCompactItem("compact-2")])],
  } satisfies Thread;

  const stale = updateThreadItem(
    thread,
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  assert.deepEqual(
    stale.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-2", "compact-1"],
  );
  assert.deepEqual(stale.stats, { compactionCount: 2 });
});

test("updateThreadItem accepts timestamped compact notifications after latest compact", () => {
  const thread = {
    ...makeThread(),
    stats: { compactionCount: 2 },
    turns: [
      {
        ...makeTurn("turn-compact", [makeCompactItem("compact-2")]),
        completedAt: 2,
      },
    ],
  } satisfies Thread;

  const updated = updateThreadItem(
    thread,
    "turn-compact",
    makeCompactItem("compact-3"),
    { completedAtMs: 3_000 },
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-2", "compact-3"],
  );
  assert.deepEqual(updated.stats, { compactionCount: 2 });
});

test("updateThreadItem preserves live init context notifications after compact", () => {
  const thread = updateThreadItem(
    {
      ...makeThread(),
      turns: [
        makeTurn("turn-compact", [
          makeUserMessage("old-user", "old prompt before compact"),
        ]),
      ],
    },
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  const updated = updateThreadItem(
    thread,
    "turn-compact",
    makeCompactionInitContextItem("init-after-compact"),
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-user", "compact-1", "init-after-compact"],
  );
  assert.deepEqual(
    buildConversationState(updated).cells.flatMap((cell) =>
      cell.entries.map((entry) => entry.id),
    ),
    [
      "compact-1",
      "init-after-compact",
    ],
  );
});

test("updateThreadItem does not initialize compact stats from visible markers", () => {
  const thread = updateThreadItem(
    {
      ...makeThread(),
      turns: [
        makeTurn("turn-compact", [
          makeAgentMessage("compact-summary", "summarizing old context"),
        ]),
      ],
    },
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  assert.equal(thread.stats, undefined);
});

test("updateThreadTurn does not infer compact stats from turn markers", () => {
  const thread = updateThreadTurn(
    {
      ...makeThread(),
      stats: { compactionCount: 4 },
      turns: [
        makeTurn("turn-old", [
          makeUserMessage("old-user", "old request"),
          makeAgentMessage("old-agent", "old answer"),
        ]),
      ],
    },
    makeTurn("turn-compact", [
      makeAgentMessage("compact-summary", "summarizing old context"),
      makeCompactItem("compact-5"),
    ]),
  );

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-user", "old-agent", "compact-summary", "compact-5"],
  );
  assert.deepEqual(thread.stats, { compactionCount: 4 });
});

test("turn completed notifications merge compact items without inferring item completion", () => {
  const thread = updateThreadTurnNotification(
    {
      ...makeThread(),
      stats: { compactionCount: 2 },
      turns: [
        makeTurn("turn-old", [
          makeUserMessage("old-user", "old request"),
          makeAgentMessage("old-agent", "old answer"),
        ]),
        makeTurn("turn-compact", [
          makeAgentMessage("compact-summary", "summarizing old context"),
        ]),
      ],
    },
    "turn/completed",
    {
      ...makeTurn("turn-compact", [
        makeAgentMessage("compact-summary", "summarizing old context"),
        makeCompactItem("compact-3"),
      ]),
      status: "completed",
    },
  );
  const analysis = buildThreadAnalysis(thread, 0);

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-user", "old-agent", "compact-summary", "compact-3"],
  );
  assert.deepEqual(thread.stats, { compactionCount: 2 });
  assert.equal(analysis.runtime.compactionCount, 2);
});

test("turn completed notifications keep explicit compact snapshots", () => {
  const thread = updateThreadTurnNotification(
    {
      ...makeThread(),
      stats: { compactionCount: 2 },
      turns: [
        {
          ...makeTurn("turn-compact", [makeCompactItem("compact-2")]),
          completedAt: 20,
        },
      ],
    },
    "turn/completed",
    {
      ...makeTurn("turn-compact", [makeCompactItem("compact-1")]),
      completedAt: 20,
      status: "completed",
    },
  );

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1"],
  );
  assert.deepEqual(thread.stats, { compactionCount: 2 });
});

test("turn completed notifications accept compact snapshots after latest compact", () => {
  const thread = updateThreadTurnNotification(
    {
      ...makeThread(),
      stats: { compactionCount: 2 },
      turns: [
        {
          ...makeTurn("turn-compact", [makeCompactItem("compact-2")]),
          completedAt: 20,
        },
      ],
    },
    "turn/completed",
    {
      ...makeTurn("turn-compact", [makeCompactItem("compact-3")]),
      startedAt: 10,
      completedAt: 21,
      status: "completed",
    },
  );

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-3"],
  );
  assert.deepEqual(thread.stats, { compactionCount: 2 });
});

test("turn completed notifications reject snapshots from before compact", () => {
  const thread = updateThreadTurnNotification(
    {
      ...makeThread(),
      stats: { compactionCount: 1 },
      turns: [
        {
          ...makeTurn("turn-compact", [makeCompactItem("compact-1")]),
          completedAt: 20,
        },
      ],
    },
    "turn/completed",
    {
      ...makeTurn("turn-old", [
        makeUserMessage("old-user", "old request"),
        makeAgentMessage("old-agent", "old answer"),
      ]),
      completedAt: 12,
      status: "completed",
    },
  );

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1"],
  );
  assert.deepEqual(thread.stats, { compactionCount: 1 });
});

test("pending turn completed compact notifications preserve authoritative snapshot stats", () => {
  const pendingUpdates = new Map<string, ThreadUpdate[]>();
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadTurnNotification(thread, "turn/completed", {
      ...makeTurn("turn-compact", [
        makeAgentMessage("compact-summary", "summarizing old context"),
        makeCompactItem("compact-3"),
      ]),
      status: "completed",
    }),
  );
  const snapshot = {
    ...makeThread(),
    stats: { compactionCount: 2 },
    turns: [
      makeTurn("turn-old", [
        makeUserMessage("old-user", "old request"),
        makeAgentMessage("old-agent", "old answer"),
      ]),
      makeTurn("turn-compact", [
        makeAgentMessage("compact-summary", "summarizing old context"),
      ]),
    ],
  } satisfies Thread;

  const updated = applyPendingThreadUpdates(snapshot, pendingUpdates);

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-user", "old-agent", "compact-summary", "compact-3"],
  );
  assert.deepEqual(updated.stats, { compactionCount: 2 });
  assert.equal(buildThreadAnalysis(updated, 0).runtime.compactionCount, 2);
});

test("turn started notifications keep lifecycle-only item behavior", () => {
  const thread = updateThreadTurnNotification(
    {
      ...makeThread(),
      turns: [makeTurn("turn-1", [makeAgentMessage("agent-1", "hello")])],
    },
    "turn/started",
    {
      ...makeTurn("turn-1", [makeCompactItem("compact-ignored")]),
      status: "inProgress",
    },
  );

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["agent-1"],
  );
});

test("turn started notifications preserve submitted user message before later output", () => {
  const started = updateThreadTurnNotification(
    {
      ...makeThread(),
      id: "telebot-root",
      agentPath: "/telebot",
      turns: [],
    },
    "turn/started",
    {
      ...makeTurn("turn-telebot", [
        makeUserMessage("user-telebot", "sync inventory"),
      ]),
      status: "inProgress",
      completedAt: null,
      durationMs: null,
    },
  );
  const withLaterOutput = updateThreadItem(
    started,
    "turn-telebot",
    makeAgentMessage("agent-telebot", "Working on it"),
    { startedAtMs: 13_000 },
  );

  assert.deepEqual(
    withLaterOutput.turns[0]?.items.map((item) => item.id),
    ["user-telebot", "agent-telebot"],
  );
  assert.equal(withLaterOutput.turns[0]?.status, "inProgress");
});

test("send response turn snapshots merge compact items without inferring stats", () => {
  const thread = updateThreadTurnSnapshot(
    {
      ...makeThread(),
      stats: { compactionCount: 1 },
      turns: [
        makeTurn("turn-old", [
          makeUserMessage("old-user", "old request"),
          makeAgentMessage("old-agent", "old answer"),
        ]),
      ],
    },
    makeTurn("turn-compact", [makeCompactItem("compact-2")]),
  );

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-user", "old-agent", "compact-2"],
  );
  assert.deepEqual(thread.stats, { compactionCount: 1 });
});

test("updateThreadItem preserves active subscriptions when a compact notification arrives", () => {
  const scheduleMonitor = makeScheduleSubscribe();
  const thread = updateThreadItem(
    {
      ...makeThread(),
      turns: [
        makeTurn("turn-old", [
          makeUserMessage("old-user", "old request"),
          makeAgentMessage("old-agent", "old answer"),
        ]),
        makeTurn("active-subscriptions", [scheduleMonitor]),
        makeTurn("turn-compact", [
          makeAgentMessage("compact-summary", "summarizing old context"),
        ]),
      ],
    },
    "turn-compact",
    makeCompactItem("compact-1"),
  );
  const analysis = buildThreadAnalysis(thread, 0);

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["old-user", "old-agent", "compact-summary", "compact-1"],
  );
  assert.deepEqual(
    thread.activeSubscriptionItems?.map((item) => item.id),
    ["active-subscription:sub-schedule"],
  );
  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "schedule")
      ?.monitors,
    [
      {
        id: "active-subscription:sub-schedule",
        subscriptionId: "sub-schedule",
        kind: "schedule",
        label: "daily digest",
        detail: "every_interval 6h",
        status: "Listening",
        statusLabel: "Listening",
        eventCount: 0,
        latestEvent: null,
      },
    ],
  );
});

test("late same-turn summary notifications update the typed summary message", () => {
  const compactedThread = updateThreadItem(
    {
      ...makeThread(),
      turns: [makeTurn("turn-compact", [])],
    },
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  const lateSummaryThread = updateThreadItem(
    compactedThread,
    "turn-compact",
    makeAgentMessage("compact-1:summary", "late summary completion"),
  );
  const lateSummaryDeltaThread = appendAgentDelta(
    compactedThread,
    "turn-compact",
    "compact-1:summary",
    " late delta",
  );
  const lateOrdinaryThread = updateThreadItem(
    compactedThread,
    "turn-compact",
    makeAgentMessage("ordinary-agent", "new ordinary output"),
  );

  assert.deepEqual(
    compactedThread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1"],
  );
  assert.deepEqual(
    lateSummaryThread.turns.flatMap((turn) =>
      turn.items.map((item) => [
        item.id,
        item.type === "agentMessage" ? item.text : "",
      ]),
    ),
    [
      ["compact-1", ""],
      ["compact-1:summary", "late summary completion"],
    ],
  );
  assert.deepEqual(
    lateSummaryDeltaThread.turns.flatMap((turn) =>
      turn.items.map((item) => [
        item.id,
        item.type === "agentMessage" ? item.text : "",
      ]),
    ),
    [
      ["compact-1", ""],
      ["compact-1:summary", " late delta"],
    ],
  );
  assert.deepEqual(
    lateOrdinaryThread.turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    ["compact-1", "ordinary-agent"],
  );
});

test("active compact turn keeps live item output after init context", () => {
  const compactedThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      {
        ...makeTurn("turn-compact", [
          makeCompactItem("compact-1"),
          makeAgentMessage("compact-1:summary", "compact summary"),
          makeInitContextItem("ctx-1"),
        ]),
        status: "running" as const,
        completedAt: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;

  const updated = updateThreadItem(
    compactedThread,
    "turn-compact",
    makeAgentMessage("after-init-context", "continuing after init context"),
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary", "ctx-1", "after-init-context"],
  );
  assert.equal(
    updated.turns[0]?.items[0]?.type === "contextCompaction"
      ? (updated.turns[0].items[0].summary ?? null)
      : null,
    null,
  );
  assert.equal(
    updated.turns[0]?.items[1]?.type === "agentMessage"
      ? updated.turns[0].items[1].text
      : null,
    "compact summary",
  );
});

test("source-proven compact snapshots prune items before a late marker", () => {
  const normalized = pruneThreadToLatestCommittedCompaction(
    normalizeThreadSnapshot({
      ...makeThread(),
      lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
      turns: [
        {
          ...makeTurn("turn-compact", [
            makeUserMessage("current-user", "continue fixing compact display"),
            makeAgentMessage("stale-agent", "old ordinary output"),
            {
              ...makeAgentMessage(
                "live-agent",
                "working on the current request",
              ),
              startedAtMs: 13_000,
            },
            {
              ...makeCommandExecution({
                id: "cmd-live",
                command: "pnpm test",
              }),
              startedAtMs: 14_000,
            },
            {
              ...makeCompactItem("compact-1"),
              completedAtMs: 12_000,
            },
            makeAgentMessage("compact-1:summary", "compact summary"),
            makeCompactionInitContextItem("ctx-1"),
          ]),
          status: "running" as const,
          completedAt: null,
          durationMs: null,
        },
      ],
      stats: { compactionCount: 1 },
    }),
  );
  const conversation = buildConversationState(normalized);

  assert.deepEqual(
    normalized.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary", "ctx-1"],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["compact-1:summary", "message"],
      ["ctx-1", "context"],
    ],
  );
  assert.equal(conversation.cells[1]?.entries[0]?.text, "compact summary");
  assert.equal(
    conversation.cells
      .flatMap((cell) => cell.entries)
      .map((entry) => entry.id)
      .includes("stale-agent"),
    false,
  );
});

test("source-proven compact snapshots drop same-turn output before a late marker", () => {
  const normalized = pruneThreadToLatestCommittedCompaction(
    normalizeThreadSnapshot({
      ...makeThread(),
      lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
      turns: [
        {
          ...makeTurn("turn-compact", [
            makeUserMessage("current-user", "continue fixing compact display"),
            {
              ...makeAgentMessage(
                "live-agent",
                "working on the current request",
              ),
              startedAtMs: 13_000,
            },
            {
              ...makeCompactItem("compact-1"),
              completedAtMs: 12_000,
            },
            makeAgentMessage("compact-1:summary", "compact summary"),
            makeCompactionInitContextItem("ctx-1"),
          ]),
          status: "running" as const,
          completedAt: null,
          durationMs: null,
        },
      ],
      stats: { compactionCount: 1 },
    }),
  );
  const conversation = buildConversationState(normalized);

  assert.deepEqual(
    normalized.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary", "ctx-1"],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["compact-1:summary", "message"],
      ["ctx-1", "context"],
    ],
  );
  assert.equal(conversation.cells[1]?.entries[0]?.text, "compact summary");
});

test("active compact turn appends a later ordinary item notification", () => {
  const compactedThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      {
        ...makeTurn("turn-compact", [
          {
            ...makeCompactItem("compact-1"),
            completedAtMs: 12_000,
          },
          makeAgentMessage("compact-1:summary", "compact summary"),
          makeInitContextItem("ctx-1"),
        ]),
        status: "running" as const,
        completedAt: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;

  const updated = updateThreadItem(
    compactedThread,
    "turn-compact",
    makeAgentMessage("old-at-boundary", "old ordinary output"),
    { completedAtMs: 12_000 },
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary", "ctx-1", "old-at-boundary"],
  );
});

test("active compact turn keeps live agent delta after init context", () => {
  const compactedThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      {
        ...makeTurn("turn-compact", [
          makeCompactItem("compact-1"),
          makeAgentMessage("compact-1:summary", "compact summary"),
          makeInitContextItem("ctx-1"),
        ]),
        status: "running" as const,
        completedAt: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;

  const updated = appendAgentDelta(
    compactedThread,
    "turn-compact",
    "after-init-context",
    "streamed after init context",
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) =>
      turn.items.map((item) => [
        item.id,
        item.type === "agentMessage" ? item.text : "",
      ]),
    ),
    [
      ["compact-1", ""],
      ["compact-1:summary", "compact summary"],
      ["ctx-1", ""],
      ["after-init-context", "streamed after init context"],
    ],
  );
  assert.equal(
    updated.turns[0]?.items[1]?.type === "agentMessage"
      ? updated.turns[0].items[1].text
      : null,
    "compact summary",
  );
});

test("active compact head keeps strictly later follow-up user item visible", () => {
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 12_000,
  } satisfies ThreadItem;
  const segmentLoadedThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      makeTurn("turn-compact", [
        compact,
        makeAgentMessage("compact-1:summary", "compact summary"),
        makeCompactionInitContextItem("ctx-1"),
      ]),
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = updateThreadItem(
    segmentLoadedThread,
    "turn-followup",
    makeUserMessage("user-after-compact", "the next request"),
    { completedAtMs: 12_001 },
  );
  const entries = buildConversationEntries(updated);

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary", "ctx-1", "user-after-compact"],
  );
  assert.equal(updated.turns.at(-1)?.id, "turn-followup");
  assert.deepEqual(
    entries.map((entry) => entry.id),
    [
      "compact-1",
      "compact-1:summary",
      "ctx-1",
      "user-after-compact",
    ],
  );
});

test("active compact follow-up turn snapshot keeps later live assistant and tool output", () => {
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 12_000,
  } satisfies ThreadItem;
  const segmentLoadedThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [makeTurn("turn-compact", [compact])],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const withUser = updateThreadTurnSnapshot(segmentLoadedThread, {
    ...makeTurn("turn-followup", [
      makeUserMessage("user-after-compact", "the next request"),
    ]),
    status: "running",
    startedAt: null,
    completedAt: null,
    durationMs: null,
  });
  const withAssistant = appendAgentDelta(
    withUser,
    "turn-followup",
    "assistant-after-compact",
    "working on it",
  );
  const updated = updateThreadItem(
    withAssistant,
    "turn-followup",
    makeCommandExecution({
      id: "cmd-after-compact",
      command: "pnpm test",
    }),
  );
  const entries = buildConversationEntries(updated);

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    [
      "compact-1",
      "user-after-compact",
      "assistant-after-compact",
      "cmd-after-compact",
    ],
  );
  assert.deepEqual(
    entries.map((entry) => entry.id),
    [
      "compact-1",
      "user-after-compact",
      "assistant-after-compact",
      "cmd-after-compact",
    ],
  );
});

test("recovered compact running turn keeps live assistant after post-compact user", () => {
  const recoveredThread = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("turn-recovered", [
          {
            ...makeCompactItem("compact-1"),
            completedAtMs: 12_000,
          },
          makeEmptyCompactionInitContextItem("ctx-1"),
          makeUserMessage("user-after-compact", "continue after restart"),
        ]),
        status: "running" as const,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = appendAgentDelta(
    recoveredThread,
    "turn-recovered",
    "assistant-live",
    "working live",
  );
  const conversation = buildConversationState(updated);

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "ctx-1", "user-after-compact", "assistant-live"],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["ctx-1", "context"],
      ["user-after-compact", "mcpInput"],
      ["assistant-live", "message"],
    ],
  );
});

test("recovered compact running turn keeps live tool output after post-compact user", () => {
  const recoveredThread = {
    ...makeThread(),
    turns: [
      {
        ...makeTurn("turn-recovered", [
          {
            ...makeCompactItem("compact-1"),
            completedAtMs: 12_000,
          },
          makeEmptyCompactionInitContextItem("ctx-1"),
          makeUserMessage("user-after-compact", "continue after restart"),
        ]),
        status: "running" as const,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = updateThreadItem(
    recoveredThread,
    "turn-recovered",
    makeCommandExecution({
      id: "tool-live",
      command: "git status --short",
    }),
  );
  const conversation = buildConversationState(updated);

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "ctx-1", "user-after-compact", "tool-live"],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["ctx-1", "context"],
      ["user-after-compact", "mcpInput"],
      ["tool-live", "tool"],
    ],
  );
});

test("recovered compact running turn keeps later live visible items after post-compact user", () => {
  const recoveredThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      {
        ...makeTurn("turn-recovered", [
          {
            ...makeCompactItem("compact-1"),
            completedAtMs: 12_000,
          },
          makeEmptyCompactionInitContextItem("ctx-1"),
          makeUserMessage("user-after-compact", "continue after restart"),
        ]),
        status: "running" as const,
        startedAt: null,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const withAgent = updateThreadItem(
    recoveredThread,
    "turn-live-agent",
    makeAgentMessage("agent-after-compact", "live assistant completion"),
    { completedAtMs: 13_000 },
  );
  const withCommandNotification = updateThreadItem(
    withAgent,
    "turn-command-notification",
    makeCommandNotification({
      id: "cmd-live:notification:exit",
      commandItemId: "cmd-live",
      createdAtMs: 13_000,
    }),
  );
  const withBuiltin = updateThreadItem(
    withCommandNotification,
    "turn-builtin",
    makeScheduleSubscribe({ id: "builtin-after-compact" }),
    { completedAtMs: 13_001 },
  );
  const updated = updateThreadItem(
    withBuiltin,
    "turn-dynamic",
    makeDynamicToolCall({ id: "dynamic-after-compact" }),
    { completedAtMs: 13_002 },
  );
  const conversation = buildConversationState(updated);

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    [
      "compact-1",
      "ctx-1",
      "user-after-compact",
      "agent-after-compact",
      "cmd-live:notification:exit",
      "builtin-after-compact",
      "dynamic-after-compact",
    ],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["ctx-1", "context"],
      ["user-after-compact", "mcpInput"],
      ["agent-after-compact", "message"],
      ["cmd-live:notification:exit", "event"],
      ["builtin-after-compact", "tool"],
      ["dynamic-after-compact", "tool"],
    ],
  );
  assert.deepEqual(conversation.entries.find(entry => entry.id === "cmd-live:notification:exit")?.inputFact, {
    kind: "command", title: "Command completed", detail: null,
    status: "completed", inspectItemId: "cmd-live",
  });
  // A notification without its command must not create an inspectable tool.
  assert.equal(conversation.entries.some(entry => entry.id === "cmd-live"), false);
});

test("recovered compact running turn rejects command notifications before compact", () => {
  const recoveredThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      {
        ...makeTurn("turn-recovered", [
          {
            ...makeCompactItem("compact-1"),
            completedAtMs: 12_000,
          },
          makeUserMessage("user-after-compact", "continue after restart"),
        ]),
        status: "running" as const,
        startedAt: null,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = updateThreadItem(
    recoveredThread,
    "turn-stale-command-notification",
    makeCommandNotification({
      id: "cmd-old:notification:exit",
      commandItemId: "cmd-old",
      createdAtMs: 11_000,
    }),
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "user-after-compact"],
  );
});

test("recovered compact thread keeps snapshotted second live user turn and later output visible", () => {
  const recoveredThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      {
        ...makeTurn("turn-recovered", [
          {
            ...makeCompactItem("compact-1"),
            completedAtMs: 12_000,
          },
          makeEmptyCompactionInitContextItem("ctx-1"),
          makeUserMessage("user-recovery", "recover after restart"),
        ]),
        status: "running" as const,
        startedAt: null,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const withSecondUser = updateThreadTurnSnapshot(recoveredThread, {
    ...makeTurn("turn-second-user", [
      makeUserMessage("user-second", "compact feedback follow-up"),
    ]),
    status: "running",
    startedAt: null,
    completedAt: null,
    durationMs: null,
  });
  const withAssistant = appendAgentDelta(
    withSecondUser,
    "turn-second-user",
    "assistant-second",
    "working on the compact display fix",
  );
  const updated = updateThreadItem(
    withAssistant,
    "turn-second-user",
    makeCommandExecution({
      id: "tool-second",
      command: "pnpm test",
    }),
  );
  const conversation = buildConversationState(updated);

  assert.deepEqual(
    updated.turns.map((turn) => [turn.id, turn.items.map((item) => item.id)]),
    [
      ["turn-recovered", ["compact-1", "ctx-1", "user-recovery"]],
      ["turn-second-user", ["user-second", "assistant-second", "tool-second"]],
    ],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["ctx-1", "context"],
      ["user-recovery", "mcpInput"],
      ["assistant-second", "message"],
      ["tool-second", "tool"],
    ],
  );
  assert.ok(
    conversation.entries.some(
      (entry) =>
        entry.id === "user-second" &&
        entry.text === "compact feedback follow-up",
    ),
  );
});

test("recovered compact thread accepts second live user turn snapshot", () => {
  const recoveredThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      {
        ...makeTurn("turn-recovered", [
          {
            ...makeCompactItem("compact-1"),
            completedAtMs: 12_000,
          },
          makeEmptyCompactionInitContextItem("ctx-1"),
          makeUserMessage("user-recovery", "recover after restart"),
        ]),
        status: "running" as const,
        startedAt: null,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;
  const secondUserTurn = {
    ...makeTurn("turn-second-user", [
      makeUserMessage("user-second", "compact feedback follow-up"),
    ]),
    status: "running" as const,
    startedAt: null,
    completedAt: null,
    durationMs: null,
  } satisfies Turn;

  const updated = updateThreadTurnSnapshot(recoveredThread, secondUserTurn);
  const conversation = buildConversationState(updated);

  assert.deepEqual(
    updated.turns.map((turn) => [turn.id, turn.items.map((item) => item.id)]),
    [
      ["turn-recovered", ["compact-1", "ctx-1", "user-recovery"]],
      ["turn-second-user", ["user-second"]],
    ],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["ctx-1", "context"],
      ["user-recovery", "mcpInput"],
    ],
  );
});

test("non-active compact head rejects untimed missing-turn user items", () => {
  const compactedThread = {
    ...makeThread(),
    turns: [
      makeTurn("turn-compact", [
        {
          ...makeCompactItem("compact-1"),
          completedAtMs: 12_000,
        },
      ]),
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = updateThreadItem(
    compactedThread,
    "turn-old-user",
    makeUserMessage("old-user", "old request"),
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1"],
  );
});

test("active compact head rejects missing-turn user item at compact boundary", () => {
  const compactedThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      makeTurn("turn-compact", [
        {
          ...makeCompactItem("compact-1"),
          completedAtMs: 12_000,
        },
      ]),
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = updateThreadItem(
    compactedThread,
    "turn-old-user",
    makeUserMessage("old-user", "old request"),
    { completedAtMs: 12_000 },
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1"],
  );
});

test("active compact thread rejects untimed command but shows child input on the recipient consumption turn", () => {
  const threadAfterUser = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      makeTurn("turn-compact", [
        {
          ...makeCompactItem("compact-1"),
          completedAtMs: 12_000,
        },
        makeAgentMessage("compact-1:summary", "compact summary"),
        makeCompactionInitContextItem("ctx-1"),
      ]),
      {
        ...makeTurn("turn-user", [
          makeUserMessage("user-after-compact", "continue optimizing"),
        ]),
        status: "running" as const,
        startedAt: null,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;
  const command = makeCommandExecution({
    id: "cmd-after-compact",
    command: "pnpm test",
  });
  const childCompletion = makeCollabStatusItem("child-after-compact");

  const withCommand = updateThreadItem(
    threadAfterUser,
    "turn-command",
    command,
  );
  assert.equal(withCommand, threadAfterUser);
  // Native producer emits the recipient's consuming TurnContext, not the child source turn.
  const updated = updateThreadItem(withCommand, "turn-user", childCompletion, {
    completedAtMs: 12_001,
    syntheticTurnStatus: "completed",
  });
  const repeated = updateThreadItem(updated, "turn-user", childCompletion, {
    completedAtMs: 12_001,
    syntheticTurnStatus: "completed",
  });
  const entries = buildConversationEntries(repeated);

  assert.deepEqual(
    repeated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    [
      "compact-1",
      "compact-1:summary",
      "ctx-1",
      "user-after-compact",
      "child-after-compact",
    ],
  );
  assert.deepEqual(
    entries.map((entry) => entry.id),
    ["compact-1", "compact-1:summary", "ctx-1", "user-after-compact", "child-after-compact"],
  );
  assert.deepEqual(repeated.lifecycleStatus, threadAfterUser.lifecycleStatus);
  assert.deepEqual(
    entries.filter(entry => entry.id === "child-after-compact").map(entry => ({
      turnId: entry.turnId, kind: entry.kind, category: entry.toolCategory, status: entry.toolStatus,
    })),
    [{ turnId: "turn-user", kind: "tool", category: "childCompletion", status: "completed" }],
  );
});

test("active compact thread keeps untimed child completion on the in-flight turn", () => {
  const threadAfterUser = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      makeTurn("turn-compact", [
        {
          ...makeCompactItem("compact-1"),
          completedAtMs: 12_000,
        },
      ]),
      {
        ...makeTurn("turn-user", [
          makeUserMessage("user-after-compact", "continue optimizing"),
        ]),
        status: "running" as const,
        startedAt: null,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = updateThreadItem(
    threadAfterUser,
    "turn-old-child",
    makeCollabStatusItem("old-child-completion"),
    { syntheticTurnStatus: "completed" },
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "user-after-compact", "old-child-completion"],
  );
});

test("active compact thread rejects untimed missing-turn command despite later turn", () => {
  const threadAfterTimestampedTurn = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      makeTurn("turn-compact", [
        {
          ...makeCompactItem("compact-1"),
          completedAtMs: 12_000,
        },
      ]),
      {
        ...makeTurn("turn-user", [
          makeUserMessage("user-after-compact", "continue optimizing"),
        ]),
        status: "running" as const,
        startedAt: 13,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = updateThreadItem(
    threadAfterTimestampedTurn,
    "turn-old-command",
    makeCommandExecution({ id: "old-command" }),
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "user-after-compact"],
  );
});

test("active compact thread rejects missing-turn live item at compact boundary", () => {
  const threadAfterUser = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      makeTurn("turn-compact", [
        {
          ...makeCompactItem("compact-1"),
          completedAtMs: 12_000,
        },
      ]),
      {
        ...makeTurn("turn-user", [
          makeUserMessage("user-after-compact", "continue optimizing"),
        ]),
        status: "running" as const,
        startedAt: null,
        completedAt: null,
        durationMs: null,
      },
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = updateThreadItem(
    threadAfterUser,
    "turn-old",
    makeCommandExecution({ id: "old-command" }),
    { completedAtMs: 12_000 },
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "user-after-compact"],
  );
});

test("late compact summary notification creates the canonical summary message", () => {
  const compactedThread = updateThreadItem(
    makeThread(),
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  const updated = updateThreadItem(
    compactedThread,
    "turn-compact",
    makeAgentMessage(
      "compact-1:summary",
      "summary from compacted item message",
    ),
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary"],
  );
  assert.equal(
    updated.turns[0]?.items[0]?.type === "contextCompaction"
      ? (updated.turns[0].items[0].summary ?? null)
      : null,
    null,
  );
  assert.equal(
    updated.turns[0]?.items[1]?.type === "agentMessage"
      ? updated.turns[0].items[1].text
      : null,
    "summary from compacted item message",
  );
});

test("late compact summary delta updates the typed summary message", () => {
  const compactedThread = updateThreadItem(
    makeThread(),
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  const updated = appendAgentDelta(
    compactedThread,
    "turn-compact",
    "compact-1:summary",
    "streamed compact summary",
  );
  const lateOrdinaryDelta = appendAgentDelta(
    compactedThread,
    "turn-compact",
    "ordinary-agent",
    "old ordinary delta",
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) =>
      turn.items.map((item) => [
        item.id,
        item.type === "agentMessage" ? item.text : "",
      ]),
    ),
    [
      ["compact-1", ""],
      ["compact-1:summary", "streamed compact summary"],
    ],
  );
  assert.deepEqual(
    lateOrdinaryDelta.turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    ["compact-1", "ordinary-agent"],
  );
});

test("late compact summary delta targets the marker turn by typed identity", () => {
  const compactedThread = updateThreadItem(
    makeThread(),
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  const updated = appendAgentDelta(
    compactedThread,
    "missing-compact-turn",
    "compact-1:summary",
    "streamed compact summary",
  );
  const ordinaryDelta = appendAgentDelta(
    compactedThread,
    "missing-compact-turn",
    "ordinary-agent",
    "old ordinary delta",
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) =>
      turn.items.map((item) => [
        item.id,
        item.type === "agentMessage" ? item.text : "",
      ]),
    ),
    [
      ["compact-1", ""],
      ["compact-1:summary", "streamed compact summary"],
    ],
  );
  assert.deepEqual(
    ordinaryDelta.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1"],
  );
});

test("late backend compact message summary can arrive from a missing turn", () => {
  const compactedThread = updateThreadItem(
    makeThread(),
    "turn-compact",
    makeCompactItem("compact-1"),
  );

  const updated = updateThreadItem(
    compactedThread,
    "missing-compact-turn",
    makeAgentMessage(
      "compact-1:summary",
      "summary from compacted item message",
    ),
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "compact-1:summary"],
  );
  assert.equal(
    updated.turns[0]?.items[1]?.type === "agentMessage"
      ? updated.turns[0].items[1].text
      : null,
    "summary from compacted item message",
  );
});

test("segment compact head rejects assistant delta without a live turn snapshot", () => {
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 2_000,
  } satisfies ThreadItem;
  const segmentLoadedThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
    turns: [makeTurn("turn-compact", [compact])],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = appendAgentDelta(
    segmentLoadedThread,
    "turn-live",
    "live-agent",
    "new live response",
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1"],
  );
});

test("active compact head accepts in-flight user turn snapshot as a live landing point", () => {
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 2_000,
  } satisfies ThreadItem;
  const segmentLoadedThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
    turns: [makeTurn("turn-compact", [compact])],
    stats: { compactionCount: 1 },
  } satisfies Thread;
  const userTurn = {
    ...makeTurn("turn-live", [makeUserMessage("user-live", "new request")]),
    status: "running",
    startedAt: null,
    completedAt: null,
  } satisfies Turn;

  const updated = updateThreadTurnSnapshot(segmentLoadedThread, userTurn);

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "user-live"],
  );
  assert.equal(updated.turns.at(-1)?.id, "turn-live");
});

test("late compact turn snapshot preserves existing live follow-up cells", () => {
  const liveFollowupThread = {
    ...makeThread(),
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
    turns: [
      {
        ...makeTurn("turn-live", [
          makeUserMessage("user-live", "new request after compact starts"),
        ]),
        status: "running",
        startedAt: null,
        completedAt: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;
  const compactTurn = {
    ...makeTurn("turn-compact", [
      makeAgentMessage("stale-agent", "old assistant output"),
      {
        ...makeCompactItem("compact-1"),
        completedAtMs: 2_000,
      },
      makeAgentMessage("compact-1:summary", "compact summary"),
      makeCompactionInitContextItem("ctx-1"),
    ]),
    startedAt: null,
    completedAt: null,
    durationMs: null,
  } satisfies Turn;

  const updated = updateThreadTurnSnapshot(liveFollowupThread, compactTurn);
  const conversation = buildConversationState(updated);

  assert.deepEqual(
    updated.turns.map((turn) => [turn.id, turn.items.map((item) => item.id)]),
    [
      [
        "turn-compact",
        ["stale-agent", "compact-1", "compact-1:summary", "ctx-1"],
      ],
      ["turn-live", ["user-live"]],
    ],
  );
  assert.deepEqual(
    conversation.cells.map((cell) => [cell.id, cell.kind]),
    [
      ["compact-1", "compact"],
      ["compact-1:summary", "message"],
      ["ctx-1", "context"],
      ["user-live", "mcpInput"],
    ],
  );
  assert.equal(conversation.cells[1]?.entries[0]?.text, "compact summary");
  assert.equal(
    conversation.cells
      .flatMap((cell) => cell.entries)
      .map((entry) => entry.id)
      .includes("stale-agent"),
    false,
  );
});

test("non-active compact head rejects untimed missing user turn snapshots", () => {
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 2_000,
  } satisfies ThreadItem;
  const segmentLoadedThread = {
    ...makeThread(),
    turns: [makeTurn("turn-compact", [compact])],
    stats: { compactionCount: 1 },
  } satisfies Thread;
  const oldUserTurn = {
    ...makeTurn("turn-old", [makeUserMessage("user-old", "old request")]),
    startedAt: null,
    completedAt: null,
  } satisfies Turn;

  const updated = updateThreadTurnSnapshot(segmentLoadedThread, oldUserTurn);

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1"],
  );
});

test("compact head replays pending live user item when snapshot arrives later", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItem(
      thread,
      "turn-live",
      makeUserMessage("user-live", "new request"),
      {
        completedAtMs: 3_000,
      },
    ),
  );
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 2_000,
  } satisfies ThreadItem;
  const snapshot = {
    ...makeThread(),
    turns: [makeTurn("turn-compact", [compact])],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = applyPendingThreadUpdates(snapshot, pendingUpdates);

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "user-live"],
  );
});

test("segment compact head rejects a delta for an archived missing turn", () => {
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 2_000,
  } satisfies ThreadItem;
  const segmentLoadedThread = {
    ...makeThread(),
    turns: [makeTurn("turn-compact", [compact])],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const updated = appendAgentDelta(
    segmentLoadedThread,
    "turn-old",
    "old-agent",
    "late old response",
  );

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1"],
  );
});

test("segment compact head accepts later live inter-agent followup item", () => {
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 2_000,
  } satisfies ThreadItem;
  const segmentLoadedThread = {
    ...makeThread(),
    turns: [makeTurn("turn-compact", [compact])],
    stats: { compactionCount: 1 },
  } satisfies Thread;
  const followup = {
    type: "collabAgentMessage",
    id: "followup-1",
    operation: "followupTask",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    otherRecipientPaths: [],
    content: "typed status update",
    triggerTurn: true,
  } satisfies ThreadItem;

  const updated = updateThreadItem(segmentLoadedThread, "turn-live", followup, {
    completedAtMs: 3_000,
  });

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "followup-1"],
  );
  assert.equal(updated.turns.at(-1)?.id, "turn-live");
});

test("same-turn items arriving after the compact marker remain typed facts", () => {
  const compactedThread = updateThreadItem(
    {
      ...makeThread(),
      turns: [
        makeTurn("turn-compact", [
          makeAgentMessage("compact-summary", "summarizing old context"),
        ]),
      ],
    },
    "turn-compact",
    {
      ...makeCompactItem("compact-1"),
      completedAtMs: 12_000,
    },
  );

  const equalBoundaryThread = updateThreadItem(
    compactedThread,
    "turn-compact",
    makeAgentMessage("ordinary-agent", "late ordinary completion"),
    { completedAtMs: 12_000 },
  );
  const afterBoundaryThread = updateThreadItem(
    compactedThread,
    "turn-compact",
    makeAgentMessage("after-compact", "new item after compact"),
    { startedAtMs: 12_001 },
  );

  assert.deepEqual(
    equalBoundaryThread.turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    ["compact-summary", "compact-1", "ordinary-agent"],
  );
  assert.deepEqual(
    afterBoundaryThread.turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    ["compact-summary", "compact-1", "after-compact"],
  );
});

test("compact threads reject notifications timestamped before the boundary", () => {
  const compactedThread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("turn-old", [makeAgentMessage("old-agent", "old answer")]),
        makeTurn("turn-compact", [
          { ...makeCompactItem("compact-1"), completedAtMs: 2_000 },
          makeInitContextItem("ctx-1"),
          makeAgentMessage("after-compact", "continued"),
        ]),
      ],
    }),
  )[0]!;

  const lateOldTurnThread = updateThreadItem(compactedThread, "turn-old", {
    ...makeAgentMessage("old-agent", "late old completion"),
    completedAtMs: 1_000,
  });

  assert.deepEqual(
    lateOldTurnThread.turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    ["compact-1", "ctx-1", "after-compact"],
  );
});

test("pending old-turn updates do not diverge from a fresh compact reload", () => {
  const pendingUpdates = new Map<string, ThreadUpdate[]>();
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItem(
      thread,
      "turn-old",
      makeAgentMessage("old-agent", "late old completion"),
      { completedAtMs: 1_000 },
    ),
  );
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    appendAgentDelta(thread, "turn-old", "old-agent", "late old delta"),
  );
  const freshReload = {
    ...makeThread(),
    turns: [
      makeTurn("turn-compact", [
        { ...makeCompactItem("compact-1"), completedAtMs: 2_000 },
        makeInitContextItem("ctx-1"),
        makeAgentMessage("after-compact", "continued"),
      ]),
    ],
    stats: { compactionCount: 1 },
  } satisfies Thread;

  const liveProjection = applyPendingThreadUpdates(freshReload, pendingUpdates);

  assert.deepEqual(liveProjection.turns, freshReload.turns);
  assert.equal(pendingUpdates.size, 0);
});

test("compact threads treat non-matching compact-summary ids as ordinary output", () => {
  const compactedThread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("turn-compact", [
          makeCompactItem("compact-1"),
          makeInitContextItem("ctx-1"),
          makeAgentMessage("after-compact", "continued"),
        ]),
      ],
    }),
  )[0]!;

  const lateLegacySummaryThread = updateThreadItem(
    compactedThread,
    "missing-compact-turn",
    makeAgentMessage("compact-summary", "late legacy summary"),
  );
  const lateTimestampedLegacySummaryThread = updateThreadItem(
    compactedThread,
    "missing-compact-turn",
    makeAgentMessage("compact-summary", "late timestamped legacy summary"),
    { startedAtMs: 99_000 },
  );

  assert.deepEqual(
    lateLegacySummaryThread.turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    ["compact-1", "ctx-1", "after-compact"],
  );
  assert.deepEqual(
    lateTimestampedLegacySummaryThread.turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    ["compact-1", "ctx-1", "after-compact", "compact-summary"],
  );
});

test("late old turn lifecycle does not revive compacted facts", () => {
  const compactedThread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("turn-old", [makeAgentMessage("old-agent", "old answer")]),
        makeTurn("turn-compact", [makeCompactItem("compact-1")]),
      ],
    }),
  )[0]!;

  const lifecycleThread = updateThreadTurnLifecycle(compactedThread, {
    ...makeTurn("turn-old", []),
    status: "running",
    completedAt: null,
    durationMs: null,
  });
  const lateOldItemThread = updateThreadItem(
    lifecycleThread,
    "turn-old",
    makeAgentMessage("old-agent", "late old completion"),
  );

  assert.deepEqual(
    lateOldItemThread.turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    ["compact-1"],
  );
});

test("compacted threads can still create later turns with timestamps after the compact boundary", () => {
  const compactedThread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("turn-old", [makeAgentMessage("old-agent", "old answer")]),
        makeTurn("turn-compact", [makeCompactItem("compact-1")]),
      ],
    }),
  )[0]!;

  const lifecycleThread = updateThreadTurnLifecycle(compactedThread, {
    ...makeTurn("turn-new", []),
    status: "running",
    startedAt: 20,
    completedAt: null,
    durationMs: null,
  });
  const withItemThread = updateThreadItem(
    lifecycleThread,
    "turn-new",
    makeAgentMessage("new-agent", "new answer"),
    { startedAtMs: 20_000 },
  );

  assert.deepEqual(
    withItemThread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["compact-1", "new-agent"],
  );
});

// 115ab5f3b2 routes collab completion notifications to the current in-flight
// turn (`activeTurn`) instead of rejecting them as pre-compact items, so the
// late child completion now survives into the conversation cells.
test("late child completion attaches to the active turn after compact", () => {
  const compactedThread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("turn-old", [makeAgentMessage("old-agent", "old answer")]),
        makeTurn("turn-compact", [makeCompactItem("compact-1")]),
      ],
    }),
  )[0]!;
  const activeThread = updateThreadTurnLifecycle(compactedThread, {
    ...makeTurn("turn-new", []),
    status: "running",
    startedAt: 20,
    completedAt: null,
    durationMs: null,
  });

  const lateCompletionThread = updateThreadItem(
    activeThread,
    "turn-old",
    makeCollabStatusItem("old-child-completion"),
  );

  assert.deepEqual(
    lateCompletionThread.turns.flatMap((turn) =>
      turn.items.map((item) => item.id),
    ),
    ["compact-1", "old-child-completion"],
  );
  assert.deepEqual(
    buildConversationState(lateCompletionThread).cells.map((cell) => cell.id),
    ["compact-1", "old-child-completion"],
  );
});

test("compact threads still update items retained after the compact marker", () => {
  const thread = updateThreadItem(
    {
      ...makeThread(),
      turns: [
        makeTurn("turn-compact", [
          makeCompactItem("compact-1"),
          makeAgentMessage("after-compact", "continued"),
        ]),
      ],
    },
    "turn-compact",
    makeAgentMessage("after-compact", "continued with more detail"),
  );
  const afterCompact = thread.turns[0]?.items[1];

  assert.equal(afterCompact?.type, "agentMessage");
  assert.equal(
    afterCompact?.type === "agentMessage" ? afterCompact.text : null,
    "continued with more detail",
  );
});

test("conversation projects only the active compact segment", () => {
  const archivedItems = Array.from({ length: 1_000 }, (_, index) =>
    makeUserMessage(`old-user-${index}`, `old request ${index}`),
  );
  const thread = upsertThread(
    [],
    pruneThreadToLatestCommittedCompaction({
      ...makeThread(),
      turns: [
        makeTurn("turn-old", [
          ...archivedItems,
          {
            type: "fileChange" as const,
            id: "old-file",
            changes: [{ path: "/tmp/archived.ts", kind: "modified" }],
            status: "completed",
          },
        ]),
        makeTurn("turn-compact", [
          {
            type: "fileChange" as const,
            id: "same-turn-pre-compact-file",
            changes: [{ path: "/tmp/same-turn-pre.ts", kind: "modified" }],
            status: "completed",
          },
          makeCompactItem("compact-1"),
          makeCompactionInitContextItem("ctx-1"),
          {
            type: "fileChange" as const,
            id: "same-turn-post-compact-file",
            changes: [{ path: "/tmp/same-turn-post.ts", kind: "modified" }],
            status: "completed",
          },
        ]),
        makeTurn("turn-active", [
          makeUserMessage("active-user", "active request"),
          {
            type: "fileChange" as const,
            id: "active-file",
            changes: [{ path: "/tmp/active.ts", kind: "modified" }],
            status: "completed",
          },
        ]),
      ],
    }),
  )[0]!;

  const conversation = buildConversationState(thread);

  assert.equal(thread.turns.length, 2);
  assert.deepEqual(
    thread.turns[0]?.items.map((item) => item.id),
    ["compact-1", "ctx-1", "same-turn-post-compact-file"],
  );
  assert.equal(conversation.flatItems.length, 5);
  assert.deepEqual(
    conversation.cells.map((cell) => cell.id),
    [
      "compact-1",
      "ctx-1",
      "same-turn-post-compact-file",
      "active-user",
      "active-file",
    ],
  );
});

test("mergeThreadSnapshot preserves an in-flight turn missing from a stale snapshot", () => {
  const existing = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "collabAgentMessage" as const,
            id: "item-1",
            operation: "sendMessage",
            senderThreadId: "thread-2",
            senderPath: "/root/worker",
            recipientThreadId: "thread-1",
            recipientPath: "/root",
            otherRecipientPaths: [],
            content: "new backend message",
            triggerTurn: true,
          },
        ],
        itemsView: "full" as const,
        status: "running" as const,
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  const merged = mergeThreadSnapshot(existing, {
    ...makeThread(),
    turns: [],
  });

  assert.deepEqual(merged.turns, existing.turns);
});

test("mergeThreadSnapshot inserts retained local turns by timestamp", () => {
  const oldLocalTurn: Turn = {
    id: "local-old-turn",
    items: [
      {
        type: "agentMessage",
        id: "local-old-item",
        text: "older local item",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 100,
    completedAt: 120,
    durationMs: 20_000,
  };
  const newerReadTurn: Turn = {
    id: "read-new-turn",
    items: [
      {
        type: "agentMessage",
        id: "read-new-item",
        text: "newer persisted item",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 200,
    completedAt: 220,
    durationMs: 20_000,
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [oldLocalTurn],
    },
    {
      ...makeThread(),
      turns: [newerReadTurn],
    },
  );

  assert.deepEqual(
    merged.turns.map((turn) => turn.id),
    ["local-old-turn", "read-new-turn"],
  );
});

test("mergeThreadSnapshot preserves init context when a started snapshot omits turns", () => {
  const initContextTurn: Turn = {
    id: "turn-init",
    items: [
      {
        type: "injectedContext",
        id: "ctx-1",
        title: "Init Context",
        preview: "Developer",
        sections: [
          {
            label: "Developer",
            text: "Agent type file body: always inspect the active task.",
          },
        ],
      },
    ],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 1,
    completedAt: 2,
    durationMs: 1000,
  };
  const existing = {
    ...makeThread(),
    turns: [initContextTurn],
  };

  const merged = mergeThreadSnapshot(existing, {
    ...makeThread(),
    turns: [],
  });

  assert.deepEqual(merged.turns, [initContextTurn]);
  assert.deepEqual(buildConversationEntries(merged), []);
});

test("mergeThreadSnapshot preserves same-content in-flight items with different ids", () => {
  const restoredTurn = {
    id: "restored-turn",
    items: [
      {
        type: "collabAgentMessage" as const,
        id: "restored-item",
        operation: "sendMessage",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: "same backend message",
        triggerTurn: true,
      },
    ],
    itemsView: "full" as const,
    status: "running" as const,
    error: null,
    startedAt: 10,
    completedAt: null,
    durationMs: null,
  };
  const readTurn = {
    ...restoredTurn,
    id: "read-turn",
    items: [
      {
        ...restoredTurn.items[0],
        id: "read-item",
      },
    ],
    status: "completed" as const,
    completedAt: 12,
    durationMs: 2000,
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [restoredTurn],
    },
    {
      ...makeThread(),
      turns: [readTurn],
    },
  );

  assert.deepEqual(merged.turns, [readTurn, restoredTurn]);
});

test("mergeThreadSnapshot preserves same-content completed live agent turns with different ids", () => {
  const liveDelta = appendAgentDelta(
    makeThread(),
    "live-turn",
    "live-item",
    "same response",
  );
  const completedLive = updateThreadTurn(liveDelta, {
    id: "live-turn",
    items: [],
    itemsView: "notLoaded",
    status: "completed",
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  });
  const readTurn = {
    id: "read-turn",
    items: [
      {
        type: "agentMessage" as const,
        id: "read-item",
        text: "same response",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };

  const merged = mergeThreadSnapshot(completedLive, {
    ...makeThread(),
    turns: [readTurn],
  });

  assert.deepEqual(merged.turns, [readTurn, completedLive.turns[0]]);
});

test("mergeThreadSnapshot preserves same-content live child completion with different ids", () => {
  const liveItem: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "live-completion",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };
  const liveThread = updateThreadItem(makeThread(), "live-turn", liveItem, {
    completedAtMs: 3_000,
    syntheticTurnStatus: "completed",
  });
  const readTurn = {
    id: "read-turn",
    items: [
      {
        ...liveItem,
        id: "read-completion",
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 3,
    completedAt: 3,
    durationMs: null,
  };

  const merged = mergeThreadSnapshot(liveThread, {
    ...makeThread(),
    turns: [readTurn],
  });

  assert.deepEqual(merged.turns, [readTurn, liveThread.turns[0]]);
});

test("mergeThreadSnapshot preserves completed full agent turns with matching content", () => {
  const liveTurn = {
    id: "live-turn",
    items: [
      {
        type: "agentMessage" as const,
        id: "live-item",
        text: "same response",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
  const readTurn = {
    ...liveTurn,
    id: "read-turn",
    items: [
      {
        ...liveTurn.items[0],
        id: "read-item",
      },
    ],
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [liveTurn],
    },
    {
      ...makeThread(),
      turns: [readTurn],
    },
  );

  assert.deepEqual(merged.turns, [readTurn, liveTurn]);
});

test("mergeThreadSnapshot preserves every same-content item with a distinct id", () => {
  const restoredTurn = {
    id: "restored-turn",
    items: [
      {
        type: "agentMessage" as const,
        id: "restored-item-1",
        text: "same response",
        phase: null,
        memoryCitation: null,
      },
      {
        type: "agentMessage" as const,
        id: "restored-item-2",
        text: "same response",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full" as const,
    status: "running" as const,
    error: null,
    startedAt: 10,
    completedAt: null,
    durationMs: null,
  };
  const readTurn = {
    ...restoredTurn,
    id: "read-turn",
    items: [
      {
        ...restoredTurn.items[0],
        id: "read-item",
      },
    ],
    status: "completed" as const,
    completedAt: 12,
    durationMs: 2000,
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [restoredTurn],
    },
    {
      ...makeThread(),
      turns: [readTurn],
    },
  );

  assert.deepEqual(merged.turns, [readTurn, restoredTurn]);
});

test("mergeThreadSnapshot preserves distinct in-flight items with matching content", () => {
  const readTurn = {
    id: "read-turn",
    items: [
      {
        type: "collabAgentMessage" as const,
        id: "read-item",
        operation: "sendMessage",
        senderThreadId: "thread-2",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        otherRecipientPaths: [],
        content: "same backend message",
        triggerTurn: true,
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
  const liveTurn = {
    ...readTurn,
    id: "live-turn",
    items: [
      {
        ...readTurn.items[0],
        id: "live-item",
      },
    ],
    status: "running" as const,
    startedAt: 20,
    completedAt: null,
    durationMs: null,
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [liveTurn],
    },
    {
      ...makeThread(),
      turns: [readTurn],
    },
  );

  assert.deepEqual(merged.turns, [readTurn, liveTurn]);
});

test("mergeThreadSnapshot reconciles live and read user messages by stable item id", () => {
  const prompt =
    "Morpheus 已恢复预期的 Runtime Capsule 重启请求 restart-1；该请求已完成。";
  const liveTurn = {
    id: "live-recovery-turn",
    items: [
      {
        type: "userMessage" as const,
        id: "backend-user-message",
        content: [{ type: "text" as const, text: prompt }],
      },
    ],
    itemsView: "full" as const,
    status: "running" as const,
    error: null,
    startedAt: 10,
    completedAt: null,
    durationMs: null,
  };
  const readTurn = {
    id: "read-recovery-turn",
    items: [
      {
        type: "userMessage" as const,
        id: "backend-user-message",
        content: [{ type: "text" as const, text: prompt }],
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [liveTurn],
    },
    {
      ...makeThread(),
      turns: [readTurn],
    },
  );

  assert.deepEqual(
    merged.turns.flatMap((turn) =>
      turn.items.flatMap((item) =>
        item.type === "userMessage" ? [item.id] : [],
      ),
    ),
    ["backend-user-message"],
  );
  assert.deepEqual(
    buildConversationEntries(merged)
      .filter(
        (entry) =>
          entry.kind === "mcpInput" &&
          entry.mcpInput?.source?.kind === "client",
      )
      .map((entry) => entry.text),
    [prompt],
  );
});

test("mergeThreadSnapshot preserves same-text user messages with distinct ids", () => {
  const prompt =
    "Morpheus 已恢复预期的 Runtime Capsule 重启请求 call_same；该请求已完成。";
  const existingRecoveryTurn = {
    id: "completed-local-recovery-turn",
    items: [
      {
        type: "userMessage" as const,
        id: "runtime-restart-recovery:call_same",
        content: [{ type: "text" as const, text: prompt }],
      },
      {
        type: "commandExecution" as const,
        id: "cmd-audit",
        command: "audit recovery text",
        cwd: "/tmp",
        status: "completed" as const,
        notifyOn: null,
        aggregatedOutput: `${prompt}\n`,
        exitCode: 0,
        durationMs: 10,
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
  const readTurn = {
    id: "read-recovery-turn",
    items: [
      {
        type: "userMessage" as const,
        id: "backend-user-message",
        content: [{ type: "text" as const, text: prompt }],
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [existingRecoveryTurn],
    },
    {
      ...makeThread(),
      turns: [readTurn],
    },
  );

  assert.deepEqual(
    merged.turns.flatMap((turn) =>
      turn.items.flatMap((item) =>
        item.type === "userMessage" ? [item.id] : [],
      ),
    ),
    ["backend-user-message", "runtime-restart-recovery:call_same"],
  );
  assert.deepEqual(
    merged.turns.flatMap((turn) =>
      turn.items.flatMap((item) =>
        item.type === "commandExecution" ? [item.id] : [],
      ),
    ),
    ["cmd-audit"],
  );
  assert.deepEqual(
    buildConversationEntries(merged)
      .filter(
        (entry) =>
          entry.kind === "mcpInput" &&
          entry.mcpInput?.source?.kind === "client",
      )
      .map((entry) => entry.text),
    [prompt, prompt],
  );
});

test("mergeThreadSnapshot preserves independent same-text user messages", () => {
  const prompt = "same user text";
  const liveTurn = {
    id: "live-user-turn",
    items: [
      {
        type: "userMessage" as const,
        id: "live-user-message",
        content: [{ type: "text" as const, text: prompt }],
      },
    ],
    itemsView: "full" as const,
    status: "running" as const,
    error: null,
    startedAt: 20,
    completedAt: null,
    durationMs: null,
  };
  const readTurn = {
    id: "read-user-turn",
    items: [
      {
        type: "userMessage" as const,
        id: "read-user-message",
        content: [{ type: "text" as const, text: prompt }],
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };

  const merged = mergeThreadSnapshot(
    {
      ...makeThread(),
      turns: [liveTurn],
    },
    {
      ...makeThread(),
      turns: [readTurn],
    },
  );

  assert.deepEqual(
    merged.turns.flatMap((turn) =>
      turn.items.flatMap((item) =>
        item.type === "userMessage" ? [item.id] : [],
      ),
    ),
    ["read-user-message", "live-user-message"],
  );
  assert.deepEqual(
    buildConversationEntries(merged)
      .filter(
        (entry) =>
          entry.kind === "mcpInput" &&
          entry.mcpInput?.source?.kind === "client",
      )
      .map((entry) => entry.text),
    [prompt, prompt],
  );
});

test("updateThreadTurn preserves in-flight items when a completed turn arrives with new ids", () => {
  const runningTurn = {
    id: "running-turn",
    items: [
      {
        type: "agentMessage" as const,
        id: "running-item",
        text: "same response",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full" as const,
    status: "running" as const,
    error: null,
    startedAt: 10,
    completedAt: null,
    durationMs: null,
  };
  const completedTurn = {
    ...runningTurn,
    id: "completed-turn",
    items: [
      {
        ...runningTurn.items[0],
        id: "completed-item",
      },
    ],
    status: "completed" as const,
    completedAt: 12,
    durationMs: 2000,
  };

  const updated = updateThreadTurn(
    {
      ...makeThread(),
      turns: [runningTurn],
    },
    completedTurn,
  );

  assert.deepEqual(updated.turns, [runningTurn, completedTurn]);
});

test("updateThreadTurn preserves placeholder delta turns when a completed turn arrives with new ids", () => {
  const placeholderThread = appendAgentDelta(
    makeThread(),
    "placeholder-turn",
    "placeholder-item",
    "same response",
  );
  const completedTurn = {
    id: "completed-turn",
    items: [
      {
        type: "agentMessage" as const,
        id: "completed-item",
        text: "same response",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };

  const updated = updateThreadTurn(placeholderThread, completedTurn);

  assert.deepEqual(updated.turns, [placeholderThread.turns[0], completedTurn]);
});

test("updateThreadTurn preserves distinct running items when appending a same-content turn from another time", () => {
  const completedTurn = {
    id: "completed-turn",
    items: [
      {
        type: "agentMessage" as const,
        id: "completed-item",
        text: "same response",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
  const runningTurn = {
    ...completedTurn,
    id: "running-turn",
    items: [
      {
        ...completedTurn.items[0],
        id: "running-item",
      },
    ],
    status: "running" as const,
    startedAt: 20,
    completedAt: null,
    durationMs: null,
  };

  const updated = updateThreadTurn(
    {
      ...makeThread(),
      turns: [runningTurn],
    },
    completedTurn,
  );

  assert.deepEqual(updated.turns, [runningTurn, completedTurn]);
});

test("appendAgentDelta preserves later same-content assistant turns", () => {
  const completedTurn = {
    id: "completed-turn",
    items: [
      {
        type: "agentMessage" as const,
        id: "completed-item",
        text: "same response",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full" as const,
    status: "completed" as const,
    error: null,
    startedAt: 10,
    completedAt: 12,
    durationMs: 2000,
  };
  const thread = {
    ...makeThread(),
    turns: [completedTurn],
  };

  const updated = appendAgentDelta(
    thread,
    "later-turn",
    "later-item",
    "same response",
  );

  assert.deepEqual(updated.turns, [
    completedTurn,
    {
      id: "later-turn",
      items: [
        {
          type: "agentMessage",
          id: "later-item",
          text: "same response",
          phase: null,
          memoryCitation: null,
        },
      ],
      itemsView: "full",
      status: "running",
      error: null,
      startedAt: null,
      completedAt: null,
      durationMs: null,
    },
  ]);
});

test("appendAgentDelta does not create active command monitor state", () => {
  const updated = appendAgentDelta(
    markThreadCommandExecutionRunning(makeThread()),
    "turn-agent",
    "agent-message-1",
    "working",
  );
  const analysis = buildThreadAnalysis(updated, 0);

  assert.deepEqual(updated.activeCommandItems, undefined);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, []);
});

test("mergeThreadSnapshot keeps the more complete in-flight agent message text", () => {
  const existingTurn = {
    id: "turn-1",
    items: [
      {
        type: "agentMessage" as const,
        id: "item-1",
        text: "hello world",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full" as const,
    status: "running" as const,
    error: null,
    startedAt: 1,
    completedAt: null,
    durationMs: null,
  };
  const readTurn = {
    ...existingTurn,
    items: [
      {
        ...existingTurn.items[0],
        text: "hello",
      },
    ],
  };
  const existing = {
    ...makeThread(),
    turns: [existingTurn],
  };

  const merged = mergeThreadSnapshot(existing, {
    ...makeThread(),
    turns: [readTurn],
  });

  assert.equal(merged.turns.length, 1);
  assert.equal(merged.turns[0]?.id, "turn-1");
  assert.deepEqual(merged.turns[0]?.items, existingTurn.items);
});

test("updateThreadItem preserves same-turn event-driven items with different ids", () => {
  const thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "eventDrivenTool" as const,
            id: "snapshot-item",
            tool: "fs_subscribe",
            title: "File watch triggered",
            text: "build.log changed",
            completedAtMs: 100,
          },
        ],
        itemsView: "full" as const,
        status: "running" as const,
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  const updated = updateThreadItem(thread, "turn-1", {
    type: "eventDrivenTool",
    id: "live-item",
    tool: "fs_subscribe",
    title: "File watch triggered",
    text: "build.log changed",
    completedAtMs: 200,
  });

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "eventDrivenTool",
      id: "snapshot-item",
      tool: "fs_subscribe",
      title: "File watch triggered",
      text: "build.log changed",
      completedAtMs: 100,
    },
    {
      type: "eventDrivenTool",
      id: "live-item",
      tool: "fs_subscribe",
      title: "File watch triggered",
      text: "build.log changed",
      completedAtMs: 200,
    },
  ]);
});

test("updateThreadItem preserves same-turn agent delta placeholder with completed item", () => {
  const thread = appendAgentDelta(
    makeThread(),
    "turn-1",
    "delta-item",
    "same response",
  );

  const updated = updateThreadItem(
    thread,
    "turn-1",
    {
      type: "agentMessage",
      id: "completed-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
    },
    { completedAtMs: 2_000 },
  );

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "agentMessage",
      id: "delta-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
    },
    {
      type: "agentMessage",
      id: "completed-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
      completedAtMs: 2_000,
    },
  ]);
});

test("updateThreadItem preserves same-turn agent delta text when completed item has a new id", () => {
  const thread = appendAgentDelta(makeThread(), "turn-1", "delta-item", "same");

  const updated = updateThreadItem(
    thread,
    "turn-1",
    {
      type: "agentMessage",
      id: "completed-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
    },
    { completedAtMs: 2_000 },
  );

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "agentMessage",
      id: "delta-item",
      text: "same",
      phase: null,
      memoryCitation: null,
    },
    {
      type: "agentMessage",
      id: "completed-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
      completedAtMs: 2_000,
    },
  ]);
});

test("updateThreadItem does not overwrite an existing agent message with a prefix-compatible item", () => {
  const thread = updateThreadItem(makeThread(), "turn-1", {
    type: "agentMessage",
    id: "first-item",
    text: "same",
    phase: null,
    memoryCitation: null,
  });

  const updated = updateThreadItem(
    thread,
    "turn-1",
    {
      type: "agentMessage",
      id: "second-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
    },
    { completedAtMs: 3_000 },
  );

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "agentMessage",
      id: "first-item",
      text: "same",
      phase: null,
      memoryCitation: null,
    },
    {
      type: "agentMessage",
      id: "second-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
      completedAtMs: 3_000,
    },
  ]);
});

test("updateThreadItem preserves same-text agent messages unless the existing item is a delta placeholder", () => {
  const thread = updateThreadItem(makeThread(), "turn-1", {
    type: "agentMessage",
    id: "first-item",
    text: "same response",
    phase: null,
    memoryCitation: null,
  });

  const updated = updateThreadItem(thread, "turn-1", {
    type: "agentMessage",
    id: "second-item",
    text: "same response",
    phase: null,
    memoryCitation: null,
  });

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "agentMessage",
      id: "first-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
    },
    {
      type: "agentMessage",
      id: "second-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
    },
  ]);
});

test("updateThreadItem preserves completed agent messages and matching delta placeholders", () => {
  const threadWithFirst = appendAgentDelta(
    makeThread(),
    "turn-1",
    "first-delta-item",
    "same response",
  );
  const thread = appendAgentDelta(
    threadWithFirst,
    "turn-1",
    "second-delta-item",
    "same",
  );

  const updated = updateThreadItem(
    thread,
    "turn-1",
    {
      type: "agentMessage",
      id: "completed-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
    },
    { completedAtMs: 3_000 },
  );

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "agentMessage",
      id: "first-delta-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
    },
    {
      type: "agentMessage",
      id: "second-delta-item",
      text: "same",
      phase: null,
      memoryCitation: null,
    },
    {
      type: "agentMessage",
      id: "completed-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
      completedAtMs: 3_000,
    },
  ]);
});

test("updateThreadItem preserves distinct completed agent messages with matching text", () => {
  const thread = updateThreadItem(
    makeThread(),
    "turn-1",
    {
      type: "agentMessage",
      id: "first-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
    },
    { completedAtMs: 2_000 },
  );

  const updated = updateThreadItem(
    thread,
    "turn-1",
    {
      type: "agentMessage",
      id: "second-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
    },
    { completedAtMs: 3_000 },
  );

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "agentMessage",
      id: "first-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
      completedAtMs: 2_000,
    },
    {
      type: "agentMessage",
      id: "second-item",
      text: "same response",
      phase: null,
      memoryCitation: null,
      completedAtMs: 3_000,
    },
  ]);
});

test("updateThreadItem preserves same-turn collab agent messages with different ids", () => {
  const thread = updateThreadItem(makeThread(), "turn-1", {
    type: "collabAgentMessage",
    id: "live-item",
    operation: "sendMessage",
    senderThreadId: "thread-2",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    otherRecipientPaths: [],
    content: "same backend message",
    triggerTurn: true,
  });

  const updated = updateThreadItem(thread, "turn-1", {
    type: "collabAgentMessage",
    id: "completed-item",
    operation: "sendMessage",
    senderThreadId: "thread-2",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    otherRecipientPaths: [],
    content: "same backend message",
    triggerTurn: true,
  });

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "collabAgentMessage",
      id: "live-item",
      operation: "sendMessage",
      senderThreadId: "thread-2",
      senderPath: "/root/worker",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      otherRecipientPaths: [],
      content: "same backend message",
      triggerTurn: true,
    },
    {
      type: "collabAgentMessage",
      id: "completed-item",
      operation: "sendMessage",
      senderThreadId: "thread-2",
      senderPath: "/root/worker",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      otherRecipientPaths: [],
      content: "same backend message",
      triggerTurn: true,
    },
  ]);
});

test("updateThreadItem preserves typed inter-agent content across legacy same-type updates", () => {
  const initial = updateThreadItem(makeThread(), "turn-1", {
    type: "collabAgentToolCall",
    id: "send-image",
    tool: "sendInput",
    status: "inProgress",
    senderThreadId: "thread-1",
    senderPath: "/root",
    receiverThreadIds: ["thread-2"],
    receiverPaths: ["/root/worker"],
    prompt: "[image:image-1]",
    contentParts: [
      {
        type: "image_ref",
        attachmentId: "image-1",
        imageUrl: null,
      },
    ],
    model: null,
    reasoningEffort: null,
    agentsStates: {},
  });

  const updated = updateThreadItem(initial, "turn-1", {
    type: "collabAgentToolCall",
    id: "send-image",
    tool: "sendInput",
    status: "completed",
    senderThreadId: "thread-1",
    senderPath: "/root",
    receiverThreadIds: ["thread-2"],
    receiverPaths: ["/root/worker"],
    prompt: "[image:image-1]",
    model: null,
    reasoningEffort: null,
    agentsStates: {},
  });

  assert.deepEqual(
    updated.turns[0]?.items[0]?.type === "collabAgentToolCall"
      ? updated.turns[0].items[0].contentParts
      : null,
    [
      {
        type: "image_ref",
        attachmentId: "image-1",
        imageUrl: null,
      },
    ],
  );
});

test("updateThreadItem never carries typed inter-agent content across item variants", () => {
  const initial = updateThreadItem(makeThread(), "turn-1", {
    type: "collabAgentMessage",
    id: "shared-id",
    operation: "followupTask",
    senderThreadId: "thread-2",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    otherRecipientPaths: [],
    content: "[image:image-1]",
    contentParts: [
      {
        type: "image_ref",
        attachmentId: "image-1",
        imageUrl: "data:image/png;base64,cG5n",
      },
    ],
    triggerTurn: true,
  });

  const updated = updateThreadItem(initial, "turn-1", {
    type: "agentMessage",
    id: "shared-id",
    text: "replacement",
    phase: null,
    memoryCitation: null,
  });

  assert.equal(updated.turns[0]?.items[0]?.type, "agentMessage");
  assert.equal("contentParts" in (updated.turns[0]?.items[0] ?? {}), false);
});

test("updateThreadItem preserves each context compaction marker", () => {
  const thread = updateThreadItem(makeThread(), "turn-1", {
    type: "contextCompaction",
    id: "first-item",
  });

  const updated = updateThreadItem(thread, "turn-1", {
    type: "contextCompaction",
    id: "second-item",
  });

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "contextCompaction",
      id: "first-item",
    },
    {
      type: "contextCompaction",
      id: "second-item",
    },
  ]);
});

test("updateThreadItem preserves repeated dynamic tool calls with matching content", () => {
  const thread = updateThreadItem(makeThread(), "turn-1", {
    type: "dynamicToolCall",
    id: "first-item",
    namespace: "functions",
    tool: "read",
    arguments: { path: "/tmp/file" },
    status: "completed",
    contentItems: [{ text: "same output" }],
    success: true,
    durationMs: 10,
  });

  const updated = updateThreadItem(thread, "turn-1", {
    type: "dynamicToolCall",
    id: "second-item",
    namespace: "functions",
    tool: "read",
    arguments: { path: "/tmp/file" },
    status: "completed",
    contentItems: [{ text: "same output" }],
    success: true,
    durationMs: 10,
  });

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "dynamicToolCall",
      id: "first-item",
      namespace: "functions",
      tool: "read",
      arguments: { path: "/tmp/file" },
      status: "completed",
      contentItems: [{ text: "same output" }],
      success: true,
      durationMs: 10,
    },
    {
      type: "dynamicToolCall",
      id: "second-item",
      namespace: "functions",
      tool: "read",
      arguments: { path: "/tmp/file" },
      status: "completed",
      contentItems: [{ text: "same output" }],
      success: true,
      durationMs: 10,
    },
  ]);
});

test("pending thread updates replay when the thread snapshot arrives", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItem(thread, "turn-1", {
      type: "collabAgentStatusUpdate",
      id: "subagent-complete",
      senderThreadId: "thread-child",
      senderPath: "/root/worker",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      lifecycleStatus: collabAgentLifecycleState("completed", "done", null),
    }),
  );

  const updated = applyPendingThreadUpdates(makeThread(), pendingUpdates);

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(updated.turns, [
    {
      id: "turn-1",
      items: [
        {
          type: "collabAgentStatusUpdate",
          id: "subagent-complete",
          senderThreadId: "thread-child",
          senderPath: "/root/worker",
          recipientThreadId: "thread-1",
          recipientPath: "/root",
          lifecycleStatus: collabAgentLifecycleState("completed", "done", null),
        },
      ],
      itemsView: "full",
      status: "running",
      error: null,
      startedAt: null,
      completedAt: null,
      durationMs: null,
    },
  ]);
});

test("uninitialized live command notifications replay after the thread snapshot arrives", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  let threads = [makeThread()];
  const initializedThreadIds = new Set<string>();
  const commandStart = makeCommandExecution({
    command: "rtk printf hello",
    cwd: "/tmp",
    status: "running",
    notifyOn: "output",
  });
  const commandEnd = {
    ...commandStart,
    status: "completed",
    aggregatedOutput: "hello",
    exitCode: 0,
    durationMs: 10,
  } satisfies CommandExecutionItem;
  const expectedCommandEnd = {
    ...commandEnd,
    completedAtMs: 2_000,
  } satisfies CommandExecutionItem;

  threads = applyOrQueueInitializedThreadUpdate(
    threads,
    initializedThreadIds,
    pendingUpdates,
    "thread-1",
    (thread) => updateThreadItem(thread, "turn-command", commandStart),
  );
  threads = applyOrQueueInitializedThreadUpdate(
    threads,
    initializedThreadIds,
    pendingUpdates,
    "thread-1",
    (thread) =>
      appendCommandExecutionDelta(thread, "turn-command", "cmd-1", "hello"),
  );
  threads = applyOrQueueInitializedThreadUpdate(
    threads,
    initializedThreadIds,
    pendingUpdates,
    "thread-1",
    (thread) =>
      updateThreadItem(thread, "turn-command", commandEnd, {
        completedAtMs: 2_000,
      }),
  );

  assert.equal(threads[0]?.turns.length, 0);
  assert.equal(pendingUpdates.get("thread-1")?.length, 3);

  const updated = applyPendingThreadUpdates(makeThread(), pendingUpdates);

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(updated.turns[0]?.items, [expectedCommandEnd]);
  assert.deepEqual(
    buildConversationEntries(updated).map((entry) => ({
      id: entry.id,
      role: entry.role,
      text: entry.text,
    })),
    [
      {
        id: "cmd-1",
        role: "system",
        text: "/tmp • exit 0",
      },
    ],
  );
});

test("initialized live thread updates apply immediately without pending queue", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  const commandStart: ThreadItem = {
    type: "commandExecution",
    id: "cmd-1",
    command: "rtk pwd",
    cwd: "/tmp",
    status: "running",
    aggregatedOutput: null,
    exitCode: null,
    durationMs: null,
  };

  const threads = applyOrQueueInitializedThreadUpdate(
    [makeThread()],
    new Set(["thread-1"]),
    pendingUpdates,
    "thread-1",
    (thread) => updateThreadItem(thread, "turn-command", commandStart),
  );

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(threads[0]?.turns[0]?.items, [commandStart]);
});

test("live command start marks stale completed snapshot active for monitors", () => {
  const commandStart = makeCommandExecution({
    command: "rtk tail -f /tmp/build.log",
    cwd: "/repo",
    notifyOn: "output",
  });
  const updated = updateThreadItem(
    markThreadCommandExecutionRunning(makeThread()),
    "turn-command",
    commandStart,
    { startedAtMs: 1_000 },
  );
  const analysis = buildThreadAnalysis(updated, 0);

  assert.deepEqual(updated.lifecycleStatus, {
    type: "active",
    activeFlags: ["running"],
  });
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, [
    {
      id: "cmd-1",
      subscriptionId: "cmd-1",
      kind: "command",
      label: "rtk tail -f /tmp/build.log",
      detail: "/repo",
      status: "Running",
      statusLabel: "Running",
      eventCount: 0,
      latestEvent: null,
    },
  ]);
});

test("live command completion removes active command monitor state", () => {
  const commandStart = makeCommandExecution({
    command: "rtk sleep 1",
    cwd: "/repo",
  });
  const commandEnd = {
    ...commandStart,
    status: "completed",
    aggregatedOutput: "",
    exitCode: 0,
    durationMs: 1000,
  } satisfies CommandExecutionItem;
  const running = updateThreadItem(
    markThreadCommandExecutionRunning(makeThread()),
    "turn-command",
    commandStart,
    { startedAtMs: 1_000 },
  );
  const completed = updateThreadItem(running, "turn-command", commandEnd, {
    completedAtMs: 2_000,
  });
  const analysis = buildThreadAnalysis(completed, 0);

  assert.deepEqual(completed.activeCommandItems, []);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, []);
});

test("mergeThreadSnapshot clears stale active command state when snapshot has none", () => {
  const commandStart = makeCommandExecution();
  const existing = {
    ...makeThread(),
    activeCommandItems: [commandStart],
  } satisfies Thread;
  const next = {
    ...makeThread(),
    updatedAt: 2,
    turns: [makeTurn("turn-1", [])],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(merged.activeCommandItems, []);
  assert.deepEqual(
    buildThreadAnalysis(merged, 0).monitors.sections[0]?.monitors,
    [],
  );
});

test("mergeThreadSnapshot preserves running active commands across active stale reads", () => {
  const commandStart = makeCommandExecution();
  const existing = {
    ...markThreadCommandExecutionRunning(makeThread()),
    activeCommandItems: [commandStart],
  } satisfies Thread;
  const next = {
    ...markThreadCommandExecutionRunning(makeThread()),
    updatedAt: 2,
    turns: [makeTurn("turn-1", [])],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(merged.activeCommandItems, [commandStart]);
  assert.deepEqual(
    buildThreadAnalysis(merged, 0).monitors.sections[0]?.monitors.map(
      (monitor) => monitor.label,
    ),
    ["rtk sleep 100"],
  );
});

test("mergeThreadSnapshot treats an explicit empty active read as authoritative", () => {
  const commandStart = makeCommandExecution();
  const existing = {
    ...markThreadCommandExecutionRunning(makeThread()),
    activeCommandItems: [commandStart],
  } satisfies Thread;
  const next = {
    ...markThreadCommandExecutionRunning(makeThread()),
    updatedAt: 2,
    turns: [makeTurn("turn-1", [])],
    activeCommandItems: [],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(merged.activeCommandItems, []);
  assert.deepEqual(
    buildThreadAnalysis(merged, 0).monitors.sections[0]?.monitors,
    [],
  );
});

test("normalizeThreadSnapshot drops legacy orphan command output placeholders", () => {
  const legacyPlaceholder: ThreadItem = {
    type: "commandExecution",
    id: "cmd-orphan",
    command: "Command output",
    cwd: "cwd pending",
    status: "inProgress",
    aggregatedOutput: "late output\n",
    exitCode: null,
    durationMs: null,
  };
  const realCommand = makeCommandExecution({
    id: "cmd-real",
    command: "pnpm test",
    cwd: "/repo",
    processId: "process-real",
  });
  const commandOutputNamedCommand = makeCommandExecution({
    id: "cmd-real-command-output",
    command: "Command output",
    cwd: "cwd pending",
    status: "inProgress",
    notifyOn: "output",
  });

  const normalized = normalizeThreadSnapshot({
    ...makeThread(),
    turns: [
      makeTurn("turn-1", [
        legacyPlaceholder,
        realCommand,
        commandOutputNamedCommand,
      ]),
      makeTurn("active-commands", [
        legacyPlaceholder,
        realCommand,
        commandOutputNamedCommand,
      ]),
    ],
    activeCommandItems: [
      legacyPlaceholder,
      realCommand,
      commandOutputNamedCommand,
    ],
  });

  assert.deepEqual(
    normalized.turns.map((turn) => turn.id),
    ["turn-1"],
  );
  assert.deepEqual(normalized.turns[0]?.items, [
    realCommand,
    commandOutputNamedCommand,
  ]);
  assert.deepEqual(normalized.activeCommandItems, [
    realCommand,
    commandOutputNamedCommand,
  ]);
  assert.deepEqual(
    buildConversationEntries(normalized).map((entry) => entry.id),
    ["cmd-real", "cmd-real-command-output"],
  );
});

test("normalizeThreadSnapshot fills canonical thread identity fields from legacy payloads", () => {
  const legacy = {
    ...makeThread(),
    id: "thread-legacy",
    sessionId: "runtime-tree-legacy",
    threadId: undefined,
    runtimeSessionId: undefined,
  } satisfies Thread;

  const normalizedLegacy = normalizeThreadSnapshot(legacy);

  assert.equal(normalizedLegacy.threadId, "thread-legacy");
  assert.equal(normalizedLegacy.runtimeSessionId, "runtime-tree-legacy");

  const canonical = normalizeThreadSnapshot({
    ...legacy,
    threadId: "thread-canonical",
    runtimeSessionId: "runtime-canonical",
  });

  assert.equal(canonical.threadId, "thread-canonical");
  assert.equal(canonical.runtimeSessionId, "runtime-canonical");
});

test("mergeThreadSnapshot preserves live active command items from thread read", () => {
  const commandStart = makeCommandExecution();
  const existing = {
    ...markThreadCommandExecutionRunning(makeThread()),
    activeCommandItems: [],
  } satisfies Thread;
  const next = {
    ...markThreadCommandExecutionRunning(makeThread()),
    updatedAt: 2,
    activeCommandItems: [commandStart],
  } satisfies Thread;

  const merged = mergeThreadSnapshot(existing, next);

  assert.deepEqual(merged.activeCommandItems, [commandStart]);
  assert.deepEqual(
    buildThreadAnalysis(merged, 0).monitors.sections[0]?.monitors,
    [
      {
        id: "cmd-1",
        subscriptionId: "cmd-1",
        kind: "command",
        label: "rtk sleep 100",
        detail: "/repo",
        status: "Running",
        statusLabel: "Running",
        eventCount: 0,
        latestEvent: null,
      },
    ],
  );
});

test("upsertThreadMetadataPreservingTurns applies live active command metadata", () => {
  const commandStart = makeCommandExecution();
  const existing = {
    ...markThreadCommandExecutionRunning(makeThread()),
    turns: [
      makeTurn("turn-1", [{ type: "userMessage", id: "msg-1", content: [] }]),
    ],
    activeCommandItems: [],
  } satisfies Thread;
  const metadata = {
    ...markThreadCommandExecutionRunning(makeThread()),
    updatedAt: 2,
    turns: [],
    activeCommandItems: [commandStart],
  } satisfies Thread;

  const [merged] = upsertThreadMetadataPreservingTurns([existing], metadata);

  assert.deepEqual(merged?.turns, existing.turns);
  assert.deepEqual(merged?.activeCommandItems, [commandStart]);
  assert.deepEqual(
    buildThreadAnalysis(merged!, 0).monitors.sections[0]?.monitors.map(
      (monitor) => monitor.label,
    ),
    ["rtk sleep 100"],
  );
});

test("compact thread keeps late command start as active command state", () => {
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 2_000,
  } satisfies ThreadItem;
  const commandStart = makeCommandExecution();
  const updated = updateThreadItem(
    markThreadCommandExecutionRunning({
      ...makeThread(),
      turns: [makeTurn("turn-compact", [compact])],
    }),
    "turn-old-command",
    commandStart,
    { startedAtMs: 3_000 },
  );
  const analysis = buildThreadAnalysis(updated, 0);

  assert.deepEqual(updated.activeCommandItems, [
    { ...commandStart, startedAtMs: 3_000 },
  ]);
  assert.deepEqual(
    analysis.monitors.sections[0]?.monitors.map((monitor) => monitor.label),
    [commandStart.command],
  );
});

test("compact-pruned late command delta does not create active command monitor state", () => {
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 2_000,
  } satisfies ThreadItem;
  const updated = appendCommandExecutionDelta(
    markThreadCommandExecutionRunning({
      ...makeThread(),
      turns: [makeTurn("turn-compact", [compact])],
    }),
    "turn-old-command",
    "cmd-1",
    "late output\n",
  );
  const analysis = buildThreadAnalysis(updated, 0);

  assert.deepEqual(updated.activeCommandItems, undefined);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, []);
});

test("compact turn command delta without existing command does not create placeholder monitor", () => {
  const compact = {
    ...makeCompactItem("compact-1"),
    completedAtMs: 2_000,
  } satisfies ThreadItem;
  const thread = markThreadCommandExecutionRunning({
    ...makeThread(),
    turns: [makeTurn("turn-compact", [compact])],
  });
  const updated = appendCommandExecutionDelta(
    thread,
    "turn-compact",
    "cmd-1",
    "late output\n",
  );
  const analysis = buildThreadAnalysis(updated, 0);

  assert.deepEqual(updated.turns, thread.turns);
  assert.deepEqual(updated.activeCommandItems, undefined);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, []);
});

test("live command delta before start does not create placeholder monitor", () => {
  const commandStart = makeCommandExecution({
    command: "rtk printf hello",
    cwd: "/tmp",
    notifyOn: "output",
  });

  const withDelta = appendCommandExecutionDelta(
    markThreadCommandExecutionRunning(makeThread()),
    "turn-command",
    "cmd-1",
    "hello\n",
  );
  const beforeStartAnalysis = buildThreadAnalysis(withDelta, 0);

  assert.deepEqual(withDelta.turns, []);
  assert.deepEqual(withDelta.activeCommandItems, undefined);
  assert.deepEqual(beforeStartAnalysis.monitors.sections[0]?.monitors, []);

  const withStart = updateThreadItem(withDelta, "turn-command", commandStart, {
    startedAtMs: 1_000,
  });
  const commandItems =
    withStart.turns[0]?.items.filter(
      (item) => item.type === "commandExecution",
    ) ?? [];
  const analysis = buildThreadAnalysis(withStart, 0);

  assert.equal(commandItems.length, 1);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, [
    {
      id: "cmd-1",
      subscriptionId: "cmd-1",
      kind: "command",
      label: "rtk printf hello",
      detail: "/tmp",
      status: "Running",
      statusLabel: "Running",
      eventCount: 0,
      latestEvent: null,
    },
  ]);
});

test("command delta does not create active placeholder when active command state is missing", () => {
  const thread = {
    ...markThreadCommandExecutionRunning(makeThread()),
    turns: [
      makeTurn("turn-command", [
        {
          ...makeCommandExecution({
            command: "rtk printf hello",
            cwd: "/tmp",
            notifyOn: "output",
          }),
        },
      ]),
    ],
    activeCommandItems: undefined,
  } satisfies Thread;

  const withDelta = appendCommandExecutionDelta(
    thread,
    "turn-command",
    "cmd-1",
    "hello\n",
  );
  const commandItem = withDelta.turns[0]?.items[0] as Extract<
    ThreadItem,
    { type: "commandExecution" }
  >;

  assert.equal(commandItem.aggregatedOutput, "hello\n");
  assert.deepEqual(withDelta.activeCommandItems, undefined);
  assert.deepEqual(
    buildThreadAnalysis(withDelta, 0).monitors.sections[0]?.monitors,
    [],
  );
});

test("uninitialized live schedule notifications update monitors after the snapshot arrives", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  let threads = [makeThread()];
  const initializedThreadIds = new Set<string>();
  const scheduleSubscribe = makeScheduleSubscribe({
    id: "schedule-1",
  });
  const scheduleUnsubscribe = makeScheduleUnsubscribe({
    id: "schedule-unsubscribe-1",
    output: {
      unsubscribed: true,
      subscription_id: "sub-schedule",
    },
  });

  threads = applyOrQueueInitializedThreadUpdate(
    threads,
    initializedThreadIds,
    pendingUpdates,
    "thread-1",
    (thread) => updateThreadItem(thread, "turn-schedule", scheduleSubscribe),
  );

  assert.equal(threads[0]?.turns.length, 0);
  let updated = applyPendingThreadUpdates(makeThread(), pendingUpdates);
  let analysis = buildThreadAnalysis(updated, 0);

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "schedule")
      ?.monitors,
    [
      {
        id: "schedule-1",
        subscriptionId: "sub-schedule",
        kind: "schedule",
        label: "daily digest",
        detail: "every_interval 6h",
        status: "Listening",
        statusLabel: "Listening",
        eventCount: 0,
        latestEvent: null,
      },
    ],
  );

  threads = [updated];
  threads = applyOrQueueInitializedThreadUpdate(
    threads,
    initializedThreadIds,
    pendingUpdates,
    "thread-1",
    (thread) =>
      updateThreadItem(
        thread,
        "turn-schedule-unsubscribe",
        scheduleUnsubscribe,
      ),
  );
  updated = applyPendingThreadUpdates(updated, pendingUpdates);
  analysis = buildThreadAnalysis(updated, 0);

  assert.equal(threads[0]?.turns.length, 1);
  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "schedule")
      ?.monitors,
    [],
  );
});

test("pending live schedule subscribe does not duplicate restored active subscription monitor", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  const restoredSchedule = makeScheduleSubscribe({
    id: "schedule-restored",
  });
  const liveSchedule = {
    ...restoredSchedule,
    id: "schedule-live",
  } satisfies BuiltinToolCallItem;
  const snapshot: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "active-subscriptions",
        items: [restoredSchedule],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: null,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItem(thread, "turn-schedule", liveSchedule),
  );

  const updated = applyPendingThreadUpdates(snapshot, pendingUpdates);
  const analysis = buildThreadAnalysis(updated, 0);

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "schedule")
      ?.monitors,
    [
      {
        id: "schedule-live",
        subscriptionId: "sub-schedule",
        kind: "schedule",
        label: "daily digest",
        detail: "every_interval 6h",
        status: "Listening",
        statusLabel: "Listening",
        eventCount: 0,
        latestEvent: null,
      },
    ],
  );
});

test("lazy list and subscribe metadata hydrate restored active subscription turns", () => {
  const listedThread = {
    ...makeThread(),
    turns: [],
  };
  const subscribedThread = {
    ...makeThread(),
    preview: "subscribed metadata",
    turns: [],
  };
  const restoredSchedule = makeScheduleSubscribe();
  const readSnapshot: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "active-subscriptions",
        items: [restoredSchedule],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: null,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  let threads = upsertThread([], listedThread);
  threads = upsertThreadMetadataPreservingTurns(threads, subscribedThread);
  threads = upsertThread(threads, readSnapshot);
  const analysis = buildThreadAnalysis(threads[0]!, 0);

  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "schedule")
      ?.monitors,
    [
      {
        id: "active-subscription:sub-schedule",
        subscriptionId: "sub-schedule",
        kind: "schedule",
        label: "daily digest",
        detail: "every_interval 6h",
        status: "Listening",
        statusLabel: "Listening",
        eventCount: 0,
        latestEvent: null,
      },
    ],
  );
});

test("metadata-only thread updates preserve active subscription current state", () => {
  const restoredSchedule = makeScheduleSubscribe();
  const loadedThread = {
    ...makeThread(),
    turns: [],
    activeSubscriptionItems: [restoredSchedule],
  };
  const metadataThread = {
    ...makeThread(),
    preview: "metadata refresh",
    turns: [],
  };

  let threads = upsertThread([], loadedThread);
  threads = upsertThreadMetadataPreservingTurns(threads, metadataThread);

  assert.deepEqual(threads[0]?.activeSubscriptionItems, [restoredSchedule]);
});

test("normalizing active subscription current state updates same-length items", () => {
  const originalSchedule = makeScheduleSubscribe();
  const updatedSchedule = {
    ...originalSchedule,
    arguments: {
      label: "daily cargo clean",
      schedule: { kind: "every_interval", interval_ms: 21_600_000 },
    },
  } satisfies BuiltinToolCallItem;

  const thread = normalizeThreadSnapshot({
    ...makeThread(),
    turns: [],
    activeSubscriptionItems: [updatedSchedule],
  });

  assert.notDeepEqual(thread.activeSubscriptionItems, [originalSchedule]);
  assert.deepEqual(thread.activeSubscriptionItems, [updatedSchedule]);
});

for (const terminalStatus of [
  "completed",
  "errored",
  "shutdown",
  "notFound",
] satisfies Array<Parameters<typeof collabAgentLifecycleState>[0]>) {
  test(`updateThreadItem preserves repeated terminal collab status updates for ${terminalStatus}`, () => {
    const thread = updateThreadItem(makeThread(), "turn-1", {
      type: "collabAgentStatusUpdate",
      id: "first-completion",
      senderThreadId: "thread-child",
      senderPath: "/root/worker",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      lifecycleStatus: collabAgentLifecycleState(terminalStatus, "done", null),
    });

    const updated = updateThreadItem(thread, "turn-1", {
      type: "collabAgentStatusUpdate",
      id: "second-completion",
      senderThreadId: "thread-child",
      senderPath: "/root/worker",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      lifecycleStatus: collabAgentLifecycleState(terminalStatus, "done", null),
    });

    assert.deepEqual(updated.turns[0]?.items, [
      {
        type: "collabAgentStatusUpdate",
        id: "first-completion",
        senderThreadId: "thread-child",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: collabAgentLifecycleState(
          terminalStatus,
          "done",
          null,
        ),
      },
      {
        type: "collabAgentStatusUpdate",
        id: "second-completion",
        senderThreadId: "thread-child",
        senderPath: "/root/worker",
        recipientThreadId: "thread-1",
        recipientPath: "/root",
        lifecycleStatus: collabAgentLifecycleState(
          terminalStatus,
          "done",
          null,
        ),
      },
    ]);
  });
}

test("collab status item notifications target the recipient thread", () => {
  const item: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "subagent-complete",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };

  assert.deepEqual(
    getThreadItemNotificationTargetThreadIds("thread-child", item),
    ["thread-1"],
  );

  const updatedRoot = updateThreadItem(makeThread(), "turn-child", item, {
    startedAtMs: 2_000,
    completedAtMs: 3_000,
    syntheticTurnStatus: "completed",
  });
  const entries = buildConversationEntries(updatedRoot);

  assert.equal(
    isThreadThinking(updatedRoot, {
      isLoadingThread: false,
      isSending: false,
    }),
    false,
  );
  assert.deepEqual(
    updatedRoot.turns.map((turn) => ({
      id: turn.id,
      status: turn.status,
      startedAt: turn.startedAt,
      completedAt: turn.completedAt,
      durationMs: turn.durationMs,
    })),
    [
      {
        id: "turn-child",
        status: "completed",
        startedAt: 2,
        completedAt: 3,
        durationMs: 1_000,
      },
    ],
  );
  assert.deepEqual(updatedRoot.turns[0]?.items, [
    {
      ...item,
      startedAtMs: 2_000,
      completedAtMs: 3_000,
    },
  ]);
  assert.deepEqual(entries.map(entry => ({
    id: entry.id, turnId: entry.turnId, kind: entry.kind,
    category: entry.toolCategory, status: entry.toolStatus, text: entry.text,
  })), [{
    id: "subagent-complete", turnId: "turn-child", kind: "tool",
    category: "childCompletion", status: "completed", text: "done",
  }]);
});

test("collab status completion notifications join the active parent turn", () => {
  const activeThread: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-parent",
        items: [
          {
            type: "userMessage",
            id: "user-1",
            content: [{ type: "text", text: "wait for worker" }],
          },
        ],
        itemsView: "full",
        status: "running",
        error: null,
        startedAt: 2,
        completedAt: null,
        durationMs: null,
      },
    ],
  };
  const item: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "subagent-complete",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };

  const updatedRoot = updateThreadItem(activeThread, "turn-child", item, {
    completedAtMs: 3_000,
    syntheticTurnStatus: "completed",
  });

  assert.deepEqual(
    updatedRoot.turns.map((turn) => ({
      id: turn.id,
      status: turn.status,
      startedAt: turn.startedAt,
      completedAt: turn.completedAt,
      durationMs: turn.durationMs,
    })),
    [
      {
        id: "turn-parent",
        status: "running",
        startedAt: 2,
        completedAt: null,
        durationMs: null,
      },
    ],
  );
  assert.deepEqual(updatedRoot.turns[0]?.items, [
    activeThread.turns[0]?.items[0],
    {
      ...item,
      completedAtMs: 3_000,
    },
  ]);
});

test("legacy child completion notifications join the active parent turn", () => {
  const activeThread: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-parent",
        items: [],
        itemsView: "full",
        status: "inProgress",
        error: null,
        startedAt: 2,
        completedAt: null,
        durationMs: null,
      },
    ],
  };
  const item: ThreadItem = {
    type: "collabAgentMessage",
    id: "child-completion",
    operation: "childCompletion",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    otherRecipientPaths: [],
    content: "done",
    triggerTurn: true,
  };

  const updatedRoot = updateThreadItem(activeThread, "turn-child", item, {
    completedAtMs: 3_000,
    syntheticTurnStatus: "completed",
  });

  assert.equal(updatedRoot.turns.length, 1);
  assert.deepEqual(updatedRoot.turns[0]?.items, [
    {
      ...item,
      completedAtMs: 3_000,
    },
  ]);
  assert.equal(updatedRoot.turns[0]?.status, "inProgress");
});

test("collab status item completion updates an existing synthetic recipient turn", () => {
  const item: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "subagent-complete",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };
  const runningRoot = updateThreadItem(makeThread(), "turn-child", item, {
    startedAtMs: 2_000,
  });

  const completedRoot = updateThreadItem(runningRoot, "turn-child", item, {
    completedAtMs: 3_000,
    syntheticTurnStatus: "completed",
  });

  assert.equal(
    isThreadThinking(completedRoot, {
      isLoadingThread: false,
      isSending: false,
    }),
    false,
  );
  assert.deepEqual(
    completedRoot.turns.map((turn) => ({
      id: turn.id,
      status: turn.status,
      startedAt: turn.startedAt,
      completedAt: turn.completedAt,
      durationMs: turn.durationMs,
    })),
    [
      {
        id: "turn-child",
        status: "completed",
        startedAt: 2,
        completedAt: 3,
        durationMs: 1_000,
      },
    ],
  );
  assert.deepEqual(completedRoot.turns[0]?.items, [
    {
      ...item,
      startedAtMs: 2_000,
      completedAtMs: 3_000,
    },
  ]);
});

test("child completion state stays ordered before later parent messages", () => {
  const parentThread: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-parent",
        items: [
          {
            type: "userMessage",
            id: "user-1",
            content: [{ type: "text", text: "wait for worker" }],
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1_000,
      },
    ],
  };
  const childCompletion: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "subagent-complete",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };
  const withSyntheticChildCompletion = updateThreadItem(
    parentThread,
    "turn-child",
    childCompletion,
    {
      completedAtMs: 3_000,
      syntheticTurnStatus: "completed",
    },
  );

  const updated = updateThreadItem(
    withSyntheticChildCompletion,
    "turn-parent",
    {
      type: "agentMessage",
      id: "agent-after-child",
      text: "continuing after worker",
      phase: null,
      memoryCitation: null,
    },
    { completedAtMs: 4_000 },
  );

  assert.equal(updated.turns.length, 1);
  assert.deepEqual(
    updated.turns[0]?.items.map((item) => item.id),
    ["user-1", "subagent-complete", "agent-after-child"],
  );
  assert.deepEqual(
    buildConversationEntries(updated).map((entry) => entry.text),
    ["wait for worker", "done", "continuing after worker"],
  );
  assert.deepEqual(
    buildConversationEntries(updated).filter(entry => entry.id === "subagent-complete")
      .map(entry => [entry.turnId, entry.toolCategory, entry.toolStatus]),
    [["turn-parent", "childCompletion", "completed"]],
  );
});

test("turn lifecycle updates preserve live child completion items", () => {
  const childCompletion: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "subagent-complete",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };
  const liveThread: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-parent",
        items: [
          {
            type: "userMessage",
            id: "user-1",
            content: [{ type: "text", text: "run worker" }],
          },
          {
            ...childCompletion,
            completedAtMs: 3_000,
          },
        ],
        itemsView: "full",
        status: "running",
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  const updated = updateThreadTurnLifecycle(liveThread, {
    id: "turn-parent",
    items: [
      {
        type: "userMessage",
        id: "user-1",
        content: [{ type: "text", text: "run worker" }],
      },
    ],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 1,
    completedAt: 4,
    durationMs: 3_000,
  });

  assert.equal(updated.turns[0]?.status, "completed");
  assert.deepEqual(
    updated.turns[0]?.items.map((item) => item.id),
    ["user-1", "subagent-complete"],
  );
  assert.deepEqual(
    buildConversationEntries(updated).map((entry) => entry.text),
    ["run worker", "done"],
  );
  assert.deepEqual(
    buildConversationEntries(updated).filter(entry => entry.id === "subagent-complete")
      .map(entry => [entry.turnId, entry.toolCategory, entry.toolStatus]),
    [["turn-parent", "childCompletion", "completed"]],
  );
});

test("turn lifecycle updates create empty turns when local items are missing", () => {
  const updated = updateThreadTurnLifecycle(makeThread(), {
    id: "turn-lifecycle",
    items: [
      {
        type: "agentMessage",
        id: "agent-from-snapshot",
        text: "snapshot-only text",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full",
    status: "running",
    error: null,
    startedAt: 5,
    completedAt: null,
    durationMs: null,
  });

  assert.deepEqual(updated.turns, [
    {
      id: "turn-lifecycle",
      items: [],
      itemsView: "full",
      status: "running",
      error: null,
      startedAt: 5,
      completedAt: null,
      durationMs: null,
    },
  ]);
});

test("metadata updates preserve repeated terminal collab status live items", () => {
  const firstCompletion: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "first-completion",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };
  const secondCompletion: ThreadItem = {
    ...firstCompletion,
    id: "second-completion",
  };
  const liveThread: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-live",
        items: [firstCompletion, secondCompletion],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1_000,
      },
    ],
  };

  const updated = upsertThreadMetadataPreservingTurns([liveThread], {
    ...liveThread,
    preview: "metadata refreshed",
    updatedAt: 10,
    turns: [],
  });

  assert.equal(updated[0]?.preview, "metadata refreshed");
  assert.deepEqual(
    updated[0]?.turns[0]?.items.map((item) => item.id),
    ["first-completion", "second-completion"],
  );
});

test("direct collab status completion notifications create completed synthetic turns", () => {
  const item: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "subagent-complete",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };

  assert.equal(
    getThreadItemNotificationSyntheticTurnStatus("item/started", item),
    undefined,
  );
  assert.equal(
    getThreadItemNotificationSyntheticTurnStatus("item/completed", item),
    "completed",
  );

  const updatedRoot = updateThreadItem(makeThread(), "turn-root", item, {
    completedAtMs: 3_000,
    syntheticTurnStatus: getThreadItemNotificationSyntheticTurnStatus(
      "item/completed",
      item,
    ),
  });

  assert.equal(
    isThreadThinking(updatedRoot, {
      isLoadingThread: false,
      isSending: false,
    }),
    false,
  );
  assert.deepEqual(
    updatedRoot.turns.map((turn) => ({
      id: turn.id,
      status: turn.status,
      startedAt: turn.startedAt,
      completedAt: turn.completedAt,
      durationMs: turn.durationMs,
    })),
    [
      {
        id: "turn-root",
        status: "completed",
        startedAt: 3,
        completedAt: 3,
        durationMs: null,
      },
    ],
  );
});

test("terminal child status does not hide restored conversation history or keep loaded thread active", () => {
  const restoredThread: Thread = {
    ...makeThread(),
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    turns: [
      {
        id: "turn-user",
        items: [
          {
            type: "userMessage",
            id: "user-1",
            content: [{ type: "text", text: "please fix this" }],
          },
          {
            type: "agentMessage",
            id: "agent-1",
            text: "I fixed it.",
            phase: null,
            memoryCitation: null,
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1_000,
      },
    ],
  };

  const childStatus: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "child-shutdown",
    senderThreadId: "thread-child",
    senderPath: "/root/worker/tester",
    recipientThreadId: "thread-1",
    recipientPath: "/root/worker",
    lifecycleStatus: collabAgentLifecycleState(
      "shutdown",
      "completed",
      "/root/worker/tester",
    ),
  };
  const updated = updateThreadItem(restoredThread, "turn-child", childStatus, {
    completedAtMs: 3_000,
    syntheticTurnStatus: "completed",
  });

  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["user-1", "agent-1", "child-shutdown"],
  );
  assert.deepEqual(
    buildConversationEntries(updated).map((entry) => entry.text),
    ["please fix this", "I fixed it.", "completed"],
  );
  assert.deepEqual(
    buildConversationEntries(updated).filter(entry => entry.id === "child-shutdown")
      .map(entry => [entry.toolCategory, entry.toolStatus]),
    [["childCompletion", "failed"]],
  );
  assert.equal(getThreadPresenceLabel(updated), "Done");
  assert.equal(threadDisplayStatusClass(updated), "done");
  assert.deepEqual(updated.lifecycleStatus, restoredThread.lifecycleStatus);
});

test("initialized live child completion preserves existing assistant messages", () => {
  const initializedThread: Thread = {
    ...makeThread(),
    turns: [
      {
        id: "turn-parent",
        items: [
          {
            type: "userMessage",
            id: "user-1",
            content: [{ type: "text", text: "run worker" }],
          },
          {
            type: "agentMessage",
            id: "agent-1",
            text: "Worker is running.",
            phase: null,
            memoryCitation: null,
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1_000,
      },
    ],
  };
  const childStatus: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "child-complete",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };

  const [updated] = applyInitializedThreadUpdate(
    [initializedThread],
    new Set(["thread-1"]),
    "thread-1",
    (thread) =>
      updateThreadItem(thread, "turn-child", childStatus, {
        completedAtMs: 3_000,
        syntheticTurnStatus: "completed",
      }),
  );

  assert.ok(updated);
  assert.deepEqual(
    updated.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    ["user-1", "agent-1", "child-complete"],
  );
  assert.deepEqual(
    buildConversationEntries(updated).map((entry) => entry.text),
    ["run worker", "Worker is running.", "done"],
  );
  assert.deepEqual(
    buildConversationEntries(updated).filter(entry => entry.id === "child-complete")
      .map(entry => [entry.toolCategory, entry.toolStatus]),
    [["childCompletion", "completed"]],
  );
});

test("uninitialized live child completion does not create display turn cache", () => {
  const thread = makeThread();
  const childStatus: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "child-complete",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };

  const updatedThreads = applyInitializedThreadUpdate(
    [thread],
    new Set(),
    "thread-1",
    (current) =>
      updateThreadItem(current, "turn-child", childStatus, {
        completedAtMs: 3_000,
        syntheticTurnStatus: "completed",
      }),
  );

  assert.deepEqual(updatedThreads, [thread]);
  assert.deepEqual(
    buildConversationEntries(updatedThreads[0]!).map((entry) => entry.text),
    [],
  );
});

test("collab status item notifications stay on the notification thread unless sent by that thread", () => {
  const item: ThreadItem = {
    type: "collabAgentStatusUpdate",
    id: "subagent-complete",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    lifecycleStatus: collabAgentLifecycleState("completed"),
  };

  assert.deepEqual(getThreadItemNotificationTargetThreadIds("thread-1", item), [
    "thread-1",
  ]);
});

test("legacy child completion message notifications target the recipient thread", () => {
  const item: ThreadItem = {
    type: "collabAgentMessage",
    id: "child-completion",
    operation: "childCompletion",
    senderThreadId: "thread-child",
    senderPath: "/root/worker",
    recipientThreadId: "thread-1",
    recipientPath: "/root",
    otherRecipientPaths: [],
    content: "done",
    triggerTurn: true,
  };

  assert.deepEqual(
    getThreadItemNotificationTargetThreadIds("thread-child", item),
    ["thread-1"],
  );
});

test("pending thread updates preserve same-content items with different ids", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItem(thread, "turn-1", {
      type: "collabAgentMessage",
      id: "pending-item",
      operation: "sendMessage",
      senderThreadId: "thread-child",
      senderPath: "/root/worker",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      otherRecipientPaths: [],
      content: "same backend message",
      triggerTurn: true,
    }),
  );
  const snapshot = {
    ...makeThread(),
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "collabAgentMessage" as const,
            id: "snapshot-item",
            operation: "sendMessage",
            senderThreadId: "thread-child",
            senderPath: "/root/worker",
            recipientThreadId: "thread-1",
            recipientPath: "/root",
            otherRecipientPaths: [],
            content: "same backend message",
            triggerTurn: true,
          },
        ],
        itemsView: "full" as const,
        status: "running" as const,
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  const updated = applyPendingThreadUpdates(snapshot, pendingUpdates);

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "collabAgentMessage",
      id: "snapshot-item",
      operation: "sendMessage",
      senderThreadId: "thread-child",
      senderPath: "/root/worker",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      otherRecipientPaths: [],
      content: "same backend message",
      triggerTurn: true,
    },
    {
      type: "collabAgentMessage",
      id: "pending-item",
      operation: "sendMessage",
      senderThreadId: "thread-child",
      senderPath: "/root/worker",
      recipientThreadId: "thread-1",
      recipientPath: "/root",
      otherRecipientPaths: [],
      content: "same backend message",
      triggerTurn: true,
    },
  ]);
});

test("pending user message is not merged with a same-text durable message by presentation heuristics", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  const prompt =
    "Morpheus 已恢复预期的 Runtime Capsule 重启请求 restart-1；该请求已完成。";
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItem(thread, "turn-pending-recovery", {
      type: "userMessage",
      id: "runtime-restart-recovery:restart-1",
      content: [{ type: "text", text: prompt }],
    }),
  );
  const snapshot = {
    ...makeThread(),
    turns: [
      {
        id: "turn-durable-recovery",
        items: [
          {
            type: "userMessage" as const,
            id: "backend-user-message",
            content: [{ type: "text" as const, text: prompt }],
          },
          {
            type: "commandExecution" as const,
            id: "cmd-audit",
            command: "audit recovery text",
            cwd: "/tmp",
            status: "completed" as const,
            notifyOn: null,
            aggregatedOutput: `${prompt}\n`,
            exitCode: 0,
            durationMs: 10,
          },
        ],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1000,
      },
    ],
  };

  const updated = applyPendingThreadUpdates(snapshot, pendingUpdates);
  const entries = buildConversationEntries(updated);

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(
    updated.turns.flatMap((turn) =>
      turn.items.flatMap((item) =>
        item.type === "userMessage" ? [item.id] : [],
      ),
    ),
    ["backend-user-message", "runtime-restart-recovery:restart-1"],
  );
  assert.deepEqual(
    entries
      .filter(
        (entry) =>
          entry.kind === "mcpInput" &&
          entry.mcpInput?.source?.kind === "client",
      )
      .map((entry) => entry.text),
    [prompt, prompt],
  );
  assert.equal(
    entries.some(
      (entry) =>
        entry.kind === "tool" && entry.toolName === "audit recovery text",
    ),
    true,
  );
});

test("pending restart recovery notices preserve distinct request identities", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  const prompt = "same recovery prompt text";
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    updateThreadItem(thread, "turn-recovery-2", {
      type: "userMessage",
      id: "runtime-restart-recovery:restart-2",
      content: [{ type: "text", text: prompt }],
    }),
  );
  const snapshot = {
    ...makeThread(),
    turns: [
      {
        id: "turn-recovery-1",
        items: [
          {
            type: "userMessage" as const,
            id: "runtime-restart-recovery:restart-1",
            content: [{ type: "text" as const, text: prompt }],
          },
        ],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1000,
      },
    ],
  };

  const updated = applyPendingThreadUpdates(snapshot, pendingUpdates);

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(
    updated.turns.flatMap((turn) =>
      turn.items.flatMap((item) =>
        item.type === "userMessage" ? [item.id] : [],
      ),
    ),
    [
      "runtime-restart-recovery:restart-1",
      "runtime-restart-recovery:restart-2",
    ],
  );
  assert.deepEqual(
    buildConversationEntries(updated)
      .filter(
        (entry) =>
          entry.kind === "mcpInput" &&
          entry.mcpInput?.source?.kind === "client",
      )
      .map((entry) => entry.text),
    [prompt, prompt],
  );
});

test("pending agent deltas preserve same-content completed assistant blocks with different ids", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    appendAgentDelta(thread, "pending-turn", "pending-item", "same response"),
  );
  const snapshot = {
    ...makeThread(),
    turns: [
      {
        id: "snapshot-turn",
        items: [
          {
            type: "agentMessage" as const,
            id: "snapshot-item",
            text: "same response",
            phase: null,
            memoryCitation: null,
          },
        ],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 10,
        completedAt: 12,
        durationMs: 2000,
      },
    ],
  };

  const updated = applyPendingThreadUpdates(snapshot, pendingUpdates);

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(updated.turns, [
    ...snapshot.turns,
    {
      id: "pending-turn",
      items: [
        {
          type: "agentMessage",
          id: "pending-item",
          text: "same response",
          phase: null,
          memoryCitation: null,
        },
      ],
      itemsView: "full",
      status: "running",
      error: null,
      startedAt: null,
      completedAt: null,
      durationMs: null,
    },
  ]);
});

for (const operation of ["sendMessage", "send_message"]) {
  test(`mergeThreadSnapshot preserves raw ${operation} assistant envelope text`, () => {
    const turn: Turn = {
      id: "turn-1",
      items: [
        {
          type: "agentMessage",
          id: `raw-${operation}`,
          text: JSON.stringify({
            author: "/root/worker",
            recipient: "/root",
            content: "legacy message",
            operation,
          }),
          phase: null,
          memoryCitation: null,
        },
      ],
      itemsView: "full",
      status: "completed",
      error: null,
      startedAt: 10,
      completedAt: 12,
      durationMs: 2000,
    };

    const merged = mergeThreadSnapshot(null, {
      ...makeThread(),
      turns: [turn],
    });

    assert.deepEqual(merged.turns[0]?.items, turn.items);
  });
}

test("pending agent deltas preserve structured process exit marker text with a distinct id", () => {
  const pendingUpdates = new Map<string, Array<(thread: Thread) => Thread>>();
  queuePendingThreadUpdate(pendingUpdates, "thread-1", (thread) =>
    appendAgentDelta(
      thread,
      "pending-turn",
      "pending-item",
      '<event_driven_tool>{"tool":"process_exit_subscribe","title":"Process exited","text":"Session 42 exited with code 0"}</event_driven_tool>',
    ),
  );
  const snapshot = {
    ...makeThread(),
    turns: [
      {
        id: "snapshot-turn",
        items: [
          {
            type: "eventDrivenTool" as const,
            id: "snapshot-item",
            tool: "process_exit_subscribe",
            title: "Process exited",
            text: "Session 42 exited with code 0",
          },
        ],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 10,
        completedAt: 12,
        durationMs: 2000,
      },
    ],
  };

  const updated = applyPendingThreadUpdates(snapshot, pendingUpdates);

  assert.equal(pendingUpdates.size, 0);
  assert.deepEqual(updated.turns, [
    ...snapshot.turns,
    {
      id: "pending-turn",
      items: [
        {
          type: "agentMessage",
          id: "pending-item",
          text: '<event_driven_tool>{"tool":"process_exit_subscribe","title":"Process exited","text":"Session 42 exited with code 0"}</event_driven_tool>',
          phase: null,
          memoryCitation: null,
        },
      ],
      itemsView: "full",
      status: "running",
      error: null,
      startedAt: null,
      completedAt: null,
      durationMs: null,
    },
  ]);
});

test("appendAgentDelta preserves split structured process exit marker text", () => {
  const partial = appendAgentDelta(makeThread(), "turn-1", "item-1", "<event");
  const middle = appendAgentDelta(
    partial,
    "turn-1",
    "item-1",
    '_driven_tool>{"tool":"process_exit_subscribe",',
  );
  const later = appendAgentDelta(
    middle,
    "turn-1",
    "item-1",
    '"title":"Process exited",',
  );

  const updated = appendAgentDelta(
    later,
    "turn-1",
    "item-1",
    '"text":"Session 42 exited with code 0"}</event_driven_tool>',
  );

  assert.equal(updated.turns[0]?.items[0]?.type, "agentMessage");
  assert.equal(
    updated.turns[0]?.items[0]?.type === "agentMessage"
      ? updated.turns[0].items[0].text
      : "",
    '<event_driven_tool>{"tool":"process_exit_subscribe","title":"Process exited","text":"Session 42 exited with code 0"}</event_driven_tool>',
  );
});

for (const operation of ["sendMessage", "send_message", "childCompletion"]) {
  test(`appendAgentDelta preserves split raw ${operation} assistant envelope`, () => {
    const envelope = JSON.stringify({
      author: "/root/worker",
      recipient: "/root",
      content: "legacy message",
      operation,
    });
    const chunks = [
      envelope.slice(0, 8),
      envelope.slice(8, 34),
      envelope.slice(34, 72),
      envelope.slice(72),
    ];

    let thread = makeThread();
    for (const chunk of chunks) {
      thread = appendAgentDelta(thread, "turn-1", "item-1", chunk);
    }
    assert.equal(thread.turns[0]?.items[0]?.type, "agentMessage");
    assert.equal(
      thread.turns[0]?.items[0]?.type === "agentMessage"
        ? thread.turns[0].items[0].text
        : "",
      envelope,
    );
  });
}

test("appendAgentDelta keeps split ordinary JSON assistant text", () => {
  const partial = appendAgentDelta(makeThread(), "turn-1", "item-1", '{"foo":');

  const updated = appendAgentDelta(partial, "turn-1", "item-1", '"bar"}');

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "agentMessage",
      id: "item-1",
      text: '{"foo":"bar"}',
      phase: null,
      memoryCitation: null,
    },
  ]);
});

test("appendAgentDelta releases split nonlegacy author JSON assistant text", () => {
  const partial = appendAgentDelta(
    makeThread(),
    "turn-1",
    "item-1",
    '{"author":',
  );

  const updated = appendAgentDelta(partial, "turn-1", "item-1", '"assistant"}');

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "agentMessage",
      id: "item-1",
      text: '{"author":"assistant"}',
      phase: null,
      memoryCitation: null,
    },
  ]);
});

test("updateThreadItem clears suppressed legacy stream buffers", () => {
  const partial = appendAgentDelta(
    makeThread(),
    "turn-1",
    "item-1",
    '{"author":',
  );
  const completed = updateThreadItem(
    partial,
    "turn-1",
    {
      type: "agentMessage",
      id: "item-1",
      text: "visible",
      phase: null,
      memoryCitation: null,
    },
    { completedAtMs: 1_000 },
  );

  const updated = appendAgentDelta(completed, "turn-1", "item-1", " text");

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "agentMessage",
      id: "item-1",
      text: "visible text",
      phase: null,
      memoryCitation: null,
      completedAtMs: 1_000,
    },
  ]);
});

test("updateThreadTurn clears suppressed legacy stream buffers", () => {
  const partial = appendAgentDelta(makeThread(), "turn-1", "item-1", "<event");
  const completed = updateThreadTurn(partial, {
    id: "turn-1",
    items: [
      {
        type: "agentMessage",
        id: "item-1",
        text: "visible",
        phase: null,
        memoryCitation: null,
      },
    ],
    itemsView: "full",
    status: "completed",
    error: null,
    startedAt: 1,
    completedAt: 2,
    durationMs: 1000,
  });

  const updated = appendAgentDelta(completed, "turn-1", "item-1", " text");

  assert.deepEqual(updated.turns[0]?.items, [
    {
      type: "agentMessage",
      id: "item-1",
      text: "visible text",
      phase: null,
      memoryCitation: null,
    },
  ]);
});

test("threadStatusClass treats active thread status as doing", () => {
  assert.equal(
    threadStatusClass({
      type: "active",
      activeFlags: [],
    }),
    "doing",
  );
});

test("treeThreadLifecycleStatusClass keeps self active thread green", () => {
  const thread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: [] },
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "agentMessage" as const,
            id: "item-1",
            text: "working",
            phase: null,
            memoryCitation: null,
          },
        ],
        itemsView: "full" as const,
        status: "running" as const,
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  assert.equal(treeThreadLifecycleStatusClass(makeTreeNode(thread)), "doing");
});

test("treeThreadLifecycleStatusClass shows subagent waiting separately", () => {
  const thread = {
    ...makeThread(),
    lifecycleStatus: { type: "waiting" as const, reason: "child" as const },
  } satisfies Thread;

  assert.equal(
    treeThreadLifecycleStatusClass(makeTreeNode(thread)),
    "waiting-subagent",
  );
  assert.equal(
    treeThreadLifecycleStatusLabel("waiting-subagent"),
    "Waiting on subagent",
  );
});

test("treeThreadLifecycleStatusLabelForNode distinguishes failed and system error states", () => {
  const failedThread = {
    ...makeThread(),
    lifecycleStatus: {
      type: "final" as const,
      result: { type: "errored" as const, message: "failed" },
    },
  };
  const systemErrorThread = {
    ...makeThread(),
    lifecycleStatus: { type: "systemError" as const, message: "crashed" },
  };

  assert.equal(
    treeThreadLifecycleStatusLabelForNode(makeTreeNode(failedThread)),
    "Failed",
  );
  assert.equal(
    treeThreadLifecycleStatusLabelForNode(makeTreeNode(systemErrorThread)),
    "System error",
  );
});

test("tree lifecycle projection separates runtime activity from durable outcome", () => {
  const cases: Array<
    [
      Thread["lifecycleStatus"],
      ReturnType<typeof treeThreadLifecycleStatusClass>,
      string,
    ]
  > = [
    [{ type: "initializing" }, "doing", "Active"],
    [{ type: "active", activeFlags: [] }, "doing", "Active"],
    [
      { type: "active", activeFlags: ["waitingOnApproval"] },
      "waiting-approval",
      "Waiting on approval",
    ],
    [
      { type: "active", activeFlags: ["waitingOnUserInput"] },
      "waiting-input",
      "Waiting on input",
    ],
    [
      { type: "waiting", reason: "child" },
      "waiting-subagent",
      "Waiting on subagent",
    ],
    [{ type: "final", result: { type: "completed" } }, "done", "Done"],
    [{ type: "final", result: { type: "interrupted" } }, "done", "Done"],
    [{ type: "final", result: { type: "shutdown" } }, "done", "Done"],
    [
      { type: "final", result: { type: "errored", message: "failed" } },
      "blocked",
      "Failed",
    ],
    [
      { type: "systemError", message: "runtime failed" },
      "blocked",
      "System error",
    ],
  ];

  for (const [lifecycleStatus, expectedClass, expectedLabel] of cases) {
    const node = makeTreeNode({ ...makeThread(), lifecycleStatus });
    assert.equal(treeThreadLifecycleStatusClass(node), expectedClass);
    assert.equal(treeThreadLifecycleStatusLabelForNode(node), expectedLabel);
  }
});

test("treeThreadLifecycleStatusClass ignores item-derived subagent waits", () => {
  const thread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: [] },
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "agentMessage" as const,
            id: "item-1",
            text: "working",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "collabAgentToolCall" as const,
            id: "item-2",
            tool: "Wait",
            status: "InProgress",
            senderThreadId: "thread-1",
            senderPath: "/root",
            receiverThreadIds: ["thread-2"],
            receiverPaths: ["/root/worker"],
            prompt: null,
            model: null,
            reasoningEffort: null,
            agentsStates: {},
          },
        ],
        itemsView: "full" as const,
        status: "inProgress" as const,
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  assert.equal(treeThreadLifecycleStatusClass(makeTreeNode(thread)), "doing");
});

test("treeThreadLifecycleStatusClass shows event tool waiting separately", () => {
  const thread = {
    ...makeThread(),
    lifecycleStatus: { type: "waiting" as const, reason: "command" as const },
  } satisfies Thread;

  assert.equal(
    treeThreadLifecycleStatusClass(makeTreeNode(thread)),
    "waiting-eventtool",
  );
});

test("treeThreadLifecycleStatusClass prioritizes backend event tool flags over subagent flags", () => {
  const thread = {
    ...makeThread(),
    lifecycleStatus: { type: "waiting" as const, reason: "command" as const },
  } satisfies Thread;

  assert.equal(
    treeThreadLifecycleStatusClass(makeTreeNode(thread)),
    "waiting-eventtool",
  );
});

test("treeThreadLifecycleStatusClass keeps completed status despite process exit restore failures", () => {
  const thread = {
    ...makeThread(),
    lifecycleStatus: {
      type: "final" as const,
      result: { type: "completed" as const },
    },
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "eventDrivenToolCall" as const,
            id: "item-1",
            tool: "process_exit_subscribe",
            arguments: { session_id: 42, label: "build process" },
            status: "completed",
            output: { subscription_id: "sub-1" },
          },
          {
            type: "eventDrivenTool" as const,
            id: "item-2",
            tool: "process_exit_subscribe",
            title: "Process exit restore failed",
            text: "[Process exit subscription restore (build process)] Could not restore session 42 after restart because the original exec session is no longer available.",
          },
        ],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1000,
      },
    ],
  };

  assert.equal(treeThreadLifecycleStatusClass(makeTreeNode(thread)), "done");
});

test("treeThreadLifecycleStatusClass keeps completed status after event tool unsubscribe", () => {
  const thread = {
    ...makeThread(),
    lifecycleStatus: {
      type: "final" as const,
      result: { type: "completed" as const },
    },
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "eventDrivenToolCall" as const,
            id: "item-1",
            tool: "process_exit_subscribe",
            arguments: { session_id: 42 },
            status: "completed",
            output: { subscription_id: "sub-1" },
          },
          {
            type: "eventDrivenToolCall" as const,
            id: "item-2",
            tool: "process_exit_unsubscribe",
            arguments: { subscription_id: "sub-1" },
            status: "completed",
            output: { ok: true },
          },
        ],
        itemsView: "full" as const,
        status: "completed" as const,
        error: null,
        startedAt: 1,
        completedAt: 2,
        durationMs: 1000,
      },
    ],
  };

  assert.equal(treeThreadLifecycleStatusClass(makeTreeNode(thread)), "done");
});

test("treeThreadLifecycleStatusClass uses backend parent wait-child status directly", () => {
  const parent = {
    ...makeThread(),
    id: "parent",
    lifecycleStatus: { type: "waiting" as const, reason: "child" as const },
  };
  const child = {
    ...makeThread(),
    id: "child",
    lifecycleStatus: { type: "active" as const, activeFlags: [] },
  };

  assert.equal(
    treeThreadLifecycleStatusClass(makeTreeNode(parent, [makeTreeNode(child)])),
    "waiting-subagent",
  );
});

test("treeThreadLifecycleStatusClass does not infer parent status from active descendants", () => {
  const parent = {
    ...makeThread(),
    id: "parent",
  };
  const activeChild = {
    ...makeThread(),
    id: "active-child",
    lifecycleStatus: { type: "active" as const, activeFlags: [] },
  };

  assert.equal(
    treeThreadLifecycleStatusClass(
      makeTreeNode(parent, [makeTreeNode(activeChild)]),
    ),
    "done",
  );
});

test("shouldNotifyProjectThreadCompleted only fires on project completed edges", () => {
  const completed = {
    type: "final" as const,
    result: { type: "completed" as const },
  };
  const active = { type: "active" as const, activeFlags: [] };
  const waiting = { type: "waiting" as const, reason: "command" as const };
  const failed = {
    type: "final" as const,
    result: { type: "errored" as const, message: "failed" },
  };
  const project = makeSidebarThread({
    id: "project",
    cwd: "/work/project",
    lifecycleStatus: active,
  });

  assert.equal(shouldNotifyProjectThreadCompleted(project, completed), true);
  assert.equal(
    shouldNotifyProjectThreadCompleted(
      { ...project, lifecycleStatus: waiting },
      completed,
    ),
    true,
  );
  assert.equal(
    shouldNotifyProjectThreadCompleted(
      { ...project, lifecycleStatus: completed },
      completed,
    ),
    false,
  );
  assert.equal(shouldNotifyProjectThreadCompleted(project, failed), false);
  assert.equal(
    shouldNotifyProjectThreadCompleted(
      makeSidebarThread({
        id: "chat",
        cwd: `/tmp/root-worker/${CHAT_COMPAT_CWD_BASENAME}`,
        lifecycleStatus: active,
      }),
      completed,
    ),
    false,
  );
  assert.equal(
    shouldNotifyProjectThreadCompleted(
      makeSubagentThread("child", "project", "/root/child", {
        cwd: "/work/project",
        lifecycleStatus: active,
      }),
      completed,
    ),
    false,
  );
});

test("treeThreadLifecycleStatusClass does not infer parent status from descendant waits", () => {
  const parent = {
    ...makeThread(),
    id: "parent",
  };
  const child = {
    ...makeThread(),
    id: "child",
    lifecycleStatus: { type: "waiting" as const, reason: "command" as const },
  } satisfies Thread;

  assert.equal(
    treeThreadLifecycleStatusClass(makeTreeNode(parent, [makeTreeNode(child)])),
    "done",
  );
});

test("treeThreadLifecycleStatusClass does not infer parent status from descendant errors", () => {
  const parent = {
    ...makeThread(),
    id: "parent",
  };
  const child = {
    ...makeThread(),
    id: "child",
    lifecycleStatus: { type: "systemError" as const },
  };

  assert.equal(
    treeThreadLifecycleStatusClass(makeTreeNode(parent, [makeTreeNode(child)])),
    "done",
  );
});

test("treeThreadLifecycleStatusClass leaves completed trees unchanged", () => {
  const parent = {
    ...makeThread(),
    id: "parent",
  };
  const child = {
    ...makeThread(),
    id: "child",
  };

  assert.equal(
    treeThreadLifecycleStatusClass(makeTreeNode(parent, [makeTreeNode(child)])),
    "done",
  );
});

test("thread path helpers read snake_case spawn metadata for display only", () => {
  const thread = {
    ...makeThread(),
    source: {
      subAgent: {
        thread_spawn: {
          parent_thread_id: "parent-1",
          depth: 1,
          agent_path: "/root/worker",
          agent_nickname: "worker",
          agent_role: "Worker Agent",
        },
      },
    },
    // Parentage is client-owned now, not server spawn metadata.
    agentParentThreadId: "parent-1",
  } satisfies Thread;

  assert.equal(getThreadPath(thread), "/root/worker");
  assert.equal(getParentThreadId(thread), "parent-1");
});

test("thread path helpers read camelCase spawn metadata for display only", () => {
  const thread = {
    ...makeThread(),
    source: {
      subAgent: {
        threadSpawn: {
          parentThreadId: "parent-2",
          depth: 1,
          agentPath: "/root/reviewer",
          agentNickname: "reviewer",
          agentRole: "Reviewer",
        },
      },
    } as unknown as Thread["source"],
    agentParentThreadId: "parent-2",
  };

  assert.equal(getThreadPath(thread), "/root/reviewer");
  assert.equal(getParentThreadId(thread), "parent-2");
});

test("buildCurrentThreadTodoItems only returns direct child threads", () => {
  const directChildUpdatedAt = Math.floor(Date.now() / 1000);
  const parent = {
    ...makeThread(),
    id: "parent",
    updatedAt: 1,
  } satisfies Thread;
  const directChild = {
    ...makeThread(),
    id: "child",
    updatedAt: directChildUpdatedAt,
    name: "Direct Child",
    agentParentThreadId: "parent",
    agentPath: "/root/child",
  } satisfies Thread;
  const sibling = {
    ...makeThread(),
    id: "sibling",
    updatedAt: 5,
    name: "Sibling",
    agentParentThreadId: "other-parent",
    agentPath: "/root/sibling",
  } satisfies Thread;
  const grandchild = {
    ...makeThread(),
    id: "grandchild",
    updatedAt: 6,
    name: "Grandchild",
    agentParentThreadId: "child",
    agentPath: "/root/child/grandchild",
  } satisfies Thread;

  assert.deepEqual(
    buildCurrentThreadTodoItems(
      [parent, directChild, sibling, grandchild],
      "parent",
      "all",
    ),
    [
      {
        id: "child",
        title: "/root/child",
        ownerPath: "/root/child",
        status: "todo",
        statusLabel: "Todo",
        updatedLabel: formatUpdatedLabel(directChildUpdatedAt),
        summary: "",
        threadId: "child",
      },
    ],
  );
});

test("getPresenceLabel surfaces canonical thread lifecycle status", () => {
  assert.equal(
    getPresenceLabel({
      type: "waiting",
      reason: "command",
    }),
    "Waiting on Event Tool",
  );
  assert.equal(
    getPresenceLabel({
      type: "waiting",
      reason: "child",
    }),
    "Waiting on Subagent",
  );
  assert.equal(
    getPresenceLabel({
      type: "active",
      activeFlags: ["waitingOnApproval"],
    }),
    "Waiting on Approval",
  );
  assert.equal(
    getPresenceLabel({
      type: "active",
      activeFlags: ["waitingOnUserInput"],
    }),
    "Waiting on Input",
  );
  assert.equal(
    getPresenceLabel({
      type: "active",
      activeFlags: [],
    }),
    "Active",
  );
  assert.equal(
    getPresenceLabel({
      type: "active",
      activeFlags: ["running"],
    }),
    "Running",
  );
  assert.equal(
    getPresenceLabel({
      type: "final",
      result: { type: "completed" },
    }),
    "Done",
  );
  assert.equal(getPresenceLabel({ type: "initializing" }), "Active");
  assert.equal(
    getPresenceLabel({
      type: "final",
      result: { type: "errored", message: "failed" },
    }),
    "Failed",
  );
  assert.equal(
    getPresenceLabel({ type: "final", result: { type: "interrupted" } }),
    "Done",
  );
  assert.equal(
    getPresenceLabel({ type: "final", result: { type: "shutdown" } }),
    "Done",
  );
  assert.equal(
    getPresenceLabel({ type: "systemError", message: "runtime failed" }),
    "System Error",
  );
});

test("getInterruptibleTurn returns the single running turn", () => {
  const runningTurn = {
    ...makeTurn("turn-running", []),
    status: "running" as const,
    startedAt: 3,
    completedAt: null,
  };
  const thread: Thread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [runningTurn],
  };

  assert.equal(getInterruptibleTurn(thread)?.id, "turn-running");
});

test("getInterruptibleTurn ignores a completed last turn", () => {
  const runningTurn = {
    ...makeTurn("turn-running", []),
    status: "running" as const,
    startedAt: 3,
    completedAt: null,
  };
  const completedTurn = {
    ...makeTurn("turn-completed", []),
    status: "completed" as const,
    startedAt: 4,
    completedAt: 5,
  };
  const thread: Thread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [runningTurn, completedTurn],
  };

  assert.equal(getInterruptibleTurn(thread)?.id, "turn-running");
});

test("getInterruptibleTurn prefers running over stale in-progress turns", () => {
  const activeTurn = {
    ...makeTurn("turn-active", []),
    status: "running" as const,
    startedAt: 3,
    completedAt: null,
  };
  const staleTurn = {
    ...makeTurn("turn-stale", []),
    status: "inProgress" as const,
    startedAt: 4,
    completedAt: null,
  };
  const thread: Thread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [activeTurn, staleTurn],
  };

  assert.equal(getInterruptibleTurn(thread)?.id, "turn-active");
});

test("getInterruptibleTurn ignores stale in-flight turns on final threads", () => {
  const thread: Thread = {
    ...makeThread(),
    lifecycleStatus: {
      type: "final" as const,
      result: { type: "completed" as const },
    },
    turns: [
      {
        ...makeTurn("turn-stale", []),
        status: "inProgress" as const,
        completedAt: null,
      },
    ],
  };

  assert.equal(getInterruptibleTurn(thread), null);
});

test("isActiveTurnMismatchError matches non-uuid turn ids", () => {
  assert.equal(
    isActiveTurnMismatchError(
      "expected active turn id auto-compact-0 but found auto-compact-1",
    ),
    true,
  );
  assert.equal(
    isActiveTurnMismatchError(
      "app-server request failed (-32600): expected active turn id turn-a but found turn-b",
    ),
    true,
  );
  assert.equal(isActiveTurnMismatchError("expected active turn id a"), false);
});

test("isThreadThinking stays false while a turn only injects init context", () => {
  const thread: Thread = {
    ...makeThread(),
    lifecycleStatus: {
      type: "active" as const,
      activeFlags: ["waitingOnUserInput"],
    },
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "userMessage" as const,
            id: "msg-1",
            content: [{ type: "text", text: "hello" }],
          },
          {
            type: "injectedContext" as const,
            id: "ctx-1",
            title: "environment",
            preview: "workspace context",
            sections: [],
          },
        ],
        itemsView: "full" as const,
        status: "inProgress" as const,
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  assert.equal(
    isThreadThinking(thread, {
      isLoadingThread: false,
      isSending: false,
    }),
    false,
  );
});

test("isThreadThinking ignores item-derived running state when backend status is idle", () => {
  const thread = {
    ...makeThread(),
    lifecycleStatus: {
      type: "final" as const,
      result: { type: "completed" as const },
    },
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "commandExecution" as const,
            id: "cmd-1",
            command: "rtk git status --short",
            cwd: "/tmp",
            status: "running",
            aggregatedOutput: null,
            exitCode: null,
            durationMs: null,
          },
        ],
        itemsView: "full" as const,
        status: "inProgress" as const,
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  assert.equal(
    isThreadThinking(thread, {
      isLoadingThread: false,
      isSending: false,
    }),
    false,
  );
});

test("isThreadThinking follows backend running active flag", () => {
  const thread: Thread = {
    ...makeThread(),
    lifecycleStatus: { type: "active" as const, activeFlags: ["running"] },
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "userMessage" as const,
            id: "msg-1",
            content: [{ type: "text", text: "hello" }],
          },
          {
            type: "commandExecution" as const,
            id: "cmd-1",
            command: "rtk git status --short",
            cwd: "/tmp",
            status: "running",
            aggregatedOutput: null,
            exitCode: null,
            durationMs: null,
          },
        ],
        itemsView: "full" as const,
        status: "inProgress" as const,
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  assert.equal(
    isThreadThinking(thread, {
      isLoadingThread: false,
      isSending: false,
    }),
    true,
  );
});

test("resolveSelectedThread returns the same object as a plain find and reuses the hint on stable arrays", () => {
  const threads = [
    { id: "a" } as unknown as Thread,
    { id: "b" } as unknown as Thread,
    { id: "c" } as unknown as Thread,
  ];
  const first = resolveSelectedThread(threads, "b", { id: null, index: -1 });
  assert.equal(first.thread, threads[1]);
  assert.deepEqual(first.hint, { id: "b", index: 1 });

  // A new array with the same order (streaming token elsewhere) reuses the hint.
  const next = threads.map((thread) => thread);
  const second = resolveSelectedThread(next, "b", first.hint);
  assert.equal(second.thread, next[1]);
  assert.deepEqual(second.hint, { id: "b", index: 1 });
});

test("resolveSelectedThread re-resolves after reorder, insert and remove", () => {
  const a = { id: "a" } as unknown as Thread;
  const b = { id: "b" } as unknown as Thread;
  const c = { id: "c" } as unknown as Thread;
  let hint = resolveSelectedThread([a, b, c], "c", { id: null, index: -1 }).hint;
  assert.deepEqual(hint, { id: "c", index: 2 });

  // Reorder: c moves to front. Hint index 2 no longer points at c -> rescan.
  const reordered = [c, a, b];
  const reorderedResult = resolveSelectedThread(reordered, "c", hint);
  assert.equal(reorderedResult.thread, c);
  assert.deepEqual(reorderedResult.hint, { id: "c", index: 0 });
  hint = reorderedResult.hint;

  // Insert before: c shifts to index 1 -> hinted slot now holds another id -> rescan.
  const inserted = [{ id: "x" } as unknown as Thread, c, a, b];
  const insertedResult = resolveSelectedThread(inserted, "c", hint);
  assert.equal(insertedResult.thread, c);
  assert.deepEqual(insertedResult.hint, { id: "c", index: 1 });
  hint = insertedResult.hint;

  // Remove selected: must return null and record a miss, not a stale object.
  const removed = [inserted[0], a, b];
  const removedResult = resolveSelectedThread(removed, "c", hint);
  assert.equal(removedResult.thread, null);
  assert.deepEqual(removedResult.hint, { id: "c", index: -1 });
});

test("resolveSelectedThread handles empty selection and empty lists", () => {
  assert.deepEqual(resolveSelectedThread([], null, { id: null, index: -1 }), {
    thread: null,
    hint: { id: null, index: -1 },
  });
  const empty = resolveSelectedThread([], "a", { id: "a", index: 0 });
  assert.equal(empty.thread, null);
  assert.deepEqual(empty.hint, { id: "a", index: -1 });
});

test("resolveSelectedThread reflects an updated selected thread object (self update)", () => {
  const before = { id: "a", name: "v1" } as unknown as Thread;
  const other = { id: "b" } as unknown as Thread;
  const hint = resolveSelectedThread([before, other], "a", { id: null, index: -1 }).hint;
  // Selected thread itself is replaced by the update (new object, same slot).
  const after = { id: "a", name: "v2" } as unknown as Thread;
  const result = resolveSelectedThread([after, other], "a", hint);
  assert.equal(result.thread, after);
  assert.deepEqual(result.hint, { id: "a", index: 0 });
});
