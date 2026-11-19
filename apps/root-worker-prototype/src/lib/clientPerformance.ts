// Renderer-local, opt-in diagnostics. Reload after changing the exact-byte flag.
export const CLIENT_PERFORMANCE_KEY = "morpheus:client-performance";
export function readClientPerformanceEnabled(): boolean {
  try {
    return typeof window !== "undefined" &&
      window.localStorage.getItem(CLIENT_PERFORMANCE_KEY) === "1";
  } catch {
    return false;
  }
}
export const CLIENT_PERFORMANCE_ENABLED = readClientPerformanceEnabled();

// Per renderer load. Once exhausted, subsequent records are omitted.
const captureOutput = typeof window !== "undefined" &&
  window.location.protocol === "file:" &&
  new URLSearchParams(window.location.search).get("rendererOutputTrace") === "1";
export const CLIENT_OUTPUT_TRACE_ENABLED = CLIENT_PERFORMANCE_ENABLED || captureOutput;
let remainingOutputRecords = 256;
const outputItems = CLIENT_OUTPUT_TRACE_ENABLED ? new Set<string>() : null;

export function traceClientOutput(
  boundary: "delta_ingress" | "completion_ingress" | "visible_layout_commit",
  itemId: string,
  textLength: number,
): void {
  if (!CLIENT_OUTPUT_TRACE_ENABLED || remainingOutputRecords === 0) return;
  if (boundary === "delta_ingress") outputItems?.add(itemId);
  else if (!outputItems?.has(itemId)) return;
  remainingOutputRecords--;
  try {
    const record = {
      operation: "stream_output",
      boundary,
      itemId: itemId.slice(0, 128),
      textLength,
      monotonicMs: performance.now(),
    };
    if (captureOutput) console.info(`[morpheus] stream-output ${JSON.stringify(record)}`);
    else console.info("[morpheus] client-performance", record);
  } catch { /* Diagnostics must not interrupt the user operation. */ }
}

export function canTraceClientOutput(itemId: string): boolean {
  return remainingOutputRecords > 0 && outputItems?.has(itemId) === true;
}

export type ClientPerformanceOperation = {
  kind: "switch" | "snapshot" | "hidden_restore";
  threadId: string | null;
  requestId: number | null;
  started: number;
  mergeNormalizeMs: number | null;
  projectionMs: number | null;
  turnCount: number | null;
  turnItemCount: number | null;
  cellCount: number | null;
  finished: boolean;
};

export function beginClientOperation(
  kind: ClientPerformanceOperation["kind"],
  threadId: string | null,
  requestId: number | null = null,
  enabled = CLIENT_PERFORMANCE_ENABLED || captureOutput,
): ClientPerformanceOperation | null {
  if (!enabled) return null;
  return {
    kind, threadId, requestId, started: performance.now(),
    mergeNormalizeMs: null, projectionMs: null,
    turnCount: null, turnItemCount: null, cellCount: null, finished: false,
  };
}

export function clientPhaseStart(operation: ClientPerformanceOperation | null): number {
  return operation && !operation.finished ? performance.now() : 0;
}

export function endClientPhase(
  operation: ClientPerformanceOperation | null,
  phase: "mergeNormalizeMs" | "projectionMs",
  started: number,
): void {
  if (operation && !operation.finished) operation[phase] = performance.now() - started;
}

// Use the existing request/selection facts; this is a predicate, not a new ledger.
export function isCurrentClientRead(
  threadId: string, requestId: number, selectionGeneration: number,
  selectedThreadId: string | null, latestRequestId: number | null,
  currentSelectionGeneration: number,
): boolean {
  return threadId === selectedThreadId && requestId === latestRequestId &&
    selectionGeneration === currentSelectionGeneration;
}

export function isClientOperationCommit<T>(
  operation: ClientPerformanceOperation | null,
  projectedThread: T | null,
  selectedThread: T | null,
): boolean {
  return !!operation && !operation.finished && projectedThread !== null &&
    projectedThread === selectedThread;
}

export function finishClientOperation(
  operation: ClientPerformanceOperation | null,
  boundary: "react_layout_commit" | "next_frame_callback" | "superseded" | "skipped" | "error" | "unmounted",
): void {
  if (!operation || operation.finished) return;
  operation.finished = true;
  // Explicit projection, never spread arbitrary data into the diagnostic sink.
  // A layout effect is a React commit boundary, and rAF is a callback, not paint.
  try {
    if (captureOutput && boundary === "react_layout_commit" &&
      (operation.kind === "switch" || operation.kind === "snapshot")) {
      console.info(`[morpheus] client-layout ${JSON.stringify({
        operation: operation.kind, elapsedMs: performance.now() - operation.started,
        mergeNormalizeMs: operation.mergeNormalizeMs, projectionMs: operation.projectionMs,
        turnCount: operation.turnCount, turnItemCount: operation.turnItemCount,
        cellCount: operation.cellCount,
      })}`);
    }
    if (!CLIENT_PERFORMANCE_ENABLED && captureOutput) return;
    console.info("[morpheus] client-performance", {
      operation: operation.kind, boundary,
      threadId: operation.threadId?.slice(0, 128) ?? null,
      requestId: operation.requestId,
      elapsedMs: performance.now() - operation.started,
      mergeNormalizeMs: operation.mergeNormalizeMs,
      projectionMs: operation.projectionMs,
      turnCount: operation.turnCount, turnItemCount: operation.turnItemCount,
      cellCount: operation.cellCount,
    });
  } catch { /* Diagnostics must not interrupt the user operation. */ }
}
