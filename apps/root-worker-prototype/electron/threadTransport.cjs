// Chooses the app-server connection for one thread.
//
// Local threads are served by the single stdio app-server child. Cloud threads
// are served by the remote WebSocket client registered for that thread id. Any
// thread id the registry does not know keeps the existing local behaviour, so
// the local path is untouched (the local app-server reports its own unknown
// thread errors exactly as before).

const { REMOTE_REQUEST_PREFIX } = require("./remoteThreadRegistry.cjs");

function createThreadTransportRouter({ localClient, registry }) {
  if (!localClient) {
    throw new Error("createThreadTransportRouter requires a localClient");
  }
  if (!registry) {
    throw new Error("createThreadTransportRouter requires a registry");
  }

  function clientFor(threadId) {
    if (typeof threadId === "string" && threadId) {
      const remote = registry.clientFor(threadId);
      if (remote) {
        return remote;
      }
    }
    return localClient;
  }

  function isRemoteThread(threadId) {
    return Boolean(
      typeof threadId === "string" && threadId && registry.clientFor(threadId),
    );
  }

  function request(threadId, method, params) {
    return clientFor(threadId).request(method, params);
  }

  /// Server-initiated requests from remote threads arrive wrapped as
  /// `remote:<threadId>:<originalId>`. Everything else belongs to the local
  /// stdio connection.
  function ownerForServerRequestId(requestId) {
    return registry.resolveServerRequestId(requestId);
  }

  async function respondToServerRequest(requestId, result) {
    if (typeof requestId === "string" && requestId.startsWith(REMOTE_REQUEST_PREFIX)) {
      const owner = ownerForServerRequestId(requestId);
      if (!owner) {
        throw new Error("the remote app-server request is no longer pending");
      }
      const client = registry.clientFor(owner.threadId);
      if (!client) {
        throw new Error("the remote app-server connection is no longer open");
      }
      return client.respondToServerRequest(owner.requestId, result);
    }
    return localClient.respondToServerRequest(requestId, result);
  }

  async function rejectServerRequest(requestId, message, code) {
    if (typeof requestId === "string" && requestId.startsWith(REMOTE_REQUEST_PREFIX)) {
      const owner = ownerForServerRequestId(requestId);
      if (!owner) {
        throw new Error("the remote app-server request is no longer pending");
      }
      const client = registry.clientFor(owner.threadId);
      if (!client) {
        throw new Error("the remote app-server connection is no longer open");
      }
      return client.rejectServerRequest(owner.requestId, message, code);
    }
    return localClient.rejectServerRequest(requestId, message, code);
  }

  return {
    clientFor,
    isRemoteThread,
    request,
    respondToServerRequest,
    rejectServerRequest,
  };
}

module.exports = {
  createThreadTransportRouter,
};
