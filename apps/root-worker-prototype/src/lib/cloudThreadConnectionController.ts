// Controller for cloud thread connections.
//
// Keeps the renderer's projection of main-process cloud connections (one
// WebSocket per cloud thread) in one place, independent of React, so the
// transitions — connect / connect failure / connection lost / logout — are
// unit-testable without an Electron bridge. The controller never auto-reconnects:
// a lost connection stays disconnected until the user explicitly retries.

import {
  applyCloudThreadConnectFailure,
  applyCloudThreadConnected,
  applyCloudThreadConnectionEvent,
  beginCloudThreadConnection,
  clearCloudThreadConnections,
  cloudThreadConnectionStateEqual,
  initialCloudThreadConnection,
  mergeCloudThreadConnections,
  setCloudThreadConnection,
  type CloudThreadConnectionEvent,
  type CloudThreadConnectionMap,
  type CloudThreadConnectionState,
} from "./cloudThreadConnection";

export type CloudThreadBridge = {
  cloudStatus?: () => Promise<{
    threadIds?: string[];
    connections?: Array<{ threadId?: string; connected?: boolean }>;
  }>;
  connectCloudThread?: (threadId: string) => Promise<{
    ok?: boolean;
    threadId?: string;
    connected?: boolean;
    reused?: boolean;
    code?: string;
    message?: string;
  }>;
  disconnectCloudThread?: (threadId: string) => Promise<{
    ok?: boolean;
    threadId?: string;
    disconnected?: boolean;
  }>;
};

export type CloudThreadConnectionSnapshot = {
  connections: CloudThreadConnectionMap;
  /** Thread ids the main process currently has a client for. */
  threadIds: string[];
};

export type CloudThreadConnectOutcome = {
  ok: boolean;
  code?: string;
};

/// Shared initial snapshot for the controller and its React binding so both
/// start from the same referentially stable empty state.
export const EMPTY_CLOUD_THREAD_CONNECTION_SNAPSHOT: CloudThreadConnectionSnapshot = {
  connections: {},
  threadIds: [],
};

