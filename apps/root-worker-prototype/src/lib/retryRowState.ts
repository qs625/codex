import type {
  RetryRowAnchor,
  RetryRowState,
} from "../components/RetryStatusCard";
import type {
  AppServerRetryAttemptNotification,
  ConversationCell,
} from "../types";
import { conversationCellInProgress } from "./conversationActivityFold";

export type { RetryRowAnchor };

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
  // original failure. When the first attempt had no anchor (the thread was not
  // selected / had no projected cells), a later attempt may fill it in — that
  // only makes the placement more precise and never moves an existing anchor.
  const anchor = sameTurn
    ? (existing!.anchor ?? anchorAtRetry)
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

/// Drop the retry row for a thread when a compaction boundary lands. The
/// compact turn owns the new transcript; any card captured before it belongs
/// to the previous turn and must not stay parked at the compact boundary.
export function clearRetryRowForThread(
  current: Record<string, RetryRowState>,
  threadId: string,
): Record<string, RetryRowState> {
  if (!(threadId in current)) {
    return current;
  }
  const next = { ...current };
  delete next[threadId];
  return next;
}

/// Whether a late `retry/attempt` notification still belongs to the thread's
/// active turn. A notification with no matching active turn is stale: after
/// compaction the previous turn is gone and must not resurrect its card.
export function shouldAcceptRetryAttemptForActiveTurn({
  activeTurnId,
  notificationTurnId,
  existingTurnId,
  existingPhase,
}: {
  activeTurnId: string | null;
  notificationTurnId: string;
  existingTurnId?: string | null;
  existingPhase?: RetryRowState["phase"];
}): boolean {
  if (activeTurnId) {
    return activeTurnId === notificationTurnId;
  }
  // No active turn means the thread is between turns or compacting. The only
  // safe case is a continuation of the same non-terminal card that was already
  // accepted while the turn was live.
  return (
    existingTurnId === notificationTurnId &&
    existingPhase !== "settled" &&
    existingPhase !== "exhausted" &&
    existingPhase !== "interrupted"
  );
}

/// Suffix for the synthetic cell that holds the entries appended to the anchor
/// cell after the retry row was inserted. Kept stable so the virtual list's
/// height measurements and tool-open overrides survive re-renders.
const RETRY_TAIL_CELL_SUFFIX = "::retry-tail";

export function retryTailCellId(cellId: string): string {
  return `${cellId}${RETRY_TAIL_CELL_SUFFIX}`;
}

/// Id of the newest visible compaction cell (`kind === "compact"`), or null
/// when the projection shows no compact boundary.
export function latestCompactCellId(
  cells: readonly ConversationCell[],
): string | null {
  for (let index = cells.length - 1; index >= 0; index -= 1) {
    const cell = cells[index]!;
    if (cell.kind === "compact") {
      return cell.id;
    }
  }
  return null;
}

type RetryRowPlacement = {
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
///
/// The same rule applies inside an `activityFold`: the run of activity cells
/// that existed at retry time is cut at the anchor entry into two internally
/// consistent folds (head keeps its id + expanded state, tail holds the entries
/// that arrived later), so a growing fold cannot drag the row to the bottom.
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

  if (anchor.entryId) {
    const anchoredCellIndex = cells.findIndex((cell) =>
      cell.entries.some((entry) => entry.id === anchor.entryId),
    );
    if (anchoredCellIndex >= 0) {
      const cell = cells[anchoredCellIndex]!;
      // The anchor was captured before this turn's content was projected (the
      // retry arrived in the same batch as the user's send). Once the turn's
      // own input cell exists, the row belongs after that input, not after the
      // previous turn. Only when the anchor sits before that input: an anchor
      // that already lies after the turn's input (e.g. an active-command tail
      // row) is still the right insertion point.
      const anchorEntry = cell.entries.find(
        (entry) => entry.id === anchor.entryId,
      )!;
      if (
        anchor.turnId &&
        anchorEntry.turnId &&
        anchorEntry.turnId !== anchor.turnId
      ) {
        const input = lastTurnInputPosition(cells, anchor.turnId);
        if (input && input.cellIndex >= anchoredCellIndex) {
          return splitCellAfterEntry(cells, input.cellIndex, input.entryIndex);
        }
      }
      if (cell.kind === "activityFold") {
        return placeRetryRowInActivityFold(
          cells,
          anchoredCellIndex,
          cell,
          anchor.entryId,
        );
      }
      const entryIndex = cell.entries.findIndex(
        (entry) => entry.id === anchor.entryId,
      );
      return splitCellAfterEntry(cells, anchoredCellIndex, entryIndex);
    }
    // The anchor entry is gone (e.g. the cell was rebuilt under a new id);
    // fall back to the cell id, then to an order-verified position.
    const cellIndex = cells.findIndex((cell) => cell.id === anchor.cellId);
    if (cellIndex >= 0) {
      return { cells, extraRowIndex: cellIndex };
    }
  } else if (anchor.turnId) {
    // No anchor was captured (the thread was not selected / had no projected
    // cells at retry time). The retrying turn's own input is the verifiable
    // position: the row belongs right after it, before its response.
    const input = lastTurnInputPosition(cells, anchor.turnId);
    if (input) {
      return splitCellAfterEntry(cells, input.cellIndex, input.entryIndex);
    }
  }
  return { cells, extraRowIndex: fallbackRetryRowIndex(cells, anchor) };
}

