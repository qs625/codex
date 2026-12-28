import "../i18n/catalogs/conversation";
import type { ConversationCell } from "../types";
import { getTranslator } from "../i18n";
import { canMergeConversationEntries } from "./conversationCompact";

const HIDDEN_COMMAND_NOTIFICATION_TITLES = new Set(
  (["en", "zh-CN"] as const).flatMap((locale) => {
    const text = getTranslator("conversation", locale);
    return [
      text("commandOutputAvailable"),
      text("commandCompleted"),
      text("commandFailed"),
      text("commandExitReceived"),
      text("commandUpdated"),
    ];
  }),
);

// Command notifications are background progress/status facts; the command tool
// row already carries the inspectable output drawer. Keep these rows out of the
// transcript in every locale (covers both commandExecutionNotification and
// codeModeCellNotification input facts).
function isHiddenCommandNotification(
  entry: ConversationCell["entries"][number],
) {
  return (
    entry.inputFact?.kind === "command" &&
    HIDDEN_COMMAND_NOTIFICATION_TITLES.has(entry.inputFact.title)
  );
}

export function filterConversationCellsForDisplay(
  cells: ConversationCell[],
): ConversationCell[] {
  const filtered: ConversationCell[] = [];
  // A hidden cell (a command notification that display filtering drops) used
  // to sit between two tool cells and kept `buildConversationCells` from
  // grouping them. Once the separator is gone, re-group the now-adjacent tool
  // cells with the same rules the builder uses.
  let droppedSinceLastCell = false;
  for (const cell of cells) {
    const entries = cell.entries.filter(
      (entry) =>
        entry.toolCategory !== "commandNotification" &&
        !isHiddenCommandNotification(entry),
    );
    if (entries.length === 0) {
      droppedSinceLastCell = true;
      continue;
    }
    // Nothing was filtered: keep the original cell so downstream memoization
    // and identity checks keep working (avoids allocating a fresh object for
    // every cell on every streaming token).
    const nextCell =
      entries.length === cell.entries.length ? cell : { ...cell, entries };
    const previous = filtered[filtered.length - 1];
    if (
      droppedSinceLastCell &&
      previous &&
      previous.kind === "tool" &&
      nextCell.kind === "tool" &&
      previous.entries.length > 0 &&
      nextCell.entries.length > 0 &&
      canMergeConversationEntries(
        previous.entries[previous.entries.length - 1]!,
        nextCell.entries[0]!,
      )
    ) {
      filtered[filtered.length - 1] = {
        ...previous,
        entries: [...previous.entries, ...nextCell.entries],
      };
      droppedSinceLastCell = false;
      continue;
    }
    filtered.push(nextCell);
    droppedSinceLastCell = false;
  }
  return filtered;
}
