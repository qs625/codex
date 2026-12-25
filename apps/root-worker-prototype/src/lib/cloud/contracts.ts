// Shared, implementation-free contract for cloud access (T69-32).
//
// Pure TypeScript: no Node / Electron / DOM imports. The Electron main process
// (`window.codexDesktop` IPC) and the browser web bridge both implement the
// cloud surface described here, and the renderer only ever depends on these
// types. Nothing in this file performs I/O or changes behavior; it is the
// single place where the cloud abstraction boundary is written down.
//
// Design: `.morpheus/design/cloud-architecture/cloud-architecture.md` §4.

import type {
  ProjectTaskCreateResult,
  ProjectTaskSnapshotResult,
} from "../../types";

// --------------------------------------------------------------- agent rows

export type CloudAgentStatus =
  | "pending"
  | "running"
  | "stopped"
  | "failed"
  | "unknown";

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
  /** Center-side server hosting this instance (multi-server rollout, T69-32).
   *  Absent while the center runs a single server. */
  serverId?: string;
  /** Human-readable server label; presentation / diagnostics only. */
  serverLabel?: string;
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
  /** Center-side server the instance was scheduled onto (multi-server). */
  serverId?: string;
  /** Raw control-service status right after the create call. */
  status?: string;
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

export type CloudAgentStopResult = {
  threadId: string;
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
  /// Explicit target server; omitted = center picks one (multi-server).
  serverId?: string;
};

/// One TRAE builtin model offered by the control service's model proxy.
export type CloudAgentBuiltinModel = {
  id: string;
  displayName: string;
  contextWindow: number | null;
  maxContextWindow: number | null;
};