/// Split the cell at `entryIndex` so the retry row lands right after that
/// entry. When the entry is already the cell's last entry the cell is kept
/// unchanged.
function splitCellAfterEntry(
  cells: ConversationCell[],
  cellIndex: number,
  entryIndex: number,
): RetryRowPlacement {
  const cell = cells[cellIndex]!;
  if (cell.kind === "activityFold") {
    return placeRetryRowInActivityFold(
      cells,
      cellIndex,
      cell,
      cell.entries[entryIndex]!.id,
    );
  }
  if (entryIndex >= cell.entries.length - 1) {
    return { cells, extraRowIndex: cellIndex };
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
  next.splice(cellIndex, 1, head, tail);
  return { cells: next, extraRowIndex: cellIndex };
}

/// Placement when the anchor entry/cell no longer exists in the projection.
/// Prefer a verifiable ordering fact over the transcript tail:
/// 1. a compaction that happened after the retry — the retry belongs right
///    before the newest compact boundary (everything older was pruned);
/// 2. the retrying turn — the row lands after that turn's last surviving cell;
/// 3. otherwise the tail, as before.
function fallbackRetryRowIndex(
  cells: ConversationCell[],
  anchor: RetryRowAnchor,
): number {
  const compactId = latestCompactCellId(cells);
  if (
    anchor.compactId !== undefined &&
    compactId !== null &&
    compactId !== anchor.compactId
  ) {
    return cells.findIndex((cell) => cell.id === compactId) - 1;
  }
  if (anchor.turnId) {
    for (let index = cells.length - 1; index >= 0; index -= 1) {
      if (
        cells[index]!.entries.some(
          (entry) => entry.turnId === anchor.turnId,
        )
      ) {
        return index;
      }
    }
  }
  return cells.length - 1;
}

/// Position of the last user-authored input of `turnId` (client input or
/// ordinary user message). Used when a stale anchor predates the turn.
function lastTurnInputPosition(
  cells: ConversationCell[],
  turnId: string,
): { cellIndex: number; entryIndex: number } | null {
  for (let index = cells.length - 1; index >= 0; index -= 1) {
    const entries = cells[index]!.entries;
    for (let entryIndex = entries.length - 1; entryIndex >= 0; entryIndex -= 1) {
      const entry = entries[entryIndex]!;
      if (
        entry.turnId === turnId &&
        (entry.role === "user" || entry.kind === "mcpInput")
      ) {
        return { cellIndex: index, entryIndex };
      }
    }
  }
  return null;
}

/// Cut an activity-fold run at the anchor entry. The fold renders from
/// `activityFold.cells`, so the cut happens at the child-cell boundary too:
/// both resulting folds keep `entries === flatMap(cells, cell.entries)`, which
/// preserves the rendered body and the "N activities" count without duplicating
/// or dropping an entry. When the anchor is the fold's last entry the fold is
/// returned unchanged.
function placeRetryRowInActivityFold(
  cells: ConversationCell[],
  foldIndex: number,
  foldCell: ConversationCell,
  anchorEntryId: string,
): RetryRowPlacement {
  const fold = foldCell.activityFold;
  if (!fold || fold.cells.length === 0) {
    return { cells, extraRowIndex: foldIndex };
  }
  const childIndex = fold.cells.findIndex((child) =>
    child.entries.some((entry) => entry.id === anchorEntryId),
  );
  if (childIndex < 0) {
    // `entries` mirrors `activityFold.cells`; a miss means the fold is out of
    // sync. Leave it intact and place the row after it.
    return { cells, extraRowIndex: foldIndex };
  }
  const child = fold.cells[childIndex]!;
  const entryIndex = child.entries.findIndex(
    (entry) => entry.id === anchorEntryId,
  );
  const headChildCells = fold.cells.slice(0, childIndex);
  const tailChildCells = fold.cells.slice(childIndex + 1);
  if (entryIndex === child.entries.length - 1) {
    headChildCells.push(child);
  } else {
    headChildCells.push({
      ...child,
      entries: child.entries.slice(0, entryIndex + 1),
    });
    tailChildCells.unshift({
      ...child,
      id: retryTailCellId(child.id),
      entries: child.entries.slice(entryIndex + 1),
    });
  }
  if (tailChildCells.length === 0) {
    return { cells, extraRowIndex: foldIndex };
  }
  const headFold: ConversationCell = {
    ...foldCell,
    entries: headChildCells.flatMap((cell) => cell.entries),
    // The head fold no longer ends at the tail: the retry row follows it.
    activityFold: { cells: headChildCells, inProgress: false },
  };
  const tailFold: ConversationCell = {
    id: `activity-fold:${tailChildCells[0]!.id}`,
    kind: "activityFold",
    entries: tailChildCells.flatMap((cell) => cell.entries),
    activityFold: {
      cells: tailChildCells,
      inProgress: fold.inProgress && tailChildCells.some(conversationCellInProgress),
    },
  };
  const next = cells.slice();
  next.splice(foldIndex, 1, headFold, tailFold);
  return { cells: next, extraRowIndex: foldIndex };
}
