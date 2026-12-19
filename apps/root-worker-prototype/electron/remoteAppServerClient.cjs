// Remote app-server client: the same event/request surface as the local
// `AppServerClient`, but carried over one authenticated WebSocket instead of a
// stdio child process.
//
// The control service mints a short-lived ticket per instance; the caller passes
// the ready-to-connect `wsUrl` (already carrying `?jwt_token=`) and `ticket`
// (sent as `Authorization: Bearer <ticket>`). This client never caches or
// refreshes the ticket: reconnecting is the registry's job, and an expired
// ticket surfaces as a typed connection failure rather than a silent retry.

const { errorMessage } = require("./errorMessage.cjs");

const { EventEmitter } = require("node:events");

const CONNECT_TIMEOUT_MS = 10_000;
const INITIALIZE_TIMEOUT_MS = 10_000;
const CLIENT_INFO = {
  name: "root_worker_prototype_electron",
  title: "Root Worker Prototype",
  version: "0.1.0",
};
const WS_OPEN = 1;

function typedConnectionError(code, message) {
  const error = new Error(message);
  error.connectionCode = code;
  return error;
}

class RemoteAppServerClient extends EventEmitter {
  constructor(options = {}) {
    super();
    this.wsUrl = options.wsUrl;
    this.authToken = options.authToken ?? null;
    this.threadId = options.threadId ?? null;
    this.webSocketImpl = options.webSocketImpl ?? globalThis.WebSocket;
    this.connectTimeoutMs = options.connectTimeoutMs ?? CONNECT_TIMEOUT_MS;
    this.initializeTimeoutMs =
      options.initializeTimeoutMs ?? INITIALIZE_TIMEOUT_MS;
    this.socket = null;
    this.lastExit = null;
    this.pending = new Map();
    this.nextRequestId = 1;
    this.stopping = false;
    this.initialized = false;
    this.resetReadyPromise();
    if (options.autoStart !== false) {
      void this.start().catch((error) => {
        this.readyReject(error instanceof Error ? error : new Error(String(error)));
      });
    }
  }

  resetReadyPromise() {
    this.readyPromise = new Promise((resolve, reject) => {
      this.readyResolve = resolve;
      this.readyReject = reject;
    });
    // Callers that never await `ready()` must not crash on a connection error.
    this.readyPromise.catch(() => {});
  }

  async ready() {
    return this.readyPromise;
  }

  get status() {
    return {
      connected: this.isSocketOpen(),
      remote: true,
      threadId: this.threadId,
      pid: null,
      ...(!this.isSocketOpen() && this.lastExit ? { lastExit: this.lastExit } : {}),
    };
  }

  isSocketOpen() {
    return Boolean(this.socket && this.socket.readyState === WS_OPEN);
  }

  async start() {
    if (typeof this.webSocketImpl !== "function") {
      throw typedConnectionError(
        "websocket_unavailable",
        "This runtime has no built-in WebSocket implementation",
      );
    }
    if (typeof this.wsUrl !== "string" || !this.wsUrl) {
      throw typedConnectionError("invalid_url", "remote app-server URL is missing");
    }
    const headers = {};
    if (this.authToken) {
      headers.Authorization = `Bearer ${this.authToken}`;
    }
    let socket;
    try {
      socket = new this.webSocketImpl(this.wsUrl, { headers });
    } catch (error) {
      const failure = typedConnectionError(
        "connect_failed",
        errorMessage(error),
      );
      this.readyReject(failure);
      throw failure;
    }
    this.socket = socket;
    this.stopping = false;

    const connectTimer = setTimeout(() => {
      if (this.socket === socket && !this.isSocketOpen()) {
        this.failConnection(
          socket,
          typedConnectionError("connect_timeout", "Timed out connecting to the remote app-server"),
          { closeSocket: true },
        );
      }
    }, this.connectTimeoutMs);
    connectTimer.unref?.();

    socket.addEventListener("open", () => {
      clearTimeout(connectTimer);
      if (this.socket !== socket) {
        return;
      }
      this.emit("status", this.status);
      void this.initialize();
    });
    socket.addEventListener("message", (event) => {
      if (this.socket !== socket) {
        return;
      }
      this.handleRawData(event?.data);
    });
    socket.addEventListener("error", () => {
      // The close event that follows carries the actionable facts; the error
      // event itself has no stable code across runtimes.
    });
    socket.addEventListener("close", (event) => {
      clearTimeout(connectTimer);
      if (this.socket !== socket) {
        return;
      }
      const code = typeof event?.code === "number" ? event.code : null;
      const reason = typeof event?.reason === "string" ? event.reason : "";
      this.failConnection(socket, null, {
        closeSocket: false,
        code,
        reason: reason || "connection closed",
      });
    });
  }

  /// Rejects pending requests, records typed exit facts, and (optionally)
  /// closes the socket. A late close after `stop()` is not an unexpected exit.
  failConnection(socket, error, options = {}) {
    if (this.socket !== socket) {
      return;
    }
    this.socket = null;
    const reason =
      options.reason ??
      (error instanceof Error ? error.message : "remote app-server connection failed");
    const failure =
      error ??
      typedConnectionError(
        options.code === 4401 || options.code === 1008 ? "unauthorized" : "connection_closed",
        reason,
      );
    this.rejectPendingRequests(failure);
    this.lastExit = {
      code: options.code ?? null,
      reason,
      at: Date.now(),
      expected: this.stopping,
      remote: true,
      threadId: this.threadId,
    };
    if (options.closeSocket) {
      try {
        socket.close();
      } catch {
        // Already closing.
      }
    }
    if (!this.stopping) {
      this.readyReject(failure);
    }
    this.emit("exit", { ...this.lastExit });
    this.emit("status", { ...this.status, reason });
  }

