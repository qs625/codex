import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { flushSync } from "react-dom";
import {
  CLIENT_PERFORMANCE_ENABLED, beginClientOperation, finishClientOperation,
  type ClientPerformanceOperation,
} from "../lib/clientPerformance";

import {
  ActivityFoldRow,
  ArtifactRow,
  CompactRow,
  ContextRow,
  EventRow,
  McpInputClusterRow,
  MessageRow,
  ReplyCardRow,
  ToolRow,
} from "./Conversation";
import {
  buildConversationVirtualLayout,
  clampConversationScrollTopForLayout,
  estimateConversationCellHeight,
  findConversationWindow,
} from "../lib/conversationVirtualization";
import {
  planConversationContentChangeScroll,
  planConversationHeightChangeScroll,
  planConversationMountScroll,
  updateConversationBottomFollow,
  type ConversationScrollMemory,
} from "../lib/conversationScroll";
import type { ConversationCell } from "../types";
import type { OpenUserLink } from "../lib/markdown";
import { FileChangeRow, type OpenRecordedPatch } from "./FileChangeRow";

type ConversationVirtualListProps = {
  onOpenRecordedPatch?: OpenRecordedPatch;
  cells: ConversationCell[];
  /// Controlled rows injected into the flow (e.g. the inline retry status).
  /// `index` is the cell index the row follows (`-1` = before the first cell),
  /// so the row stays between the pre-retry item and any recovered content.
  extraRows?: ConversationVirtualExtraRow[];
  conversationKey?: string | null;
  containerRef: RefObject<HTMLDivElement | null>;
  focusedItem: { itemId: string; token: number } | null;
  onOpenLocalFile: (target: string) => void;
  onOpenArtifactUrl: OpenUserLink;
  onNavigateToAgent?: (threadId: string, agentPath: string) => void;
  searchCurrentCellId: string | null;
  searchMatchCellIds: Set<string>;
  restoreScroll?: ConversationScrollMemory | null;
  selectedInjectedContextItemId?: string | null;
  selectedToolTransactionId?: string | null;
  inspectableToolTransactionIds?: ReadonlySet<string>;
  isToolInspectorOpen?: boolean;
  onSelectInjectedContext?: (
    itemId: string,
    sectionIndex?: number | null,
  ) => void;
  onSelectToolTransaction?: (itemId: string, trigger: HTMLElement) => void;
  onInspectAnnotation?: (entryId: string, trigger: HTMLElement) => void;
};

export type ConversationVirtualExtraRow = {
  index: number;
  id: string;
  node: ReactNode;
  estimatedHeight: number;
};

type ViewportState = {
  scrollTop: number;
  viewportHeight: number;
};

type FocusedItemRequest = { itemId: string; token: number };

type PendingFocusRequest = FocusedItemRequest & {
  attempts: number;
};

const MAX_FOCUSED_ITEM_SCROLL_ATTEMPTS = 3;

export function defaultToolCellOpen(): boolean {
  return false;
}

export function resolveToolCellOpen(
  cell: ConversationCell,
  overrides: ReadonlyMap<string, boolean>,
): boolean {
  return overrides.get(cell.id) ?? defaultToolCellOpen();
}

export function updateToolCellOpenOverrides(
  current: ReadonlyMap<string, boolean>,
  cellId: string,
  isOpen: boolean,
): Map<string, boolean> {
  if (current.get(cellId) === isOpen) {
    return current as Map<string, boolean>;
  }
  const next = new Map(current);
  next.set(cellId, isOpen);
  return next;
}

export function retainLiveToolCellOpenOverrides(
  current: ReadonlyMap<string, boolean>,
  cellsById: Pick<ReadonlyMap<string, unknown>, "has">,
): Map<string, boolean> {
  if (current.size === 0) {
    return current as Map<string, boolean>;
  }
  const next = new Map(
    Array.from(current).filter(([cellId]) => cellsById.has(cellId)),
  );
  return next.size === current.size ? (current as Map<string, boolean>) : next;
}

export function shouldHandleFocusedItemRequest({
  focusedItem,
  lastHandledRequest,
}: {
  focusedItem: FocusedItemRequest | null;
  lastHandledRequest: FocusedItemRequest | null;
}) {
  return (
    focusedItem !== null &&
    (lastHandledRequest === null ||
      lastHandledRequest.itemId !== focusedItem.itemId ||
      lastHandledRequest.token !== focusedItem.token)
  );
}

export function hasPendingPriorityScrollRequest({
  hasActiveSearchResult,
  focusedItem,
  lastHandledRequest,
  pendingRequest,
}: {
  hasActiveSearchResult: boolean;
  focusedItem: FocusedItemRequest | null;
  lastHandledRequest: FocusedItemRequest | null;
  pendingRequest: PendingFocusRequest | null;
}) {
  return (
    hasActiveSearchResult ||
    shouldHandleFocusedItemRequest({ focusedItem, lastHandledRequest }) ||
    pendingRequest !== null
  );
}

export function planFocusedItemScrollAttempt({
  attempts,
  targetMeasured,
  maxAttempts = MAX_FOCUSED_ITEM_SCROLL_ATTEMPTS,
}: {
  attempts: number;
  targetMeasured: boolean;
  maxAttempts?: number;
}) {
  const nextAttempts = attempts + 1;
  return {
    behavior: attempts === 0 ? "smooth" : "auto",
    nextAttempts,
    shouldComplete: targetMeasured || nextAttempts >= maxAttempts,
  } satisfies {
    behavior: ScrollBehavior;
    nextAttempts: number;
    shouldComplete: boolean;
  };
}

export function planConversationCellMeasurement({
  measuredHeight,
  previousHeight,
  wasMeasured,
}: {
  measuredHeight: number;
  previousHeight: number;
  wasMeasured: boolean;
}) {
  const roundedHeight = Math.ceil(measuredHeight);
  return {
    roundedHeight,
    heightChanged: roundedHeight !== previousHeight,
    shouldBumpHeightVersion: !wasMeasured || roundedHeight !== previousHeight,
  };
}

type ConversationCellMeasurementTarget = {
  cellId: string;
  element: HTMLElement;
};

/**
 * Resize-settle coordination for the virtual list.
 *
 * A window zoom or panel drag changes the container width many times per
 * second. Each width tick makes every mounted row's `ResizeObserver` fire, and
 * measuring/rebuilding the virtual layout for every intermediate tick is the
 * resize hot path. While a resize is in flight, cell measurements are deferred
 * into `pending`, and flushed once after the resize has settled (a couple of
 * animation frames without another width change), producing a single
 * measurement batch and a single `heightVersion` bump.
 */
