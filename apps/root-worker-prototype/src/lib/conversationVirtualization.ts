import type { ConversationCell, ConversationEntry } from "../types";

export const CONVERSATION_ROW_GAP = 18;
const CONVERSATION_OVERSCAN_PX = 640;

const DEFAULT_MESSAGE_ROW_HEIGHT = 104;
const DEFAULT_EVENT_ROW_HEIGHT = 72;
const DEFAULT_TOOL_ROW_HEIGHT = 112;
const DEFAULT_ARTIFACT_ROW_HEIGHT = 420;
const DEFAULT_COMPACT_ROW_HEIGHT = 156;
const DEFAULT_CONTEXT_ROW_HEIGHT = 132;
const DEFAULT_MCP_INPUT_ROW_HEIGHT = 220;
const DEFAULT_ACTIVITY_FOLD_ROW_HEIGHT = 40;
const TEXT_LINE_HEIGHT = 22;
const TEXT_CHARS_PER_LINE = 72;
const TOOL_CHARS_PER_LINE = 84;
const ATTACHMENT_BLOCK_HEIGHT = 176;
const INTER_AGENT_IMAGE_HEIGHT = 220;

type ConversationVirtualLayout = {
  heights: number[];
  offsets: number[];
  totalHeight: number;
  /// Pixel offset (top) for each cell, after extra rows are interleaved.
  cellTop: number[];
  /// Ordered rows aligned with `offsets`: either a cell (by input index) or an
  /// injected extra row (by id).
  rows: ConversationVirtualRow[];
};

export type ConversationVirtualRow =
  | { kind: "cell"; cellIndex: number }
  | { kind: "extra"; id: string };

/// A controlled row injected into the conversation flow between cells, used by
/// the inline retry status. `index` is the cell index it follows (`-1` inserts
/// before the first cell); `height` is its fixed pixel height. Extra rows carry
/// their own stable `id` and are laid out with the same `CONVERSATION_ROW_GAP`
/// as regular rows so they read as part of the transcript.
export type ConversationExtraRow = {
  index: number;
  id: string;
  height: number;
};

export function estimateConversationCellHeight(cell: ConversationCell): number {
  if (cell.kind === "activityFold") {
    // Collapsed by default: a single header row. Expansion is measured.
    return DEFAULT_ACTIVITY_FOLD_ROW_HEIGHT;
  }

  if (cell.kind === "event") {
    return DEFAULT_EVENT_ROW_HEIGHT;
  }

  if (cell.kind === "tool") {
    return estimateToolCellHeight(cell.entries);
  }

  if (cell.kind === "artifact") {
    return estimateArtifactCellHeight(cell.entries[0]);
  }

  if (cell.kind === "compact") {
    return estimateCompactCellHeight();
  }

  if (cell.kind === "context") {
    return DEFAULT_CONTEXT_ROW_HEIGHT;
  }

  if (cell.kind === "mcpInput") {
    return estimateMcpInputCellHeight(cell.entries);
  }

  return estimateMessageCellHeight(cell.entries);
}

/// Per-cell height-estimate cache keyed by cell id, validated by reference.
/// A layout is rebuilt whenever `heightVersion` bumps (e.g. a scrolled-in row is
/// measured) even though the cell objects are unchanged. Reusing the cached
/// estimate for ref-identical cells turns that rebuild from an O(N) re-estimate
/// into a cheap scan, which is the dominant cost on the scroll path.
export type ConversationHeightEstimateCache = Map<
  string,
  { cell: ConversationCell; height: number }
>;

function computeCellHeights(
  cells: ConversationCell[],
  measuredHeights: ReadonlyMap<string, number>,
  estimateCache?: ConversationHeightEstimateCache,
): number[] {
  const heights = new Array<number>(cells.length);
  for (let index = 0; index < cells.length; index += 1) {
    const cell = cells[index]!;
    const measured = measuredHeights.get(cell.id);
    if (measured !== undefined) {
      heights[index] = measured;
      continue;
    }
    if (estimateCache) {
      const cached = estimateCache.get(cell.id);
      if (cached && cached.cell === cell) {
        heights[index] = cached.height;
        continue;
      }
      const height = estimateConversationCellHeight(cell);
      estimateCache.set(cell.id, { cell, height });
      heights[index] = height;
      continue;
    }
    heights[index] = estimateConversationCellHeight(cell);
  }
  return heights;
}