  rejectPendingRequests(error) {
    for (const pending of this.pending.values()) {
      pending.reject(error);
    }
    this.pending.clear();
  }

  async stop(reason = "remote app-server stop requested") {
    this.stopping = true;
    const socket = this.socket;
    this.socket = null;
    this.rejectPendingRequests(new Error(`remote app-server stopping: ${reason}`));
    if (socket) {
      try {
        socket.close(1000, reason);
      } catch {
        // Best effort; the socket may already be closed.
      }
    }
    return { ok: true };
  }

  async request(method, params) {
    if (method !== "initialize") {
      await this.ready();
    }
    return this.sendRequest(method, params);
  }

  async notify(method, params) {
    if (method !== "initialized") {
      await this.ready();
    }
    this.write({ method, params });
  }

  async respondToServerRequest(id, result) {
    await this.ready();
    this.write({ id, result });
  }

  async rejectServerRequest(id, message, code = -32601) {
    await this.ready();
    this.write({ id, error: { code, message } });
  }

  async initialize() {
    const timer = setTimeout(() => {
      const error = typedConnectionError(
        "initialize_timeout",
        "Timed out waiting for the remote app-server initialize response",
      );
      this.readyReject(error);
      const socket = this.socket;
      if (socket) {
        this.failConnection(socket, error, { closeSocket: true });
      }
    }, this.initializeTimeoutMs);
    timer.unref?.();
    try {
      const initializeResult = await this.sendRequest("initialize", {
        clientInfo: CLIENT_INFO,
        capabilities: {
          experimentalApi: true,
        },
      });
      clearTimeout(timer);
      await this.notify("initialized", {});
      this.initialized = true;
      this.readyResolve();
      this.emit("status", { ...this.status, initializeResult });
    } catch (error) {
      clearTimeout(timer);
      this.readyReject(error instanceof Error ? error : new Error(String(error)));
    }
  }

  write(message) {
    const socket = this.socket;
    if (!socket || socket.readyState !== WS_OPEN) {
      throw typedConnectionError(
        "not_connected",
        "remote app-server connection is not open",
      );
    }
    socket.send(JSON.stringify(message));
  }

  sendRequest(method, params) {
    const id = this.nextRequestId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      try {
        this.write({ id, method, params });
      } catch (error) {
        this.pending.delete(id);
        reject(error);
      }
    });
  }

  handleRawData(data) {
    if (typeof data === "string") {
      this.parseAndHandle(data);
      return;
    }
    if (typeof Buffer !== "undefined" && Buffer.isBuffer(data)) {
      this.parseAndHandle(data.toString("utf8"));
      return;
    }
    if (data instanceof ArrayBuffer) {
      this.parseAndHandle(Buffer.from(data).toString("utf8"));
      return;
    }
    if (ArrayBuffer.isView(data)) {
      this.parseAndHandle(
        Buffer.from(data.buffer, data.byteOffset, data.byteLength).toString("utf8"),
      );
      return;
    }
    if (data && typeof data.text === "function") {
      void data.text().then(
        (text) => this.parseAndHandle(text),
        () => {},
      );
    }
  }

  parseAndHandle(line) {
    if (typeof line !== "string" || !line.trim()) {
      return;
    }
    let message;
    try {
      message = JSON.parse(line);
    } catch {
      return;
    }
    this.handleMessage(message);
  }

  handleMessage(message) {
    if (!message || typeof message !== "object") {
      return;
    }

    if (
      (typeof message.id === "number" || typeof message.id === "string") &&
      typeof message.method === "string"
    ) {
      this.emit("request", {
        id: message.id,
        method: message.method,
        params: message.params,
      });
      return;
    }

    if (
      typeof message.id === "number" &&
      Object.prototype.hasOwnProperty.call(message, "result")
    ) {
      const pending = this.pending.get(message.id);
      if (!pending) {
        return;
      }
      this.pending.delete(message.id);
      pending.resolve(message.result);
      return;
    }

    if (
      typeof message.id === "number" &&
      Object.prototype.hasOwnProperty.call(message, "error")
    ) {
      const pending = this.pending.get(message.id);
      if (!pending) {
        return;
      }
      this.pending.delete(message.id);
      const errorPayload = message.error ?? {};
      const error = new Error(
        `remote app-server request failed (${errorPayload.code ?? "unknown"}): ${errorPayload.message ?? "unknown error"}`,
      );
      error.rpcCode = errorPayload.code;
      error.rpcMessage = errorPayload.message;
      const configCode = errorPayload.data?.config_write_error_code;
      if (
        [
          "configLayerReadonly",
          "configVersionConflict",
          "configValidationError",
          "configPathNotFound",
          "configSchemaUnknownKey",
          "userLayerNotFound",
        ].includes(configCode)
      ) {
        error.configWriteErrorCode = configCode;
      }
      pending.reject(error);
      return;
    }

    if (typeof message.method === "string") {
      this.emit("notification", {
        method: message.method,
        params: message.params,
      });
    }
  }
}

module.exports = {
  RemoteAppServerClient,
  CLIENT_INFO,
};