const CONVERSATION_RESIZE_SETTLE_FRAMES = 2;

/**
 * Classify a container ResizeObserver tick so the resize-settle window and
 * viewport sync only react to real width changes. A hidden tab that becomes
 * visible goes from width 0 to the real width; that is a restore, not a window
 * resize, so it must not defer row measurement behind the settle window.
 */
export function classifyConversationContainerResize({
  wasHidden,
  hidden,
  previousWidth,
  nextWidth,
}: {
  wasHidden: boolean;
  hidden: boolean;
  previousWidth: number;
  nextWidth: number;
}) {
  const restoredFromHidden = wasHidden && !hidden;
  const widthChanged = nextWidth !== previousWidth;
  return {
    restoredFromHidden,
    widthChanged,
    beginResizeSettle: widthChanged && !hidden && !restoredFromHidden,
    skipWhenHeightUnchanged: widthChanged && !restoredFromHidden,
  };
}

export type ConversationCellMeasurementDecision =
  | "defer"
  | "flushSync"
  | "request";

/**
 * Decide how a per-cell ResizeObserver tick should publish a measurement.
 * While a window resize is in flight, measurements are deferred into the
 * settle batch. A hidden row that becomes visible outside a resize must be
 * measured synchronously before paint so it does not flash its cached
 * collapsed/expanded offset for a frame.
 */
export function decideConversationCellMeasurement({
  wasHidden,
  hidden,
  resizeInFlight,
}: {
  wasHidden: boolean;
  hidden: boolean;
  resizeInFlight: boolean;
}): ConversationCellMeasurementDecision {
  if (resizeInFlight) {
    return "defer";
  }
  return wasHidden && !hidden ? "flushSync" : "request";
}

type ConversationResizeState = {
  isResizeInFlight: () => boolean;
  requestDeferredMeasurement: (target: ConversationCellMeasurementTarget) => void;
  cancelDeferredMeasurement: (target: ConversationCellMeasurementTarget) => void;
};

/**
 * Owns the resize-settle window: while it is open, cell measurements are
 * deferred; once `settleFrames` animation frames pass without another resize,
 * the deferred targets are handed to `flush` exactly once. Pure frame
 * bookkeeping, so the scheduling contract is unit-testable without a DOM.
 */
export function createConversationResizeSettle({
  settleFrames,
  flush,
  requestFrame = (callback) => window.requestAnimationFrame(callback),
  cancelFrame = (frameId) => window.cancelAnimationFrame(frameId),
}: {
  settleFrames: number;
  flush: (targets: ConversationCellMeasurementTarget[]) => void;
  requestFrame?: (callback: () => void) => number;
  cancelFrame?: (frameId: number) => void;
}): ConversationResizeState & {
  begin: () => void;
  dispose: () => void;
} {
  let frameId: number | null = null;
  let framesRemaining = 0;
  let inFlight = false;
  const deferred = new Map<string, ConversationCellMeasurementTarget>();

  const flushDeferred = () => {
    framesRemaining = 0;
    inFlight = false;
    const targets = Array.from(deferred.values());
    deferred.clear();
    if (targets.length > 0) {
      flush(targets);
    }
  };

  const tick = () => {
    frameId = null;
    framesRemaining -= 1;
    if (framesRemaining <= 0) {
      flushDeferred();
      return;
    }
    frameId = requestFrame(tick);
  };

  return {
    begin() {
      inFlight = true;
      if (frameId !== null) {
        cancelFrame(frameId);
      }
      framesRemaining = settleFrames;
      frameId = requestFrame(tick);
    },
    isResizeInFlight: () => inFlight,
    requestDeferredMeasurement(target) {
      deferred.set(target.cellId, target);
    },
    cancelDeferredMeasurement(target) {
      if (deferred.get(target.cellId)?.element === target.element) {
        deferred.delete(target.cellId);
      }
    },
    dispose() {
      if (frameId !== null) {
        cancelFrame(frameId);
        frameId = null;
      }
      framesRemaining = 0;
      inFlight = false;
      deferred.clear();
    },
  };
}

type ConversationCellMeasurement = ConversationCellMeasurementTarget & {
  height: number;
};

export function createConversationCellMeasurementBatcher({
  cancelFrame,
  measure,
  onMeasurements,
  requestFrame,
}: {
  cancelFrame: (frameId: number) => void;
  measure: (element: HTMLElement) => number;
  onMeasurements: (measurements: ConversationCellMeasurement[]) => void;
  requestFrame: (callback: () => void) => number;
}) {
  const pending = new Map<string, HTMLElement>();
  let frameId: number | null = null;

  const flush = () => {
    frameId = null;
    const measurements = Array.from(pending, ([cellId, element]) => ({
      cellId,
      element,
      height: measure(element),
    }));
    pending.clear();
    if (measurements.length > 0) {
      onMeasurements(measurements);
    }
  };

  return {
    flush() {
      if (frameId !== null) {
        cancelFrame(frameId);
      }
      flush();
    },
    request({ cellId, element }: ConversationCellMeasurementTarget) {
      pending.set(cellId, element);
      if (frameId === null) {
        frameId = requestFrame(flush);
      }
    },
    measureNow(targets: ConversationCellMeasurementTarget[]) {
      const measurements = targets.map(({ cellId, element }) => {
        if (pending.get(cellId) === element) {
          pending.delete(cellId);
        }
        return { cellId, element, height: measure(element) };
      });
      if (pending.size === 0 && frameId !== null) {
        cancelFrame(frameId);
        frameId = null;
      }
      if (measurements.length > 0) {
        onMeasurements(measurements);
      }
    },
    cancel({ cellId, element }: ConversationCellMeasurementTarget) {
      if (pending.get(cellId) === element) {
        pending.delete(cellId);
      }
    },
    cancelAll() {
      pending.clear();
      if (frameId !== null) {
        cancelFrame(frameId);
        frameId = null;
      }
    },
  };
}

