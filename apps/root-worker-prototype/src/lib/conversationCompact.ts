import type { ConversationCell, ConversationEntry } from "../types";

export function buildConversationCells(
  entries: ConversationEntry[],
  previousCells?: ConversationCell[] | null,
): ConversationCell[] {
  const cells = buildConversationCellsForSegment(entries);
  return reuseConversationCells(cells, previousCells);
}

function buildConversationCellsForSegment(
  entries: ConversationEntry[],
): ConversationCell[] {
  const cells: ConversationCell[] = [];
  const compactSummaryEntryIds = new Set(
    entries.flatMap((entry) =>
      entry.kind === "compact" ? [`${entry.id}:summary`] : [],
    ),
  );
  let entryIndex = 0;

  while (entryIndex < entries.length) {
    const entry = entries[entryIndex];
    if (!entry) {
      entryIndex += 1;
      continue;
    }

    if (entry.kind === "compact") {
      cells.push({
        id: entry.id,
        kind: "compact",
        entries: [entry],
      });
      entryIndex += 1;
      continue;
    }

    const nextCellEntries = [entry];
    while (
      entryIndex + nextCellEntries.length < entries.length &&
      shouldMergeConversationEntry(
        {
          id: nextCellEntries[0]?.id ?? entry.id,
          kind: nextCellEntries[0]?.kind ?? entry.kind,
          entries: nextCellEntries,
        },
        entries[entryIndex + nextCellEntries.length]!,
        compactSummaryEntryIds,
      )
    ) {
      nextCellEntries.push(entries[entryIndex + nextCellEntries.length]!);
    }

    cells.push({
      id: nextCellEntries[0]?.id ?? entry.id,
      kind: nextCellEntries[0]?.kind ?? entry.kind,
      entries: nextCellEntries,
    });

    entryIndex += nextCellEntries.length;
  }

  return cells;
}

function reuseConversationCells(
  cells: ConversationCell[],
  previousCells?: ConversationCell[] | null,
): ConversationCell[] {
  if (!previousCells) {
    return cells;
  }

  const previousCellsByKey = new Map(
    previousCells.map((cell) => [conversationCellReuseKey(cell), cell]),
  );

  return cells.map((cell) => {
    const existingCell = previousCellsByKey.get(conversationCellReuseKey(cell));
    if (
      existingCell &&
      existingCell.entries.length === cell.entries.length &&
      existingCell.entries.every(
        (entry, entryIndex) => entry === cell.entries[entryIndex],
      )
    ) {
      return existingCell;
    }
    return cell;
  });
}

function conversationCellReuseKey(cell: ConversationCell) {
  return `${cell.kind}:${cell.id}`;
}

function shouldMergeConversationEntry(
  cell: ConversationCell,
  nextEntry: ConversationEntry,
  compactSummaryEntryIds: ReadonlySet<string>,
) {
  const previousEntry = cell.entries.at(-1);
  if (!previousEntry) {
    return false;
  }
  if (previousEntry.fileChange || nextEntry.fileChange) {
    return (
      cell.kind === "tool" &&
      nextEntry.kind === "tool" &&
      Boolean(previousEntry.fileChange && nextEntry.fileChange) &&
      previousEntry.turnId !== undefined &&
      previousEntry.turnId === nextEntry.turnId
    );
  }

  if (nextEntry.kind === "compact") {
    return false;
  }

  if (cell.kind === "artifact" || nextEntry.kind === "artifact") {
    return false;
  }

  if (cell.kind === "tool" && nextEntry.kind === "tool") {
    if (previousEntry.turnId !== nextEntry.turnId) {
      return false;
    }
    if (
      isStandaloneNotificationEntry(previousEntry) ||
      isStandaloneNotificationEntry(nextEntry)
    ) {
      return canMergeStandaloneToolNotifications(previousEntry, nextEntry);
    }
    if (
      previousEntry.toolCategory === "context" ||
      nextEntry.toolCategory === "context"
    ) {
      return false;
    }
    if (Boolean(previousEntry.interAgent) !== Boolean(nextEntry.interAgent)) {
      return false;
    }
    return previousEntry.interAgent ? false : true;
  }

  if (
    cell.kind === "message" &&
    nextEntry.kind === "message" &&
    previousEntry.role === "agent" &&
    nextEntry.role === "agent"
  ) {
    if (
      compactSummaryEntryIds.has(previousEntry.id) ||
      compactSummaryEntryIds.has(nextEntry.id)
    ) {
      return false;
    }
    if (
      previousEntry.turnId === undefined ||
      nextEntry.turnId === undefined ||
      previousEntry.turnId !== nextEntry.turnId
    ) {
      return false;
    }
    return true;
  }

  return false;
}

function canMergeStandaloneToolNotifications(
  previousEntry: ConversationEntry,
  nextEntry: ConversationEntry,
) {
  return (
    isMergeableCommandNotificationEntry(previousEntry) &&
    isMergeableCommandNotificationEntry(nextEntry)
  );
}

function isMergeableCommandNotificationEntry(entry: ConversationEntry) {
  return entry.toolCategory === "commandNotification";
}

function isStandaloneNotificationEntry(entry: ConversationEntry) {
  return (
    entry.toolCategory === "commandNotification" ||
    entry.toolCategory === "childCompletion" ||
    entry.toolCategory === "subagentNotification"
  );
}
