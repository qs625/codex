// Typed projection for cloud agents (sidebar, create wizard and status bar).
//
// The control service owns status, identity and every relative-time label.
// This module only normalizes payloads and formats the creation timestamp
// (presentation only). It never derives expiry or status from the local clock.

import { objectOrNull, stringOrNull, text } from "./shared";

import type {
  CloudAgentBotSetupPoll,
  CloudAgentBotSetupPollState,
  CloudAgentBotSetupStart,
  CloudAgentInstance,
  CloudAgentRow,
  CloudAgentStatus,
} from "./cloud/contracts";

// The cloud agent types live in the shared contract module (T69-32); this
// module keeps re-exporting them so existing callers are unchanged.
export type {
  CloudAgentApi,
  CloudAgentBotSetupPoll,
  CloudAgentBotSetupPollState,
  CloudAgentBotSetupStart,
  CloudAgentBuiltinModel,
  CloudAgentCreateResult,
  CloudAgentDeleteResult,
  CloudAgentFailure,
  CloudAgentInstance,
  CloudAgentResult,
  CloudAgentResumeResult,
  CloudAgentRow,
  CloudAgentSpawnInput,
  CloudAgentStatus,
} from "./cloud/contracts";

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
  // Multi-server center rows carry their host (T69-32); single-server rows
  // omit the fields, so the normalized row stays byte-identical to before.
  const serverId = stringOrNull(value.server_id ?? value.serverId);
  const serverLabel = stringOrNull(value.server_label ?? value.serverLabel);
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
    ...(serverId ? { serverId } : {}),
    ...(serverLabel ? { serverLabel } : {}),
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
