// Client-side connection state for cloud threads.
//
// The desktop main process owns the session cookie, connect tickets and the
// per-thread WebSocket. The renderer only ever sees typed facts: whether the
// user is signed in, whether one cloud thread is connected, and a small typed
// reason when it is not. This module keeps that projection pure and testable
// so the app shell can derive "connected / connecting / disconnected / stopped"
// without inventing history or secrets.

import type { CloudAgentRow } from "./cloudAgent";
import { text } from "./shared";

export type CloudThreadConnectionStatus =
  | "unconnected"
  | "connecting"
  | "connected"
  | "disconnected"
  | "failed";

export type CloudThreadConnectionState = {
  status: CloudThreadConnectionStatus;
  reason: string | null;
  /** Set while the main process accepted the connection attempt. */
  connectedAt?: number;
};

export type CloudThreadConnectionMap = Record<string, CloudThreadConnectionState>;

export type CloudThreadRowState = {
  /** True while the control service is still provisioning the sandbox. */
  creating: boolean;
  /** True when the instance is stopped or failed: read-only history only. */
  readOnly: boolean;
  connection: CloudThreadConnectionState;
  /** True when the composer may accept input. */
  canSend: boolean;
  /** True when there is a retryable connection failure. */
  canRetry: boolean;
};

export type CloudThreadConnectionEvent = {
  threadId: string;
  connected: boolean;
  reason?: string | null;
};

/// True while the control service is still provisioning the sandbox: the
/// row's id is a placeholder that has no app-server to connect to yet.
export function isCloudRowPending(
  row: CloudAgentRow | null | undefined,
): boolean {
  return row?.status === "pending";
}

/// True when a cloud row has no usable sandbox to connect to or hydrate from:
/// still provisioning, stopped, or failed. Kept in one place so connection,
/// sign-in, and hydration paths cannot drift apart.
export function isCloudThreadInactive(
  row: CloudAgentRow | null | undefined,
): boolean {
  return (
    row?.status === "stopped" ||
    row?.status === "failed" ||
    isCloudRowPending(row)
  );
}

const IDLE_CLOUD_THREAD_CONNECTION: CloudThreadConnectionState = {
  status: "unconnected",
  reason: null,
};

/// Maps a connection failure code to a catalog key in the `cloudAgent`
/// namespace. Unknown codes fall back to the generic connection failure copy;
/// the raw message is never shown because it may carry transport details.
export type CloudConnectionReasonKey =
  | "connectionReasonUnreachable"
  | "connectionReasonTimeout"
  | "connectionReasonLoginRequired"
  | "connectionReasonNotConfigured"
  | "connectionReasonUnsupported"
  | "connectionReasonClosed"
  | "connectionReasonInstanceStopped"
  | "connectionReasonGeneric";

export function cloudConnectionReasonKey(code: unknown): CloudConnectionReasonKey {
  const value = text(code);
  switch (value) {
    case "unreachable":
      return "connectionReasonUnreachable";
    case "timeout":
    case "connect_timeout":
    case "initialize_timeout":
      return "connectionReasonTimeout";
    case "login_required":
    case "unauthorized":
      return "connectionReasonLoginRequired";
    case "not_configured":
      return "connectionReasonNotConfigured";
    case "websocket_unavailable":
      return "connectionReasonUnsupported";
    case "connection_closed":
    case "disconnected":
      return "connectionReasonClosed";
    case "instance_not_running":
    case "not_running":
      return "connectionReasonInstanceStopped";
    default:
      return "connectionReasonGeneric";
  }
}

export function initialCloudThreadConnection(): CloudThreadConnectionState {
  return { status: "unconnected", reason: null };
}

/// Marks a connect attempt as in flight. Reconnecting from a disconnected or
/// failed state is the only transition into "connecting".
export function beginCloudThreadConnection(
  previous: CloudThreadConnectionState | undefined,
): CloudThreadConnectionState {
  if (previous?.status === "connected") {
    return previous;
  }
  return { status: "connecting", reason: null };
}

/// Applies a successful connectCloudThread result. Reuses the previous
/// connected timestamp when the main process reused an existing connection.
export function applyCloudThreadConnected(
  previous: CloudThreadConnectionState | undefined,
  now = Date.now(),
): CloudThreadConnectionState {
  if (previous?.status === "connected") {
    return { ...previous, reason: null };
  }
  return { status: "connected", reason: null, connectedAt: now };
}

/// Applies a failed connectCloudThread result. A failure never fabricates
/// history; the reason is a stable code, never a secret-bearing message.
export function applyCloudThreadConnectFailure(
  code: unknown,
): CloudThreadConnectionState {
  const reason = text(code) || "connect_failed";
  return { status: "failed", reason };
}

/// Applies the `cloud/threadConnection/changed` notification. A disconnect
/// keeps whatever history is already loaded; it never clears the thread.
export function applyCloudThreadConnectionEvent(
  previous: CloudThreadConnectionState | undefined,
  event: CloudThreadConnectionEvent,
): CloudThreadConnectionState {
  if (event.connected) {
    return applyCloudThreadConnected(previous);
  }
  // An explicit disconnect reason from the main process (e.g. "disconnected")
  // is a normal close; any other reason is a connection loss that can retry.
  const reason = text(event.reason);
  if (previous?.status === "unconnected" && !reason) {
    return previous;
  }
  return {
    status: "disconnected",
    reason: reason || "connection_closed",
  };
}

export function cloudThreadConnectionStateEqual(
  left: CloudThreadConnectionState | undefined,
  right: CloudThreadConnectionState | undefined,
): boolean {
  return Boolean(
    left &&
      right &&
      left.status === right.status &&
      left.reason === right.reason &&
      left.connectedAt === right.connectedAt,
  );
}

