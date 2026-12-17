import type { RetryRowState } from "../components/RetryStatusCard";
import type {
  AppServerRetryAttemptNotification,
  ConversationCell,
} from "../types";

/// Phases that already represent a finished outcome for the turn. A retry fact
/// that arrives after one of these (e.g. a stale event landing just after the
/// turn completed) must not resurrect the row back into a live countdown.
const TERMINAL_PHASES = new Set<RetryRowState["phase"]>([
  "settled",
  "exhausted",
  "interrupted",
]);

/// Whether the retry row is currently parked in a real backoff countdown.
///
/// `waiting`/`cancelFailed` only mean "the turn is waiting to retry" while
/// `nextAttemptAtMs` is still in the future. Once the countdown elapses the
/// attempt is already in flight (or has recovered), so the turn is working
/// again and must not be treated as a retry wait: the composer's queue-send
/// affordance and the queued-input row both key off this predicate.
export function isRetryWaitCountdownActive(
  state: RetryRowState | null | undefined,
  nowMs: number,
): boolean {
  if (!state) {
    return false;
  }
  if (state.phase !== "waiting" && state.phase !== "cancelFailed") {
    return false;
  }
  return state.nextAttemptAtMs != null && state.nextAttemptAtMs > nowMs;
}

/// Where the retry row was inserted: the last conversation cell and the last
/// entry of that cell at retry time. The entry id matters because the cell can
/// keep absorbing later entries (consecutive tools of one turn merge into the
/// cell that already exists), so the cell alone cannot mark the insertion point.
export type RetryRowAnchor = { cellId: string; entryId: string };

/// Fold a `retry/attempt` fact into the per-thread retry-row map. `anchor` is
/// the last displayed cell/entry at retry time; it is only consulted when a new
/// turn starts retrying, so the row stays anchored to its original insertion
/// point across subsequent attempts of the same turn.
export function applyRetryAttempt(
  current: Record<string, RetryRowState>,
  notification: AppServerRetryAttemptNotification,
  anchorAtRetry: RetryRowAnchor | null,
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
    ? (existing!.anchor ?? null)
    : anchorAtRetry;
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
      anchor,
    },
  };
}

/// Suffix for the synthetic cell that holds the entries appended to the anchor
/// cell after the retry row was inserted. Kept stable so the virtual list's
/// height measurements and tool-open overrides survive re-renders.
const RETRY_TAIL_CELL_SUFFIX = "::retry-tail";

export function retryTailCellId(cellId: string): string {
  return `${cellId}${RETRY_TAIL_CELL_SUFFIX}`;
}

export type RetryRowPlacement = {
  /// Cells to render: identical to the input unless the anchor cell absorbed
  /// entries after the retry, in which case it is split in two at the anchor.
  cells: ConversationCell[];
  /// Index of the cell the retry row follows, or null when there is no cell to
  /// anchor to.
  extraRowIndex: number | null;
};

/// Place the inline retry row immediately after the last entry that existed
/// when the retry started. The anchor cell keeps growing while the retry is in
/// flight (consecutive tools of the same turn merge into it), so the row is
/// pinned to the anchor entry rather than to the end of the cell; the entries
/// that arrived later move into a synthetic tail cell behind the row.
export function placeRetryRowAfterAnchor(
  cells: ConversationCell[],
  anchor: RetryRowAnchor | null | undefined,
): RetryRowPlacement {
  if (cells.length === 0) {
    return { cells, extraRowIndex: null };
  }
  if (!anchor) {
    return { cells, extraRowIndex: cells.length - 1 };
  }

  const anchoredCellIndex = cells.findIndex((cell) =>
    cell.entries.some((entry) => entry.id === anchor.entryId),
  );
  if (anchoredCellIndex === -1) {
    // The anchor entry is gone (e.g. the cell was rebuilt under a new id);
    // fall back to the cell id, then to the end of the transcript.
    const cellIndex = cells.findIndex((cell) => cell.id === anchor.cellId);
    return {
      cells,
      extraRowIndex: cellIndex >= 0 ? cellIndex : cells.length - 1,
    };
  }

  const cell = cells[anchoredCellIndex]!;
  // Activity-fold cells render from `activityFold.cells`, not `entries`, so
  // splitting them by `entries` would duplicate the fold body and desync the
  // count. Keep the whole fold intact and place the retry row after it.
  if (cell.kind === "activityFold") {
    return { cells, extraRowIndex: anchoredCellIndex };
  }
  const entryIndex = cell.entries.findIndex(
    (entry) => entry.id === anchor.entryId,
  );
  if (entryIndex === cell.entries.length - 1) {
    return { cells, extraRowIndex: anchoredCellIndex };
  }

  const head: ConversationCell = {
    ...cell,
    entries: cell.entries.slice(0, entryIndex + 1),
  };
  const tail: ConversationCell = {
    ...cell,
    id: retryTailCellId(cell.id),
    entries: cell.entries.slice(entryIndex + 1),
  };
  const next = cells.slice();
  next.splice(anchoredCellIndex, 1, head, tail);
  return { cells: next, extraRowIndex: anchoredCellIndex };
}
