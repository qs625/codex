// Browser-side cloud thread transport.
//
// Mirrors the Electron main process's `remoteAppServerClient.cjs` +
// `remoteThreadRegistry.cjs` for the web build: one JSON-RPC over WebSocket
// connection per cloud thread, carried by the control plane's same-origin WS
// proxy (`{base}api/instances/{threadId}/ws`, session-cookie authenticated).
// The browser never sees the sandbox JWT or connect ticket.
//
// Server-initiated request ids are wrapped as `remote:<threadId>:<origId>` so
// the renderer's approval state keys cannot collide across threads; responding
// maps the wrapped id back to the original id on the owning connection.

import {
  normalizeNotification,
  normalizeThread,
} from "./webNormalize";

const REMOTE_REQUEST_PREFIX = "remote:";
const CONNECT_TIMEOUT_MS = 10_000;
const INITIALIZE_TIMEOUT_MS = 10_000;
const WS_OPEN = 1;

export const WEB_CLIENT_INFO = {
  name: "morpheus_web_client",
  title: "Morpheus Web",
  version: "0.1.0",
};

export type WebJsonRpcMessage = {
  id?: number | string;
  method?: string;
  params?: unknown;
  result?: unknown;
  error?: { code?: number; message?: string; data?: unknown };
};

export type WebThreadNotificationEnvelope = {
  type: "notification";
  notification: { method: string; params?: unknown };
  threadId: string;
  remote: true;
};

export type WebThreadRequestEnvelope = {
  type: "request";
  request: { id: string; method: string; params?: unknown };
  threadId: string;
  remote: true;
};

export type WebCloudThreadEvent =
  | WebThreadNotificationEnvelope
  | WebThreadRequestEnvelope;

export type WebCloudConnectionStatus = {
  threadId: string;
  connected: boolean;
  reason?: string | null;
};

export type WebSocketLike = {
  readyState: number;
  send(data: string): void;
  close(code?: number, reason?: string): void;
  addEventListener(type: string, listener: (event: any) => void): void;
  removeEventListener?(type: string, listener: (event: any) => void): void;
};

export type WebSocketFactory = (
  url: string,
  protocols?: string | string[],
) => WebSocketLike;

/// The browser's `WebSocket` constructor. Unlike a factory function it must be
/// invoked with `new` (calling it as a plain function throws a `TypeError`).
export type WebSocketConstructor = new (
  url: string,
  protocols?: string | string[],
) => WebSocketLike;

/// Either a browser-like constructor (called with `new`) or a factory function.
export type WebSocketProvider = WebSocketFactory | WebSocketConstructor;

export type WebCloudThreadClientOptions = {
  /// Resolves the same-origin proxy URL for one thread.
  wsUrlFor: (threadId: string) => string;
  /// WebSocket constructor or factory; defaults to the global `WebSocket`.
  webSocketFactory?: WebSocketProvider;
  /// Called for every notification/request envelope the renderer consumes.
  onEvent: (event: WebCloudThreadEvent) => void;
  /// Called whenever one thread's connection state changes.
  onConnectionStatus?: (status: WebCloudConnectionStatus) => void;
  connectTimeoutMs?: number;
  initializeTimeoutMs?: number;
};

type PendingRequest = {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
};

type PendingServerRequest = { threadId: string; requestId: string | number };

type ConnectionEntry = {
  socket: WebSocketLike;
  threadId: string;
  initialized: boolean;
  pending: Map<number, PendingRequest>;
  nextRequestId: number;
  readyPromise: Promise<void>;
  readyResolve: () => void;
  readyReject: (error: Error) => void;
};

export type WebCloudThreadClient = {
  connect(threadId: string): Promise<{
    ok: boolean;
    threadId?: string;
    connected?: boolean;
    reused?: boolean;
    code?: string;
    message?: string;
  }>;
  disconnect(threadId: string): Promise<{ ok: boolean; threadId: string; disconnected: boolean }>;
  disconnectAll(): Promise<void>;
  status(): {
    threadIds: string[];
    connections: Array<{ threadId: string; connected: boolean }>;
  };
  request<T = unknown>(threadId: string, method: string, params?: unknown): Promise<T>;
  notify(threadId: string, method: string, params?: unknown): Promise<void>;
  respondToServerRequest(requestId: string | number, result: unknown): Promise<boolean>;
  rejectServerRequest(
    requestId: string | number,
    message: string,
    code?: number,
  ): Promise<boolean>;
};

function typedError(code: string, message: string): Error & { connectionCode?: string } {
  const error = new Error(message) as Error & { connectionCode?: string };
  error.connectionCode = code;
  return error;
}

