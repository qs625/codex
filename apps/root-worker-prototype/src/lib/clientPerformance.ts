import { createContext } from "react";

// Renderer-local, opt-in diagnostics. Reload after changing the exact-byte flag.
const CLIENT_PERFORMANCE_KEY = "morpheus:client-performance";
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
const captureSummary = typeof window !== "undefined" && window.location.protocol === "file:" &&
  new URLSearchParams(window.location.search).get("rendererOutputTrace") === "2";
export const CLIENT_OUTPUT_TRACE_ENABLED = !captureSummary && (CLIENT_PERFORMANCE_ENABLED || captureOutput);

type Point = [length: number, ms: number];
type Identity = { threadId: string; turnId: string; itemId: string };
export const outputWitness = Symbol("renderer output witness");
export type OutputWitness = {
  identity: Identity;
  revision: number;
  count: number;
  length: number;
  terminal: boolean;
  reconciled: boolean;
};
export const OutputWitnessContext = createContext<ReturnType<typeof createOutputSummary> | null>(null);
const thresholds = [256, 512, 1024, 2048, 4096, 8192, 16384, 32768];
type Reason = "complete" | "interrupted" | "continuity" | "reconciled" | "missing_completion" | "missing_layout";

export function createOutputSummary(now = () => performance.now(), emit: (value: object) => void = (value) => {
  console.info(`[morpheus] stream-summary ${JSON.stringify(value)}`);
}, schedule: (fn: () => void, ms: number) => unknown = (fn, ms) => setTimeout(fn, ms)) {
  let identity: Identity | null = null;
  let started = 0;
  let done = false;
  let ingressCount = 0, ingressLength = 0;
  let firstIngress: number | null = null, lastIngress: number | null = null;
  let completion: Point | null = null, terminal: OutputWitness | null = null;
  let applied: OutputWitness | null = null;
  let firstLayout: Point | null = null, lastLayout: Point | null = null;
  let layoutRevision: number | null = null;
  const checkpoints: [Point | null, Point | null][] = thresholds.map(() => [null, null]);
  const matches = (id: Identity) => !done && identity?.threadId === id.threadId &&
    identity.turnId === id.turnId && identity.itemId === id.itemId;
  function checkIdentity(id: Identity, compatible = true) {
    if (!done && identity?.itemId === id.itemId && (!matches(id) || !compatible)) finish("continuity");
    return matches(id);
  }
  const clock = () => now() - started;
  const prefix = (point: Point, column: 0 | 1) => {
    thresholds.forEach((threshold, i) => {
      if (point[0] >= threshold && !checkpoints[i]![column]) checkpoints[i]![column] = point;
    });
  };
  function finish(reason: Reason) {
    if (!identity || done) return;
    done = true;
    const sourceComplete = (reason === "complete" || reason === "missing_layout") && !!terminal &&
      !terminal.reconciled && terminal.count === ingressCount && terminal.length === ingressLength;
    const finalLayout = reason !== "interrupted" && completion && terminal && layoutRevision === terminal.revision &&
      lastLayout?.[0] === completion[0] ? lastLayout : null;
    try {
      emit({ reason, sourceComplete, finalCommitObserved: finalLayout !== null, ingressCount, ingressLength,
        appliedCount: applied?.count ?? 0, appliedLength: applied?.length ?? 0,
        firstIngress, lastIngress, completion, firstLayout, lastLayout, finalLayout, checkpoints });
    } catch { /* Diagnostics must not interrupt the user operation. */ }
  }
  function expired() {
    if (done) return true;
    const ms = clock();
    if (completion && (ms >= completion[1] + 5000 || ms >= 600000)) {
      finish(terminal?.reconciled ? "reconciled" : terminal ? "missing_layout" : "continuity");
    } else if (ms >= 600000) finish("missing_completion");
    return done;
  }
  function finalizeReady() {
    if (terminal && layoutRevision === terminal.revision && lastLayout?.[0] === completion?.[0]) {
      finish(terminal.reconciled ? "reconciled" :
        terminal.count === ingressCount && terminal.length === ingressLength ? "complete" : "continuity");
    }
  }
  return {
    start(id: Identity) {
      if (matches(id)) { finish("continuity"); return null; }
      if (identity) return null;
      identity = id;
      started = now();
      schedule(expired, 600000);
      return { identity, revision: 0, count: 0, length: 0, terminal: false, reconciled: false };
    },
    checkStart(id: Identity) {
      checkIdentity(id, false);
    },
    checkIdentity,
    ingress(id: Identity, length: number) {
      if (!checkIdentity(id) || expired() || !length) return null;
      if (completion) { finish("continuity"); return null; }
      firstIngress ??= clock();
      lastIngress = clock();
      ingressCount++;
      ingressLength += length;
      prefix([ingressLength, lastIngress], 0);
      return ingressCount;
    },
    complete(id: Identity, length: number) {
      if (!checkIdentity(id) || expired()) return false;
      if (completion) { finish("continuity"); return false; }
      completion = [length, clock()];
      schedule(expired, 5000);
      return true;
    },
    observe(witness: OutputWitness, visibleLength?: number) {
      if (!matches(witness.identity) || expired()) return;
      if (!applied || applied.count <= witness.count) applied = witness;
      if (witness.terminal) terminal = witness;
      if (visibleLength !== undefined && visibleLength > 0 && layoutRevision !== witness.revision) {
        const observation: Point = [visibleLength, clock()];
        firstLayout ??= observation;
        lastLayout = observation;
        layoutRevision = witness.revision;
        prefix(observation, 1);
      }
      finalizeReady();
    },
    selection(threadId: string | null) {
      if (identity && identity.threadId !== threadId) finish("interrupted");
    },
    invalidate(threadId?: string, turnId?: string, itemIds?: string[]) {
      if (identity && (!threadId || identity.threadId === threadId) &&
        (!turnId || identity.turnId === turnId) && (!itemIds || itemIds.includes(identity.itemId))) finish("interrupted");
    },
    active: () => done ? null : identity,
  };
}
export const outputSummary = captureSummary ? createOutputSummary() : null;
let remainingOutputRecords = 256;
const outputItems = CLIENT_OUTPUT_TRACE_ENABLED ? new Set<string>() : null;
// Bounded so an opt-in trace of a very long session cannot grow forever: once
// the record budget is spent (or the set hits the cap) tracking resets.
const MAX_TRACKED_OUTPUT_ITEMS = 512;

