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

/// Whether two entries that ended up adjacent after display filtering may be
/// grouped into one tool cell. Reuses the exact grouping rules of
/// `buildConversationCells` so filtering a hidden row can never merge rows the
/// builder would have kept apart (cross-turn tools, reply cards, inter-agent
/// rows, context rows, unknown-turn patches, standalone notifications).
export function canMergeConversationEntries(
  previousEntry: ConversationEntry,
  nextEntry: ConversationEntry,
): boolean {
  if (previousEntry.kind !== "tool" || nextEntry.kind !== "tool") {
    return false;
  }
  return shouldMergeConversationEntry(
    "tool",
    previousEntry,
    nextEntry,
    EMPTY_COMPACT_SUMMARY_IDS,
  );
}

const EMPTY_COMPACT_SUMMARY_IDS: ReadonlySet<string> = new Set();

function shouldMergeConversationEntry(
  kind: ConversationCell["kind"],
  previousEntry: ConversationEntry,
  nextEntry: ConversationEntry,
  compactSummaryEntryIds: ReadonlySet<string>,
) {
  if (nextEntry.kind === "compact") {
    return false;
  }

  if (kind === "mcpInput" && nextEntry.kind === "mcpInput") {
    // Consecutive same-source inputs merge into one cluster. `external_app`
    // additionally requires the same label; client inputs never merge with any
    // other source (they only merge with each other).
    return mcpInputSourceKey(previousEntry) === mcpInputSourceKey(nextEntry);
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
    // Reply result cards are first-class rows; never merge them into a tool
    // group (the renderer shows one ReplyCardRow per cell and would drop the
    // other entries).
    if (previousEntry.replyCard || nextEntry.replyCard) {
      return false;
    }
    // Patch entries only merge inside a known turn: two entries whose turn id
    // is unknown may belong to different turns, so keep them separate.
    if (
      (previousEntry.fileChange || nextEntry.fileChange) &&
      previousEntry.turnId === undefined
    ) {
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
    // Actual inter-agent rows (with `interAgent` presentation) are first-class
    // visible rows: never merge them with an adjacent ordinary tool. Plain
    // agent-query tools (`read_agent`, `list_agents`, `wait`, `closeAgent`) have
    // no `interAgent` and may group like any other tool.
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
    // An explicit reply row is a first-class visible answer; keep it separate
    // from surrounding agent "thinking" so it never merges into a folded run.
    if (previousEntry.replyRow || nextEntry.replyRow) {
      return false;
    }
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

/// Identity used to decide whether two adjacent `mcpInput` entries belong to the
/// same cluster. `external_app` sources must also match on `label` and the
/// chat/thread they came from, so a cluster never mixes facts from different
/// conversations; other kinds merge on kind alone.
function mcpInputSourceKey(entry: ConversationEntry): string {
  const source = entry.mcpInput?.source;
  const kind = source?.kind ?? "unknown";
  if (kind === "external_app") {
    const lark = entry.mcpInput?.lark;
    const chat = lark?.chatId ?? "";
    const thread = lark?.threadId ?? "";
    return `${kind}:${source?.label?.trim() ?? ""}:${chat}:${thread}`;
  }
  return kind;
}
