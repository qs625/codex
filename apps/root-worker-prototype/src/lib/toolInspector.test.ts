import assert from "node:assert/strict";
import test from "node:test";

import {
  buildToolInspectorViewModel,
  boundedInspectorText,
  findInspectableToolItem,
  redactSensitiveValues,
  selectInspectableToolTransactionIds,
  shouldPruneToolInspectorSelection,
} from "./toolInspector";
import type { Thread, ThreadItem } from "../types";

const builtin = (
  overrides: Partial<Extract<ThreadItem, { type: "builtinToolCall" }>> = {},
) =>
  ({
    type: "builtinToolCall",
    id: "tool-1",
    tool: "list_agents",
    arguments: { path: "/root" },
    status: "completed",
    output: { agents: [{ path: "/root/worker" }] },
    ...overrides,
  }) satisfies Extract<ThreadItem, { type: "builtinToolCall" }>;

test("ordinary tool inspector distinguishes pending, empty, value, and error", () => {
  assert.deepEqual(
    buildToolInspectorViewModel(
      builtin({ status: "running", output: null }),
    ).result,
    { kind: "pending", partial: false },
  );
  assert.deepEqual(
    buildToolInspectorViewModel(builtin({ output: null })).result,
    { kind: "empty", emptyType: "null" },
  );
  assert.deepEqual(
    buildToolInspectorViewModel(builtin({ output: [] })).result,
    { kind: "empty", emptyType: "array" },
  );
  assert.deepEqual(
    buildToolInspectorViewModel(builtin({ output: {} })).result,
    { kind: "empty", emptyType: "object" },
  );
  assert.equal(
    buildToolInspectorViewModel(builtin()).result.kind,
    "value",
  );

  const failed = buildToolInspectorViewModel({
    type: "mcpToolCall",
    id: "mcp-1",
    server: "docs",
    tool: "read",
    status: "failed",
    arguments: { id: "doc-1" },
    result: null,
    error: { code: "NOT_FOUND", message: "Document missing" },
    durationMs: 12,
  }).result;
  assert.deepEqual(failed, {
    kind: "error",
    code: "NOT_FOUND",
    message: "Document missing",
    details: { code: "NOT_FOUND", message: "Document missing" },
  });
});

test("command inspector maps typed command facts without terminal ownership", () => {
  const model = buildToolInspectorViewModel({
    type: "commandExecution",
    id: "command-1",
    command: "pnpm test",
    cwd: "/work/project",
    status: "failed",
    aggregatedOutput: "\u001b[31mfailed\u001b[0m\n",
    exitCode: 1,
    durationMs: 840,
  });
  assert.deepEqual(model.command, {
    output: "\u001b[31mfailed\u001b[0m\n",
    exitCode: 1,
    durationMs: 840,
    running: false,
  });
  assert.deepEqual(model.parameters, {
    command: "pnpm test",
    cwd: "/work/project",
    notifyOn: null,
  });
});

test("selection resolves replayed typed items and live command items by id", () => {
  const command = {
    type: "commandExecution",
    id: "live-command",
    command: "tail -f output.log",
    cwd: "/work",
    status: "running",
    aggregatedOutput: "line\n",
    exitCode: null,
    durationMs: null,
  } satisfies Extract<ThreadItem, { type: "commandExecution" }>;
  const thread = {
    id: "thread-1",
    turns: [{ items: [builtin()], id: "turn-1" }],
    activeCommandItems: [command],
  } as Thread;
  assert.equal(findInspectableToolItem(thread, "tool-1")?.id, "tool-1");
  assert.equal(
    findInspectableToolItem(thread, "live-command")?.id,
    "live-command",
  );
  assert.equal(findInspectableToolItem(thread, "missing"), null);
});