export const ConversationVirtualList = memo(function ConversationVirtualList({
  onOpenRecordedPatch,
  cells,
  extraRows,
  conversationKey = null,
  containerRef,
  focusedItem,
  onOpenLocalFile,
  onOpenArtifactUrl,
  onNavigateToAgent,
  searchCurrentCellId,
  searchMatchCellIds,
  restoreScroll = null,
  selectedInjectedContextItemId = null,
  selectedToolTransactionId = null,
  inspectableToolTransactionIds,
  isToolInspectorOpen = false,
  onSelectInjectedContext,
  onSelectToolTransaction,
  onInspectAnnotation,
}: ConversationVirtualListProps) {
  const measuredHeightsRef = useRef<Map<string, number>>(new Map());
  const measuredCellIdsRef = useRef<Set<string>>(new Set());
  // Cache of per-cell height estimates keyed by cell id + validated by cell
  // reference. Lets scroll-time re-layouts (heightVersion bumps from measuring a
  // scrolled-in row) reuse estimates for unchanged cells instead of re-walking
  // every cell's content. Cleared on thread switch (see conversationKey effect).
  const heightEstimateCacheRef = useRef<
    Map<string, { cell: ConversationCell; height: number }>
  >(new Map());
  const restoreScrollRef = useRef(restoreScroll);
  restoreScrollRef.current = restoreScroll;
  // Holds the thread's raw remembered position while the container is hidden.
  // The scroll decision must not be computed from a hidden container's zero
  // metrics, or the remembered offset would be clamped away.
  const pendingRestoreRef = useRef<
    { restoreScroll: ConversationScrollMemory | null } | null
  >(null);
  const layoutRef = useRef<ReturnType<
    typeof buildConversationVirtualLayout
  > | null>(null);
  const [heightVersion, setHeightVersion] = useState(0);
  const [viewport, setViewport] = useState<ViewportState>({
    scrollTop: 0,
    viewportHeight: 0,
  });
  const viewportRef = useRef(viewport);
  viewportRef.current = viewport;
  const [toolCellOpenOverrides, setToolCellOpenOverrides] = useState<
    Map<string, boolean>
  >(() => new Map());
  const [foldOpenOverrides, setFoldOpenOverrides] = useState<
    Map<string, boolean>
  >(() => new Map());
  const [focusedEntryId, setFocusedEntryId] = useState<string | null>(null);
  const [focusedEntryToken, setFocusedEntryToken] = useState<number | null>(
    null,
  );
  const [highlightedCellId, setHighlightedCellId] = useState<string | null>(
    null,
  );
  const lastHandledFocusRequestRef = useRef<{
    itemId: string;
    token: number;
  } | null>(null);
  const pendingFocusRequestRef = useRef<PendingFocusRequest | null>(null);
  const shouldFollowBottomRef = useRef(true);
  const userScrollIntentRef = useRef(false);
  const sawScrollEventRef = useRef(false);
  const pendingInternalScrollTopRef = useRef<number | null>(null);
  const pendingBottomStickFrameRef = useRef(0);
  const pendingMeasurementBottomStickFrameRef = useRef(0);
  const handleCellMeasurementsRef = useRef<
    (measurements: ConversationCellMeasurement[]) => void
  >(() => {});
  const measurementBatcherRef = useRef<ReturnType<
    typeof createConversationCellMeasurementBatcher
  > | null>(null);
  let measurementBatcher = measurementBatcherRef.current;
  if (measurementBatcher === null) {
    measurementBatcher = createConversationCellMeasurementBatcher({
      cancelFrame: (frameId) => window.cancelAnimationFrame(frameId),
      measure: (element) =>
        // Mounted rows in a hidden tab have no layout box. Their zero bounds
        // must not replace the last visible height before the tab is shown.
        element.isConnected && element.getClientRects().length > 0
          ? element.getBoundingClientRect().height
          : Number.NaN,
      onMeasurements: (measurements) =>
        handleCellMeasurementsRef.current(measurements),
      requestFrame: (callback) => window.requestAnimationFrame(callback),
    });
    measurementBatcherRef.current = measurementBatcher;
  }
  // Resize-settle coordination. The container observer opens a resize window
  // on a width change; per-cell observers then defer their measurement instead
  // of measuring every intermediate frame. The deferred batch is flushed once
  // after the resize has been quiet for CONVERSATION_RESIZE_SETTLE_FRAMES.
  const resizeSettleRef = useRef<ReturnType<
    typeof createConversationResizeSettle
  > | null>(null);
  let resizeSettle = resizeSettleRef.current;
  if (resizeSettle === null) {
    resizeSettle = createConversationResizeSettle({
      settleFrames: CONVERSATION_RESIZE_SETTLE_FRAMES,
      flush: (targets) => {
        measurementBatcher.measureNow(targets);
      },
    });
    resizeSettleRef.current = resizeSettle;
  }
  const resizeStateRef = useRef<ConversationResizeState>(resizeSettle);

  function markPendingInternalScrollTop(
    container: HTMLDivElement,
    target: number,
  ) {
    if (Math.abs(container.scrollTop - target) < 1) {
      return;
    }
    pendingInternalScrollTopRef.current = target;
  }

  function applyConversationScrollMemory(
    container: HTMLDivElement,
    memory: ConversationScrollMemory,
  ) {
    shouldFollowBottomRef.current = memory.shouldStick;
    const needsScroll = Math.abs(container.scrollTop - memory.scrollTop) >= 1;
    pendingInternalScrollTopRef.current = needsScroll ? memory.scrollTop : null;
    if (needsScroll) {
      container.scrollTop = memory.scrollTop;
    }
    setViewport((current) => {
      const next = {
        scrollTop: memory.scrollTop,
        viewportHeight: container.clientHeight,
      };
      return current.scrollTop === next.scrollTop &&
        current.viewportHeight === next.viewportHeight
        ? current
        : next;
    });
  }

  // Restore this thread's own offset. A thread with no memory starts pinned to
  // the bottom; a thread left mid-conversation returns to the same offset and
  // stops following new cells.
  //
  // The container can be hidden (another workspace tab is active). A hidden
  // container has zero metrics, so writing a scrollTop there is meaningless;
  // keep the memory pending and apply it once the tab is visible again.
  function isConversationContainerVisible(container: HTMLDivElement) {
    return container.getClientRects().length > 0;
  }

  useLayoutEffect(() => {
    pendingRestoreRef.current = null;
    const container = containerRef.current;
    if (!container) {
      return;
    }
    if (!isConversationContainerVisible(container)) {
      shouldFollowBottomRef.current =
        restoreScrollRef.current?.shouldStick ?? true;
      pendingRestoreRef.current = { restoreScroll: restoreScrollRef.current };
      return;
    }
    const memory = planConversationMountScroll({
      restoreScroll: restoreScrollRef.current,
      scrollHeight: container.scrollHeight,
      clientHeight: container.clientHeight,
    });
    shouldFollowBottomRef.current = memory.shouldStick;
    applyConversationScrollMemory(container, memory);
  }, [conversationKey]);

  // Retry a restore that could not be applied yet (hidden tab or unmeasured
  // thread). Once applied it is cleared, so later cells never yank the user
  // back to an old offset.
  useLayoutEffect(() => {
    const pending = pendingRestoreRef.current;
    const container = containerRef.current;
    if (!pending || !container || !isConversationContainerVisible(container)) {
      return;
    }
    pendingRestoreRef.current = null;
    applyConversationScrollMemory(
      container,
      planConversationMountScroll({
        restoreScroll: pending.restoreScroll,
        scrollHeight: container.scrollHeight,
        clientHeight: container.clientHeight,
      }),
    );
  }, [cells, heightVersion]);

  useEffect(() => {
    measuredHeightsRef.current.clear();
    measuredCellIdsRef.current.clear();
    heightEstimateCacheRef.current.clear();
    layoutRef.current = null;
    pendingFocusRequestRef.current = null;
    lastHandledFocusRequestRef.current = null;
    userScrollIntentRef.current = false;
    sawScrollEventRef.current = false;
    if (pendingBottomStickFrameRef.current !== 0) {
      window.cancelAnimationFrame(pendingBottomStickFrameRef.current);
      pendingBottomStickFrameRef.current = 0;
    }
    if (pendingMeasurementBottomStickFrameRef.current !== 0) {
      window.cancelAnimationFrame(
        pendingMeasurementBottomStickFrameRef.current,
      );
      pendingMeasurementBottomStickFrameRef.current = 0;
    }
    resizeSettleRef.current?.dispose();
    setToolCellOpenOverrides(new Map());
    setFoldOpenOverrides(new Map());
    setFocusedEntryId(null);
    setFocusedEntryToken(null);
    setHighlightedCellId(null);
    setHeightVersion((version) => version + 1);
  }, [conversationKey]);

  useLayoutEffect(
    () => () => {
      measurementBatcherRef.current?.cancelAll();
      if (pendingMeasurementBottomStickFrameRef.current !== 0) {
        window.cancelAnimationFrame(
          pendingMeasurementBottomStickFrameRef.current,
        );
        pendingMeasurementBottomStickFrameRef.current = 0;
      }
      resizeSettleRef.current?.dispose();
    },
    [],
  );

  const indexedCellsById = useMemo(
    () =>
      new Map(cells.map((cell, index) => [cell.id, { cell, index }] as const)),
    [cells],
  );

  useEffect(() => {
    let removedMeasuredHeights = false;

    for (const cellId of measuredHeightsRef.current.keys()) {
      if (!indexedCellsById.has(cellId)) {
        measuredHeightsRef.current.delete(cellId);
        removedMeasuredHeights = true;
      }
    }
    for (const cellId of measuredCellIdsRef.current.keys()) {
      if (!indexedCellsById.has(cellId)) {
        measuredCellIdsRef.current.delete(cellId);
        removedMeasuredHeights = true;
      }
    }
    for (const cellId of heightEstimateCacheRef.current.keys()) {
      if (!indexedCellsById.has(cellId)) {
        heightEstimateCacheRef.current.delete(cellId);
      }
    }

    if (removedMeasuredHeights) {
      setHeightVersion((version) => version + 1);
    }

    setToolCellOpenOverrides((current) =>
      retainLiveToolCellOpenOverrides(current, indexedCellsById),
    );
    setFoldOpenOverrides((current) =>
      retainLiveToolCellOpenOverrides(current, indexedCellsById),
    );
  }, [indexedCellsById]);

  const layout = useMemo(
    () =>
      buildConversationVirtualLayout(
        cells,
        measuredHeightsRef.current,
        heightEstimateCacheRef.current,
        extraRows?.map((row) => ({
          index: row.index,
          id: row.id,
          height: row.estimatedHeight,
        })),
      ),
    [cells, extraRows, heightVersion],
  );
  layoutRef.current = layout;
  const diagnosticConversationKeyRef = useRef(conversationKey);
  diagnosticConversationKeyRef.current = conversationKey;

  useLayoutEffect(() => {
    const container = containerRef.current;
    if (!container) {
      return;
    }

    let frameId = 0;
    let lastObservedWidth = container.clientWidth;
    let wasHidden = container.getClientRects().length === 0;
    let restoreOperation: ClientPerformanceOperation | null = null;
    const resizeObserver = new ResizeObserver(() => {
      const hidden = container.getClientRects().length === 0;
      const nextWidth = container.clientWidth;
      const classification = classifyConversationContainerResize({
        wasHidden,
        hidden,
        previousWidth: lastObservedWidth,
        nextWidth,
      });
      wasHidden = hidden;
      lastObservedWidth = nextWidth;
      if (CLIENT_PERFORMANCE_ENABLED) {
        if (classification.restoredFromHidden && !restoreOperation) {
          restoreOperation = beginClientOperation("hidden_restore", diagnosticConversationKeyRef.current ?? null);
          if (restoreOperation) restoreOperation.cellCount = layoutRef.current?.heights.length ?? null;
        }
      }
      if (classification.beginResizeSettle) {
        resizeSettleRef.current?.begin();
      }
      cancelAnimationFrame(frameId);
      frameId = window.requestAnimationFrame(() => {
        syncViewport({
          skipWhenHeightUnchanged: classification.skipWhenHeightUnchanged,
        });
      });
    });

    const syncViewport = ({
      skipWhenHeightUnchanged = false,
    }: { skipWhenHeightUnchanged?: boolean } = {}) => {
      // A hidden tab's zero metrics are not a user scroll or a new viewport.
      if (container.getClientRects().length === 0) {
        finishClientOperation(restoreOperation, "skipped");
        restoreOperation = null;
        return;
      }
      // A width-only resize leaves the viewport height (and scrollTop) intact:
      // the layout already accounts for the new width through row measurements,
      // so re-reading scroll metrics and calling setViewport is pure churn.
      if (
        skipWhenHeightUnchanged &&
        pendingRestoreRef.current === null &&
        restoreOperation === null &&
        container.clientHeight === viewportRef.current.viewportHeight
      ) {
        finishClientOperation(restoreOperation, "skipped");
        restoreOperation = null;
        return;
      }
      // A restore deferred while the tab was hidden or the thread unmeasured
      // is applied as soon as the container has real layout.
      const deferredRestore = pendingRestoreRef.current;
      if (deferredRestore && isConversationContainerVisible(container)) {
        pendingRestoreRef.current = null;
        applyConversationScrollMemory(
          container,
          planConversationMountScroll({
            restoreScroll: deferredRestore.restoreScroll,
            scrollHeight: container.scrollHeight,
            clientHeight: container.clientHeight,
          }),
        );
      }
      const pendingInternalScrollTop = pendingInternalScrollTopRef.current;
      const reachedPendingInternalScrollTop =
        pendingInternalScrollTop !== null &&
        Math.abs(container.scrollTop - pendingInternalScrollTop) < 1;
      const sawScrollEvent = sawScrollEventRef.current;
      const hadUserScrollIntent =
        userScrollIntentRef.current ||
        (sawScrollEvent && pendingInternalScrollTop === null);
      userScrollIntentRef.current = false;
      sawScrollEventRef.current = false;
      if (reachedPendingInternalScrollTop) {
        pendingInternalScrollTopRef.current = null;
      }
      const metrics = {
        scrollHeight: container.scrollHeight,
        clientHeight: container.clientHeight,
        scrollTop: container.scrollTop,
      };
      shouldFollowBottomRef.current = updateConversationBottomFollow({
        hadUserScrollIntent,
        metrics,
        shouldFollowBottom: shouldFollowBottomRef.current,
      }).shouldFollowBottom;
      setViewport((current) => {
        const next = {
          scrollTop: metrics.scrollTop,
          viewportHeight: metrics.clientHeight,
        };
        return current.scrollTop === next.scrollTop &&
          current.viewportHeight === next.viewportHeight
          ? current
          : next;
      });
      finishClientOperation(restoreOperation, "next_frame_callback");
      restoreOperation = null;
    };

    const handleScroll = () => {
      sawScrollEventRef.current = true;
      cancelAnimationFrame(frameId);
      frameId = window.requestAnimationFrame(() => syncViewport());
    };
    const markUserScrollIntent = () => {
      userScrollIntentRef.current = true;
      pendingInternalScrollTopRef.current = null;
    };
    const markViewportUserScrollIntent = (event: PointerEvent) => {
      if (event.target === container) {
        userScrollIntentRef.current = true;
        pendingInternalScrollTopRef.current = null;
      }
    };

    syncViewport();
    resizeObserver.observe(container);
    container.addEventListener("scroll", handleScroll, { passive: true });
    container.addEventListener("wheel", markUserScrollIntent, {
      passive: true,
    });
    container.addEventListener("touchmove", markUserScrollIntent, {
      passive: true,
    });
    container.addEventListener("keydown", markUserScrollIntent);
    container.addEventListener("pointerdown", markViewportUserScrollIntent, {
      passive: true,
    });

    return () => {
      finishClientOperation(restoreOperation, "unmounted");
      cancelAnimationFrame(frameId);
      resizeObserver.disconnect();
      container.removeEventListener("scroll", handleScroll);
      container.removeEventListener("wheel", markUserScrollIntent);
      container.removeEventListener("touchmove", markUserScrollIntent);
      container.removeEventListener("keydown", markUserScrollIntent);
      container.removeEventListener(
        "pointerdown",
        markViewportUserScrollIntent,
      );
    };
  }, [containerRef]);

  useLayoutEffect(() => {
    const container = containerRef.current;
    if (!container || container.getClientRects().length === 0) {
      return;
    }
    const nextScrollTop = clampConversationScrollTopForLayout(
      layout,
      container.scrollTop,
      container.clientHeight,
    );
    if (nextScrollTop !== container.scrollTop) {
      markPendingInternalScrollTop(container, nextScrollTop);
      container.scrollTop = nextScrollTop;
    }

    setViewport((current) => {
      const next = {
        scrollTop: nextScrollTop,
        viewportHeight: container.clientHeight,
      };
      return current.scrollTop === next.scrollTop &&
        current.viewportHeight === next.viewportHeight
        ? current
        : next;
    });
  }, [cells, containerRef, heightVersion, layout]);

  const focusedItemId = focusedItem?.itemId ?? null;
  const focusedItemToken = focusedItem?.token ?? null;
  const hasPriorityScrollRequest = hasPendingPriorityScrollRequest({
    hasActiveSearchResult: searchCurrentCellId !== null,
    focusedItem:
      focusedItemId && focusedItemToken !== null
        ? { itemId: focusedItemId, token: focusedItemToken }
        : null,
    lastHandledRequest: lastHandledFocusRequestRef.current,
    pendingRequest: pendingFocusRequestRef.current,
  });

  useLayoutEffect(() => {
    const container = containerRef.current;
    if (!container || container.getClientRects().length === 0) {
      return;
    }

    const scrollPlan = planConversationContentChangeScroll({
      hasPriorityScrollRequest,
      shouldFollowBottom: shouldFollowBottomRef.current,
    });
    if (!scrollPlan.shouldStickToBottom) {
      return;
    }

    const stickToBottom = () => {
      if (container.getClientRects().length === 0) {
        return;
      }
      const bottom = Math.max(
        0,
        container.scrollHeight - container.clientHeight,
      );
      markPendingInternalScrollTop(container, bottom);
      container.scrollTop = bottom;
      setViewport((current) => {
        const next = {
          scrollTop: container.scrollTop,
          viewportHeight: container.clientHeight,
        };
        return current.scrollTop === next.scrollTop &&
          current.viewportHeight === next.viewportHeight
          ? current
          : next;
      });
    };

    stickToBottom();
    if (pendingBottomStickFrameRef.current !== 0) {
      window.cancelAnimationFrame(pendingBottomStickFrameRef.current);
    }
    pendingBottomStickFrameRef.current = window.requestAnimationFrame(() => {
      pendingBottomStickFrameRef.current = 0;
      stickToBottom();
    });

    return () => {
      if (pendingBottomStickFrameRef.current !== 0) {
        window.cancelAnimationFrame(pendingBottomStickFrameRef.current);
        pendingBottomStickFrameRef.current = 0;
      }
    };
  }, [
    containerRef,
    hasPriorityScrollRequest,
    heightVersion,
    // Extra rows (retry status, queued input) change the flow height without
    // changing `cells`; a thread pinned to the bottom must follow them. The
    // layout is derived from `cells`, so `cells` needs no separate entry.
    layout,
    viewport.viewportHeight,
  ]);

  useEffect(() => {
    const nextFocusedItem =
      focusedItemId && focusedItemToken !== null
        ? { itemId: focusedItemId, token: focusedItemToken }
        : null;

    if (!nextFocusedItem) {
      pendingFocusRequestRef.current = null;
      return;
    }

    if (
      shouldHandleFocusedItemRequest({
        focusedItem: nextFocusedItem,
        lastHandledRequest: lastHandledFocusRequestRef.current,
      })
    ) {
      const pending = pendingFocusRequestRef.current;
      if (
        !pending ||
        pending.itemId !== nextFocusedItem.itemId ||
        pending.token !== nextFocusedItem.token
      ) {
        pendingFocusRequestRef.current = {
          ...nextFocusedItem,
          attempts: 0,
        };
      }
    }

    const pendingRequest = pendingFocusRequestRef.current;
    if (!pendingRequest) {
      return;
    }
    const index = cells.findIndex((cell) =>
      cell.entries.some((entry) => entry.id === pendingRequest.itemId),
    );
    if (index === -1) {
      return;
    }

    const cell = cells[index];
    if (cell.kind === "activityFold") {
      setFoldOpenOverrides((current) =>
        current.get(cell.id) === true
          ? current
          : new Map(current).set(cell.id, true),
      );
    } else if (cell.kind === "tool") {
      setToolCellOpenOverrides((current) =>
        current.get(cell.id) === true
          ? current
          : new Map(current).set(cell.id, true),
      );
    }
    setFocusedEntryId(pendingRequest.itemId);
    setFocusedEntryToken(pendingRequest.token);
    const container = containerRef.current;
    const top = layoutRef.current?.cellTop[index] ?? 0;
    if (container) {
      const plan = planFocusedItemScrollAttempt({
        attempts: pendingRequest.attempts,
        targetMeasured: measuredCellIdsRef.current.has(cell.id),
      });
      const focusScrollTop = Math.min(
        Math.max(0, top - 24),
        Math.max(0, container.scrollHeight - container.clientHeight),
      );
      markPendingInternalScrollTop(container, focusScrollTop);
      container.scrollTo({
        top: focusScrollTop,
        behavior: plan.behavior,
      });
      pendingFocusRequestRef.current = plan.shouldComplete
        ? null
        : {
            ...pendingRequest,
            attempts: plan.nextAttempts,
          };
      if (plan.shouldComplete) {
        lastHandledFocusRequestRef.current = {
          itemId: pendingRequest.itemId,
          token: pendingRequest.token,
        };
      }
    }
    setHighlightedCellId(cell.id);
    const timeout = window.setTimeout(() => {
      setHighlightedCellId((current) => (current === cell.id ? null : current));
    }, 2000);
    return () => window.clearTimeout(timeout);
  }, [cells, containerRef, focusedItemId, focusedItemToken, heightVersion]);

  const visibleWindow = useMemo(
    () =>
      findConversationWindow(
        layout,
        viewport.scrollTop,
        viewport.viewportHeight,
      ),
    [layout, viewport],
  );

  function handleCellMeasurements(measurements: ConversationCellMeasurement[]) {
    const container = containerRef.current;
    const metrics = container
      ? {
          scrollHeight: container.scrollHeight,
          clientHeight: container.clientHeight,
          scrollTop: container.scrollTop,
        }
      : null;
    let shouldBumpHeightVersion = false;
    let scrollTopAdjustment = 0;
    let shouldStickToBottom = false;
    for (const { cellId, element, height } of measurements) {
      if (!element.isConnected || !Number.isFinite(height)) {
        continue;
      }
      const indexedCell = indexedCellsById.get(cellId);
      if (!indexedCell) {
        continue;
      }
      const { cell, index } = indexedCell;
      const previousHeight =
        measuredHeightsRef.current.get(cell.id) ??
        estimateConversationCellHeight(cell);
      const measurementPlan = planConversationCellMeasurement({
        measuredHeight: height,
        previousHeight,
        wasMeasured: measuredCellIdsRef.current.has(cell.id),
      });
      measuredCellIdsRef.current.add(cell.id);
      if (!measurementPlan.shouldBumpHeightVersion) {
        continue;
      }
      shouldBumpHeightVersion = true;
      if (!measurementPlan.heightChanged) {
        continue;
      }

      measuredHeightsRef.current.set(cell.id, measurementPlan.roundedHeight);
      if (metrics) {
        const scrollPlan = planConversationHeightChangeScroll({
          cellTop: layoutRef.current?.cellTop[index] ?? 0,
          heightDelta: measurementPlan.roundedHeight - previousHeight,
          metrics,
        });
        scrollTopAdjustment += scrollPlan.scrollTopAdjustment;
        shouldStickToBottom ||= scrollPlan.shouldStickToBottom;
      }
    }

    if (!shouldBumpHeightVersion) {
      return;
    }

    if (container && scrollTopAdjustment !== 0) {
      const nextScrollTop = Math.min(
        Math.max(0, container.scrollTop + scrollTopAdjustment),
        Math.max(0, container.scrollHeight - container.clientHeight),
      );
      markPendingInternalScrollTop(container, nextScrollTop);
      container.scrollTop = nextScrollTop;
    }

    setHeightVersion((version) => version + 1);

    if (container && shouldStickToBottom) {
      if (pendingMeasurementBottomStickFrameRef.current !== 0) {
        window.cancelAnimationFrame(
          pendingMeasurementBottomStickFrameRef.current,
        );
      }
      pendingMeasurementBottomStickFrameRef.current =
        window.requestAnimationFrame(() => {
          pendingMeasurementBottomStickFrameRef.current = 0;
          if (container.getClientRects().length === 0) {
            return;
          }
          const bottom = Math.max(
            0,
            container.scrollHeight - container.clientHeight,
          );
          markPendingInternalScrollTop(container, bottom);
          container.scrollTop = bottom;
        });
    }
  }
  handleCellMeasurementsRef.current = handleCellMeasurements;

  const handleToolOpenChange = useCallback((cellId: string, isOpen: boolean) => {
    setToolCellOpenOverrides((current) =>
      updateToolCellOpenOverrides(current, cellId, isOpen),
    );
  }, []);

  const handleFoldOpenChange = useCallback(
    (cellId: string, isOpen: boolean) => {
      setFoldOpenOverrides((current) =>
        updateToolCellOpenOverrides(current, cellId, isOpen),
      );
    },
    [],
  );

  return (
    <div
      className="conversation-virtual-list"
      data-conversation-key={conversationKey ?? undefined}
      style={{ height: `${layout.totalHeight}px` }}
    >
      {layout.rows
        .slice(visibleWindow.startIndex, visibleWindow.endIndex)
        .map((row, relativeIndex) => {
          const rowIndex = visibleWindow.startIndex + relativeIndex;
          const top = layout.offsets[rowIndex] ?? 0;
          if (row.kind === "extra") {
            const extraRow = extraRows?.find((candidate) => candidate.id === row.id);
            if (!extraRow) {
              return null;
            }
            return (
              <div
                key={`${conversationKey ?? ""}:extra:${extraRow.id}`}
                className="conversation-extra-row"
                style={{ transform: `translateY(${top}px)` }}
              >
                {extraRow.node}
              </div>
            );
          }
          const cell = cells[row.cellIndex];
          if (!cell) {
            return null;
          }
          return (
            <MeasuredConversationCell
              key={conversationCellInstanceKey(conversationKey, cell.id)}
              cellId={cell.id}
              highlighted={cell.id === highlightedCellId}
              measurementBatcher={measurementBatcher}
              resizeState={resizeStateRef.current}
              searchCurrent={cell.id === searchCurrentCellId}
              searchMatch={searchMatchCellIds.has(cell.id)}
              top={top}
            >
              <ConversationCellRow
                cell={cell}
                isToolOpen={resolveToolCellOpen(cell, toolCellOpenOverrides)}
                selectedToolEntryId={selectedToolTransactionId}
                inspectableToolTransactionIds={inspectableToolTransactionIds}
                isToolInspectorOpen={isToolInspectorOpen}
                onOpenLocalFile={onOpenLocalFile}
                onOpenArtifactUrl={onOpenArtifactUrl}
                onNavigateToAgent={onNavigateToAgent}
                onToolOpenChange={handleToolOpenChange}
                onSelectToolTransaction={onSelectToolTransaction}
                onInspectAnnotation={onInspectAnnotation}
                selectedInjectedContextItemId={selectedInjectedContextItemId}
                onSelectInjectedContext={onSelectInjectedContext}
                onOpenRecordedPatch={onOpenRecordedPatch}
                focusedEntryId={focusedEntryId}
                focusedEntryToken={focusedEntryToken}
                isFoldOpen={
                  foldOpenOverrides.get(cell.id) ?? false
                }
                onFoldOpenChange={handleFoldOpenChange}
              />
            </MeasuredConversationCell>
          );
        })}
    </div>
  );
});

