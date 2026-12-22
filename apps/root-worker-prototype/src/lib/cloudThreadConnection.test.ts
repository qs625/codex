import test from "node:test";
import assert from "node:assert/strict";

import type { CloudAgentRow } from "./cloudAgent";
import {
  applyCloudThreadConnectFailure,
  applyCloudThreadConnected,
  applyCloudThreadConnectionEvent,
  beginCloudThreadConnection,
  clearCloudThreadConnections,
  cloudConnectionReasonKey,
  cloudThreadDisplayName,
  cloudThreadIdSet,
  excludeCloudThreads,
  initialCloudThreadConnection,
  isCloudRowPending,
  isCloudThreadInactive,
  mergeCloudThreadConnections,
  resolveComposerModelCatalogThreadId,
  resolveCloudThreadRowState,
  setCloudThreadConnection,
} from "./cloudThreadConnection";

function row(patch: Partial<CloudAgentRow> = {}): CloudAgentRow {
  return {
    threadId: "cloud-thread-1",
    name: "客服助手",
    status: "running",
    statusLabel: "running",
    errorMessage: "",
    ...patch,
  };
}

test("connection transitions cover connect, connected, failure and lost", () => {
  const idle = initialCloudThreadConnection();
  assert.equal(idle.status, "unconnected");

  const connecting = beginCloudThreadConnection(idle);
  assert.equal(connecting.status, "connecting");
  // A second connect while connecting keeps the in-flight state.
  assert.equal(beginCloudThreadConnection(connecting).status, "connecting");

  const connected = applyCloudThreadConnected(connecting, 1000);
  assert.equal(connected.status, "connected");
  assert.equal(connected.connectedAt, 1000);
  // Reuse of an existing connection keeps the original timestamp.
  assert.equal(applyCloudThreadConnected(connected, 2000).connectedAt, 1000);

  const failed = applyCloudThreadConnectFailure("unreachable");
  assert.equal(failed.status, "failed");
  assert.equal(failed.reason, "unreachable");
  assert.equal(applyCloudThreadConnectFailure("").reason, "connect_failed");

  const lost = applyCloudThreadConnectionEvent(connected, {
    threadId: "cloud-thread-1",
    connected: false,
    reason: "connection closed",
  });
  assert.equal(lost.status, "disconnected");
  assert.equal(lost.reason, "connection closed");
  // No automatic reconnect: the state stays disconnected until retried.
  assert.equal(
    applyCloudThreadConnectionEvent(lost, {
      threadId: "cloud-thread-1",
      connected: false,
    }).status,
    "disconnected",
  );
});

test("a connected event restores the connected state without dropping history", () => {
  const lost = applyCloudThreadConnectionEvent(undefined, {
    threadId: "t1",
    connected: false,
    reason: "closed",
  });
  assert.equal(lost.status, "disconnected");
  const restored = applyCloudThreadConnectionEvent(lost, {
    threadId: "t1",
    connected: true,
  });
  assert.equal(restored.status, "connected");
  assert.equal(restored.reason, null);
});

test("connection map set/clear/merge keeps entries stable", () => {
  const base = setCloudThreadConnection({}, "t1", {
    status: "connected",
    reason: null,
    connectedAt: 5,
  });
  // Same state returns the identical map so React skips re-rendering.
  assert.equal(
    setCloudThreadConnection(base, "t1", {
      status: "connected",
      reason: null,
      connectedAt: 5,
    }),
    base,
  );
  const merged = mergeCloudThreadConnections(base, [
    { threadId: "t2", connected: true },
    { threadId: "t3", connected: false },
  ]);
  assert.equal(merged.t1.status, "connected");
  assert.equal(merged.t2.status, "connected");
  assert.equal(merged.t3.status, "disconnected");
  assert.deepEqual(
    clearCloudThreadConnections(merged, ["t1", "t2"]),
    { t3: { status: "disconnected", reason: "connection_closed" } },
  );
  assert.deepEqual(clearCloudThreadConnections(merged), {});
});

