// Typed projection for cloud agents (sidebar, create wizard and status bar).
//
// The control service owns status, identity and every relative-time label.
// This module only normalizes payloads and formats the creation timestamp
// (presentation only). It never derives expiry or status from the local clock.

import { objectOrNull, stringOrNull, text } from "./shared";

type CloudAgentStatus = "pending" | "running" | "stopped" | "failed" | "unknown";

export type CloudAgentRow = {
  threadId: string;
  /** Control-service placeholder id while a spawn is pending; maps the
   *  creation-time id to the row once it is promoted to the real thread id. */
  spawnId?: string;
  /** Optional client-visible parent instance id; absent means a root row. */
  parentThreadId?: string | null;
  /** Canonical control-service task path for this instance (e.g. `/qs_bot`). */
  path?: string | null;
  /** Canonical path of the parent instance (`/` for a top-level instance). */
  parentPath?: string | null;
  name: string;
  status: CloudAgentStatus;
  statusLabel: string;
  errorMessage: string;
};

export type CloudAgentFailure = {
  ok: false;
  code: string;
  message: string;
  /** HTTP status from the control service, when the failure came from a response. */
  status?: number;
  /** Set when the instance was already created but a later stage failed. */
  threadId?: string;
};

export type CloudAgentResult<T> = { ok: true; data: T } | CloudAgentFailure;

export type CloudAgentBotSetupStart = {
  setupId: string;
  url: string;
};

export type CloudAgentBotSetupPollState =
  | "pending"
  | "ready"
  | "expired"
  | "failed";

export type CloudAgentBotSetupPoll = {
  state: CloudAgentBotSetupPollState;
  appId: string;
  warnings: string[];
  message: string;
};

export type CloudAgentCreateResult = {
  threadId: string;
};

export type CloudAgentInstance = {
  threadId: string;
  status: CloudAgentStatus;
  errorMessage: string;
};

export type CloudAgentDeleteResult = {
  threadId: string;
};

export type CloudAgentResumeResult = {
  threadId: string;
  /** Control-service status after the resume (pending / running / stopped). */
  status: string;
};

export type CloudAgentSpawnInput = {
  name: string;
  description: string;
  botSetupId?: string;
  /// TRAE builtin model id (from listBuiltinModels); omitted = control default.
  builtinModel?: string;
  /// Reasoning effort for the builtin model: low / medium / high.
  reasoningEffort?: string;
  /// Context window override (positive integer); omitted = model default.
  contextWindow?: number;
};

/// One TRAE builtin model offered by the control service's model proxy.
export type CloudAgentBuiltinModel = {
  id: string;
  displayName: string;
  contextWindow: number | null;
  maxContextWindow: number | null;
};

export type CloudAgentApi = {
  listInstances: () => Promise<CloudAgentResult<CloudAgentRow[]>>;
  /// TRAE builtin model catalog (GET /api/model-proxy/v1/models).
  listBuiltinModels: () => Promise<CloudAgentResult<CloudAgentBuiltinModel[]>>;
  spawnInstance: (input: CloudAgentSpawnInput) => Promise<CloudAgentResult<CloudAgentCreateResult>>;
  /// Reads one instance row (GET /api/instances/{id}); used to poll a pending
  /// spawn or async rebuild/resume until it leaves pending.
  getInstance: (threadId: string) => Promise<CloudAgentResult<CloudAgentInstance>>;
  startBotSetup: (name: string) => Promise<CloudAgentResult<CloudAgentBotSetupStart>>;
  pollBotSetup: (setupId: string) => Promise<CloudAgentResult<CloudAgentBotSetupPoll>>;
  /// Deletes one cloud instance via the control service (owner-checked).
  deleteInstance: (threadId: string) => Promise<CloudAgentResult<CloudAgentDeleteResult>>;
  /// Explicitly rebuilds the sandbox of an existing (stopped) cloud thread.
  resumeInstance: (threadId: string) => Promise<CloudAgentResult<CloudAgentResumeResult>>;
};

const PENDING = new Set([
  "pending",
  "creating",
  "queued",
  "provisioning",
  "starting",
  "创建中",
]);
const RUNNING = new Set(["running", "active", "运行中"]);
const STOPPED = new Set(["stopped", "stopping", "已停止"]);
// Startup failures land here. `unknown` stays reserved for values the client
// genuinely does not recognize, so a failed instance is never shown as merely
// "unknown" (which would keep the composer enabled).
const FAILED = new Set([
  "failed",
  "failed_start",
  "sandbox_start_failed",
  "start_failed",
  "error",
  "崩溃",
]);

