export type TerminalTabLabelSource = {
  origin: "user" | "model";
  title?: string | null;
  commandItemId?: string | null;
};

export type TerminalTabLabelContext = {
  terminal: string;
  indexed: (index: number) => string;
  userIndex: number;
  userCount: number;
};

/*
 * User shells have no meaningful per-tab name: the runtime only knows which
 * executable was launched, which is an implementation detail. They are labeled
 * by origin and localized at render time, numbered only when several user tabs
 * would otherwise be indistinguishable. Model commands keep their command text.
 */
export function terminalTabTitle(
  tab: TerminalTabLabelSource,
  context: TerminalTabLabelContext,
): string {
  if (tab.origin === "model") {
    const title = (tab.title ?? "").trim();
    return title || (tab.commandItemId ?? "").trim() || context.terminal;
  }
  return context.userCount > 1
    ? context.indexed(context.userIndex)
    : context.terminal;
}

export function terminalUserTabIndexes(
  tabs: readonly (TerminalTabLabelSource & { id: string })[],
): { indexes: Map<string, number>; count: number } {
  const indexes = new Map<string, number>();
  let count = 0;
  for (const tab of tabs) {
    if (tab.origin !== "user") {
      continue;
    }
    count += 1;
    indexes.set(tab.id, count);
  }
  return { indexes, count };
}
