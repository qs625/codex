// Per-thread registry of remote app-server connections.
//
// The local client has one stdio app-server child that hosts every local
// thread. Cloud threads live on their own sandbox app-server, reached over one
// authenticated WebSocket each. This registry owns that mapping:
//
//   threadId -> { client: RemoteAppServerClient, identity, expiresAt }
//
// It is deliberately transport-agnostic (the client is injected) so routing,
// ticket freshness, replacement, and server-request id scoping are testable
// without a real sandbox.

const REMOTE_REQUEST_PREFIX = "remote:";

function trimmed(value) {
  return typeof value === "string" && value.trim() ? value.trim() : "";
}

function typedError(code, message, extra = {}) {
  return { ok: false, code, message, ...extra };
}

function createRemoteThreadRegistry(options = {}) {
  const entries = new Map();
  // Concurrent connects for one thread share one attempt instead of racing to
  // replace each other's half-open connection.
  const connecting = new Map();
  // Server-initiated request ids are only unique per app-server. The renderer
  // keys approval state by `String(requestId)`, so remote request ids are
  // wrapped with their thread id and mapped back to the exact original id.
  const pendingServerRequests = new Map();

  const connectTicket =
    options.connectTicket ??
    (async () => typedError("not_configured", "cloud connect is not configured"));
  const createClient = options.createClient;
  if (typeof createClient !== "function") {
    throw new Error("createRemoteThreadRegistry requires a createClient function");
  }

  function clientFor(threadId) {
    return entries.get(threadId)?.client ?? null;
  }

  function has(threadId) {
    return entries.has(threadId);
  }

  function forgetServerRequests(threadId) {
    for (const [encoded, owner] of pendingServerRequests) {
      if (owner.threadId === threadId) {
        pendingServerRequests.delete(encoded);
      }
    }
  }

  /// Rewrites one server-initiated request so its id carries the thread id.
  function scopeServerRequest(threadId, request) {
    const encoded = `${REMOTE_REQUEST_PREFIX}${threadId}:${request.id}`;
    pendingServerRequests.set(encoded, { threadId, requestId: request.id });
    return { ...request, id: encoded };
  }

  /// Resolves a wrapped id back to `{threadId, requestId}`. The mapping is
  /// dropped on first use so a stale respond cannot target a new request.
  function resolveServerRequestId(requestId) {
    const owner = pendingServerRequests.get(requestId);
    if (!owner) {
      return null;
    }
    pendingServerRequests.delete(requestId);
    return owner;
  }

  /// `serverRequest/resolved` carries the server's original id; rewrite it to
  /// the wrapped id the renderer saw.
  function scopeResolvedNotification(threadId, notification) {
    if (notification?.method !== "serverRequest/resolved") {
      return notification;
    }
    const params = notification.params;
    if (!params || typeof params !== "object") {
      return notification;
    }
    const original = params.requestId;
    if (original === undefined || original === null) {
      return notification;
    }
    const encoded = `${REMOTE_REQUEST_PREFIX}${threadId}:${original}`;
    const owner = pendingServerRequests.get(encoded);
    if (owner) {
      pendingServerRequests.delete(encoded);
    }
    return {
      ...notification,
      params: { ...params, requestId: encoded },
    };
  }

  async function connect(threadId) {
    const id = trimmed(threadId);
    if (!id) {
      return typedError("invalid_thread_id", "A thread id is required to connect.");
    }
    const existing = entries.get(id);
    if (existing && existing.client.status?.connected && existing.client.initialized !== false) {
      return {
        ok: true,
        threadId: id,
        connected: true,
        reused: true,
        identity: existing.identity,
        expiresAt: existing.expiresAt,
      };
    }
    if (connecting.has(id)) {
      return connecting.get(id);
    }
    const attempt = connectOnce(id, existing).finally(() => {
      if (connecting.get(id) === attempt) {
        connecting.delete(id);
      }
    });
    connecting.set(id, attempt);
    return attempt;
  }

  async function connectOnce(id, existing) {
    let ticket;
    try {
      ticket = await connectTicket(id);
    } catch {
      ticket = typedError("connect_failed", "Could not obtain a connection ticket.");
    }
    if (!ticket || ticket.ok !== true) {
      return ticket && typeof ticket === "object" && ticket.ok === false
        ? ticket
        : typedError("connect_failed", "Could not obtain a connection ticket.");
    }
    if (existing) {
      entries.delete(id);
      forgetServerRequests(id);
      try {
        await existing.client.stop("replaced by a new connection");
      } catch {
        // The old connection is being discarded either way.
      }
    }
    const client = createClient({
      threadId: id,
      wsUrl: ticket.wsUrl,
      authToken: ticket.ticket,
      autoStart: false,
    });
    const entry = {
      client,
      identity: ticket.identity ?? null,
      expiresAt: ticket.expiresAt ?? null,
    };
    entries.set(id, entry);
    const isCurrent = () => entries.get(id)?.client === client;
    client.on("notification", (notification) => {
      if (isCurrent()) {
        options.onNotification?.(id, notification);
      }
    });
    client.on("request", (request) => {
      if (isCurrent()) {
        options.onRequest?.(id, request);
      }
    });
    client.on("status", (status) => {
      if (isCurrent()) {
        options.onStatus?.(id, status);
      }
    });
    client.on("exit", (facts) => {
      if (!isCurrent()) {
        return;
      }
      entries.delete(id);
      forgetServerRequests(id);
      options.onExit?.(id, facts);
    });
    try {
      await client.start();
      await client.ready();
    } catch (error) {
      if (isCurrent()) {
        entries.delete(id);
      }
      forgetServerRequests(id);
      try {
        await client.stop("connect failed");
      } catch {
        // Already closed.
      }
      const code =
        (error && typeof error.connectionCode === "string" && error.connectionCode) ||
        "connect_failed";
      return typedError(code, error instanceof Error ? error.message : "Could not connect to the remote app-server.");
    }
    return {
      ok: true,
      threadId: id,
      connected: true,
      identity: entry.identity,
      expiresAt: entry.expiresAt,
    };
  }

  async function disconnect(threadId) {
    if (connecting.has(threadId)) {
      // Let an in-flight connect settle first so its client is stopped rather
      // than left running after the caller asked to disconnect.
      try {
        await connecting.get(threadId);
      } catch {
        // The connect failure already cleaned up after itself.
      }
    }
    const entry = entries.get(threadId);
    if (!entry) {
      return { ok: true, threadId, disconnected: false };
    }
    entries.delete(threadId);
    forgetServerRequests(threadId);
    try {
      await entry.client.stop("disconnected by client");
    } catch {
      // Already closed.
    }
    options.onStatus?.(threadId, { connected: false, reason: "disconnected" });
    return { ok: true, threadId, disconnected: true };
  }

  async function closeAll(reason = "application quit") {
    if (connecting.size > 0) {
      await Promise.allSettled([...connecting.values()]);
    }
    const current = [...entries.values()];
    entries.clear();
    pendingServerRequests.clear();
    await Promise.all(
      current.map((entry) =>
        Promise.resolve()
          .then(() => entry.client.stop(reason))
          .catch(() => {}),
      ),
    );
    return { ok: true, closed: current.length };
  }

  /// Rejects a server request the renderer cannot answer (unsupported or no
  /// renderer), routing it to the connection that issued it.
  async function rejectServerRequest(threadId, requestId, message) {
    const client = clientFor(threadId);
    if (!client) {
      return;
    }
    try {
      await client.rejectServerRequest(requestId, message);
    } catch {
      // The connection may already be gone; nothing else to answer.
    }
  }

  function status() {
    return {
      threadIds: [...entries.keys()],
      connections: [...entries.entries()].map(([threadId, entry]) => ({
        threadId,
        connected: Boolean(entry.client.status?.connected),
        identity: entry.identity,
        expiresAt: entry.expiresAt,
      })),
    };
  }

  return {
    clientFor,
    has,
    connect,
    disconnect,
    closeAll,
    status,
    scopeServerRequest,
    resolveServerRequestId,
    scopeResolvedNotification,
    rejectServerRequest,
  };
}

module.exports = {
  REMOTE_REQUEST_PREFIX,
  createRemoteThreadRegistry,
};