/// The renderer-facing instance catalog API (existing `CloudAgentApi`).
/// Results are wrapped in `CloudAgentResult` so an unreachable bridge or a
/// typed control-plane failure is a value, never an exception.
export type CloudAgentApi = {
  listInstances: () => Promise<CloudAgentResult<CloudAgentRow[]>>;
  /// Registered agent hosts (GET /api/servers). A single-server deployment
  /// answers one synthesized `default` row; a failed request degrades to that
  /// same fallback so callers never see an empty host list.
  listServers: () => Promise<CloudAgentResult<CloudServer[]>>;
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

/// Cloud IPC surface exposed on `window.codexDesktop` (Electron preload) and
/// implemented by the web bridge. Optional methods keep older capsules and the
/// browser bridge (which lacks a few local-only entries) type-compatible.
export type CloudAgentIpcBridge = {
  listCloudAgentInstances?: () => Promise<unknown>;
  listCloudAgentServers?: () => Promise<unknown>;
  listCloudAgentBuiltinModels?: () => Promise<unknown>;
  spawnCloudAgentInstance?: (input: CloudAgentSpawnInput) => Promise<unknown>;
  getCloudAgentInstance?: (threadId: string) => Promise<unknown>;
  startCloudAgentBotSetup?: (name: string) => Promise<unknown>;
  pollCloudAgentBotSetup?: (setupId: string) => Promise<unknown>;
  deleteCloudAgentInstance?: (threadId: string) => Promise<unknown>;
  resumeCloudAgentInstance?: (threadId: string) => Promise<unknown>;
};

// ------------------------------------------------------------------ servers

export type CloudServerStatus = "online" | "offline" | "draining";

/// One agent host (machine) registered with the center service.
export type CloudServer = {
  serverId: string;
  endpoint: string;
  region?: string | null;
  capacity?: number | null;
  capabilities?: string[];
  status: CloudServerStatus;
};

// -------------------------------------------------------------------- auth

export type CloudAuthStatus = {
  loggedIn: boolean;
  username: string | null;
};

export type CloudLoginOutcome =
  | { ok: true; username: string | null; message?: string }
  | { ok: false; message: string; code?: string };

export interface CloudAuth {
  status(): Promise<CloudAuthStatus>;
  login(): Promise<CloudLoginOutcome>;
  logout(): Promise<{ ok: boolean }>;
}

// ---------------------------------------------------------------- catalog

export interface CloudInstanceCatalog {
  listServers(): Promise<CloudServer[]>;
  /// Every instance visible to the signed-in owner; each row carries serverId.
  listInstances(): Promise<CloudAgentRow[]>;
  getInstance(threadId: string): Promise<CloudAgentInstance>;
  createInstance(input: CloudAgentSpawnInput): Promise<CloudAgentCreateResult>;
  deleteInstance(threadId: string): Promise<CloudAgentDeleteResult>;
  resumeInstance(threadId: string): Promise<CloudAgentResumeResult>;
  stopInstance(threadId: string): Promise<CloudAgentStopResult>;
  botSetupStart(name: string): Promise<CloudAgentBotSetupStart>;
  botSetupPoll(setupId: string): Promise<CloudAgentBotSetupPoll>;
  listBuiltinModels(): Promise<CloudAgentBuiltinModel[]>;
}

// ------------------------------------------------------------- connections

export type CloudThreadConnectOutcome = {
  ok: boolean;
  code?: string;
};

export type CloudThreadConnectResult = {
  ok: boolean;
  threadId?: string;
  connected?: boolean;
  reused?: boolean;
  code?: string;
  message?: string;
};

export type CloudThreadDisconnectResult = {
  ok: boolean;
  threadId: string;
  disconnected: boolean;
};

export type CloudThreadConnectionEvent = {
  threadId: string;
  connected: boolean;
  reason?: string | null;
};

export type CloudConnectionInfo = {
  threadId?: string;
  connected?: boolean;
  identity?: unknown;
  expiresAt?: unknown;
};

export type CloudConnectionStatus = {
  threadIds?: string[];
  connections?: CloudConnectionInfo[];
};

/// Result of `window.codexDesktop.cloudStatus()`: the connection snapshot plus
/// the optional sign-in facts the desktop bridge also reports.
export type CloudBridgeStatus = CloudConnectionStatus & {
  loggedIn?: boolean;
  username?: string | null;
};

/// Per-thread connection IPC surface (desktop preload and web bridge).
export type CloudThreadBridge = {
  cloudStatus?: () => Promise<CloudBridgeStatus>;
  connectCloudThread?: (threadId: string) => Promise<CloudThreadConnectResult>;
  disconnectCloudThread?: (threadId: string) => Promise<CloudThreadDisconnectResult>;
};

export interface CloudConnectionProvider {
  connect(threadId: string): Promise<CloudThreadConnectOutcome>;
  disconnect(threadId: string): Promise<void>;
  status(): Promise<CloudConnectionStatus>;
  onEvent(cb: (event: CloudThreadConnectionEvent) => void): () => void;
}

// ----------------------------------------------------------------- threads

/// Per-thread app-server JSON-RPC. Implemented today by `threadTransport`
/// (desktop) and `webCloudThreadClient` (web). Both name the server-request
/// answer `respondToServerRequest`; the preload IPC channel that forwards to
/// it is `respondServerRequest`.
export interface CloudThreadRpc {
  request(threadId: string, method: string, params?: unknown): Promise<unknown>;
  respondToServerRequest(requestId: string | number, result: unknown): Promise<unknown>;
  rejectServerRequest(
    requestId: string | number,
    message: string,
    code?: number,
  ): Promise<unknown>;
}

/// Routing surface of the desktop `threadTransport` router, which additionally
/// remembers which thread ids belong to a cloud app-server (with their server
/// ownership once the center reports it — the `serverId` parameter is added in
/// the multi-server step, so the contract stays source-compatible with today's
/// `.cjs` router).
export interface CloudThreadTransportRouter extends CloudThreadRpc {
  isRemoteThread(threadId: string): boolean;
  isKnownRemoteThread(threadId: string): boolean;
  rememberRemoteThread(threadId: string): void;
}

// ---------------------------------------------------------------- terminal

export type CloudTerminalTransportKind = "local" | "remote";

export interface CloudTerminalTransport {
  kind: CloudTerminalTransportKind;
  threadId?: string | null;
  request(method: string, params?: unknown): Promise<unknown>;
}

export interface CloudTerminal {
  transportFor(threadId: string | null): CloudTerminalTransport;
}

// ------------------------------------------------------------ project tasks

export type CloudProjectTaskSnapshot = ProjectTaskSnapshotResult;
export type CloudProjectTaskCreateResult = ProjectTaskCreateResult;

export type CloudProjectTaskScope = {
  threadId?: string;
  projectPath?: string;
  cwd?: string;
};

export type CloudProjectTaskCreateInput = CloudProjectTaskScope & {
  title: string;
  description?: string;
  idempotencyKey: string;
  agentPath?: string | null;
};

export type CloudProjectTaskChangeEvent = {
  projectPath: string;
  version: number;
};

export interface CloudProjectTaskStore {
  snapshot(input: CloudProjectTaskScope): Promise<CloudProjectTaskSnapshot>;
  create(input: CloudProjectTaskCreateInput): Promise<CloudProjectTaskCreateResult>;
  subscribeChanged(cb: (event: CloudProjectTaskChangeEvent) => void): () => void;
}

// ---------------------------------------------------------------- schedules

export type CloudScheduleSpec = {
  kind: string;
  [key: string]: unknown;
};

export type CloudScheduleSubscribeInput = {
  schedule: CloudScheduleSpec;
  label?: string;
  message?: string;
};

export type CloudScheduleSubscribeResult = {
  subscription_id: string;
  schedule?: CloudScheduleSpec;
  schedule_summary?: string;
  label?: string | null;
  next_fire_at?: string | null;
};

export type CloudScheduleListEntry = {
  subscription_id: string;
  schedule: CloudScheduleSpec;
  schedule_summary: string;
  label: string | null;
  next_fire_at: string | null;
  pending_delivery: boolean;
};

export type CloudScheduleListResult = {
  schedules: CloudScheduleListEntry[];
};

export type CloudScheduleUnsubscribeResult = {
  unsubscribed: boolean;
  subscriptionId: string;
};

export interface CloudScheduleStore {
  subscribe(input: CloudScheduleSubscribeInput): Promise<CloudScheduleSubscribeResult>;
  list(): Promise<CloudScheduleListResult>;
  unsubscribe(subscriptionId: string): Promise<CloudScheduleUnsubscribeResult>;
}

// ---------------------------------------------------------------- provider

/// Everything the renderer needs from a cloud deployment. Electron main and
/// the web bridge each supply one implementation; replacing how the cloud is
/// reached (single center today, many agent hosts later) means replacing this
/// object, not the renderer.
export interface CloudProvider {
  auth: CloudAuth;
  catalog: CloudInstanceCatalog;
  connections: CloudConnectionProvider;
  threads: CloudThreadRpc;
  /// Optional: defaults to routing terminal RPC through `threads`.
  terminal?: CloudTerminal;
  projectTasks: CloudProjectTaskStore;
  schedules: CloudScheduleStore;
}
