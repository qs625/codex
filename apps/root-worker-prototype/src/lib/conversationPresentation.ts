import "../i18n/catalogs/conversation";
import type { ConversationCell } from "../types";
import { getTranslator } from "../i18n";

const HIDDEN_COMMAND_NOTIFICATION_TITLES = new Set(
  (["en", "zh-CN"] as const).flatMap((locale) => {
    const text = getTranslator("conversation", locale);
    return [text("commandOutputAvailable"), text("commandCompleted")];
  }),
);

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
  return cells.flatMap((cell) => {
    const entries = cell.entries.filter(
      (entry) =>
        entry.toolCategory !== "commandNotification" &&
        !isHiddenCommandNotification(entry),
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
