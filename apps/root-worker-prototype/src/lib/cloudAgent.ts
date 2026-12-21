// Typed projection for the cloud agent console.
//
// The control service owns status, identity and every relative-time label.
// This module only normalizes payloads and formats the creation timestamp
// (presentation only). It never derives expiry or status from the local clock.

import { objectOrNull, stringOrNull, text } from "./shared";

type CloudAgentStatus = "pending" | "running" | "stopped" | "failed" | "unknown";
type CloudAgentIdentity = "bot" | "bot+user" | "unknown";
export type CloudAgentFilter = "all" | "running" | "needs_auth" | "stopped";
type CloudAgentTone = "ok" | "attention" | "stopped" | "failed" | "unknown";

export type CloudAgentRow = {
  threadId: string;
  /** Control-service placeholder id while a spawn is pending; maps the
   *  creation-time id to the row once it is promoted to the real thread id. */
  spawnId?: string;
  /** Optional client-visible parent instance id; absent means a root row. */
  parentThreadId?: string | null;
  sandboxSessionId: string;
  name: string;
  botName: string;
  appId: string;
  profileName: string;
  identity: CloudAgentIdentity;
  status: CloudAgentStatus;
  statusLabel: string;
  userExpiryLabel: string;
  /** Typed expiry flag: prefer the backend's `user_expired`, else its label. */
  userExpired: boolean;
  createdAt: string;
  feishuUrl: string | null;
  errorCode: string;
  errorMessage: string;
  messageDelivery: "delivered" | "undelivered" | "unknown";
};

export type CloudAgentProfile = {
  name: string;
  appId: string;
  botReady: boolean;
  userReady: boolean;
  userExpiryLabel: string;
};

export type CloudAgentDeviceAuth = {
  state: "idle" | "waiting" | "expired" | "authorized";
  verificationUrl: string;
  userCode: string;
  qrDataUrl: string | null;
  expiresInSec: number;
  userName: string | null;
  expiryLabel: string | null;
};

export type CloudAgentFailure = {
  ok: false;
  code: string;
  message: string;
  missing?: string[];
  tool?: string;
  available?: string[];
  /** Set when the instance was already created but a later stage failed. */
  threadId?: string;
  stage?: "bind" | "send" | string;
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
  profileName: string;
  warnings: string[];
  message: string;
  code: string;
};

export type CloudAgentCreateResult = {
  threadId: string;
  /** "pending" when the control service accepted the spawn asynchronously. */
  status?: string;
};

export type CloudAgentInstance = {
  threadId: string;
  spawnId: string;
  status: CloudAgentStatus;
  statusLabel: string;
  error: string;
  name: string;
  description: string;
  sandboxSessionId: string;
  endpointUrl: string;
  createdAt: string;
};

export type CloudAgentDeleteResult = {
  threadId: string;
  /** True when an instance row existed and was removed; false is idempotent. */
  deleted: boolean;
};

export type CloudAgentResumeResult = {
  threadId: string;
  /** Control-service status after the resume (running / stopped). */
  status: string;
  /** True when the sandbox was rebuilt (false when already running). */
  resumed: boolean;
};

