import type { RetryRowState } from "../components/RetryStatusCard";
import type { AppServerRetryAttemptNotification } from "../types";

/// Phases that already represent a finished outcome for the turn. A retry fact
/// that arrives after one of these (e.g. a stale event landing just after the
/// turn completed) must not resurrect the row back into a live countdown.
const TERMINAL_PHASES = new Set<RetryRowState["phase"]>([
  "settled",
  "exhausted",
  "interrupted",
]);

/// Fold a `retry/attempt` fact into the per-thread retry-row map. `anchorCellId`
/// is the last displayed cell at retry time; it is only consulted when a new
/// turn starts retrying, so the row stays anchored to its original insertion
/// point across subsequent attempts of the same turn.
export function applyRetryAttempt(
  current: Record<string, RetryRowState>,
  notification: AppServerRetryAttemptNotification,
  anchorCellId: string | null,
): Record<string, RetryRowState> {
  const existing = current[notification.threadId];
  const sameTurn = existing?.turnId === notification.turnId;

  // A retry fact for a turn that already reached a terminal outcome must not
  // revive the row; keep the settled/exhausted/interrupted summary as-is.
  if (sameTurn && TERMINAL_PHASES.has(existing!.phase)) {
    return current;
  }

  // While the user is stopping, a retry fact that arrives late must not flip the
  // row back to waiting; the Stop outcome owns the phase. The retry numbers keep
  // updating so a cancel-failed row shows fresh facts.
  if (sameTurn && existing!.phase === "stopping") {
    return {
      ...current,
      [notification.threadId]: {
        ...existing!,
        attempt: notification.attempt,
        limit: notification.limit ?? existing!.limit ?? null,
        source: notification.source,
        scope: notification.scope ?? "stream",
        nextAttemptAtMs: notification.nextAttemptAtMs,
      },
    };
  }

  // Insert once at the retry site: keep the anchor + startedAt from the first
  // attempt of this turn so the row stays put and the span starts at the
  // original failure.
  const anchor = sameTurn
    ? (existing!.anchorCellId ?? null)
    : anchorCellId;
  const startedAtMs = sameTurn
    ? (existing!.startedAtMs ?? null)
    : notification.nextAttemptAtMs - notification.delayMs;
  return {
    ...current,
    [notification.threadId]: {
      phase: "waiting",
      attempt: notification.attempt,
      turnId: notification.turnId,
      limit: notification.limit ?? null,
      source: notification.source,
      scope: notification.scope ?? "stream",
      nextAttemptAtMs: notification.nextAttemptAtMs,
      startedAtMs,
      endedAtMs: null,
      anchorCellId: anchor,
    },
  };
}