test("inspectable transaction ids keep their Set identity while the content is unchanged", () => {
  const command = {
    type: "commandExecution",
    id: "live-command",
    command: "tail -f output.log",
    cwd: "/work",
    status: "running",
    aggregatedOutput: "line\n",
    exitCode: null,
    durationMs: null,
  } satisfies Extract<ThreadItem, { type: "commandExecution" }>;
  const thread = {
    id: "thread-1",
    turns: [{ items: [builtin()], id: "turn-1" }],
    activeCommandItems: [command],
  } as Thread;
  const cells = (ids: string[]) => [
    { entries: ids.map((id) => ({ id, kind: "tool" as const })) },
  ];
  const first = selectInspectableToolTransactionIds(
    thread,
    cells(["tool-1", "live-command", "not-a-tool"]),
    null,
  );
  assert.deepEqual([...first].sort(), ["live-command", "tool-1"]);
  const second = selectInspectableToolTransactionIds(
    thread,
    cells(["live-command", "tool-1"]),
    first,
  );
  assert.equal(second, first, "same ids reuse the previous Set reference");
  const third = selectInspectableToolTransactionIds(
    thread,
    cells(["tool-1"]),
    second,
  );
  assert.notEqual(third, second);
  assert.deepEqual([...third], ["tool-1"]);
  // Command input facts resolve their inspect item id too.
  const facts = selectInspectableToolTransactionIds(
    thread,
    [{ entries: [{ id: "fact-1", kind: "event", inputFact: { inspectItemId: "live-command" } }] }],
    null,
  );
  assert.deepEqual([...facts], ["live-command"]);
});

test("inspectable transaction ids preserve first-match semantics for duplicate ids within a turn", () => {
  const cells = [
    { entries: [{ id: "duplicate", kind: "tool" as const }] },
  ];
  const thread = {
    id: "thread-duplicate",
    turns: [
      {
        id: "turn-1",
        items: [
          { type: "agentMessage", id: "duplicate", text: "first" } as ThreadItem,
          builtin({ id: "duplicate" }),
        ],
      },
    ],
  } as Thread;
  assert.deepEqual([
    ...selectInspectableToolTransactionIds(thread, cells, null),
  ], []);

  const laterThread = {
    ...thread,
    turns: [
      ...thread.turns,
      { id: "turn-2", items: [builtin({ id: "duplicate" })] },
    ],
  } as Thread;
  assert.deepEqual([
    ...selectInspectableToolTransactionIds(laterThread, cells, null),
  ], ["duplicate"]);
});

test("inspectable transaction ids match linear lookup across a large fixture", () => {
  const inspectableTypes = new Set([
    "builtinToolCall",
    "dynamicToolCall",
    "mcpToolCall",
    "eventDrivenToolCall",
    "eventCommandCall",
    "commandExecution",
  ]);
  const inspectable = (item: ThreadItem) => inspectableTypes.has(item.type);
  const reference = (
    thread: Thread,
    cells: Array<{
      entries: Array<{
        id: string;
        kind: string;
        inputFact?: { inspectItemId?: string };
      }>;
    }>,
  ) => {
    const result = new Set<string>();
    for (const cell of cells) {
      for (const entry of cell.entries) {
        const itemId =
          entry.kind === "tool" ? entry.id : entry.inputFact?.inspectItemId;
        if (!itemId || result.has(itemId)) continue;
        const found =
          thread.turns.some((turn) =>
            turn.items.some(
              (item) => item.id === itemId && inspectable(item),
            ),
          ) ||
          [
            ...(thread.activeCommandItems ?? []),
            ...(thread.activeSubscriptionItems ?? []),
          ].some((item) => item.id === itemId && inspectable(item));
        if (found) result.add(itemId);
      }
    }
    return result;
  };

  const toolIds: string[] = [];
  const turns = Array.from({ length: 80 }, (_, turnIndex) => {
    const items = Array.from({ length: 30 }, (_, itemIndex) => {
      const id = `turn-${turnIndex}-item-${itemIndex}`;
      if (itemIndex % 3 === 0) toolIds.push(id);
      return itemIndex % 3 === 0
        ? builtin({ id, tool: `tool-${itemIndex}` })
        : ({ type: "agentMessage", id, text: `message ${itemIndex}` } as ThreadItem);
    });
    return { id: `turn-${turnIndex}`, items };
  });
  const activeCommands = Array.from({ length: 12 }, (_, index) => ({
    type: "commandExecution" as const,
    id: `active-command-${index}`,
    command: `echo ${index}`,
    cwd: "/work",
    status: "running" as const,
    aggregatedOutput: "",
    exitCode: null,
    durationMs: null,
  }));
  const thread = {
    id: "thread-large",
    turns,
    activeCommandItems: activeCommands,
  } as Thread;
  const visibleIds = [
    ...toolIds,
    ...activeCommands.map((item) => item.id),
    "missing",
  ];
  const cells = [
    { entries: visibleIds.map((id) => ({ id, kind: "tool" })) },
    {
      entries: [
        {
          id: "fact",
          kind: "event",
          inputFact: { inspectItemId: "active-command-0" },
        },
      ],
    },
  ];

  const actual = selectInspectableToolTransactionIds(thread, cells, null);
  const expected = reference(thread, cells);
  assert.deepEqual([...actual].sort(), [...expected].sort());
  assert.equal(actual.size, toolIds.length + activeCommands.length);

  const repeated = selectInspectableToolTransactionIds(thread, cells, actual);
  assert.equal(
    repeated,
    actual,
    "unchanged selection reuses the previous Set identity",
  );
});

