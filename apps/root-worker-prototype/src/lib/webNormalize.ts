// Browser-side normalizers for app-server payloads received directly over the
// cloud WebSocket.
//
// The Electron main process normalizes `thread/read` responses and
// notifications before the renderer sees them (`electron/main.cjs`
// `normalizeThread` / `normalizeNotification`). In the web client there is no
// main process, so this module mirrors the subset the renderer actually relies
// on: typed status values, lifecycle status, usage projections, and the
// user-input image alias.

import type { Thread, ThreadLifecycleStatus, Turn } from "../types";

function typedValue(value: unknown, fallback: string): string {
  if (typeof value === "string") return value;
  if (value && typeof value === "object" && typeof (value as { type?: unknown }).type === "string") {
    return (value as { type: string }).type;
  }
  return fallback;
}

function statusValue(value: unknown): string {
  return typedValue(value, "unknown");
}

function pathValue(value: unknown): unknown {
  if (typeof value === "string" || value == null) return value;
  if (value && typeof value === "object" && typeof (value as { path?: unknown }).path === "string") {
    return (value as { path: string }).path;
  }
  return String(value);
}

function normalizeLifecycleFinalStatus(result: unknown): Record<string, unknown> {
  if (!result || typeof result !== "object") return { type: "completed" };
  const record = result as Record<string, unknown>;
  if (record.type === "completed") {
    return {
      type: "completed",
      ...(typeof record.lastAgentMessage === "string"
        ? { lastAgentMessage: record.lastAgentMessage }
        : {}),
    };
  }
  if (record.type === "errored") {
    return {
      type: "errored",
      ...(typeof record.message === "string" ? { message: record.message } : {}),
    };
  }
  if (typeof record.type === "string") return { ...record };
  return { type: "completed" };
}

export function normalizeLifecycleStatus(status: unknown): ThreadLifecycleStatus {
  if (status && typeof status === "object" && typeof (status as { type?: unknown }).type === "string") {
    const record = status as Record<string, unknown>;
    switch (record.type) {
      case "idle":
        if (record.reason === "waitChild") return { type: "waiting", reason: "child" };
        if (record.reason === "waitCommand") return { type: "waiting", reason: "command" };
        if (record.reason === "waitEventSubscription") {
          return { type: "waiting", reason: "eventSubscription" };
        }
        return { type: "final", result: { type: "completed" } };
      case "complete":
      case "notLoaded":
        return { type: "final", result: { type: "completed" } };
      case "systemError":
        return {
          type: "systemError",
          message: typeof record.message === "string" ? record.message : null,
        };
      case "active":
        return {
          type: "active",
          activeFlags: Array.isArray(record.activeFlags)
            ? record.activeFlags.filter(
                (flag): flag is "running" | "waitingOnApproval" =>
                  flag === "running" || flag === "waitingOnApproval",
              )
            : [],
        };
      case "waiting":
        return {
          type: "waiting",
          reason: typeof record.reason === "string" ? record.reason : "unknown",
        } as ThreadLifecycleStatus;
      case "final":
        return {
          type: "final",
          result: normalizeLifecycleFinalStatus(record.result),
        } as ThreadLifecycleStatus;
      case "initializing":
        return { type: "initializing" };
      default:
        return { type: "final", result: { type: "completed" } };
    }
  }
  if (typeof status === "string") {
    if (status === "active") return { type: "active", activeFlags: [] };
    if (status === "initializing") return { type: "initializing" };
    if (status === "systemError") return { type: "systemError", message: null };
    return { type: "final", result: { type: "completed" } };
  }
  return { type: "final", result: { type: "completed" } };
}

function normalizeUserInput(input: unknown): unknown {
  if (!input || typeof input !== "object") return input;
  const record = input as Record<string, unknown>;
  if (record.type === "image" && typeof record.url === "string" && record.image_url == null) {
    return { ...record, image_url: record.url };
  }
  return input;
}

function normalizeCollabAgentState(state: unknown): unknown {
  if (!state || typeof state !== "object") return state;
  const record = state as Record<string, unknown>;
  return {
    ...record,
    lifecycleStatus: normalizeLifecycleStatus(record.lifecycleStatus ?? record.status),
  };
}

