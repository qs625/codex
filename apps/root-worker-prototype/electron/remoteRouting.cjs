// Envelope construction for events that come from a remote (cloud) app-server.
//
// Local app-server notifications keep their exact existing shape. Remote
// events are additionally attributed to the thread they belong to, so a cloud
// event can never be mistaken for a local thread or for another cloud thread.
// The thread id comes from the payload when the server supplies one, and from
// the connection otherwise (e.g. a connection-level status/notification).

function remoteNotificationThreadId(notification) {
  const params = notification?.params;
  if (params && typeof params === "object") {
    if (typeof params.threadId === "string" && params.threadId) {
      return params.threadId;
    }
    if (
      notification?.method === "thread/started" &&
      typeof params.thread?.id === "string" &&
      params.thread.id
    ) {
      return params.thread.id;
    }
  }
  return null;
}

/// Builds the renderer envelope for one remote notification. `notification` is
/// already normalized and has had any scoped ids rewritten.
function buildRemoteNotificationEnvelope(threadId, notification) {
  return {
    ...notification,
    threadId: remoteNotificationThreadId(notification) ?? threadId,
    remote: true,
  };
}

/// Builds the renderer envelope for one remote server request. `request` is
/// already scoped (its id carries the thread) and normalized.
function buildRemoteServerRequestEnvelope(threadId, request) {
  return {
    ...request,
    threadId,
    remote: true,
  };
}

module.exports = {
  buildRemoteNotificationEnvelope,
  buildRemoteServerRequestEnvelope,
  remoteNotificationThreadId,
};
