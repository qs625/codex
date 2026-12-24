import type { Thread, ThreadItem } from "../types";
import { normalizeStatusToken } from "./shared";

export type CommandExecutionItem = Extract<
  ThreadItem,
  { type: "commandExecution" }
>;

export function isRunningCommandExecutionStatus(status: string) {
  const normalized = normalizeStatusToken(status);
  return normalized === "running" || normalized === "inprogress";
}

function isCommandExecutionItem(
  item: ThreadItem,
): item is CommandExecutionItem {
  return item.type === "commandExecution";
}

/**
 * A legacy `commandExecution` placeholder that some old snapshots wrote before
 * the command was actually started. It is not a real command: no process id,
 * no notify setting, no duration, and still running with an empty exit code.
 * Shared by the thread snapshot normalizer and the active command tail builder
 * so both agree on what to drop.
 */
export function isLegacyOrphanCommandOutputPlaceholder(
  item: ThreadItem,
): boolean {
  if (item.type !== "commandExecution") {
    return false;
  }
  return (
    item.command === "Command output" &&
    item.cwd === "cwd pending" &&
    isRunningCommandExecutionStatus(item.status) &&
    !item.processId &&
    item.notifyOn == null &&
    item.exitCode === null &&
    item.durationMs === null
  );
}

export function selectActiveCommandItems(
  thread: Pick<Thread, "activeCommandItems"> | null | undefined,
) {
  return dedupeCommandExecutionItems(thread?.activeCommandItems ?? []);
}

export function selectRunningActiveCommandItems(
  thread: Pick<Thread, "activeCommandItems"> | null | undefined,
) {
  return selectActiveCommandItems(thread).filter((item) =>
    isRunningCommandExecutionStatus(item.status),
  );
}

/**
 * `exec_command` keeps waiting for the command for this long before handing the
 * caller a background session (matches `DEFAULT_EXEC_INITIAL_WAIT_MS` /
 * `DEFAULT_EXEC_COMMAND_TIMEOUT_MS`). The Thread analysis panel only lists
 * commands that are still running past this window: anything that finishes
 * within it is not a live command the user needs to see.
 */
export const LIVE_RUNNING_COMMAND_MIN_AGE_MS = 10_000;

export function commandExecutionStartedAtMs(
  item: CommandExecutionItem,
): number | null {
  const startedAtMs = item.startedAtMs ?? item.createdAtMs;
  return typeof startedAtMs === "number" && Number.isFinite(startedAtMs)
    ? startedAtMs
    : null;
}

/**
 * Whether a running command is old enough to be listed as live. Commands
 * without any recorded start time (legacy snapshots) stay visible instead of
 * silently disappearing.
 */
export function isLongRunningCommandExecution(
  item: CommandExecutionItem,
  nowMs: number,
  minAgeMs: number = LIVE_RUNNING_COMMAND_MIN_AGE_MS,
): boolean {
  const startedAtMs = commandExecutionStartedAtMs(item);
  if (startedAtMs === null) {
    return true;
  }
  const ageMs = nowMs - startedAtMs;
  if (!Number.isFinite(ageMs)) {
    return true;
  }
  return ageMs >= minAgeMs;
}

/**
 * True while at least one running command is still inside the exec wait
 * window, i.e. its visibility in the live command list can still flip without
 * any thread event. The panel ticks its clock only while this holds.
 */
export function hasYoungRunningCommandExecution(
  thread: Pick<Thread, "activeCommandItems"> | null | undefined,
  nowMs: number,
  minAgeMs: number = LIVE_RUNNING_COMMAND_MIN_AGE_MS,
): boolean {
  return selectRunningActiveCommandItems(thread).some((item) => {
    const startedAtMs = commandExecutionStartedAtMs(item);
    if (startedAtMs === null) {
      return false;
    }
    return nowMs - startedAtMs < minAgeMs;
  });
}

export function findActiveCommandItem(
  thread: Pick<Thread, "activeCommandItems"> | null | undefined,
  commandItemId: string,
) {
  return (
    selectActiveCommandItems(thread).find(
      (item) => item.id === commandItemId,
    ) ?? null
  );
}

function dedupeCommandExecutionItems(items: ThreadItem[]) {
  const itemsById = new Map<string, CommandExecutionItem>();
  for (const item of items) {
    if (isCommandExecutionItem(item)) {
      itemsById.set(item.id, item);
    }
  }
  return Array.from(itemsById.values());
}
