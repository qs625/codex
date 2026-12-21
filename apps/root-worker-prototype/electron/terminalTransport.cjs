// Chooses the app-server connection for the terminal panel, by thread.
//
// Local threads (and a panel with no thread selected) keep the single local
// stdio app-server. Cloud threads use the remote WebSocket registered for the
// thread id. A cloud thread whose connection is not open fails loudly instead
// of falling back to the local app-server: the local app-server does not know
// that thread id (or, worse, could host a local thread that shares it).

const REMOTE_NOT_CONNECTED_MESSAGE =
  "Cloud thread connection is not open; reconnect and retry.";

/// Pure routing decision: `remote` only for a non-empty thread id that is a
/// cloud thread. Anything else (local thread, missing id) stays local.
function terminalTransportKind(threadId, isRemote) {
  return typeof threadId === "string" &&
    threadId.length > 0 &&
    isRemote === true
    ? "remote"
    : "local";
}

/// The thread a notification belongs to. Remote envelopes carry the thread id
/// of the connection at the top level (command/exec events have no thread id in
/// their params); item events also carry it in params.
function notificationSourceThreadId(notification) {
  if (!notification || typeof notification !== "object") {
    return null;
  }
  if (
    typeof notification.threadId === "string" &&
    notification.threadId.length > 0
  ) {
    return notification.threadId;
  }
  const params = notification.params;
  if (
    params &&
    typeof params === "object" &&
    typeof params.threadId === "string" &&
    params.threadId.length > 0
  ) {
    return params.threadId;
  }
  return null;
}

/// Whether a terminal notification may be applied to the panel showing
/// `panelThreadId`.
///
/// Local notifications keep the historical behaviour (they are delivered to
/// every panel; per-tab thread checks still apply to model terminals). Remote
/// notifications are attributed to the thread whose connection produced them,
/// so a cloud command event can never touch a local panel or another cloud
/// thread's panel.
function terminalNotificationBelongsToPanel(panelThreadId, notification) {
  if (!notification || notification.remote !== true) {
    return true;
  }
  const sourceThreadId = notificationSourceThreadId(notification);
  if (!sourceThreadId) {
    return false;
  }
  return panelThreadId === sourceThreadId;
}

function createTerminalTransportRouter({
  localClient,
  threadTransport,
}) {
  if (!localClient) {
    throw new Error("createTerminalTransportRouter requires a localClient");
  }
  if (!threadTransport) {
    throw new Error("createTerminalTransportRouter requires a threadTransport");
  }

  /// The thread-transport router owns the "seen as a cloud thread" set; the
  /// terminal panel only consumes it.
  function isKnownRemoteThread(threadId) {
    return typeof threadTransport.isKnownRemoteThread === "function"
      ? Boolean(threadTransport.isKnownRemoteThread(threadId))
      : false;
  }

  /// A thread is treated as remote while its connection is registered, and
  /// also after it has been seen as remote (so a dropped connection errors
  /// instead of silently reaching the local app-server).
  function isRemoteThread(threadId) {
    if (typeof threadId !== "string" || !threadId) {
      return false;
    }
    return (
      Boolean(threadTransport.isRemoteThread(threadId)) ||
      Boolean(isKnownRemoteThread(threadId))
    );
  }

  function kindFor(threadId) {
    return terminalTransportKind(threadId, isRemoteThread(threadId));
  }

  /// The transport for one thread: `{ kind, request(method, params) }`. A
  /// cloud thread whose connection is not open gets a transport that rejects
  /// with REMOTE_NOT_CONNECTED_MESSAGE instead of the local client.
  function transportFor(threadId) {
    if (kindFor(threadId) === "remote") {
      return {
        kind: "remote",
        threadId,
        request: (method, params) => {
          if (!threadTransport.isRemoteThread(threadId)) {
            return Promise.reject(new Error(REMOTE_NOT_CONNECTED_MESSAGE));
          }
          return threadTransport.request(threadId, method, params);
        },
      };
    }
    return {
      kind: "local",
      threadId: null,
      request: (method, params) => localClient.request(method, params),
    };
  }

  function request(threadId, method, params) {
    return transportFor(threadId).request(method, params);
  }

  return { isRemoteThread, kindFor, transportFor, request };
}

module.exports = {
  REMOTE_NOT_CONNECTED_MESSAGE,
  createTerminalTransportRouter,
  notificationSourceThreadId,
  terminalNotificationBelongsToPanel,
  terminalTransportKind,
};
