import assert from "node:assert/strict";
import test from "node:test";

import { filterConversationCellsForDisplay } from "./conversationPresentation";
import type { ConversationCell, ConversationEntry } from "../types";

function entry(
  id: string,
  toolCategory?: "command" | "commandNotification",
): ConversationEntry {
  return {
    id,
    kind: "tool" as const,
    author: "Morpheus",
    role: "agent",
    text: id,
    timestamp: "now",
    attachments: [],
    toolCategory,
  };
}

function userEntry(id: string, text: string): ConversationEntry {
  return {
    id,
    kind: "message",
    author: "You",
    role: "user",
    text,
    timestamp: "now",
    attachments: [],
  };
}

function eventEntry(id: string, text: string): ConversationEntry {
  return {
    id,
    kind: "event",
    author: "root",
    role: "system",
    text,
    timestamp: "now",
    attachments: [],
  };
}

function initContextEntry(
  id: string,
  label = "Runtime Activity",
): ConversationEntry {
  return {
    id,
    kind: "tool",
    author: "root",
    role: "system",
    text: "Runtime restart evidence.",
    timestamp: "now",
    attachments: [],
    toolName: `Init Context · ${label}`,
    toolStatus: "completed",
    toolDetails: `${label}\nRuntime restart evidence.`,
    toolCategory: "context",
  };
}

test("keeps command entries visible while filtering command notifications", () => {
  const cells = [
    {
      id: "mixed",
      kind: "tool",
      entries: [entry("message"), entry("command", "command")],
    },
    {
      id: "notification",
      kind: "tool",
      entries: [entry("notification", "commandNotification")],
    },
  ] satisfies ConversationCell[];

  assert.deepEqual(filterConversationCellsForDisplay(cells), [
    {
      id: "mixed",
      kind: "tool",
      entries: [entry("message"), entry("command", "command")],
    },
  ]);
  assert.equal(cells[0].entries.length, 2);
});

test("keeps top-level init context and flat post-compact init context", () => {
  const cells = [
    {
      id: "live-init-context",
      kind: "tool",
      entries: [initContextEntry("ctx-live")],
    },
    {
      id: "compact",
      kind: "compact",
      entries: [entry("compact-entry")],
    },
    {
      id: "retained-init-context",
      kind: "tool",
      entries: [initContextEntry("ctx-retained")],
    },
    {
      id: "ordinary-context",
      kind: "tool",
      entries: [initContextEntry("ctx-different", "Environment")],
    },
  ] satisfies ConversationCell[];

  assert.deepEqual(
    filterConversationCellsForDisplay(cells).flatMap((cell) =>
      cell.entries.flatMap((displayEntry) => [displayEntry.id]),
    ),
    ["ctx-live", "compact-entry", "ctx-retained", "ctx-different"],
  );
});

test("does not use presentation filtering to reconcile typed recovery facts", () => {
  const prompt =
    "Morpheus 已恢复预期的 Runtime Capsule 重启请求。\n\n恢复标识：runtime-restart:call_same";
  const cells = [
    {
      id: "typed-recovery",
      kind: "event",
      entries: [
        eventEntry(
          "runtime-restart:call_same",
          "Runtime Capsule recovery: health check failed",
        ),
      ],
    },
    {
      id: "durable-recovery",
      kind: "message",
      entries: [userEntry("item-26", prompt)],
    },
  ] satisfies ConversationCell[];

  assert.deepEqual(
    filterConversationCellsForDisplay(cells).flatMap((cell) =>
      cell.entries.map((entry) => entry.id),
    ),
    ["runtime-restart:call_same", "item-26"],
  );
});

test("keeps typed restart recovery event when no durable user row exists", () => {
  const cells = [
    {
      id: "typed-recovery",
      kind: "event",
      entries: [
        eventEntry(
          "runtime-restart:call_only",
          "Runtime Capsule recovery: health check failed",
        ),
      ],
    },
  ] satisfies ConversationCell[];

  assert.deepEqual(
    filterConversationCellsForDisplay(cells).flatMap((cell) =>
      cell.entries.map((entry) => entry.id),
    ),
    ["runtime-restart:call_only"],
  );
});

