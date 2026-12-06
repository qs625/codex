import type { ConversationCell, ConversationEntry } from "../types";

export function buildConversationCells(
  entries: ConversationEntry[],
  previousCells?: ConversationCell[] | null,
): ConversationCell[] {
  const cells: ConversationCell[] = [];
  const previousCellsByKey = previousCells && new Map(
    previousCells.map((cell) => [`${cell.kind}:${cell.id}`, cell]),
  );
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

    let end = entryIndex + 1;
    while (
      entry.kind !== "compact" &&
      end < entries.length &&
      shouldMergeConversationEntry(
        entry.kind,
        entries[end - 1]!,
        entries[end]!,
        compactSummaryEntryIds,
      )
    ) {
      end += 1;
    }

    const existingCell = previousCellsByKey?.get(`${entry.kind}:${entry.id}`);
    const canReuse =
      existingCell &&
      existingCell.entries.length === end - entryIndex &&
      existingCell.entries.every(
        (previousEntry, offset) => previousEntry === entries[entryIndex + offset],
      );
    cells.push(canReuse ? existingCell : {
      id: entry.id,
      kind: entry.kind,
      entries: entries.slice(entryIndex, end),
    });
    entryIndex = end;
  }
  return cells;
}

function shouldMergeConversationEntry(
  kind: ConversationCell["kind"],
  previousEntry: ConversationEntry,
  nextEntry: ConversationEntry,
  compactSummaryEntryIds: ReadonlySet<string>,
) {
  if (previousEntry.fileChange || nextEntry.fileChange) {
    return (
      kind === "tool" &&
      nextEntry.kind === "tool" &&
      Boolean(previousEntry.fileChange && nextEntry.fileChange) &&
      previousEntry.turnId !== undefined &&
      previousEntry.turnId === nextEntry.turnId
    );
  }

  if (nextEntry.kind === "compact") {
    return false;
  }

  if (kind === "mcpInput" || nextEntry.kind === "mcpInput") {
    return false;
  }

  if (kind === "artifact" || nextEntry.kind === "artifact") {
    return false;
  }

  if (kind === "tool" && nextEntry.kind === "tool") {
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
    kind === "message" &&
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