export function normalizeItem(item: unknown): unknown {
  if (!item || typeof item !== "object") return item;
  const record = item as Record<string, unknown>;
  switch (record.type) {
    case "userMessage":
      return {
        ...record,
        content: Array.isArray(record.content)
          ? record.content.map(normalizeUserInput)
          : [],
      };
    case "commandExecution":
      return { ...record, status: statusValue(record.status), cwd: pathValue(record.cwd) };
    case "fileChange":
      return {
        ...record,
        status: statusValue(record.status),
        changes: Array.isArray(record.changes)
          ? record.changes.map((change) => {
              const entry = (change ?? {}) as Record<string, unknown>;
              const kind = entry.kind;
              return {
                ...entry,
                kind: typedValue(kind, "unknown"),
                move_path:
                  entry.move_path ??
                  (kind && typeof kind === "object"
                    ? (kind as { move_path?: unknown }).move_path ?? null
                    : null),
              };
            })
          : [],
      };
    case "mcpToolCall":
    case "dynamicToolCall":
    case "eventDrivenToolCall":
    case "builtinToolCall":
      return { ...record, status: statusValue(record.status) };
    case "collabAgentToolCall":
      return {
        ...record,
        status: statusValue(record.status),
        agentsStates: Object.fromEntries(
          Object.entries((record.agentsStates ?? {}) as Record<string, unknown>).map(
            ([key, state]) => [key, normalizeCollabAgentState(state)],
          ),
        ),
      };
    case "collabAgentStatusUpdate":
      return {
        ...record,
        lifecycleStatus: normalizeCollabAgentState(record.lifecycleStatus ?? record.status),
      };
    case "imageView":
      return { ...record, path: pathValue(record.path) };
    case "imageGeneration":
      return { ...record, savedPath: pathValue(record.savedPath) };
    default:
      return item;
  }
}

function normalizeTurn(turn: unknown): Turn {
  const record = (turn ?? {}) as Record<string, unknown>;
  return {
    ...record,
    status: statusValue(record.status),
    items: Array.isArray(record.items) ? record.items.map(normalizeItem) : [],
  } as unknown as Turn;
}

function normalizeTokenUsageBreakdown(usage: unknown): Record<string, number> {
  const record = (usage ?? {}) as Record<string, unknown>;
  return {
    totalTokens: Number(record.totalTokens ?? 0),
    inputTokens: Number(record.inputTokens ?? 0),
    cachedInputTokens: Number(record.cachedInputTokens ?? 0),
    outputTokens: Number(record.outputTokens ?? 0),
    reasoningOutputTokens: Number(record.reasoningOutputTokens ?? 0),
  };
}

function normalizeThreadTokenUsage(usage: unknown): unknown {
  if (!usage || typeof usage !== "object") return null;
  const record = usage as Record<string, unknown>;
  return {
    ...record,
    total: normalizeTokenUsageBreakdown(record.total),
    last: normalizeTokenUsageBreakdown(record.last),
    modelContextWindow:
      typeof record.modelContextWindow === "number" ? record.modelContextWindow : null,
  };
}

function normalizeThreadContextUsage(usage: unknown): unknown {
  if (!usage || typeof usage !== "object") return null;
  const record = usage as Record<string, unknown>;
  const loaded = (record.loadedSkills ?? {}) as Record<string, unknown>;
  return {
    ...record,
    loadedSkills: {
      ...loaded,
      skills: Array.isArray(loaded.skills)
        ? loaded.skills.map(normalizeThreadSkillUsage)
        : [],
    },
  };
}

function normalizeThreadSkillUsage(skill: unknown): unknown {
  const record = (skill ?? {}) as Record<string, unknown>;
  return { ...record, kind: typedValue(record.kind, "all") };
}

function normalizeThreadCacheUsage(usage: unknown): unknown {
  if (!usage || typeof usage !== "object") return null;
  const record = usage as Record<string, unknown>;
  const count = (value: unknown) =>
    typeof value === "string" && /^(0|[1-9][0-9]*)$/.test(value);
  if (
    typeof record.epochId !== "string" ||
    !count(record.reportedRequests) ||
    !(record.endedRequests === null || count(record.endedRequests)) ||
    !record.result ||
    typeof record.result !== "object"
  ) {
    return null;
  }
  return usage;
}

export function normalizeRunConfig(runConfig: unknown): Record<string, unknown> | null {
  if (!runConfig || typeof runConfig !== "object") return null;
  const record = runConfig as Record<string, unknown>;
  return {
    model: typeof record.model === "string" ? record.model : "",
    modelProvider: typeof record.modelProvider === "string" ? record.modelProvider : "",
    reasoningEffort:
      typeof record.reasoningEffort === "string" ? record.reasoningEffort : null,
    serviceTier: typeof record.serviceTier === "string" ? record.serviceTier : null,
  };
}

