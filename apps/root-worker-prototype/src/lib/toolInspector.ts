import type { Thread, ThreadItem } from "../types";
import { inspectText } from "../i18n/catalogs/inspect";
import { normalizeStatusToken } from "./shared";

export type InspectableToolItem = Extract<
  ThreadItem,
  {
    type:
      | "builtinToolCall"
      | "dynamicToolCall"
      | "mcpToolCall"
      | "eventDrivenToolCall"
      | "eventCommandCall"
      | "commandExecution";
  }
>;

export type ToolInspectorResult =
  | { kind: "pending"; partial: boolean; value?: unknown }
  | { kind: "empty"; emptyType: "null" | "array" | "object" | "text" }
  | { kind: "value"; value: unknown }
  | { kind: "error"; code: string | null; message: string; details: unknown }
  | { kind: "unknown"; value: unknown };

type ToolInspectorViewModel = {
  id: string;
  name: string;
  status: string;
  durationMs: number | null;
  parameters: unknown;
  recordedResult: unknown;
  source: Record<string, unknown>;
  result: ToolInspectorResult;
  command: {
    output: string;
    exitCode: number | null;
    durationMs: number | null;
    running: boolean;
  } | null;
};

const RUNNING_STATUSES = new Set([
  "inprogress",
  "pending",
  "queued",
  "running",
  "started",
]);
const ERROR_STATUSES = new Set([
  "aborted",
  "cancelled",
  "canceled",
  "error",
  "errored",
  "failed",
  "timedout",
]);
const SENSITIVE_KEY = /(?:^|[_-])(api[_-]?key|authorization|cookie|password|secret|token)(?:$|[_-])/i;

export function findInspectableToolItem(
  thread: Thread | null,
  itemId: string | null,
): InspectableToolItem | null {
  if (!thread || !itemId) {
    return null;
  }
  for (const turn of thread.turns) {
    const item = turn.items.find((candidate) => candidate.id === itemId);
    if (item && isInspectableToolItem(item)) {
      return item;
    }
  }
  for (const item of [
    ...(thread.activeCommandItems ?? []),
    ...(thread.activeSubscriptionItems ?? []),
  ]) {
    if (item.id === itemId && isInspectableToolItem(item)) {
      return item;
    }
  }
  return null;
}

/// Ids of the tool entries (and command input facts) whose source item is still
/// inspectable in `thread`. Reuses `previous` when the set contents are equal,
/// so every visible `ToolRow`/`EventRow` keeps its memo across streaming
/// tokens (the comparator checks `inspectableEntryIds` by identity).
/// `entries` may be any iterable of the visible conversation entries.
export function selectInspectableToolTransactionIds(
  thread: Thread | null,
  entries: Iterable<ConversationCellLike> | null | undefined,
  previous?: ReadonlySet<string> | null,
): ReadonlySet<string> {
  const inspectableIds = collectInspectableToolItemIds(thread);
  const ids = new Set<string>();
  for (const cell of entries ?? []) {
    for (const entry of cell.entries) {
      const itemId =
        entry.kind === "tool"
          ? entry.id
          : entry.inputFact?.inspectItemId ?? null;
      if (!itemId || ids.has(itemId)) {
        continue;
      }
      if (inspectableIds.has(itemId)) {
        ids.add(itemId);
      }
    }
  }
  if (previous && previous.size === ids.size) {
    let same = true;
    for (const id of ids) {
      if (!previous.has(id)) {
        same = false;
        break;
      }
    }
    if (same) {
      return previous;
    }
  }
  return ids;
}

function collectInspectableToolItemIds(
  thread: Thread | null,
): ReadonlySet<string> {
  const ids = new Set<string>();
  if (!thread) {
    return ids;
  }
  for (const turn of thread.turns) {
    const seenInTurn = new Set<string>();
    for (const item of turn.items) {
      if (seenInTurn.has(item.id)) {
        continue;
      }
      seenInTurn.add(item.id);
      if (isInspectableToolItem(item)) {
        ids.add(item.id);
      }
    }
  }
  for (const item of [
    ...(thread.activeCommandItems ?? []),
    ...(thread.activeSubscriptionItems ?? []),
  ]) {
    if (isInspectableToolItem(item)) {
      ids.add(item.id);
    }
  }
  return ids;
}