export function buildConversationVirtualLayout(
  cells: ConversationCell[],
  measuredHeights: ReadonlyMap<string, number>,
  estimateCache?: ConversationHeightEstimateCache,
  extraRows: readonly ConversationExtraRow[] = [],
): ConversationVirtualLayout {
  const cellHeights = computeCellHeights(cells, measuredHeights, estimateCache);

  if (extraRows.length === 0) {
    const offsets = new Array<number>(cells.length);
    const cellTop = new Array<number>(cells.length);
    const rows: ConversationVirtualRow[] = new Array(cells.length);
    let cursor = 0;
    for (let index = 0; index < cellHeights.length; index += 1) {
      offsets[index] = cursor;
      cellTop[index] = cursor;
      rows[index] = { kind: "cell", cellIndex: index };
      cursor += cellHeights[index]!;
      if (index < cellHeights.length - 1) {
        cursor += CONVERSATION_ROW_GAP;
      }
    }
    return {
      heights: cellHeights,
      offsets,
      totalHeight: cursor,
      cellTop,
      rows,
    };
  }

  const extrasByAfter = new Map<number, ConversationExtraRow[]>();
  for (const row of extraRows) {
    const existing = extrasByAfter.get(row.index);
    if (existing) {
      existing.push(row);
    } else {
      extrasByAfter.set(row.index, [row]);
    }
  }

  const heights: number[] = [];
  const offsets: number[] = [];
  const rows: ConversationVirtualRow[] = [];
  const cellTop = new Array<number>(cells.length);
  let cursor = 0;
  let first = true;
  const pushRow = (height: number, row: ConversationVirtualRow): number => {
    if (!first) {
      cursor += CONVERSATION_ROW_GAP;
    }
    const rowIndex = heights.length;
    offsets.push(cursor);
    heights.push(height);
    rows.push(row);
    cursor += height;
    first = false;
    return rowIndex;
  };
  const pushExtrasAfter = (cellIndex: number) => {
    const list = extrasByAfter.get(cellIndex);
    if (!list) {
      return;
    }
    for (const row of list) {
      pushRow(row.height, { kind: "extra", id: row.id });
    }
  };

  pushExtrasAfter(-1);
  for (let index = 0; index < cells.length; index += 1) {
    const rowIndex = pushRow(cellHeights[index]!, { kind: "cell", cellIndex: index });
    cellTop[index] = offsets[rowIndex]!;
    pushExtrasAfter(index);
  }

  return { heights, offsets, totalHeight: cursor, cellTop, rows };
}

export function findConversationWindow(
  layout: ConversationVirtualLayout,
  scrollTop: number,
  viewportHeight: number,
  overscanPx = CONVERSATION_OVERSCAN_PX,
) {
  const { offsets, heights } = layout;
  if (offsets.length === 0) {
    return {
      startIndex: 0,
      endIndex: 0,
    };
  }

  const safeViewportHeight = Math.max(0, viewportHeight);
  const safeScrollTop = clampConversationScrollTopForLayout(
    layout,
    scrollTop,
    safeViewportHeight,
  );
  const startOffset = Math.max(0, safeScrollTop - overscanPx);
  const endOffset = safeScrollTop + safeViewportHeight + overscanPx;

  const startIndex = findFirstIntersectingIndex(offsets, heights, startOffset);
  const endIndex = Math.min(
    offsets.length,
    findLastIntersectingIndex(offsets, heights, endOffset) + 1,
  );

  return { startIndex, endIndex };
}

export function clampConversationScrollTopForLayout(
  layout: Pick<ConversationVirtualLayout, "totalHeight">,
  scrollTop: number,
  viewportHeight: number,
) {
  const safeScrollTop = Number.isFinite(scrollTop) ? Math.max(0, scrollTop) : 0;
  const safeViewportHeight = Number.isFinite(viewportHeight)
    ? Math.max(0, viewportHeight)
    : 0;
  const maxScrollTop = Math.max(0, layout.totalHeight - safeViewportHeight);
  return Math.min(safeScrollTop, maxScrollTop);
}

function estimateMcpInputCellHeight(entries: ConversationEntry[]) {
  let height = DEFAULT_MCP_INPUT_ROW_HEIGHT;
  for (const entry of entries) {
    height += estimateWrappedTextHeight(entry.text, TEXT_CHARS_PER_LINE, 1);
    if (entry.attachments.length > 0) {
      height += ATTACHMENT_BLOCK_HEIGHT;
      height += (entry.attachments.length - 1) * 18;
    }
  }
  return height;
}

