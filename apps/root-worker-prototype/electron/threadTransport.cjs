// Chooses the app-server connection for one thread.
//
// Local threads are served by the single stdio app-server child. Cloud threads
// are served by the remote WebSocket client registered for that thread id. Any
// thread id the registry does not know keeps the existing local behaviour, so
// the local path is untouched (the local app-server reports its own unknown
// thread errors exactly as before).

const { REMOTE_REQUEST_PREFIX } = require("./remoteThreadRegistry.cjs");

const ACP_REQUEST_PREFIX = "acp:";

function createThreadTransportRouter({ localClient, registry, acpService = null }) {
  if (!localClient) {
    throw new Error("createThreadTransportRouter requires a localClient");
  }
  if (!registry) {
    throw new Error("createThreadTransportRouter requires a registry");
  }
  const resolveAcpService = () =>
    typeof acpService === "function" ? acpService() : acpService;

  // Thread ids the client has learned are cloud (remote) threads, kept even
  // after their WebSocket closes. `isRemoteThread` stays "connected right
  // now" so request routing keeps its existing local fallback; the terminal
  // transport uses `isKnownRemoteThread` to reject instead of falling back.
  const knownRemoteThreadIds = new Set();

  /// Marks a thread id as belonging to a cloud app-server. Empty or non-string
  /// ids are ignored.
  function rememberRemoteThread(threadId) {
    if (typeof threadId === "string" && threadId.trim()) {
      knownRemoteThreadIds.add(threadId);
    }
  }

  function isKnownRemoteThread(threadId) {
    return (
      typeof threadId === "string" &&
      threadId.trim().length > 0 &&
      knownRemoteThreadIds.has(threadId)
    );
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

  function remoteNotConnectedError(threadId) {
    const error = new Error(
      "the cloud thread is not connected; its app-server is unavailable",
    );
    error.code = "remote_not_connected";
    error.threadId = threadId;
    return error;
  }

  function isAcpThread(threadId) {
    const service = resolveAcpService();
    return Boolean(
      typeof threadId === "string" &&
        threadId &&
        service?.isAcpThread?.(threadId),
    );
  }

  function isKnownAcpThread(threadId) {
    const service = resolveAcpService();
    return Boolean(
      typeof threadId === "string" &&
        threadId &&
        service?.isAcpThread?.(threadId),
    );
  }

  function request(threadId, method, params) {
    if (isAcpThread(threadId)) {
      return resolveAcpService().request(method, params);
    }
    // A known cloud thread whose socket is closed must fail loudly instead of
    // falling back to the local stdio app-server (which would report a
    // misleading unknown-thread error or, worse, touch a same-id local thread).
    // Same contract as `codex:listModels`, the terminal router, and the
    // workspace-config transport.
    if (
      typeof threadId === "string" &&
      threadId &&
      !isRemoteThread(threadId) &&
      isKnownRemoteThread(threadId)
    ) {
      return Promise.reject(remoteNotConnectedError(threadId));
    }
    return clientFor(threadId).request(method, params);
  }

  /// Server-initiated requests from remote threads arrive wrapped as
  /// `remote:<threadId>:<originalId>`. Everything else belongs to the local
  /// stdio connection.
  function ownerForServerRequestId(requestId) {
    return registry.resolveServerRequestId(requestId);
  }

  function requireRemoteClient(requestId) {
    if (typeof requestId !== "string" || !requestId.startsWith(REMOTE_REQUEST_PREFIX)) {
      return null;
    }
    const owner = ownerForServerRequestId(requestId);
    if (!owner) {
      throw new Error("the remote app-server request is no longer pending");
    }
    const client = registry.clientFor(owner.threadId);
    if (!client) {
      throw new Error("the remote app-server connection is no longer open");
    }
    return { owner, client };
  }

  async function respondToServerRequest(requestId, result) {
    const service = resolveAcpService();
    if (
      typeof requestId === "string" &&
      requestId.startsWith(ACP_REQUEST_PREFIX) &&
      service
    ) {
      return service.respondServerRequest(requestId, result);
    }
    const remote = requireRemoteClient(requestId);
    if (remote) {
      return remote.client.respondToServerRequest(remote.owner.requestId, result);
    }
    return localClient.respondToServerRequest(requestId, result);
  }

  async function rejectServerRequest(requestId, message, code) {
    const service = resolveAcpService();
    if (
      typeof requestId === "string" &&
      requestId.startsWith(ACP_REQUEST_PREFIX) &&
      service
    ) {
      return service.rejectServerRequest(requestId, message, code);
    }
    const remote = requireRemoteClient(requestId);
    if (remote) {
      return remote.client.rejectServerRequest(
        remote.owner.requestId,
        message,
        code,
      );
    }
    return localClient.rejectServerRequest(requestId, message, code);
  }

  return {
    isRemoteThread,
    isKnownRemoteThread,
    isAcpThread,
    isKnownAcpThread,
    rememberRemoteThread,
    request,
    respondToServerRequest,
    rejectServerRequest,
  };
}

module.exports = {
  createThreadTransportRouter,
};
