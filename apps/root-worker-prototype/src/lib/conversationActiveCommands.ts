import type { ConversationEntry, Thread, ThreadItem } from "../types";
import { selectRunningActiveCommandItems } from "./activeCommands";
import { isLegacyOrphanCommandOutputPlaceholder } from "./conversationToolPresentation";

export type ConversationFlatItemState = {
  id: string;
  item: ThreadItem;
  timestamp: string;
  orderKeyMs?: number;
  sequence?: number;
  entries: ConversationEntry[];
};

type CommandExecutionItem = Extract<ThreadItem, { type: "commandExecution" }>;

type BuildConversationItemEntries = (
  item: ThreadItem,
  options: {
    author: string;
    timestamp: string;
    commandLookup: Map<string, string>;
  },
) => ConversationEntry[];

export function buildActiveCommandConversationTail({
  thread,
  author,
  timestamp,
  orderKeyMs,
  sequenceStart,
  commandLookup,
  historyItemIds,
  includeItem,
  previous,
  buildItemEntries,
}: {
  thread: Pick<Thread, "activeCommandItems">;
  author: string;
  timestamp: (item: ThreadItem) => string;
  orderKeyMs: (item: ThreadItem) => number;
  sequenceStart: number;
  commandLookup: Map<string, string>;
  historyItemIds: ReadonlySet<string>;
  includeItem?: (item: ThreadItem) => boolean;
  previous: { flatItems: ConversationFlatItemState[] } | null | undefined;
  buildItemEntries: BuildConversationItemEntries;
}) {
  const previousFlatItems = buildPreviousActiveCommandFlatItemLookup(previous);
  const flatItems: ConversationFlatItemState[] = [];
  const entries: ConversationEntry[] = [];

  for (const item of selectRunningActiveCommandItems(thread)) {
    if (
      historyItemIds.has(item.id) ||
      isLegacyOrphanCommandOutputPlaceholder(item) ||
      includeItem?.(item) === false
    ) {
      continue;
    }
    const previousFlatItem = previousFlatItems.get(item.id);
    const itemTimestamp = timestamp(item);
    const activeTurnId = activeCommandTurnId(item.id);
    const rebuiltEntries =
      previousFlatItem &&
      previousFlatItem.id === item.id &&
      previousFlatItem.item.type === "commandExecution" &&
      commandExecutionItemsEqual(previousFlatItem.item, item) &&
      previousFlatItem.timestamp === itemTimestamp
        ? previousFlatItem.entries
        : buildItemEntries(item, {
            author,
            timestamp: itemTimestamp,
            commandLookup,
          }).map((entry) => ({
            ...entry,
            turnId: activeTurnId,
          }));

    flatItems.push({
      id: item.id,
      item,
      timestamp: itemTimestamp,
      orderKeyMs: orderKeyMs(item),
      sequence: sequenceStart + flatItems.length,
      entries: rebuiltEntries,
    });
    entries.push(...rebuiltEntries);
  }

  return {
    flatItems,
    entries,
  };
}

function buildPreviousActiveCommandFlatItemLookup(
  previous: { flatItems: ConversationFlatItemState[] } | null | undefined,
) {
  const lookup = new Map<string, ConversationFlatItemState>();
  for (const flatItem of previous?.flatItems ?? []) {
    if (
      flatItem.item.type === "commandExecution" &&
      flatItem.entries.every(
        (entry) => entry.turnId === activeCommandTurnId(flatItem.id),
      )
    ) {
      lookup.set(flatItem.id, flatItem);
    }
  }
  return lookup;
}

function activeCommandTurnId(commandItemId: string) {
  return `active-command:${commandItemId}`;
}

function commandExecutionItemsEqual(
  left: CommandExecutionItem,
  right: CommandExecutionItem,
) {
  return (
    left.id === right.id &&
    left.command === right.command &&
    left.cwd === right.cwd &&
    left.processId === right.processId &&
    left.source === right.source &&
    left.status === right.status &&
    left.initialWaitMs === right.initialWaitMs &&
    left.notifyOn === right.notifyOn &&
    left.aggregatedOutput === right.aggregatedOutput &&
    left.exitCode === right.exitCode &&
    left.durationMs === right.durationMs &&
    left.startedAtMs === right.startedAtMs &&
    left.completedAtMs === right.completedAtMs
  );
}