export type CloudAgentSpawnInput = {
  name: string;
  description: string;
  profileName?: string;
  appId?: string;
  appSecret?: string;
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
  listProfiles: () => Promise<CloudAgentResult<CloudAgentProfile[]>>;
  /// TRAE builtin model catalog (GET /api/model-proxy/v1/models).
  listBuiltinModels: () => Promise<CloudAgentResult<CloudAgentBuiltinModel[]>>;
  spawnInstance: (input: CloudAgentSpawnInput) => Promise<CloudAgentResult<CloudAgentCreateResult>>;
  /// Reads one instance row (GET /api/instances/{id}); used to poll a pending
  /// spawn until it leaves pending.
  getInstance: (threadId: string) => Promise<CloudAgentResult<CloudAgentInstance>>;
  startBotSetup: (name: string) => Promise<CloudAgentResult<CloudAgentBotSetupStart>>;
  pollBotSetup: (setupId: string) => Promise<CloudAgentResult<CloudAgentBotSetupPoll>>;
  /// Legacy control-service helpers kept for the bridge type. The desktop
  /// conversation flow uses the shared thread transport instead.
  sendInput: (threadId: string, text: string) => Promise<CloudAgentResult<null>>;
  readConversation: (threadId: string) => Promise<CloudAgentResult<unknown>>;
  /// Deletes one cloud instance via the control service (owner-checked).
  deleteInstance: (threadId: string) => Promise<CloudAgentResult<CloudAgentDeleteResult>>;
  /// Explicitly rebuilds the sandbox of an existing (stopped) cloud thread.
  resumeInstance: (threadId: string) => Promise<CloudAgentResult<CloudAgentResumeResult>>;
  beginUserAuth: (profileName: string) => Promise<CloudAgentResult<CloudAgentDeviceAuth>>;
  pollUserAuth: (profileName: string) => Promise<CloudAgentResult<CloudAgentDeviceAuth>>;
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

function normalizeIdentity(raw: unknown): CloudAgentIdentity {
  const value = text(raw).toLowerCase();
  if (value === "bot") {
    return "bot";
  }
  if (value === "bot+user" || value === "bot_user" || value === "user") {
    return "bot+user";
  }
  return "unknown";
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
    sandboxSessionId: text(value.sandbox_session_id ?? value.sandboxSessionId),
    // The control service does not persist an agent name yet; never present the
    // thread id as if it were the user-chosen name.
    name: text(value.name ?? value.agent_name ?? value.agentName),
    botName: text(value.bot_name ?? value.botName),
    appId: text(value.app_id ?? value.appId),
    profileName: text(value.profile_name ?? value.profileName),
    identity: normalizeIdentity(value.identity),
    status,
    statusLabel: statusRaw,
    userExpiryLabel: text(value.user_expiry_label ?? value.userExpiryLabel),
    userExpired:
      value.user_expired === true ||
      value.userExpired === true ||
      text(value.user_expiry_label ?? value.userExpiryLabel) === "已过期",
    createdAt: text(value.created_at ?? value.createdAt),
    feishuUrl: stringOrNull(value.feishu_url ?? value.feishuUrl),
    errorCode: text(value.error_code ?? value.errorCode ?? value.code),
    // The control service exposes a single non-secret `error` string on both
    // list rows and the single-instance poll response.
    errorMessage: text(
      value.error_message ?? value.errorMessage ?? value.error,
    ),
    messageDelivery:
      value.message_delivery === "delivered" || value.messageDelivery === "delivered"
        ? "delivered"
        : value.message_delivery === "undelivered" ||
            value.messageDelivery === "undelivered"
          ? "undelivered"
          : "unknown",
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

export function normalizeProfileList(payload: unknown): CloudAgentProfile[] {
  const value = objectOrNull(payload) ?? {};
  const list = Array.isArray(payload)
    ? payload
    : Array.isArray(value.profiles)
      ? value.profiles
      : [];
  return list
    .map((entry) => {
      const profile = objectOrNull(entry) ?? {};
      return {
        name: text(profile.name ?? profile.profileName),
        appId: text(profile.appId ?? profile.app_id),
        botReady: profile.bot_ready === true || profile.botReady === true,
        userReady: profile.user_ready === true || profile.userReady === true,
        userExpiryLabel: text(profile.user_expiry_label ?? profile.userExpiryLabel),
      };
    })
    .filter((profile) => profile.name);
}

export function cloudAgentTone(row: CloudAgentRow): CloudAgentTone {
  if (row.status === "pending") {
    return "unknown";
  }
  if (row.status === "stopped") {
    return "stopped";
  }
  if (row.status === "failed") {
    return "failed";
  }
  if (row.status === "unknown") {
    return "unknown";
  }
  // Only an expiry-flavoured label means "needs attention"; a normal
  // authorization label must not turn the row amber.
  if (row.identity === "bot+user" && row.userExpiryLabel && /过期|expire/i.test(row.userExpiryLabel)) {
    return "attention";
  }
  return "ok";
}

/// Status dots (sidebar and row-leading) stay muted for failures: the design
/// reserves the hard red for the list status label and the detail alert.
export function cloudAgentDotTone(row: CloudAgentRow): CloudAgentTone {
  const tone = cloudAgentTone(row);
  return tone === "failed" ? "stopped" : tone;
}

function isUserExpired(row: CloudAgentRow): boolean {
  return row.identity === "bot+user" && row.userExpired;
}

export function filterCloudAgents(
  rows: readonly CloudAgentRow[],
  filter: CloudAgentFilter,
  query = "",
): CloudAgentRow[] {
  const needle = query.trim().toLowerCase();
  return rows.filter((row) => {
    if (filter === "running" && row.status !== "running") {
      return false;
    }
    if (filter === "stopped" && row.status !== "stopped") {
      return false;
    }
    if (filter === "needs_auth" && !isUserExpired(row)) {
      return false;
    }
    if (!needle) {
      return true;
    }
    return [row.name, row.botName, row.threadId, row.appId, row.profileName]
      .join("\n")
      .toLowerCase()
      .includes(needle);
  });
}

export function cloudAgentCounts(rows: readonly CloudAgentRow[]) {
  return {
    all: rows.length,
    running: rows.filter((row) => row.status === "running").length,
    pending: rows.filter((row) => row.status === "pending").length,
    needsAuth: rows.filter(isUserExpired).length,
    stopped: rows.filter((row) => row.status === "stopped").length,
  };
}

/// Normalizes the single-instance poll payload (GET /api/instances/{id}).
/// Accepts either a flat row or one wrapped under `instance`.
export function normalizeInstance(payload: unknown): CloudAgentInstance {
  const outer = objectOrNull(payload) ?? {};
  const value = objectOrNull(outer.instance) ?? outer;
  const row = normalizeRow(value);
  return {
    threadId: row.threadId,
    spawnId: row.spawnId ?? "",
    status: row.status,
    statusLabel: row.statusLabel,
    error: row.errorMessage,
    name: row.name,
    description: text(value.description),
    sandboxSessionId: row.sandboxSessionId,
    endpointUrl: text(value.endpoint_url ?? value.endpointUrl),
    createdAt: row.createdAt,
  };
}

export function tail(value: string, length = 4): string {
  const trimmed = value.trim();
  if (!trimmed) {
    return "";
  }
  return trimmed.length <= length ? trimmed : trimmed.slice(-length);
}

export function shortThreadId(threadId: string): string {
  return tail(threadId, 4);
}

export function shortSessionId(sessionId: string): string {
  return tail(sessionId, 5);
}

/// Creation time is presentation only; never used to infer status or expiry.
export function formatCreatedAt(value: string, locale: string): string {
  const trimmed = value.trim();
  if (!trimmed) {
    return "";
  }
  const millis = /^\d+(\.\d+)?Z?$/.test(trimmed)
    ? Number(trimmed.replace(/Z$/, "")) * 1000
    : Date.parse(trimmed);
  if (!Number.isFinite(millis)) {
    return "";
  }
  try {
    return new Intl.DateTimeFormat(locale, {
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
    }).format(new Date(millis));
  } catch {
    return "";
  }
}

export function formatCountdown(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  return `${Math.floor(safe / 60)}:${String(safe % 60).padStart(2, "0")}`;
}

export function isValidAgentName(name: string): boolean {
  const trimmed = name.trim();
  return trimmed.length >= 1 && trimmed.length <= 40;
}

export function deviceAuthFromPayload(payload: unknown): CloudAgentDeviceAuth {
  const value = objectOrNull(payload) ?? {};
  const state = text(value.state);
  const expires = Number(value.expires_in_sec ?? value.expiresInSec);
  return {
    state:
      state === "waiting" || state === "expired" || state === "authorized"
        ? state
        : "idle",
    verificationUrl: text(value.verification_url ?? value.verificationUrl),
    userCode: text(value.user_code ?? value.userCode),
    qrDataUrl: stringOrNull(value.qr_data_url ?? value.qrDataUrl),
    expiresInSec: Number.isFinite(expires) ? Math.max(0, expires) : 0,
    userName: stringOrNull(value.user_name ?? value.userName),
    expiryLabel: stringOrNull(value.expiry_label ?? value.expiryLabel),
  };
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
    profileName: text(value.profileName ?? value.profile_name),
    warnings,
    message: text(value.message),
    code: text(value.code),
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