test("does not treat ordinary user mentions of restart ids as recovery rows", () => {
  const cells = [
    {
      id: "typed-recovery",
      kind: "event",
      entries: [
        eventEntry(
          "runtime-restart:call_same",
          "Runtime Capsule recovery: health check failed",
        ),
      ],
    },
    {
      id: "ordinary-user",
      kind: "message",
      entries: [
        userEntry(
          "ordinary-user-message",
          "请检查 runtime-restart:call_same 为什么显示了两次。",
        ),
      ],
    },
  ] satisfies ConversationCell[];

  assert.deepEqual(
    filterConversationCellsForDisplay(cells).flatMap((cell) =>
      cell.entries.map((entry) => entry.id),
    ),
    ["runtime-restart:call_same", "ordinary-user-message"],
  );
});

test("keeps active root restart recovery marker row once", () => {
  const prompt =
    "Morpheus 已恢复预期的 Runtime Capsule 重启请求。\n\n恢复标识：runtime-restart:call_active";
  const cells = [
    {
      id: "active-recovery",
      kind: "message",
      entries: [userEntry("item-active", prompt)],
    },
  ] satisfies ConversationCell[];

  assert.deepEqual(
    filterConversationCellsForDisplay(cells).flatMap((cell) =>
      cell.entries.map((entry) => entry.id),
    ),
    ["item-active"],
  );
});

test("keeps independent same-text non-recovery user rows", () => {
  const cells = [
    {
      id: "first-user",
      kind: "message",
      entries: [userEntry("user-1", "repeat")],
    },
    {
      id: "second-user",
      kind: "message",
      entries: [userEntry("user-2", "repeat")],
    },
  ] satisfies ConversationCell[];

  assert.deepEqual(
    filterConversationCellsForDisplay(cells).flatMap((cell) =>
      cell.entries.map((entry) => entry.id),
    ),
    ["user-1", "user-2"],
  );
});

test("keeps distinct restart recovery request ids", () => {
  const cells = [
    {
      id: "first-recovery",
      kind: "message",
      entries: [
        userEntry(
          "item-1",
          "Morpheus 已恢复预期的 Runtime Capsule 重启请求 call_first；该请求已完成。",
        ),
      ],
    },
    {
      id: "second-recovery",
      kind: "message",
      entries: [
        userEntry(
          "item-2",
          "Morpheus 已恢复预期的 Runtime Capsule 重启请求 call_second；该请求已完成。",
        ),
      ],
    },
  ] satisfies ConversationCell[];

  assert.deepEqual(
    filterConversationCellsForDisplay(cells).flatMap((cell) =>
      cell.entries.map((entry) => entry.id),
    ),
    ["item-1", "item-2"],
  );
});

test("returns original cell references when nothing is filtered", () => {
  const cells = [
    {
      id: "message",
      kind: "message",
      entries: [entry("m1"), entry("m2")],
    },
    {
      id: "tool",
      kind: "tool",
      entries: [entry("t1", "command")],
    },
  ] satisfies ConversationCell[];

  const filtered = filterConversationCellsForDisplay(cells);
  assert.equal(filtered.length, 2);
  assert.ok(Object.is(filtered[0], cells[0]));
  assert.ok(Object.is(filtered[1], cells[1]));
});

test("allocates a new cell only when a commandNotification entry is dropped", () => {
  const keep = {
    id: "keep",
    kind: "tool",
    entries: [entry("t1", "command")],
  } satisfies ConversationCell;
  const mixed = {
    id: "mixed",
    kind: "tool",
    entries: [entry("m1"), entry("n1", "commandNotification")],
  } satisfies ConversationCell;

  const filtered = filterConversationCellsForDisplay([keep, mixed]);
  assert.equal(filtered.length, 2);
  assert.ok(Object.is(filtered[0], keep), "untouched cell keeps identity");
  assert.ok(!Object.is(filtered[1], mixed), "filtered cell is a new object");
  assert.deepEqual(filtered[1].entries.map((e) => e.id), ["m1"]);
});