export function conversationCellInstanceKey(
  conversationKey: string | null | undefined,
  cellId: string,
) {
  return conversationKey ? `${conversationKey}:${cellId}` : cellId;
}

// Opt-in diagnostics (same flag as client performance tracing): count actual
// row-build executions so a browser harness can prove that a scroll-only
// re-render no longer rebuilds every visible row. Zero cost when disabled.
declare global {
  interface Window {
    __morpheusRowRenderCount?: number;
  }
}
function recordRowRender() {
  if (!CLIENT_PERFORMANCE_ENABLED || typeof window === "undefined") return;
  window.__morpheusRowRenderCount =
    (window.__morpheusRowRenderCount ?? 0) + 1;
}

function renderConversationCell(
  cell: ConversationCell,
  isToolOpen: boolean,
  selectedToolEntryId: string | null,
  inspectableToolTransactionIds: ReadonlySet<string> | undefined,
  isToolInspectorOpen: boolean,
  onOpenLocalFile: (target: string) => void,
  onOpenArtifactUrl: OpenUserLink,
  onNavigateToAgent:
    | ((threadId: string, agentPath: string) => void)
    | undefined,
  onToggleOpen: (open: boolean) => void,
  onSelectToolTransaction:
    | ((itemId: string, trigger: HTMLElement) => void)
    | undefined,
  onInspectAnnotation:
    | ((entryId: string, trigger: HTMLElement) => void)
    | undefined,
  selectedInjectedContextItemId: string | null,
  onSelectInjectedContextSection: ((sectionIndex?: number) => void) | undefined,
  onOpenRecordedPatch?: OpenRecordedPatch,
  focusedEntryId: string | null = null,
  focusedEntryToken: number | null = null,
  isFoldOpen = false,
  onFoldToggleOpen: ((open: boolean) => void) | undefined = undefined,
) {
  recordRowRender();
  if (cell.kind === "activityFold") {
    const fold = cell.activityFold;
    if (!fold) {
      return null;
    }
    return (
      <ActivityFoldRow
        entries={cell.entries}
        cells={fold.cells}
        inProgress={fold.inProgress}
        isOpen={isFoldOpen}
        onToggleOpen={onFoldToggleOpen ?? (() => {})}
        focusedEntryId={focusedEntryId}
        focusedEntryToken={focusedEntryToken}
        selectedToolEntryId={selectedToolEntryId}
        inspectableToolTransactionIds={inspectableToolTransactionIds}
        isToolInspectorOpen={isToolInspectorOpen}
        onSelectToolTransaction={onSelectToolTransaction}
        onNavigateToAgent={onNavigateToAgent}
        onOpenLocalFile={onOpenLocalFile}
        onOpenUserLink={onOpenArtifactUrl}
        onInspectAnnotation={onInspectAnnotation}
        onOpenRecordedPatch={onOpenRecordedPatch}
      />
    );
  }
  const patch = cell.entries[0]?.fileChange;
  if (patch && cell.entries.length === 1) return <FileChangeRow item={patch} isOpen={isToolOpen} onToggleOpen={onToggleOpen} onOpenRecordedPatch={onOpenRecordedPatch} />;
  if (cell.kind === "event") {
    return (
      <EventRow
        entry={cell.entries[0]}
        selectedEntryId={selectedToolEntryId}
        inspectableEntryIds={inspectableToolTransactionIds}
        isInspectorOpen={isToolInspectorOpen}
        onInspectEntry={onSelectToolTransaction}
      />
    );
  }

  if (cell.kind === "compact") {
    return <CompactRow entry={cell.entries[0]} />;
  }

  if (cell.kind === "context") {
    const entry = cell.entries[0];
    return (
      <ContextRow
        entry={entry}
        isSelected={entry.id === selectedInjectedContextItemId}
        onSelect={onSelectInjectedContextSection}
      />
    );
  }

  if (cell.kind === "mcpInput") {
    return <McpInputClusterRow entries={cell.entries} />;
  }

  if (cell.kind === "tool") {
    const replyCard = cell.entries.find((entry) => entry.replyCard);
    if (replyCard) {
      return <ReplyCardRow entry={replyCard} />;
    }
    return (
      <ToolRow
        entries={cell.entries}
        isOpen={isToolOpen}
        onToggleOpen={onToggleOpen}
        selectedEntryId={selectedToolEntryId}
        inspectableEntryIds={inspectableToolTransactionIds}
        isInspectorOpen={isToolInspectorOpen}
        onInspectEntry={onSelectToolTransaction}
        onNavigateToAgent={onNavigateToAgent}
        onOpenUserLink={onOpenArtifactUrl}
        onOpenRecordedPatch={onOpenRecordedPatch}
      />
    );
  }

  if (cell.kind === "artifact") {
    return (
      <ArtifactRow entry={cell.entries[0]} onOpenUserLink={onOpenArtifactUrl} />
    );
  }

  return (
    <MessageRow
      entries={cell.entries}
      onOpenLocalFile={onOpenLocalFile}
      onOpenUserLink={onOpenArtifactUrl}
      onInspectAnnotation={onInspectAnnotation}
    />
  );
}

