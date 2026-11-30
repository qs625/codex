import type { ConversationCell } from "../types";

export function filterConversationCellsForDisplay(
  cells: ConversationCell[],
): ConversationCell[] {
  return cells.flatMap((cell) => {
    const entries = cell.entries.filter(
      (entry) => entry.toolCategory !== "commandNotification",
    );
    // Nothing was filtered: return the original cell so downstream memoization
    // and identity checks keep working (avoids allocating a fresh object for
    // every cell on every streaming token).
    if (entries.length > 0 && entries.length === cell.entries.length) {
      return [cell];
    }
    return entries.length > 0 ? [{ ...cell, entries }] : [];
  });
}