test("row state derives read-only, canSend and canRetry from instance and connection", () => {
  const running = row();
  const connected = resolveCloudThreadRowState({
    row: running,
    connection: { status: "connected", reason: null },
    loggedIn: true,
  });
  assert.equal(connected.canSend, true);
  assert.equal(connected.readOnly, false);
  assert.equal(connected.canRetry, false);

  const disconnected = resolveCloudThreadRowState({
    row: running,
    connection: { status: "disconnected", reason: "closed" },
    loggedIn: true,
  });
  assert.equal(disconnected.canSend, false);
  assert.equal(disconnected.canRetry, true);

  const failedConnect = resolveCloudThreadRowState({
    row: running,
    connection: { status: "failed", reason: "unreachable" },
    loggedIn: true,
  });
  assert.equal(failedConnect.canSend, false);
  assert.equal(failedConnect.canRetry, true);

  const connecting = resolveCloudThreadRowState({
    row: running,
    connection: { status: "connecting", reason: null },
    loggedIn: true,
  });
  assert.equal(connecting.connection.status, "connecting");
  assert.equal(connecting.canSend, false);
  assert.equal(connecting.canRetry, false);

  const loggedOut = resolveCloudThreadRowState({
    row: running,
    connection: { status: "connected", reason: null },
    loggedIn: false,
  });
  assert.equal(loggedOut.canSend, false);
  assert.equal(loggedOut.canRetry, false);

  const stopped = resolveCloudThreadRowState({
    row: row({ status: "stopped" }),
    connection: { status: "connected", reason: null },
    loggedIn: true,
  });
  assert.equal(stopped.readOnly, true);
  assert.equal(stopped.canSend, false);
  assert.equal(stopped.canRetry, false);

  const failedInstance = resolveCloudThreadRowState({
    row: row({ status: "failed" }),
    connection: { status: "connected", reason: null },
    loggedIn: true,
  });
  assert.equal(failedInstance.readOnly, true);
  assert.equal(failedInstance.canSend, false);
});

test("a pending spawn is creating: never sendable, retryable, or connectable", () => {
  const pending = resolveCloudThreadRowState({
    row: row({ status: "pending", spawnId: "spawn-1" }),
    connection: { status: "connected", reason: null },
    loggedIn: true,
  });
  assert.equal(pending.creating, true);
  assert.equal(pending.readOnly, false);
  assert.equal(pending.connection.status, "connected");
  assert.equal(pending.canSend, false);
  assert.equal(pending.canRetry, false);

  const pendingConnecting = resolveCloudThreadRowState({
    row: row({ status: "pending" }),
    connection: { status: "connecting", reason: null },
    loggedIn: true,
  });
  assert.equal(pendingConnecting.creating, true);
  assert.equal(pendingConnecting.connection.status, "connecting");

  // A running row is not creating.
  const running = resolveCloudThreadRowState({
    row: row(),
    connection: { status: "connected", reason: null },
    loggedIn: true,
  });
  assert.equal(running.creating, false);
});

test("cloud connection reason keys never echo raw transport text", () => {
  assert.equal(cloudConnectionReasonKey("unreachable"), "connectionReasonUnreachable");
  assert.equal(cloudConnectionReasonKey("timeout"), "connectionReasonTimeout");
  assert.equal(cloudConnectionReasonKey("initialize_timeout"), "connectionReasonTimeout");
  assert.equal(cloudConnectionReasonKey("login_required"), "connectionReasonLoginRequired");
  assert.equal(cloudConnectionReasonKey("unauthorized"), "connectionReasonLoginRequired");
  assert.equal(cloudConnectionReasonKey("not_configured"), "connectionReasonNotConfigured");
  assert.equal(cloudConnectionReasonKey("websocket_unavailable"), "connectionReasonUnsupported");
  assert.equal(cloudConnectionReasonKey("disconnected"), "connectionReasonClosed");
  assert.equal(cloudConnectionReasonKey("instance_not_running"), "connectionReasonInstanceStopped");
  assert.equal(cloudConnectionReasonKey("not_running"), "connectionReasonInstanceStopped");
  assert.equal(cloudConnectionReasonKey("something-new"), "connectionReasonGeneric");
});

test("cloud thread ids are excluded from the local sidebar but kept in threads", () => {
  const rows = [row({ threadId: "cloud-1" }), row({ threadId: "cloud-2" })];
  const ids = cloudThreadIdSet(rows, ["cloud-3"]);
  assert.deepEqual([...ids].sort(), ["cloud-1", "cloud-2", "cloud-3"]);

  const threads = [{ id: "local-1" }, { id: "cloud-1" }, { id: "local-2" }];
  assert.deepEqual(
    excludeCloudThreads(threads, ids).map((thread) => thread.id),
    ["local-1", "local-2"],
  );
  // Without cloud ids the original array is returned untouched.
  assert.equal(excludeCloudThreads(threads, new Set()), threads);
});

