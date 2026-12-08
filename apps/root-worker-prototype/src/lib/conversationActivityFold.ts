import type { ConversationCell } from "../types";

/// Left-side activity that collapses under the outer "N activities" block:
/// tool groups, patches, reasoning rows, and command/event activity. Messages,
/// inbound inputs, artifacts, compactions, and injected context stay in place.
function isActivityCell(cell: ConversationCell): boolean {
  // A reply result card is a first-class visible row, not left-side activity.
  if (cell.entries.some((entry) => entry.replyCard)) {
    return false;
  }
  return cell.kind === "tool" || cell.kind === "event";
}

function foldCellId(cells: ConversationCell[]): string {
  const first = cells[0];
  const last = cells[cells.length - 1];
  return `activity-fold:${first?.id ?? "?"}..${last?.id ?? "?"}`;
}

/**
 * Collapse each run of consecutive left-side activity cells (between messages,
 * inputs, artifacts, and other non-activity cells) into one `activityFold`
 * cell. Each fold keeps its child cells so the renderer can mount the existing
 * `ToolRow`/`EventRow` unchanged once expanded. A single-item run still folds.
 *
 * This runs on top of `buildConversationCells` and does not change its grouping.
 * `inProgress` marks a run that ends at the tail while the thread is still
 * streaming, so the header can append "· in progress" without auto-expanding.
 */
export function foldConversationActivity(
  cells: ConversationCell[],
  options: { threadStreaming: boolean },
): ConversationCell[] {
  const result: ConversationCell[] = [];
  let run: ConversationCell[] = [];

  const flush = (isTail: boolean) => {
    if (run.length === 0) {
      return;
    }
    const childCells = run;
    run = [];
    const inProgress =
      isTail && options.threadStreaming && childCells.some(cellInProgress);
    result.push({
      id: foldCellId(childCells),
      kind: "activityFold",
      entries: childCells.flatMap((cell) => cell.entries),
      activityFold: { cells: childCells, inProgress },
    });
  };

  for (const cell of cells) {
    if (isActivityCell(cell)) {
      run.push(cell);
      continue;
    }
    flush(false);
    result.push(cell);
  }
  flush(true);
  return result;
}

function cellInProgress(cell: ConversationCell): boolean {
  return cell.entries.some(
    (entry) =>
      entry.toolStatus === "inProgress" ||
      entry.fileChange?.status === "inProgress" ||
      entry.inputFact?.status === "received",
  );
}