function estimateMessageCellHeight(entries: ConversationEntry[]) {
  let height = DEFAULT_MESSAGE_ROW_HEIGHT;
  for (const entry of entries) {
    height += estimateWrappedTextHeight(entry.text, TEXT_CHARS_PER_LINE, 1);
    const attachmentCount = entry.attachments.length;
    if (attachmentCount > 0) {
      height += ATTACHMENT_BLOCK_HEIGHT;
      if (attachmentCount > 1) {
        height += (attachmentCount - 1) * 18;
      }
    }
  }
  return height;
}

function estimateArtifactCellHeight(entry: ConversationEntry | undefined) {
  if (!entry?.artifact) {
    return DEFAULT_ARTIFACT_ROW_HEIGHT;
  }
  const sourceLines = Math.min(
    14,
    Math.max(1, entry.artifact.content.split("\n").length),
  );
  return (
    DEFAULT_ARTIFACT_ROW_HEIGHT +
    estimateWrappedTextHeight(entry.text, TOOL_CHARS_PER_LINE, 1) +
    sourceLines * 8
  );
}

function estimateToolCellHeight(entries: ConversationEntry[]) {
  // Ordinary tool groups mount collapsed: their details are hidden, regardless
  // of payload size. Inflating unmounted rows with those details pushes later
  // rows far away and forces serial measurement passes to repair the offsets.
  // Open groups keep their actual ResizeObserver measurement via the map above.
  // Inter-agent cards have a separate visible preview and retain its estimate.
  if (!entries.every((entry) => entry.interAgent)) {
    return DEFAULT_TOOL_ROW_HEIGHT;
  }
  let height = DEFAULT_TOOL_ROW_HEIGHT;
  for (const entry of entries) {
    height += estimateWrappedTextHeight(entry.text, TOOL_CHARS_PER_LINE, 1);
    if (entry.toolDetails) {
      height += estimateWrappedTextHeight(
        entry.toolDetails,
        TOOL_CHARS_PER_LINE,
        3,
      );
      height += 24;
    }
    if (entry.toolOutput) {
      height += 52;
    }
    for (const part of entry.interAgent?.contentParts ?? []) {
      height +=
        part.type === "text"
          ? estimateWrappedTextHeight(part.text, TOOL_CHARS_PER_LINE, 1)
          : INTER_AGENT_IMAGE_HEIGHT;
    }
  }
  if (entries.length > 1) {
    height += (entries.length - 1) * 24;
  }
  return height;
}

function estimateCompactCellHeight() {
  return DEFAULT_COMPACT_ROW_HEIGHT;
}

function estimateWrappedTextHeight(
  text: string,
  charsPerLine: number,
  minLines: number,
) {
  const normalized = text.trim();
  if (normalized.length === 0) {
    return minLines * TEXT_LINE_HEIGHT;
  }

  const wrappedLines = normalized.split("\n").reduce((count, line) => {
    const lineLength = Math.max(1, line.length);
    return count + Math.ceil(lineLength / charsPerLine);
  }, 0);

  return Math.max(minLines, wrappedLines) * TEXT_LINE_HEIGHT;
}

function findFirstIntersectingIndex(
  offsets: number[],
  heights: number[],
  targetOffset: number,
) {
  let low = 0;
  let high = offsets.length - 1;
  let result = offsets.length - 1;

  while (low <= high) {
    const mid = Math.floor((low + high) / 2);
    const rowEnd = offsets[mid] + heights[mid];
    if (rowEnd >= targetOffset) {
      result = mid;
      high = mid - 1;
    } else {
      low = mid + 1;
    }
  }

  return result;
}

function findLastIntersectingIndex(
  offsets: number[],
  heights: number[],
  targetOffset: number,
) {
  let low = 0;
  let high = offsets.length - 1;
  let result = 0;

  while (low <= high) {
    const mid = Math.floor((low + high) / 2);
    if (offsets[mid] <= targetOffset) {
      result = mid;
      low = mid + 1;
    } else {
      high = mid - 1;
    }
  }

  while (
    result < offsets.length - 1 &&
    offsets[result] + heights[result] < targetOffset
  ) {
    result += 1;
  }

  return result;
}