test("thread switching preserves the source selection and prunes only missing current items", () => {
  assert.equal(
    shouldPruneToolInspectorSelection({
      itemExists: false,
      selectedThreadId: "thread-b",
      selectionThreadId: "thread-a",
    }),
    false,
  );
  assert.equal(
    shouldPruneToolInspectorSelection({
      itemExists: true,
      selectedThreadId: "thread-a",
      selectionThreadId: "thread-a",
    }),
    false,
  );
  assert.equal(
    shouldPruneToolInspectorSelection({
      itemExists: false,
      selectedThreadId: "thread-a",
      selectionThreadId: "thread-a",
    }),
    true,
  );
});

test("unsupported typed values use the explicit unknown fallback", () => {
  const cyclic: { self?: unknown } = {};
  cyclic.self = cyclic;
  assert.deepEqual(
    buildToolInspectorViewModel(builtin({ output: cyclic })).result,
    {
      kind: "unknown",
      value: "[Unserializable typed value]",
    },
  );
});

test("secret-shaped typed fields are redacted before display and copy", () => {
  assert.deepEqual(
    redactSensitiveValues({
      api_key: "secret",
      nested: { password: "hidden", visible: "ok" },
      tokenCount: 4,
    }),
    {
      api_key: "[REDACTED]",
      nested: { password: "[REDACTED]", visible: "ok" },
      tokenCount: 4,
    },
  );
});

test("cyclic parameters and errors remain bounded while secrets stay redacted", () => {
  const parameters: Record<string, unknown> = { api_key: "secret" };
  parameters.self = parameters;
  const parameterModel = buildToolInspectorViewModel(
    builtin({ arguments: parameters }),
  );
  assert.deepEqual(parameterModel.parameters, {
    api_key: "[REDACTED]",
    self: "[Circular]",
  });

  const error: Record<string, unknown> = {
    message: "failed",
    access_token: "secret",
  };
  error.self = error;
  const errorResult = buildToolInspectorViewModel({
    type: "mcpToolCall",
    id: "mcp-cyclic",
    server: "server",
    tool: "tool",
    status: "failed",
    arguments: {},
    result: null,
    error,
    durationMs: null,
  }).result;
  assert.deepEqual(errorResult, {
    kind: "error",
    code: null,
    message: "failed",
    details: {
      message: "failed",
      access_token: "[REDACTED]",
      self: "[Circular]",
    },
  });
});

test("wide parameters retain complete redacted data while display is bounded", () => {
  const wideArray = Array.from({ length: 20_000 }, (_, index) => index);
  const redactedArray = redactSensitiveValues(wideArray) as unknown[];
  assert.equal(redactedArray.length, 20_000);
  assert.equal(redactedArray.at(-1), 19_999);

  const wideObject: Record<string, number> = {};
  for (let index = 0; index < 20_000; index += 1) {
    wideObject[`field_${index}`] = index;
  }
  const redactedObject = redactSensitiveValues(wideObject) as Record<
    string,
    unknown
  >;
  assert.equal(Object.keys(redactedObject).length, 20_000);
  assert.equal(redactedObject.field_19999, 19_999);

  const fullText = JSON.stringify(redactedArray, null, 2);
  const display = boundedInspectorText(fullText, 200, 20);
  assert.equal(display.truncated, true);
  assert.equal(display.preview.split("\n").length, 20);
  assert.match(fullText, /19999/);
});