export function traceClientOutput(
  boundary: "delta_ingress" | "completion_ingress" | "visible_layout_commit",
  itemId: string,
  textLength: number,
): void {
  if (!CLIENT_OUTPUT_TRACE_ENABLED || remainingOutputRecords === 0) return;
  if (boundary === "delta_ingress") {
    if (outputItems && outputItems.size >= MAX_TRACKED_OUTPUT_ITEMS) {
      outputItems.clear();
    }
    outputItems?.add(itemId);
  } else if (!outputItems?.has(itemId)) return;
  remainingOutputRecords--;
  if (remainingOutputRecords === 0) outputItems?.clear();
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
  // Round-trip for the thread/read RPC (including backend work), measured
  // separately from the local projection so `elapsedMs`, `mergeNormalizeMs`
  // and `projectionMs` keep meaning "local snapshot processing only".
  readRpcMs: number | null;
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
  enabled = CLIENT_PERFORMANCE_ENABLED || captureOutput || captureSummary,
): ClientPerformanceOperation | null {
  if (!enabled) return null;
  return {
    kind, threadId, requestId, started: performance.now(),
    readRpcMs: null, mergeNormalizeMs: null, projectionMs: null,
    turnCount: null, turnItemCount: null, cellCount: null, finished: false,
  };
}

// Attribute the elapsed time since `rpcStarted` to `readRpcMs`, then re-anchor
// `started` so the remaining phases (`mergeNormalizeMs`, `projectionMs`,
// `elapsedMs`) keep expressing only local snapshot processing. Idempotent: a
// second call (e.g. from the error path after the RPC already completed) is a
// no-op, so the RPC window is never overwritten or double-counted.
export function endClientReadRpc(
  operation: ClientPerformanceOperation | null,
  rpcStarted: number | null,
): void {
  if (!operation || operation.finished || rpcStarted === null || operation.readRpcMs !== null) return;
  const now = performance.now();
  operation.readRpcMs = now - rpcStarted;
  operation.started = now;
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
    if ((captureOutput || captureSummary) && boundary === "react_layout_commit" &&
      (operation.kind === "switch" || operation.kind === "snapshot")) {
      console.info(`[morpheus] client-layout ${JSON.stringify({
        operation: operation.kind, elapsedMs: performance.now() - operation.started,
        readRpcMs: operation.readRpcMs,
        mergeNormalizeMs: operation.mergeNormalizeMs, projectionMs: operation.projectionMs,
        turnCount: operation.turnCount, turnItemCount: operation.turnItemCount,
        cellCount: operation.cellCount,
      })}`);
    }
    if (!CLIENT_PERFORMANCE_ENABLED && (captureOutput || captureSummary)) return;
    console.info("[morpheus] client-performance", {
      operation: operation.kind, boundary,
      threadId: operation.threadId?.slice(0, 128) ?? null,
      requestId: operation.requestId,
      elapsedMs: performance.now() - operation.started,
      readRpcMs: operation.readRpcMs,
      mergeNormalizeMs: operation.mergeNormalizeMs,
      projectionMs: operation.projectionMs,
      turnCount: operation.turnCount, turnItemCount: operation.turnItemCount,
      cellCount: operation.cellCount,
    });
  } catch { /* Diagnostics must not interrupt the user operation. */ }
}
