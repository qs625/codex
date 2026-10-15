import type { ConversationCell } from "../types";

export function filterConversationCellsForDisplay(
  cells: ConversationCell[],
): ConversationCell[] {
  return cells.flatMap((cell) => {
    const entries = cell.entries.filter(
      (entry) => entry.toolCategory !== "commandNotification",
    );
    return entries.length > 0 ? [{ ...cell, entries }] : [];
  });
}