type ConversationCellLike = {
  entries: Iterable<{
    id: string;
    kind: string;
    inputFact?: { inspectItemId?: string | null } | null;
  }>;
};

export function shouldPruneToolInspectorSelection({
  itemExists,
  selectedThreadId,
  selectionThreadId,
}: {
  itemExists: boolean;
  selectedThreadId: string | null;
  selectionThreadId: string;
}) {
  return selectedThreadId === selectionThreadId && !itemExists;
}

function isInspectableToolItem(
  item: ThreadItem,
): item is InspectableToolItem {
  return (
    item.type === "builtinToolCall" ||
    item.type === "dynamicToolCall" ||
    item.type === "mcpToolCall" ||
    item.type === "eventDrivenToolCall" ||
    item.type === "eventCommandCall" ||
    item.type === "commandExecution"
  );
}

export function buildToolInspectorViewModel(
  item: InspectableToolItem,
): ToolInspectorViewModel {
  const source = {
    type: item.type, id: item.id,
    ...(item.startedAtMs !== undefined ? { startedAtMs: item.startedAtMs } : {}),
    ...(item.completedAtMs !== undefined ? { completedAtMs: item.completedAtMs } : {}),
  };
  if (item.type === "commandExecution") {
    const running = isRunningStatus(item.status);
    return {
      id: item.id,
      name: item.command,
      status: item.status,
      durationMs: item.durationMs ?? null,
      parameters: redactSensitiveValues({
        command: item.command,
        cwd: item.cwd,
        notifyOn: item.notifyOn ?? null,
      }),
      recordedResult: item.aggregatedOutput ?? "",
      source,
      result: running
        ? { kind: "pending", partial: Boolean(item.aggregatedOutput) }
        : emptyOrValue(item.aggregatedOutput ?? ""),
      command: {
        output: item.aggregatedOutput ?? "",
        exitCode: item.exitCode ?? null,
        durationMs: item.durationMs ?? null,
        running,
      },
    };
  }

  const parameters =
    item.type === "eventCommandCall"
      ? { command: item.command, cwd: item.cwd }
      : item.arguments;
  const rawResult =
    item.type === "dynamicToolCall"
      ? item.contentItems
      : item.type === "mcpToolCall"
        ? item.result
        : item.output;
  const explicitError = item.type === "mcpToolCall" ? item.error : null;
  const failed =
    explicitError != null ||
    (item.type === "dynamicToolCall" && item.success === false) ||
    isErrorStatus(item.status);

  return {
    id: item.id,
    name:
      item.type === "eventCommandCall"
        ? item.label?.trim() || item.command
        : item.tool,
    status: item.status,
    durationMs:
      item.type === "dynamicToolCall" || item.type === "mcpToolCall"
        ? (item.durationMs ?? null)
        : null,
    parameters: redactSensitiveValues(parameters),
    recordedResult: redactSensitiveValues(rawResult),
    source: redactSensitiveValues({
      ...source,
      ...(item.type === "mcpToolCall" ? { server: item.server } : {}),
      ...(item.type === "dynamicToolCall" ? { namespace: item.namespace } : {}),
    }) as Record<string, unknown>,
    result: resultPresentation({
      failed,
      explicitError,
      rawResult,
      running: isRunningStatus(item.status),
    }),
    command: null,
  };
}

export function redactSensitiveValues(
  value: unknown,
  state = {
    activeObjects: new WeakSet<object>(),
  },
  depth = 0,
): unknown {
  if (depth > 64) {
    return "[Depth limit]";
  }
  if (Array.isArray(value)) {
    if (state.activeObjects.has(value)) {
      return "[Circular]";
    }
    state.activeObjects.add(value);
    const redacted = value.map((nested) =>
      redactSensitiveValues(nested, state, depth + 1),
    );
    state.activeObjects.delete(value);
    return redacted;
  }
  if (!value || typeof value !== "object") {
    return value;
  }
  if (state.activeObjects.has(value)) {
    return "[Circular]";
  }
  state.activeObjects.add(value);
  const redacted: Record<string, unknown> = {};
  for (const key in value) {
    if (!Object.prototype.hasOwnProperty.call(value, key)) {
      continue;
    }
    const nested = (value as Record<string, unknown>)[key];
    redacted[key] = SENSITIVE_KEY.test(key)
      ? "[REDACTED]"
      : redactSensitiveValues(nested, state, depth + 1);
  }
  state.activeObjects.delete(value);
  return redacted;
}