export function normalizeThreadGoal(goal: unknown): Record<string, unknown> {
  const record = (goal ?? {}) as Record<string, unknown>;
  return {
    threadId: record.threadId ?? record.thread_id ?? "",
    objective: record.objective ?? "",
    status: statusValue(record.status),
    tokenBudget:
      record.tokenBudget === undefined
        ? (record.token_budget ?? null)
        : record.tokenBudget,
    tokensUsed: Number(record.tokensUsed ?? record.tokens_used ?? 0),
    timeUsedSeconds: Number(
      record.timeUsedSeconds ?? record.time_used_seconds ?? 0,
    ),
    createdAt: Number(record.createdAt ?? record.created_at ?? 0),
    updatedAt: Number(record.updatedAt ?? record.updated_at ?? 0),
  };
}

export function normalizeThread(thread: unknown): Thread {
  const record = (thread ?? {}) as Record<string, unknown>;
  const tokenUsage = Object.prototype.hasOwnProperty.call(record, "tokenUsage")
    ? record.tokenUsage
      ? normalizeThreadTokenUsage(record.tokenUsage)
      : null
    : null;
  const contextUsage = Object.prototype.hasOwnProperty.call(record, "contextUsage")
    ? record.contextUsage
      ? normalizeThreadContextUsage(record.contextUsage)
      : null
    : null;
  return {
    ...record,
    lifecycleStatus: normalizeLifecycleStatus(record.lifecycleStatus ?? record.status),
    skills: Array.isArray(record.skills) ? record.skills.map(normalizeThreadSkillUsage) : [],
    threadUsage: { tokenUsage, contextUsage },
    ...(Object.prototype.hasOwnProperty.call(record, "tokenUsage") ? { tokenUsage } : {}),
    ...(Object.prototype.hasOwnProperty.call(record, "contextUsage") ? { contextUsage } : {}),
    ...(Object.prototype.hasOwnProperty.call(record, "cacheUsage")
      ? { cacheUsage: normalizeThreadCacheUsage(record.cacheUsage) }
      : {}),
    turns: Array.isArray(record.turns) ? record.turns.map(normalizeTurn) : [],
  } as unknown as Thread;
}

export function normalizeNotification(notification: {
  method: string;
  params?: unknown;
}): { method: string; params?: unknown } {
  const params = (notification.params ?? {}) as Record<string, unknown>;
  switch (notification.method) {
    case "thread/started":
      return {
        ...notification,
        params: { ...params, thread: normalizeThread(params.thread) },
      };
    case "thread/skills/updated":
      return {
        ...notification,
        params: {
          ...params,
          skills: Array.isArray(params.skills)
            ? params.skills.map(normalizeThreadSkillUsage)
            : [],
        },
      };
    case "thread/runConfig/updated":
      return {
        ...notification,
        params: { ...params, runConfig: normalizeRunConfig(params.runConfig) },
      };
    case "thread/tokenUsage/updated":
      return {
        ...notification,
        params: { ...params, tokenUsage: normalizeThreadTokenUsage(params.tokenUsage) },
      };
    case "thread/contextUsage/updated":
      return {
        ...notification,
        params: {
          ...params,
          tokenUsage: normalizeThreadTokenUsage(params.tokenUsage),
          contextUsage: normalizeThreadContextUsage(params.contextUsage),
        },
      };
    case "thread/cacheUsage/updated":
      return {
        ...notification,
        params: { ...params, cacheUsage: normalizeThreadCacheUsage(params.cacheUsage) },
      };
    case "thread/status/changed":
      return {
        ...notification,
        params: {
          ...params,
          lifecycleStatus: normalizeLifecycleStatus(params.lifecycleStatus ?? params.status),
        },
      };
    case "thread/goal/updated":
      return {
        ...notification,
        params: { ...params, goal: normalizeThreadGoal(params.goal) },
      };
    case "turn/started":
    case "turn/completed":
      return { ...notification, params: { ...params, turn: normalizeTurn(params.turn) } };
    case "item/started":
    case "item/completed":
      return { ...notification, params: { ...params, item: normalizeItem(params.item) } };
    default:
      return notification;
  }
}
