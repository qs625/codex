import type { ConversationCell } from "../types";

/// The agent's own "thinking" that collapses under the outer "N activities"
/// block: tool groups, patches, and ordinary agent prose (which is not a reply
/// to the user). Inbound inputs, explicit reply rows, artifacts, compactions,
/// injected context, actual inter-agent communication, and system rows
/// (recovery/error banners, plan, goal, review mode, web search, command
/// failure/exit facts, …) stay visible so users keep seeing runtime health
/// signals, the replies the agent explicitly chose to send, and cross-agent
/// messages while the block is collapsed.
function isActivityCell(cell: ConversationCell): boolean {
  // Reply result cards, explicit reply rows, and actual inter-agent messages
  // (`interAgent` presentation: collabAgentMessage / collabAgentStatusUpdate /
  // spawnAgent / sendInput / resumeAgent) are first-class visible rows, not
  // left-side activity. Plain agent-query tools like `read_agent`,
  // `list_agents`, `wait`, and `closeAgent` share the `multiAgent` category but
  // carry no `interAgent`, so they fold like any other tool call.
  if (
    cell.entries.some(
      (entry) => entry.replyCard || entry.replyRow || entry.interAgent,
    )
  ) {
    return false;
  }
  if (cell.kind === "tool") {
    return true;
  }
  // Agent-authored prose (including imageView "Viewed …" rows) is the agent's
  // own thinking, like a tool call, so it folds too. Ordinary user messages
  // (role `user`) and mixed-role cells stay visible. A compaction summary is
  // also an agent message but it is a durable, user-facing explanation of what
  // got compressed (id `<compaction>:summary`), so it stays visible.
  if (cell.kind === "message") {
    if (cell.id.endsWith(":summary")) {
      return false;
    }
    return (
      cell.entries.length > 0 &&
      cell.entries.every((entry) => entry.role === "agent")
    );
  }
  // Event rows are system notices (including command failure/exit facts that
  // survive display filtering); keep them first-class and visible so they also
  // split surrounding tool runs into separate activity folds.
  return false;
}

/// Fold id anchored on the segment's first cell, which is stable while the tail
/// keeps growing, so a user-expanded streaming segment never resets to collapsed.
function foldCellId(cells: ConversationCell[]): string {
  return `activity-fold:${cells[0]?.id ?? "?"}`;
}

/**
 * Collapse each run of consecutive agent-thinking cells (tool groups and
 * ordinary agent prose) into one `activityFold` cell, splitting only at visible
 * rows (inputs, replies, artifacts, inter-agent messages, and system notices).
 * Each fold keeps its child cells so the renderer can mount the existing
 * `ToolRow`/`EventRow`/`MessageRow` unchanged once expanded. A single-item run
 * still folds.
 *
 * This runs on top of `buildConversationCells` and does not change its grouping.
 * `inProgress` marks a run that ends at the tail while the thread is still
 * streaming, so the header can append "· in progress" without auto-expanding.
 */
export function foldConversationActivity(
  cells: ConversationCell[],
  options: {
    threadStreaming: boolean;
    /// Previous fold result (same thread). A fold whose child cells are the
    /// same references and whose `inProgress` flag is unchanged is returned as
    /// the same object, so `memo` rows and the virtual layout cache keep their
    /// identity across streaming tokens.
    previousCells?: readonly ConversationCell[] | null;
  },
): ConversationCell[] {
  const previousFoldsById = new Map<string, ConversationCell>();
  for (const cell of options.previousCells ?? []) {
    if (cell.kind === "activityFold" && cell.activityFold) {
      previousFoldsById.set(cell.id, cell);
    }
  }
  const result: ConversationCell[] = [];
  let run: ConversationCell[] = [];

  const flush = (isTail: boolean) => {
    if (run.length === 0) {
      return;
    }
    const childCells = run;
    run = [];
    const inProgress =
      isTail && options.threadStreaming && childCells.some(conversationCellInProgress);
    const id = foldCellId(childCells);
    const previous = previousFoldsById.get(id);
    if (previous?.activityFold && sameFoldChildren(previous.activityFold, childCells, inProgress)) {
      result.push(previous);
      return;
    }
    result.push({
      id,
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

function sameFoldChildren(
  previous: NonNullable<ConversationCell["activityFold"]>,
  childCells: ConversationCell[],
  inProgress: boolean,
): boolean {
  if (previous.inProgress !== inProgress) {
    return false;
  }
  if (previous.cells.length !== childCells.length) {
    return false;
  }
  for (let index = 0; index < childCells.length; index += 1) {
    if (previous.cells[index] !== childCells[index]) {
      return false;
    }
  }
  return true;
}

export function conversationCellInProgress(cell: ConversationCell): boolean {
  return cell.entries.some(
    (entry) =>
      entry.toolStatus === "inProgress" ||
      entry.fileChange?.status === "inProgress" ||
      entry.inputFact?.status === "received",
  );
}
