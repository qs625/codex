import type { ConversationCell } from "../types";

/// Left-side activity that collapses under the outer "N activities" block:
/// tool groups, patches, and command activity. Messages, inbound inputs,
/// artifacts, compactions, injected context, and system rows (recovery/error
/// banners, plan, goal, review mode, web search, …) stay visible so users keep
/// seeing runtime health signals while the block is collapsed.
function isActivityCell(cell: ConversationCell): boolean {
  // A reply result card is a first-class visible row, not left-side activity.
  if (cell.entries.some((entry) => entry.replyCard)) {
    return false;
  }
  if (cell.kind === "tool") {
    return true;
  }
  // Only command activity rows fold; other `event` rows are system notices.
  return (
    cell.kind === "event" &&
    cell.entries.some((entry) => entry.inputFact?.kind === "command")
  );
}

/// Fold id anchored on the segment's first cell, which is stable while the tail
/// keeps growing, so a user-expanded streaming segment never resets to collapsed.
function foldCellId(cells: ConversationCell[]): string {
  return `activity-fold:${cells[0]?.id ?? "?"}`;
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
