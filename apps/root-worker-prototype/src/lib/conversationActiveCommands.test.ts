import test from "node:test";
import assert from "node:assert/strict";

import { buildActiveCommandConversationTail } from "./conversationActiveCommands";
import type { ConversationEntry, ThreadItem } from "../types";

function commandItem(
  overrides: Partial<Extract<ThreadItem, { type: "commandExecution" }>> = {},
) {
  return {
    type: "commandExecution" as const,
    id: "cmd-1",
    command: "pnpm test",
    cwd: "/work/project",
    status: "running",
    aggregatedOutput: "x".repeat(3 * 1024 * 1024),
    exitCode: null,
    durationMs: null,
    startedAtMs: 1,
    completedAtMs: null,
    ...overrides,
  };
}

function entry(): ConversationEntry {
  return {
    id: "cmd-1",
    turnId: "active-command:cmd-1",
    kind: "tool",
    author: "root",
    role: "system",
    text: "work/project • running",
    timestamp: "09:41",
    attachments: [],
    toolName: "pnpm test",
    toolStatus: "running",
    toolCategory: "command",
  };
}

test("active command reuse compares exact fields without serializing the output", () => {
  const previousItem = Object.assign(commandItem(), {
    toJSON() {
      throw new Error("active command comparison must not stringify");
    },
  });
  const currentItem = Object.assign(commandItem(), {
    toJSON() {
      throw new Error("active command comparison must not stringify");
    },
  });
  const previousEntries = [entry()];
  let rebuilds = 0;

  const result = buildActiveCommandConversationTail({
    thread: { activeCommandItems: [currentItem] },
    author: "root",
    timestamp: () => "09:41",
    orderKeyMs: () => 1,
    sequenceStart: 0,
    commandLookup: new Map(),
    historyItemIds: new Set(),
    previous: {
      flatItems: [
        {
          id: "cmd-1",
          item: previousItem,
          timestamp: "09:41",
          orderKeyMs: 1,
          sequence: 0,
          entries: previousEntries,
        },
      ],
    },
    buildItemEntries: () => {
      rebuilds += 1;
      return [entry()];
    },
  });

  assert.equal(rebuilds, 0);
  assert.equal(result.flatItems[0]?.entries, previousEntries);
  assert.equal(result.entries[0], previousEntries[0]);
});

test("active command output growth rebuilds the derived entry", () => {
  const previousItem = commandItem({ aggregatedOutput: "first" });
  const currentItem = commandItem({ aggregatedOutput: "first\nsecond" });
  let rebuilds = 0;

  const result = buildActiveCommandConversationTail({
    thread: { activeCommandItems: [currentItem] },
    author: "root",
    timestamp: () => "09:41",
    orderKeyMs: () => 1,
    sequenceStart: 0,
    commandLookup: new Map(),
    historyItemIds: new Set(),
    previous: {
      flatItems: [
        {
          id: "cmd-1",
          item: previousItem,
          timestamp: "09:41",
          orderKeyMs: 1,
          sequence: 0,
          entries: [entry()],
        },
      ],
    },
    buildItemEntries: () => {
      rebuilds += 1;
      return [entry()];
    },
  });

  assert.equal(rebuilds, 1);
  assert.equal(result.flatItems[0]?.item, currentItem);
});