// Binds this cell's id to the list-level handlers once, so the row components
// receive referentially stable `onToggleOpen`/`onSelect` callbacks across
// scroll-driven re-renders of the virtual list. Without this, every scroll
// frame created fresh closures, defeating the row-level memo comparators and
// re-parsing markdown for every visible row.
const ConversationCellRow = memo(function ConversationCellRow({
  cell,
  isToolOpen,
  selectedToolEntryId,
  inspectableToolTransactionIds,
  isToolInspectorOpen,
  onOpenLocalFile,
  onOpenArtifactUrl,
  onNavigateToAgent,
  onToolOpenChange,
  onSelectToolTransaction,
  onInspectAnnotation,
  selectedInjectedContextItemId,
  onSelectInjectedContext,
  onOpenRecordedPatch,
  focusedEntryId,
  focusedEntryToken,
  isFoldOpen,
  onFoldOpenChange,
}: {
  cell: ConversationCell;
  isToolOpen: boolean;
  selectedToolEntryId: string | null;
  inspectableToolTransactionIds: ReadonlySet<string> | undefined;
  isToolInspectorOpen: boolean;
  onOpenLocalFile: (target: string) => void;
  onOpenArtifactUrl: OpenUserLink;
  onNavigateToAgent:
    | ((threadId: string, agentPath: string) => void)
    | undefined;
  onToolOpenChange: (cellId: string, isOpen: boolean) => void;
  onSelectToolTransaction:
    | ((itemId: string, trigger: HTMLElement) => void)
    | undefined;
  onInspectAnnotation:
    | ((entryId: string, trigger: HTMLElement) => void)
    | undefined;
  selectedInjectedContextItemId: string | null;
  onSelectInjectedContext:
    | ((itemId: string, sectionIndex?: number | null) => void)
    | undefined;
  onOpenRecordedPatch?: OpenRecordedPatch;
  focusedEntryId: string | null;
  focusedEntryToken: number | null;
  isFoldOpen: boolean;
  onFoldOpenChange: (cellId: string, isOpen: boolean) => void;
}) {
  const cellId = cell.id;
  const onToggleOpen = useCallback(
    (open: boolean) => onToolOpenChange(cellId, open),
    [onToolOpenChange, cellId],
  );
  const onFoldToggleOpen = useCallback(
    (open: boolean) => onFoldOpenChange(cellId, open),
    [onFoldOpenChange, cellId],
  );
  const contextEntryId = cell.kind === "context" ? cell.entries[0]?.id : null;
  const onSelectInjectedContextSection = useCallback(
    (sectionIndex?: number) => {
      if (contextEntryId != null) {
        onSelectInjectedContext?.(contextEntryId, sectionIndex ?? null);
      }
    },
    [onSelectInjectedContext, contextEntryId],
  );
  return renderConversationCell(
    cell,
    isToolOpen,
    selectedToolEntryId,
    inspectableToolTransactionIds,
    isToolInspectorOpen,
    onOpenLocalFile,
    onOpenArtifactUrl,
    onNavigateToAgent,
    onToggleOpen,
    onSelectToolTransaction,
    onInspectAnnotation,
    selectedInjectedContextItemId,
    contextEntryId != null ? onSelectInjectedContextSection : undefined,
    onOpenRecordedPatch,
    focusedEntryId,
    focusedEntryToken,
    isFoldOpen,
    onFoldToggleOpen,
  );
});