export function setCloudThreadConnection(
  current: CloudThreadConnectionMap,
  threadId: string,
  next: CloudThreadConnectionState,
): CloudThreadConnectionMap {
  const id = text(threadId);
  if (!id) {
    return current;
  }
  const previous = current[id];
  if (cloudThreadConnectionStateEqual(previous, next)) {
    return current;
  }
  return { ...current, [id]: next };
}

export function clearCloudThreadConnections(
  current: CloudThreadConnectionMap,
  threadIds?: readonly string[],
): CloudThreadConnectionMap {
  if (!threadIds) {
    return Object.keys(current).length === 0 ? current : {};
  }
  let changed = false;
  const next = { ...current };
  for (const threadId of threadIds) {
    if (threadId in next) {
      delete next[threadId];
      changed = true;
    }
  }
  return changed ? next : current;
}

/// Merges the main process's `cloudStatus().connections` snapshot into the
/// local map. Connected entries win; entries the main process no longer
/// reports stay as-is so a disconnect notification is not overwritten.
export function mergeCloudThreadConnections(
  current: CloudThreadConnectionMap,
  connections: ReadonlyArray<{ threadId?: string; connected?: boolean }>,
): CloudThreadConnectionMap {
  let next = current;
  for (const connection of connections) {
    const threadId = text(connection?.threadId);
    if (!threadId) {
      continue;
    }
    if (connection.connected) {
      next = setCloudThreadConnection(
        next,
        threadId,
        applyCloudThreadConnected(next[threadId]),
      );
    } else if (!next[threadId]) {
      next = setCloudThreadConnection(next, threadId, {
        status: "disconnected",
        reason: "connection_closed",
      });
    }
  }
  return next;
}

/// Derives the view state for one cloud thread from its instance row and the
/// connection map. Read-only instance states take precedence over connection
/// state: a stopped/failed instance cannot accept new turns even if a socket
/// happens to be open.
export function resolveCloudThreadRowState({
  row,
  connection,
  loggedIn,
}: {
  row: CloudAgentRow | null;
  connection?: CloudThreadConnectionState;
  loggedIn: boolean;
}): CloudThreadRowState {
  const current = connection ?? IDLE_CLOUD_THREAD_CONNECTION;
  const readOnlyReason =
    row?.status === "stopped"
      ? "stopped"
      : row?.status === "failed"
        ? "failed"
        : null;
  const readOnly = readOnlyReason !== null;
  const creating = isCloudRowPending(row);
  const connected = !readOnly && !creating && current.status === "connected";
  const canSend = connected && loggedIn;
  const canRetry =
    !readOnly &&
    !creating &&
    loggedIn &&
    (current.status === "disconnected" ||
      current.status === "failed" ||
      current.status === "unconnected");
  return {
    creating,
    readOnly,
    connection: current,
    canSend,
    canRetry,
  };
}

/// Cloud thread ids that must be kept out of the local sidebar tree. Built from
/// both the instance list and any thread the main process already connected so
/// a connected cloud thread never leaks into the local tree before the list
/// refresh lands.
export function cloudThreadIdSet(
  rows: readonly CloudAgentRow[],
  connectedThreadIds: readonly string[] = [],
): Set<string> {
  const ids = new Set<string>();
  for (const row of rows) {
    const id = text(row.threadId);
    if (id) {
      ids.add(id);
    }
  }
  for (const id of connectedThreadIds) {
    const trimmedId = text(id);
    if (trimmedId) {
      ids.add(trimmedId);
    }
  }
  return ids;
}

/// Which app-server the composer's model picker should read its catalog from:
/// - no selected thread → `undefined` (local default, unchanged behavior);
/// - a local thread → its own thread id (routes to the local app-server);
/// - a cloud thread → its thread id only while the remote connection is up,
///   otherwise `null` (clear the picker instead of showing local models).
///
/// Delegates the cloud "is this connection usable" decision to
/// `resolveCloudThreadRowState` so a stopped/failed/pending instance never
/// reads a catalog even if a socket happens to be open.
export function resolveComposerModelCatalogThreadId({
  selectedThreadId,
  isCloudThread,
  row = null,
  connection,
}: {
  selectedThreadId: string | null;
  isCloudThread: boolean;
  row?: CloudAgentRow | null;
  connection?: CloudThreadConnectionState;
}): string | null | undefined {
  if (!selectedThreadId) {
    return undefined;
  }
  if (!isCloudThread) {
    return selectedThreadId;
  }
  const state = resolveCloudThreadRowState({
    row,
    connection,
    loggedIn: true,
  });
  const usable =
    !state.readOnly && !state.creating && state.connection.status === "connected";
  return usable ? selectedThreadId : null;
}

/// Removes cloud threads from the array the local sidebar is built from. The
/// threads array itself still keeps them so the shared conversation panel can
/// render them.
export function excludeCloudThreads<T extends { id: string }>(
  threads: readonly T[],
  cloudThreadIds: ReadonlySet<string>,
): T[] {
  if (cloudThreadIds.size === 0) {
    return threads as T[];
  }
  return threads.filter((thread) => !cloudThreadIds.has(thread.id));
}

/// Returns the display name for a cloud thread's conversation tab: the
/// instance row name wins over whatever the sandbox thread happens to carry.
export function cloudThreadDisplayName(
  row: { name?: string | null } | null | undefined,
  fallback: string | null | undefined,
): string | null {
  const name = text(row?.name);
  if (name) {
    return name;
  }
  const next = text(fallback);
  return next || null;
}