export function createWebCloudThreadClient(
  options: WebCloudThreadClientOptions,
): WebCloudThreadClient {
  const entries = new Map<string, ConnectionEntry>();
  const connecting = new Map<string, Promise<any>>();
  const pendingServerRequests = new Map<string, PendingServerRequest>();

  function factory(): WebSocketProvider {
    if (options.webSocketFactory) return options.webSocketFactory;
    const ctor = (globalThis as { WebSocket?: WebSocketConstructor }).WebSocket;
    if (!ctor) {
      throw typedError("websocket_unavailable", "This browser has no WebSocket implementation");
    }
    return ctor;
  }

  function createSocket(provider: WebSocketProvider, url: string): WebSocketLike {
    // The browser `WebSocket` is a constructor and must be invoked with `new`
    // (calling it as a plain function throws a `TypeError`). Custom factory
    // functions (e.g. arrow functions in tests) have no `prototype`, so keep
    // calling those as plain functions.
    if (typeof provider === "function" && "prototype" in provider) {
      return new (provider as unknown as WebSocketConstructor)(url);
    }
    return (provider as unknown as WebSocketFactory)(url);
  }

  function emitStatus(threadId: string, connected: boolean, reason?: string | null) {
    options.onConnectionStatus?.({ threadId, connected, reason: reason ?? null });
  }

  function forgetServerRequests(threadId: string) {
    for (const [encoded, owner] of pendingServerRequests) {
      if (owner.threadId === threadId) pendingServerRequests.delete(encoded);
    }
  }

  function failConnection(entry: ConnectionEntry, error: Error, reason: string) {
    if (entries.get(entry.threadId) !== entry) return;
    entries.delete(entry.threadId);
    for (const pending of entry.pending.values()) pending.reject(error);
    entry.pending.clear();
    forgetServerRequests(entry.threadId);
    entry.readyReject(error);
    emitStatus(entry.threadId, false, reason);
  }

  function handleMessage(entry: ConnectionEntry, raw: unknown) {
    if (entries.get(entry.threadId) !== entry) return;
    let message: WebJsonRpcMessage;
    if (typeof raw === "string") {
      try {
        message = JSON.parse(raw) as WebJsonRpcMessage;
      } catch {
        return;
      }
    } else if (raw && typeof raw === "object") {
      message = raw as WebJsonRpcMessage;
    } else {
      return;
    }
    if (!message || typeof message !== "object") return;

    // Server-initiated request: wrap the id with the thread id.
    if (
      (typeof message.id === "number" || typeof message.id === "string") &&
      typeof message.method === "string"
    ) {
      const encoded = `${REMOTE_REQUEST_PREFIX}${entry.threadId}:${String(message.id)}`;
      pendingServerRequests.set(encoded, {
        threadId: entry.threadId,
        requestId: message.id,
      });
      options.onEvent({
        type: "request",
        threadId: entry.threadId,
        remote: true,
        request: { id: encoded, method: message.method, params: message.params },
      });
      return;
    }

    if (typeof message.id === "number" && "result" in message) {
      const pending = entry.pending.get(message.id);
      if (!pending) return;
      entry.pending.delete(message.id);
      pending.resolve(message.result);
      return;
    }

    if (typeof message.id === "number" && message.error) {
      const pending = entry.pending.get(message.id);
      if (!pending) return;
      entry.pending.delete(message.id);
      const code = message.error.code ?? "unknown";
      const text = message.error.message ?? "unknown error";
      const error = new Error(`remote app-server request failed (${code}): ${text}`) as Error & {
        rpcCode?: number;
        rpcMessage?: string;
        configWriteErrorCode?: string;
      };
      error.rpcCode = message.error.code;
      error.rpcMessage = message.error.message;
      // Mirror appServerRpcMessage.cjs: config/workspace/write failures carry
      // `data.config_write_error_code` so the workspace can react to conflicts.
      const configCode = (message.error.data as { config_write_error_code?: unknown } | undefined)
        ?.config_write_error_code;
      if (typeof configCode === "string") {
        error.configWriteErrorCode = configCode;
      }
      pending.reject(error);
      return;
    }

    if (typeof message.method === "string") {
      let notification = { method: message.method, params: message.params };
      // `serverRequest/resolved` carries the server's original id; rewrite it
      // to the wrapped id the renderer saw.
      if (notification.method === "serverRequest/resolved") {
        const params = notification.params as { requestId?: unknown } | undefined;
        if (params && params.requestId != null) {
          const encoded = `${REMOTE_REQUEST_PREFIX}${entry.threadId}:${String(params.requestId)}`;
          if (pendingServerRequests.has(encoded)) pendingServerRequests.delete(encoded);
          notification = {
            method: notification.method,
            params: { ...(params as object), requestId: encoded },
          };
        }
      }
      const normalized = normalizeNotification(notification);
      options.onEvent({
        type: "notification",
        threadId: entry.threadId,
        remote: true,
        notification: normalized,
      });
    }
  }

  function sendRequest(entry: ConnectionEntry, method: string, params: unknown): Promise<unknown> {
    // The connection may have closed between `readyEntry` and this call; never
    // register a pending request that nothing can settle.
    if (entries.get(entry.threadId) !== entry || entry.socket.readyState !== WS_OPEN) {
      return Promise.reject(
        typedError("not_connected", "the cloud thread connection is closed"),
      );
    }
    const id = entry.nextRequestId++;
    return new Promise((resolve, reject) => {
      entry.pending.set(id, { resolve, reject });
      try {
        entry.socket.send(JSON.stringify({ id, method, params }));
      } catch (error) {
        entry.pending.delete(id);
        reject(error instanceof Error ? error : new Error(String(error)));
      }
    });
  }

  function sendNotify(entry: ConnectionEntry, method: string, params: unknown) {
    entry.socket.send(JSON.stringify({ method, params }));
  }

  async function initialize(entry: ConnectionEntry) {
    let timer: ReturnType<typeof setTimeout> | null = null;
    try {
      const timeout = new Promise<never>((_, reject) => {
        timer = setTimeout(() => {
          reject(typedError("initialize_timeout", "Timed out waiting for the remote app-server initialize response"));
        }, options.initializeTimeoutMs ?? INITIALIZE_TIMEOUT_MS);
      });
      const initializeResult = await Promise.race([
        sendRequest(entry, "initialize", {
          clientInfo: WEB_CLIENT_INFO,
          capabilities: { experimentalApi: true },
        }),
        timeout,
      ]);
      sendNotify(entry, "initialized", {});
      entry.initialized = true;
      entry.readyResolve();
      void initializeResult;
      emitStatus(entry.threadId, true, null);
    } catch (error) {
      const failure = error instanceof Error ? error : new Error(String(error));
      try {
        entry.socket.close();
      } catch {
        // Already closing.
      }
      failConnection(entry, failure, failure.message);
    } finally {
      if (timer) clearTimeout(timer);
    }
  }

  function connectOnce(threadId: string): Promise<any> {
    let socket: WebSocketLike;
    try {
      socket = createSocket(factory(), options.wsUrlFor(threadId));
    } catch (error) {
      const failure = error instanceof Error ? error : new Error(String(error));
      return Promise.resolve({
        ok: false,
        threadId,
        code: (failure as { connectionCode?: string }).connectionCode ?? "connect_failed",
        message: failure.message,
      });
    }

    let readyResolve!: () => void;
    let readyReject!: (error: Error) => void;
    const readyPromise = new Promise<void>((resolve, reject) => {
      readyResolve = resolve;
      readyReject = reject;
    });
    readyPromise.catch(() => {});

    const entry: ConnectionEntry = {
      socket,
      threadId,
      initialized: false,
      pending: new Map(),
      nextRequestId: 1,
      readyPromise,
      readyResolve,
      readyReject,
    };
    entries.set(threadId, entry);

    let connectTimer: ReturnType<typeof setTimeout> | null = null;

    socket.addEventListener("open", () => {
      if (connectTimer) clearTimeout(connectTimer);
      if (entries.get(threadId) !== entry) return;
      void initialize(entry);
    });
    socket.addEventListener("message", (event: { data?: unknown }) => {
      handleMessage(entry, event?.data);
    });
    socket.addEventListener("error", () => {
      // The close event that follows carries the actionable facts.
    });
    socket.addEventListener("close", (event: { code?: number; reason?: string }) => {
      if (connectTimer) clearTimeout(connectTimer);
      if (entries.get(threadId) !== entry) return;
      const code = event?.code === 4401 || event?.code === 1008 ? "unauthorized" : "connection_closed";
      const reason = event?.reason || "connection closed";
      failConnection(entry, typedError(code, reason), reason);
    });

    connectTimer = setTimeout(() => {
      if (entries.get(threadId) !== entry || entry.initialized) return;
      try {
        socket.close();
      } catch {
        // ignore
      }
      failConnection(entry, typedError("connect_timeout", "Timed out connecting to the remote app-server"), "connect_timeout");
    }, options.connectTimeoutMs ?? CONNECT_TIMEOUT_MS);

    return readyPromise.then(
      () => {
        return { ok: true, threadId, connected: true };
      },
      (error: Error) => {
        return {
          ok: false,
          threadId,
          code: (error as { connectionCode?: string }).connectionCode ?? "connect_failed",
          message: error.message,
        };
      },
    );
  }

  async function connect(threadId: string) {
    const id = threadId.trim();
    if (!id) {
      return { ok: false, code: "invalid_thread_id", message: "A thread id is required." };
    }
    const existing = entries.get(id);
    if (existing && existing.initialized && existing.socket.readyState === WS_OPEN) {
      return { ok: true, threadId: id, connected: true, reused: true };
    }
    if (connecting.has(id)) return connecting.get(id);
    const attempt = connectOnce(id).finally(() => {
      if (connecting.get(id) === attempt) connecting.delete(id);
    });
    connecting.set(id, attempt);
    return attempt;
  }

  async function disconnect(threadId: string) {
    const id = threadId.trim();
    if (!id) return { ok: true, threadId, disconnected: false };
    if (connecting.has(id)) {
      try {
        await connecting.get(id);
      } catch {
        // ignore
      }
    }
    const entry = entries.get(id);
    if (!entry) return { ok: true, threadId: id, disconnected: false };
    entries.delete(id);
    for (const pending of entry.pending.values()) {
      pending.reject(typedError("disconnected", "remote app-server disconnected"));
    }
    entry.pending.clear();
    forgetServerRequests(id);
    try {
      entry.socket.close(1000, "disconnected by client");
    } catch {
      // ignore
    }
    emitStatus(id, false, "disconnected");
    return { ok: true, threadId: id, disconnected: true };
  }

  async function disconnectAll() {
    const ids = [...entries.keys()];
    for (const id of ids) {
      await disconnect(id);
    }
  }

  function entryFor(threadId: string): ConnectionEntry {
    const entry = entries.get(threadId);
    if (!entry) {
      throw typedError(
        "not_connected",
        "the cloud thread is not connected; reconnect and try again",
      );
    }
    return entry;
  }

  async function ensureEntry(threadId: string): Promise<ConnectionEntry> {
    const existing = entries.get(threadId);
    if (existing && existing.initialized) return existing;
    const outcome = await connect(threadId);
    if (!outcome.ok) {
      throw typedError(
        outcome.code ?? "connect_failed",
        outcome.message ?? "could not connect to the cloud thread",
      );
    }
    return entryFor(threadId);
  }

  /// Returns the live connection for a thread, connecting only when there is
  /// none. When the connection is already initialized the entry is returned
  /// synchronously (no await), so callers can send in the same tick.
  function readyEntry(threadId: string): ConnectionEntry | Promise<ConnectionEntry> {
    const existing = entries.get(threadId);
    if (existing && existing.initialized) return existing;
    return ensureEntry(threadId);
  }

  async function request<T>(threadId: string, method: string, params?: unknown): Promise<T> {
    const ready = readyEntry(threadId);
    const entry = ready instanceof Promise ? await ready : ready;
    return (await sendRequest(entry, method, params)) as T;
  }

  async function notify(threadId: string, method: string, params?: unknown) {
    const ready = readyEntry(threadId);
    const entry = ready instanceof Promise ? await ready : ready;
    sendNotify(entry, method, params);
  }

  function resolveServerRequest(requestId: string | number): PendingServerRequest | null {
    const key = String(requestId);
    const owner = pendingServerRequests.get(key);
    if (!owner) return null;
    pendingServerRequests.delete(key);
    return owner;
  }

  async function respondToServerRequest(requestId: string | number, result: unknown) {
    const owner = resolveServerRequest(requestId);
    if (!owner) return false;
    const entry = entries.get(owner.threadId);
    if (!entry) return false;
    if (!entry.initialized) await entry.readyPromise;
    entry.socket.send(JSON.stringify({ id: owner.requestId, result }));
    return true;
  }

  async function rejectServerRequest(
    requestId: string | number,
    message: string,
    code = -32601,
  ) {
    const owner = resolveServerRequest(requestId);
    if (!owner) return false;
    const entry = entries.get(owner.threadId);
    if (!entry) return false;
    if (!entry.initialized) await entry.readyPromise;
    entry.socket.send(JSON.stringify({ id: owner.requestId, error: { code, message } }));
    return true;
  }

  function status() {
    return {
      threadIds: [...entries.keys()],
      connections: [...entries.entries()].map(([threadId, entry]) => ({
        threadId,
        connected: entry.socket.readyState === WS_OPEN && entry.initialized,
      })),
    };
  }

  return {
    connect,
    disconnect,
    disconnectAll,
    status,
    request,
    notify,
    respondToServerRequest,
    rejectServerRequest,
  };
}

export function normalizeThreadReadResponse(response: unknown): {
  thread: unknown;
  effectiveInitContext?: unknown;
} {
  const record = (response ?? {}) as Record<string, unknown>;
  return {
    ...record,
    thread: record.thread ? normalizeThread(record.thread) : null,
  };
}