test("cloud row name wins for the conversation tab title", () => {
  assert.equal(cloudThreadDisplayName(row({ name: "客服助手" }), "thread-1"), "客服助手");
  assert.equal(cloudThreadDisplayName(row({ name: "  " }), "thread-1"), "thread-1");
  assert.equal(cloudThreadDisplayName(null, "thread-1"), "thread-1");
  assert.equal(cloudThreadDisplayName(null, null), null);
});

test("composer model catalog source: local thread id, connected cloud id, null while cloud is not connected", () => {
  const stateFor = (
    connection: Parameters<typeof resolveCloudThreadRowState>[0]["connection"],
    patch: Partial<CloudAgentRow> = {},
  ) =>
    resolveCloudThreadRowState({
      row: row(patch),
      connection,
      loggedIn: true,
    });
  // No thread selected: local default (no thread id).
  assert.equal(
    resolveComposerModelCatalogThreadId({
      selectedThreadId: null,
      isCloudThread: false,
    }),
    undefined,
  );
  // Local thread routes to its own thread id.
  assert.equal(
    resolveComposerModelCatalogThreadId({
      selectedThreadId: "local-1",
      isCloudThread: false,
    }),
    "local-1",
  );
  // Cloud thread: remote catalog only when connected.
  assert.equal(
    resolveComposerModelCatalogThreadId({
      selectedThreadId: "cloud-1",
      isCloudThread: true,
      state: stateFor({ status: "connected", reason: null }),
    }),
    "cloud-1",
  );
  for (const status of ["unconnected", "connecting", "disconnected", "failed"] as const) {
    assert.equal(
      resolveComposerModelCatalogThreadId({
        selectedThreadId: "cloud-1",
        isCloudThread: true,
        state: stateFor({ status, reason: null }),
      }),
      null,
      `status=${status}`,
    );
  }
  // No selected cloud state (not selected / not signed in): no catalog.
  assert.equal(
    resolveComposerModelCatalogThreadId({
      selectedThreadId: "cloud-1",
      isCloudThread: true,
      state: null,
    }),
    null,
  );
});

test("composer model catalog source reuses row state: stopped/failed/pending cloud rows never read a catalog", () => {
  const stateFor = (
    connection: Parameters<typeof resolveCloudThreadRowState>[0]["connection"],
    patch: Partial<CloudAgentRow> = {},
  ) =>
    resolveCloudThreadRowState({
      row: row(patch),
      connection,
      loggedIn: true,
    });
  // A stopped/failed/pending instance has no usable sandbox even if the socket
  // still reports connected.
  for (const rowStatus of ["stopped", "failed", "pending"] as const) {
    assert.equal(
      resolveComposerModelCatalogThreadId({
        selectedThreadId: "cloud-1",
        isCloudThread: true,
        state: stateFor({ status: "connected", reason: null }, { status: rowStatus }),
      }),
      null,
      `rowStatus=${rowStatus}`,
    );
  }
  // A running row with a live connection reads the remote catalog.
  assert.equal(
    resolveComposerModelCatalogThreadId({
      selectedThreadId: "cloud-1",
      isCloudThread: true,
      state: stateFor({ status: "connected", reason: null }, { status: "running" }),
    }),
    "cloud-1",
  );
  // Local threads are unaffected by cloud state.
  assert.equal(
    resolveComposerModelCatalogThreadId({
      selectedThreadId: "local-1",
      isCloudThread: false,
      state: stateFor({ status: "connected", reason: null }, { status: "stopped" }),
    }),
    "local-1",
  );
});

test("shared row predicates mark pending rows as not connectable and stopped/failed/pending as inactive", () => {
  assert.equal(isCloudRowPending(row({ status: "pending" })), true);
  for (const status of ["running", "stopped", "failed", "unknown"] as const) {
    assert.equal(isCloudRowPending(row({ status })), false, `status=${status}`);
  }
  assert.equal(isCloudRowPending(null), false);
  assert.equal(isCloudRowPending(undefined), false);

  for (const status of ["stopped", "failed", "pending"] as const) {
    assert.equal(isCloudThreadInactive(row({ status })), true, `status=${status}`);
  }
  for (const status of ["running", "unknown"] as const) {
    assert.equal(isCloudThreadInactive(row({ status })), false, `status=${status}`);
  }
  assert.equal(isCloudThreadInactive(null), false);
  assert.equal(isCloudThreadInactive(undefined), false);
});