export function boundedInspectorText(
  text: string,
  maxChars = 100_000,
  maxLines = 4_000,
) {
  const lines = text.split("\n");
  const visible: string[] = [];
  let visibleChars = 0;
  for (const line of lines) {
    const additionalChars = line.length + (visible.length > 0 ? 1 : 0);
    if (
      visible.length >= maxLines ||
      (visible.length > 0 && visibleChars + additionalChars > maxChars)
    ) {
      break;
    }
    if (visible.length === 0 && line.length > maxChars) {
      visible.push(line.slice(0, maxChars));
      visibleChars = maxChars;
      break;
    }
    visible.push(line);
    visibleChars += additionalChars;
  }
  const preview = visible.join("\n");
  return {
    preview,
    truncated: preview.length < text.length,
  };
}

export function formatInspectorValue(value: unknown) {
  if (typeof value === "string") {
    return value;
  }
  if (
    value === null ||
    typeof value === "number" ||
    typeof value === "boolean"
  ) {
    return JSON.stringify(value);
  }
  try {
    return JSON.stringify(value, null, 2) ?? unknownValueFallback(value);
  } catch {
    return String(value);
  }
}

function resultPresentation({
  explicitError,
  failed,
  rawResult,
  running,
}: {
  explicitError: unknown;
  failed: boolean;
  rawResult: unknown;
  running: boolean;
}): ToolInspectorResult {
  if (running && rawResult == null) {
    return { kind: "pending", partial: false };
  }
  if (failed) {
    const details = explicitError ?? rawResult;
    return {
      kind: "error",
      code: errorCode(details),
      message: errorMessage(details),
      details: redactSensitiveValues(details),
    };
  }
  if (running) {
    return { kind: "pending", partial: true, value: redactSensitiveValues(rawResult) };
  }
  if (!isSupportedInspectorValue(rawResult)) {
    return { kind: "unknown", value: unknownValueFallback(rawResult) };
  }
  return emptyOrValue(redactSensitiveValues(rawResult));
}

function emptyOrValue(value: unknown): ToolInspectorResult {
  if (value === null || value === undefined) {
    return { kind: "empty", emptyType: "null" };
  }
  if (Array.isArray(value) && value.length === 0) {
    return { kind: "empty", emptyType: "array" };
  }
  if (
    typeof value === "object" &&
    Object.getPrototypeOf(value) === Object.prototype &&
    Object.keys(value as Record<string, unknown>).length === 0
  ) {
    return { kind: "empty", emptyType: "object" };
  }
  if (value === "") {
    return { kind: "empty", emptyType: "text" };
  }
  return { kind: "value", value };
}

function isRunningStatus(status: string) {
  return RUNNING_STATUSES.has(normalizeStatusToken(status));
}

function isErrorStatus(status: string) {
  return ERROR_STATUSES.has(normalizeStatusToken(status));
}

function errorCode(value: unknown) {
  if (!value || typeof value !== "object") {
    return null;
  }
  const code = (value as Record<string, unknown>).code;
  return typeof code === "string" || typeof code === "number"
    ? String(code)
    : null;
}

function errorMessage(value: unknown) {
  if (typeof value === "string" && value.trim()) {
    return value;
  }
  if (value && typeof value === "object") {
    const message = (value as Record<string, unknown>).message;
    if (typeof message === "string" && message.trim()) {
      return message;
    }
    const error = (value as Record<string, unknown>).error;
    if (typeof error === "string" && error.trim()) return error;
  }
  return inspectText()("genericError");
}

function isSupportedInspectorValue(value: unknown) {
  if (value === undefined) {
    return false;
  }
  if (
    typeof value === "function" ||
    typeof value === "symbol" ||
    typeof value === "bigint"
  ) {
    return false;
  }
  try {
    return JSON.stringify(value) !== undefined;
  } catch {
    return false;
  }
}

function unknownValueFallback(value: unknown) {
  if (typeof value === "bigint" || typeof value === "symbol") {
    return String(value);
  }
  if (typeof value === "function") {
    return "[Function]";
  }
  return "[Unserializable typed value]";
}