export function createCloudThreadConnectionController(options: {
  bridge: CloudThreadBridge;
  now?: () => number;
  onChange?: (snapshot: CloudThreadConnectionSnapshot) => void;
}) {
  const { bridge } = options;
  const now = options.now ?? (() => Date.now());
  let snapshot: CloudThreadConnectionSnapshot =
    EMPTY_CLOUD_THREAD_CONNECTION_SNAPSHOT;
  let generation = 0;

  function publish(next: CloudThreadConnectionSnapshot) {
    if (
      next === snapshot ||
      (next.threadIds.join("\u0000") === snapshot.threadIds.join("\u0000") &&
        sameConnectionMap(next.connections, snapshot.connections))
    ) {
      return;
    }
    snapshot = next;
    options.onChange?.(snapshot);
  }

  function sameConnectionMap(
    left: CloudThreadConnectionMap,
    right: CloudThreadConnectionMap,
  ) {
    const leftKeys = Object.keys(left);
    const rightKeys = Object.keys(right);
    if (leftKeys.length !== rightKeys.length) {
      return false;
    }
    return leftKeys.every((key) =>
      cloudThreadConnectionStateEqual(left[key], right[key]),
    );
  }

  function setConnections(
    updater: (current: CloudThreadConnectionMap) => CloudThreadConnectionMap,
  ) {
    const connections = updater(snapshot.connections);
    if (connections !== snapshot.connections) {
      publish({ ...snapshot, connections });
    }
  }

  function setThreadIds(threadIds: string[]) {
    if (threadIds.join("\u0000") !== snapshot.threadIds.join("\u0000")) {
      publish({ ...snapshot, threadIds });
    }
  }

  async function refreshStatus() {
    const requestGeneration = generation;
    if (!bridge.cloudStatus) {
      return snapshot;
    }
    let status;
    try {
      status = await bridge.cloudStatus();
    } catch {
      return snapshot;
    }
    if (requestGeneration !== generation) {
      return snapshot;
    }
    const threadIds = Array.isArray(status?.threadIds)
      ? status.threadIds.filter((id): id is string => typeof id === "string" && id.length > 0)
      : [];
    const connections = Array.isArray(status?.connections) ? status.connections : [];
    publish({
      threadIds,
      connections: mergeCloudThreadConnections(snapshot.connections, connections),
    });
    return snapshot;
  }

  async function connect(threadId: string): Promise<CloudThreadConnectOutcome> {
    const id = threadId.trim();
    if (!id) {
      return { ok: false, code: "invalid_thread_id" };
    }
    // A logout (`disconnectAll`) bumps the generation; any connect that was in
    // flight when that happened must not write its result back into state.
    const requestGeneration = generation;
    const existing = snapshot.connections[id];
    if (existing?.status === "connecting" || existing?.status === "connected") {
      return { ok: true };
    }
    setConnections((current) =>
      setCloudThreadConnection(
        current,
        id,
        beginCloudThreadConnection(current[id]),
      ),
    );
    if (!bridge.connectCloudThread) {
      setConnections((current) =>
        setCloudThreadConnection(
          current,
          id,
          applyCloudThreadConnectFailure("unreachable"),
        ),
      );
      return { ok: false, code: "unreachable" };
    }
    let result;
    try {
      result = await bridge.connectCloudThread(id);
    } catch (error) {
      result = {
        ok: false,
        code: "connect_failed",
        message: error instanceof Error ? error.message : undefined,
      };
    }
    if (requestGeneration !== generation) {
      return { ok: false, code: "stale" };
    }
    if (result?.ok) {
      setConnections((current) =>
        setCloudThreadConnection(
          current,
          id,
          applyCloudThreadConnected(current[id], now()),
        ),
      );
      setThreadIds(
        snapshot.threadIds.includes(id)
          ? snapshot.threadIds
          : [...snapshot.threadIds, id],
      );
      return { ok: true };
    }
    const code = typeof result?.code === "string" && result.code ? result.code : "connect_failed";
    setConnections((current) =>
      setCloudThreadConnection(
        current,
        id,
        applyCloudThreadConnectFailure(code),
      ),
    );
    return {
      ok: false,
      code,
    };
  }

  async function disconnect(threadId: string) {
    const id = threadId.trim();
    if (!id) {
      return;
    }
    const requestGeneration = generation;
    if (bridge.disconnectCloudThread) {
      try {
        await bridge.disconnectCloudThread(id);
      } catch {
        // The local state is cleared either way.
      }
    }
    if (requestGeneration !== generation) {
      // A logout cleared everything while we were awaiting; do not touch state.
      return;
    }
    setConnections((current) => clearCloudThreadConnections(current, [id]));
    setThreadIds(snapshot.threadIds.filter((item) => item !== id));
  }

  /// Called after logout: disconnects every thread the main process still
  /// holds and clears all connection state. Never throws.
  async function disconnectAll() {
    generation += 1;
    let threadIds = snapshot.threadIds;
    if (bridge.cloudStatus) {
      try {
        const status = await bridge.cloudStatus();
        if (Array.isArray(status?.threadIds)) {
          threadIds = status.threadIds.filter(
            (id): id is string => typeof id === "string" && id.length > 0,
          );
        }
      } catch {
        // Fall back to the ids we already know about.
      }
    }
    const toDisconnect = new Set([...threadIds, ...Object.keys(snapshot.connections)]);
    for (const threadId of toDisconnect) {
      if (bridge.disconnectCloudThread) {
        try {
          await bridge.disconnectCloudThread(threadId);
        } catch {
          // Best effort: the session is gone, so a stale socket is dead anyway.
        }
      }
    }
    publish({
      threadIds: [],
      connections: clearCloudThreadConnections(snapshot.connections),
    });
  }

  function handleConnectionEvent(event: CloudThreadConnectionEvent) {
    const id = event.threadId?.trim();
    if (!id) {
      return;
    }
    setConnections((current) =>
      setCloudThreadConnection(
        current,
        id,
        applyCloudThreadConnectionEvent(current[id], { ...event, threadId: id }),
      ),
    );
    if (!event.connected) {
      setThreadIds(snapshot.threadIds.filter((item) => item !== id));
    } else if (!snapshot.threadIds.includes(id)) {
      setThreadIds([...snapshot.threadIds, id]);
    }
  }

  function connectionFor(threadId: string): CloudThreadConnectionState {
    return snapshot.connections[threadId] ?? initialCloudThreadConnection();
  }

  return {
    connect,
    connectionFor,
    disconnect,
    disconnectAll,
    getSnapshot: () => snapshot,
    handleConnectionEvent,
    refreshStatus,
  };
}