test("hides every command input-fact notification in both locales", () => {
  const commandFact = (
    id: string,
    title: string,
    status: "completed" | "failed" | "received",
  ): ConversationEntry => ({
    ...eventEntry(id, title),
    inputFact: {
      kind: "command",
      title,
      detail: null,
      status,
      inspectItemId: "cmd-1",
    },
  });
  const cells = [
    {
      id: "command",
      kind: "event",
      entries: [
        commandFact("output", "Command output available", "received"),
        commandFact("completed", "Command completed", "completed"),
        commandFact("failed", "Command failed", "failed"),
        commandFact("exit", "Command exit received", "received"),
        commandFact("updated", "Command update received", "received"),
        commandFact("zh-output", "命令输出已就绪", "received"),
        commandFact("zh-completed", "命令已完成", "completed"),
        commandFact("zh-failed", "命令失败", "failed"),
        commandFact("zh-exit", "已收到命令退出事件", "received"),
        commandFact("zh-updated", "已收到命令更新", "received"),
      ],
    },
  ] satisfies ConversationCell[];

  assert.deepEqual(
    filterConversationCellsForDisplay(cells).flatMap((cell) =>
      cell.entries.map((displayEntry) => displayEntry.id),
    ),
    [],
  );
});

test("hides failed command exit input facts while keeping the command tool row", () => {
  const tool = toolEntry("cmd-1");
  const failure: ConversationEntry = {
    ...eventEntry("cmd-1:notification:exit", "Command failed"),
    inputFact: {
      kind: "command",
      title: "Command failed",
      detail: null,
      status: "failed",
      inspectItemId: "cmd-1",
    },
  };
  const cells: ConversationCell[] = [
    { id: "cmd-1", kind: "tool", entries: [tool] },
    { id: "failed-notification", kind: "event", entries: [failure] },
  ];

  const filtered = filterConversationCellsForDisplay(cells);

  assert.deepEqual(
    filtered.map((cell) => [cell.kind, cell.entries.map((e) => e.id)]),
    [["tool", ["cmd-1"]]],
  );
  assert.ok(Object.is(filtered[0], cells[0]), "untouched tool cell keeps identity");
});

test("keeps non-command input facts visible", () => {
  const subscription: ConversationEntry = {
    ...eventEntry("sub-1", "Subscription event"),
    inputFact: {
      kind: "subscription",
      title: "Subscription event",
      detail: "child notification",
      status: "received",
    },
  };
  const cells: ConversationCell[] = [
    { id: "sub-1", kind: "event", entries: [subscription] },
  ];

  const filtered = filterConversationCellsForDisplay(cells);

  assert.deepEqual(
    filtered.map((cell) => cell.entries.map((e) => e.id)),
    [["sub-1"]],
  );
});

function toolEntry(
  id: string,
  overrides: Partial<ConversationEntry> = {},
): ConversationEntry {
  return {
    id,
    kind: "tool",
    author: "Morpheus",
    role: "agent",
    text: id,
    timestamp: "now",
    attachments: [],
    toolName: "exec_command",
    toolStatus: "completed",
    toolCategory: "command",
    turnId: "turn-1",
    ...overrides,
  };
}

test("re-groups tool cells that a hidden command notification separated", () => {
  const cells: ConversationCell[] = [
    { id: "t1", kind: "tool", entries: [toolEntry("t1")] },
    { id: "n1", kind: "event", entries: [entry("n1", "commandNotification")] },
    { id: "t2", kind: "tool", entries: [toolEntry("t2")] },
    { id: "n2", kind: "event", entries: [entry("n2", "commandNotification")] },
    { id: "t3", kind: "tool", entries: [toolEntry("t3")] },
  ];

  const filtered = filterConversationCellsForDisplay(cells);

  assert.deepEqual(
    filtered.map((cell) => [cell.kind, cell.entries.map((e) => e.id)]),
    [["tool", ["t1", "t2", "t3"]]],
  );
  // The merged cell is anchored on the first tool cell and keeps its identity
  // key (kind:id) stable.
  assert.equal(filtered[0]!.id, "t1");
});