function normalizeStatus(raw: unknown): {
  status: CloudAgentStatus;
  statusRaw: string;
} {
  const value = text(raw);
  const lowered = value.toLowerCase();
  if (PENDING.has(lowered) || PENDING.has(value)) {
    return { status: "pending", statusRaw: value };
  }
  if (RUNNING.has(lowered) || RUNNING.has(value)) {
    return { status: "running", statusRaw: value };
  }
  if (STOPPED.has(lowered) || STOPPED.has(value)) {
    return { status: "stopped", statusRaw: value };
  }
  if (FAILED.has(lowered) || FAILED.has(value)) {
    return { status: "failed", statusRaw: value };
  }
  return { status: "unknown", statusRaw: value };
}

export function normalizeRow(raw: unknown): CloudAgentRow {
  const value = objectOrNull(raw) ?? {};
  const { status, statusRaw } = normalizeStatus(value.status);
  const threadId = text(value.thread_id ?? value.threadId ?? value.id);
  return {
    threadId,
    spawnId: text(value.spawn_id ?? value.spawnId) || undefined,
    parentThreadId: stringOrNull(
      value.parent_thread_id ?? value.parentThreadId ?? value.parent_instance_id ?? value.parentInstanceId,
    ),
    // Control-service canonical task path, used as the cloud thread's client
    // agent path (composer placeholder, tab subtitle) instead of `/root`.
    path: stringOrNull(value.path),
    parentPath: stringOrNull(value.parent_path ?? value.parentPath),
    // The control service does not persist an agent name yet; never present the
    // thread id as if it were the user-chosen name.
    name: text(value.name ?? value.agent_name ?? value.agentName),
    status,
    statusLabel: statusRaw,
    // The control service exposes a single non-secret `error` string on both
    // list rows and the single-instance poll response.
    errorMessage: text(
      value.error_message ?? value.errorMessage ?? value.error,
    ),
  };
}

export function normalizeInstanceList(payload: unknown): CloudAgentRow[] {
  const value = objectOrNull(payload) ?? {};
  const list = Array.isArray(payload)
    ? payload
    : Array.isArray(value.instances)
      ? value.instances
      : Array.isArray(value.items)
        ? value.items
        : [];
  return list.map(normalizeRow).filter((row) => row.threadId);
}

/// Normalizes the single-instance poll payload (GET /api/instances/{id}).
/// Accepts either a flat row or one wrapped under `instance`.
export function normalizeInstance(payload: unknown): CloudAgentInstance {
  const outer = objectOrNull(payload) ?? {};
  const value = objectOrNull(outer.instance) ?? outer;
  const row = normalizeRow(value);
  return {
    threadId: row.threadId,
    status: row.status,
    errorMessage: row.errorMessage,
  };
}

export function isValidAgentName(name: string): boolean {
  const trimmed = name.trim();
  return trimmed.length >= 1 && trimmed.length <= 40;
}

export function botSetupStartFromPayload(payload: unknown): CloudAgentBotSetupStart {
  const value = objectOrNull(payload) ?? {};
  return {
    setupId: text(value.setupId ?? value.setup_id),
    url: text(value.url),
  };
}

export function botSetupPollFromPayload(payload: unknown): CloudAgentBotSetupPoll {
  const value = objectOrNull(payload) ?? {};
  const rawState = text(value.state).toLowerCase();
  const state: CloudAgentBotSetupPollState =
    rawState === "pending" || rawState === "ready" || rawState === "expired"
      ? rawState
      : "failed";
  const warnings = Array.isArray(value.warnings)
    ? value.warnings.filter((item): item is string => typeof item === "string")
    : [];
  return {
    state,
    appId: text(value.appId ?? value.app_id),
    warnings,
    message: text(value.message),
  };
}

export type CloudAgentTreeNode = {
  row: CloudAgentRow;
  depth: number;
  children: CloudAgentTreeNode[];
};

/// Groups cloud rows by their optional parent instance. Rows without a
/// resolvable parent (the common case: the control service exposes no
/// hierarchy) stay at the top level, so the sidebar falls back to a flat list
/// under its single `/` root row.
export function buildCloudAgentTree(rows: readonly CloudAgentRow[]): CloudAgentTreeNode[] {
  const rowById = new Map(rows.map((row) => [row.threadId, row]));
  const childrenByParent = new Map<string, CloudAgentRow[]>();
  const roots: CloudAgentRow[] = [];
  for (const row of rows) {
    const parentId = row.parentThreadId ?? null;
    if (parentId && parentId !== row.threadId && rowById.has(parentId)) {
      const children = childrenByParent.get(parentId) ?? [];
      children.push(row);
      childrenByParent.set(parentId, children);
    } else {
      roots.push(row);
    }
  }
  const build = (row: CloudAgentRow, depth: number, visited: Set<string>): CloudAgentTreeNode => {
    visited.add(row.threadId);
    const children = (childrenByParent.get(row.threadId) ?? [])
      .filter((child) => !visited.has(child.threadId))
      .map((child) => build(child, depth + 1, visited));
    return { row, depth, children };
  };
  return roots.map((row) => build(row, 0, new Set()));
}