function MeasuredConversationCell({
  cellId,
  children,
  highlighted,
  measurementBatcher,
  resizeState,
  searchCurrent,
  searchMatch,
  top,
}: {
  cellId: string;
  children: ReactNode;
  highlighted: boolean;
  measurementBatcher: ReturnType<
    typeof createConversationCellMeasurementBatcher
  >;
  resizeState: ConversationResizeState;
  searchCurrent: boolean;
  searchMatch: boolean;
  top: number;
}) {
  const elementRef = useRef<HTMLDivElement | null>(null);

  useLayoutEffect(() => {
    const element = elementRef.current;
    if (!element) {
      return;
    }

    let wasHidden = element.getClientRects().length === 0;
    const requestMeasurement = (hidden: boolean) => {
      const target = { cellId, element };
      // During a window resize every mounted row's observer fires on each
      // intermediate width tick. Defer those measurements into the settle
      // window so the list measures once after the width stabilizes instead of
      // rebuilding the virtual layout for every frame.
      switch (
        decideConversationCellMeasurement({
          wasHidden,
          hidden,
          resizeInFlight: resizeState.isResizeInFlight(),
        })
      ) {
        case "defer":
          resizeState.requestDeferredMeasurement(target);
          return;
        case "flushSync":
          // ResizeObserver runs before paint. Waiting for another animation
          // frame here paints restored rows at their cached offsets.
          flushSync(() => {
            measurementBatcher.measureNow([target]);
          });
          return;
        default:
          measurementBatcher.request(target);
      }
    };

    requestMeasurement(wasHidden);
    const resizeObserver = new ResizeObserver(() => {
      const hidden = element.getClientRects().length === 0;
      requestMeasurement(hidden);
      wasHidden = hidden;
    });
    resizeObserver.observe(element);

    return () => {
      measurementBatcher.cancel({ cellId, element });
      resizeState.cancelDeferredMeasurement({ cellId, element });
      resizeObserver.disconnect();
    };
  }, [cellId, measurementBatcher, resizeState]);

  return (
    <div
      ref={elementRef}
      className={buildConversationRowClassName({
        highlighted,
        searchCurrent,
        searchMatch,
      })}
      style={{ transform: `translateY(${top}px)` }}
    >
      {children}
    </div>
  );
}

export function buildConversationRowClassName({
  highlighted,
  searchCurrent,
  searchMatch,
}: {
  highlighted: boolean;
  searchCurrent: boolean;
  searchMatch: boolean;
}) {
  const classNames = ["conversation-virtual-row"];
  if (highlighted) {
    classNames.push("highlighted");
  }
  if (searchMatch) {
    classNames.push("search-match");
  }
  if (searchCurrent) {
    classNames.push("search-current");
  }
  return classNames.join(" ");
}