test("re-groups tool cells separated by hidden command input facts", () => {
  const fact = (id: string, title: string): ConversationEntry => ({
    ...eventEntry(id, title),
    inputFact: {
      kind: "command",
      title,
      detail: null,
      status: title === "Command failed" ? "failed" : "received",
      inspectItemId: "cmd-1",
    },
  });
  const cells: ConversationCell[] = [
    { id: "t1", kind: "tool", entries: [toolEntry("t1")] },
    { id: "fact", kind: "event", entries: [fact("f1", "Command completed")] },
    { id: "fact2", kind: "event", entries: [fact("f2", "Command failed")] },
    { id: "fact3", kind: "event", entries: [fact("f3", "Command exit received")] },
    { id: "t2", kind: "tool", entries: [toolEntry("t2")] },
  ];

  const filtered = filterConversationCellsForDisplay(cells);

  assert.deepEqual(
    filtered.map((cell) => [cell.kind, cell.entries.map((e) => e.id)]),
    [["tool", ["t1", "t2"]]],
  );
});

test("does not merge tool cells across a hidden separator when the merge rules forbid it", () => {
  const replyCard = toolEntry("reply", {
    replyCard: {
      threadId: "thread-1",
      status: "delivered",
      messageId: "om_1",
      sourceLabel: "Lark",
    },
  });
  const interAgent = toolEntry("agent", {
    interAgent: {
      kind: "incoming",
      direction: "incoming",
      targetPaths: [],
      primaryPath: "/root/child",
      title: "child",
    },
  });
  const context = toolEntry("ctx", { toolCategory: "context" });
  const unknownTurnPatch = toolEntry("patch", {
    turnId: undefined,
    fileChange: {
      type: "fileChange",
      id: "patch",
      status: "completed",
      changes: [],
    },
  });
  const otherTurn = toolEntry("turn-2", { turnId: "turn-2" });
  const cases: Array<[string, ConversationEntry]> = [
    ["reply card", replyCard],
    ["inter-agent", interAgent],
    ["context", context],
    ["unknown-turn patch", unknownTurnPatch],
    ["cross-turn", otherTurn],
  ];
  for (const [label, second] of cases) {
    const cells: ConversationCell[] = [
      { id: "t1", kind: "tool", entries: [toolEntry("t1")] },
      {
        id: "n1",
        kind: "event",
        entries: [entry("n1", "commandNotification")],
      },
      { id: second.id, kind: "tool", entries: [second] },
    ];
    const filtered = filterConversationCellsForDisplay(cells);
    assert.deepEqual(
      filtered.map((cell) => cell.entries.map((e) => e.id)),
      [["t1"], [second.id]],
      label,
    );
  }
});

test("does not merge tool cells that were already adjacent without a hidden separator", () => {
  const cells: ConversationCell[] = [
    { id: "t1", kind: "tool", entries: [toolEntry("t1")] },
    { id: "t2", kind: "tool", entries: [toolEntry("t2")] },
  ];

  const filtered = filterConversationCellsForDisplay(cells);

  assert.deepEqual(
    filtered.map((cell) => cell.entries.map((e) => e.id)),
    [["t1"], ["t2"]],
  );
  assert.ok(Object.is(filtered[0], cells[0]));
  assert.ok(Object.is(filtered[1], cells[1]));
});

test("keeps an unfiltered trailing tool cell untouched after a dropped notification", () => {
  const cells: ConversationCell[] = [
    { id: "t1", kind: "tool", entries: [toolEntry("t1")] },
    { id: "n1", kind: "event", entries: [entry("n1", "commandNotification")] },
    { id: "msg", kind: "message", entries: [userEntry("m1", "hi")] },
  ];

  const filtered = filterConversationCellsForDisplay(cells);

  assert.deepEqual(
    filtered.map((cell) => [cell.kind, cell.entries.map((e) => e.id)]),
    [
      ["tool", ["t1"]],
      ["message", ["m1"]],
    ],
  );
});
