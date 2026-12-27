"use strict";

const { errorMessage } = require("./errorMessage.cjs");

// Stable loopback MCP endpoint owned by Electron Main.
//
// app-server is configured once, at spawn, with a URL and bearer token. The
// helper itself is started on demand and stopped when idle, so its random port
// and token cannot be the app-server's configuration. This proxy is that
// stable endpoint: it forwards `POST /mcp` to the currently admitted helper,
// starting it first if needed, and releases the helper after an idle window.
//
// The proxy holds only supervision state (in-flight count, idle timer). It
// stores no Computer Use semantics and no thread/turn state.

const crypto = require("node:crypto");
const http = require("node:http");

const {
  COMPUTER_USE_HTTP_TOKEN_ENV,
  COMPUTER_USE_HTTP_URL_ENV,
} = require("./computerUseHttpSupervisor.cjs");

const COMPUTER_USE_HTTP_HOST = "127.0.0.1";
const COMPUTER_USE_HTTP_PATH = "/mcp";
const DEFAULT_IDLE_TIMEOUT_MS = 10 * 60 * 1_000;
const DEFAULT_REQUEST_TIMEOUT_MS = 120_000;
const MAX_BODY_BYTES = 1024 * 1024;
// Bound for draining `server.close()` during stop: a socket accepted between
// the close request and the destroy sweep must not be able to wedge quit.
const DEFAULT_STOP_CLOSE_TIMEOUT_MS = 1_000;

function createComputerUseHttpProxy({
  supervisor,
  logger = console,
  idleTimeoutMs = DEFAULT_IDLE_TIMEOUT_MS,
  requestTimeoutMs = DEFAULT_REQUEST_TIMEOUT_MS,
  stopCloseTimeoutMs = DEFAULT_STOP_CLOSE_TIMEOUT_MS,
  randomToken = () => crypto.randomBytes(32).toString("base64url"),
  createServer = http.createServer,
  requestUpstream = http.request,
  setTimeoutFn = setTimeout,
  clearTimeoutFn = clearTimeout,
} = {}) {
  if (!supervisor || typeof supervisor.start !== "function") {
    throw new Error("Computer Use HTTP proxy requires a supervisor");
  }
  if (!Number.isFinite(idleTimeoutMs) || idleTimeoutMs < 0) {
    throw new Error("Computer Use HTTP proxy idle timeout must be non-negative");
  }

  let server = null;
  let starting = null;
  let endpoint = null;
  let token = null;
  let inFlight = 0;
  let idleTimer = null;
  let stopped = false;
  const sockets = new Set();

  function clearIdleTimer() {
    if (idleTimer) {
      clearTimeoutFn(idleTimer);
      idleTimer = null;
    }
  }

  function scheduleIdleRelease() {
    clearIdleTimer();
    if (stopped || idleTimeoutMs === 0 || inFlight > 0) {
      return;
    }
    idleTimer = setTimeoutFn(() => {
      idleTimer = null;
      void releaseIdleHelper();
    }, idleTimeoutMs);
    idleTimer.unref?.();
  }

  async function releaseIdleHelper() {
    if (stopped || inFlight > 0) {
      return;
    }
    try {
      await supervisor.stop();
    } catch (error) {
      logger.error?.(
        "[prototype] Computer Use helper idle stop failed",
        errorMessage(error),
      );
      // A failed stop retains the child handle; keep the proxy usable and
      // retry the release after the next idle window instead of hot-looping.
      scheduleIdleRelease();
    }
  }

  function authorized(request) {
    const header = request.headers.authorization;
    if (typeof header !== "string" || typeof token !== "string") {
      return false;
    }
    const provided = Buffer.from(header);
    const expected = Buffer.from(`Bearer ${token}`);
    return (
      provided.length === expected.length &&
      crypto.timingSafeEqual(provided, expected)
    );
  }

  function respondJson(response, status, body) {
    if (response.headersSent || response.destroyed) {
      return;
    }
    const payload = Buffer.from(JSON.stringify(body));
    response.writeHead(status, {
      "Content-Type": "application/json",
      "Content-Length": String(payload.length),
      Connection: "close",
    });
    response.end(payload);
  }

  async function readBody(request) {
    const declared = Number(request.headers["content-length"]);
    if (Number.isFinite(declared) && declared > MAX_BODY_BYTES) {
      const error = new Error("request body too large");
      error.code = "body-too-large";
      throw error;
    }
    const chunks = [];
    let size = 0;
    let timedOut = false;
    let timer = null;
    if (requestTimeoutMs > 0) {
      timer = setTimeout(() => {
        timedOut = true;
        request.destroy(new Error("request body timed out"));
      }, requestTimeoutMs);
      timer.unref?.();
    }
    try {
      for await (const chunk of request) {
        size += chunk.length;
        if (size > MAX_BODY_BYTES) {
          const error = new Error("request body too large");
          error.code = "body-too-large";
          throw error;
        }
        chunks.push(chunk);
      }
    } catch (error) {
      if (timedOut) {
        const timeoutError = new Error("request body timed out");
        timeoutError.code = "body-timeout";
        throw timeoutError;
      }
      throw error;
    } finally {
      if (timer) {
        clearTimeout(timer);
      }
    }
    return Buffer.concat(chunks);
  }

  function forwardToHelper({ body, request, response, environment }) {
    const target = environment[COMPUTER_USE_HTTP_URL_ENV];
    const helperToken = environment[COMPUTER_USE_HTTP_TOKEN_ENV];
    const headers = {
      "Content-Type": request.headers["content-type"] ?? "application/json",
      "Content-Length": String(body.length),
      Authorization: `Bearer ${helperToken}`,
    };
    if (request.headers.accept) {
      headers.Accept = request.headers.accept;
    }
    let settled = false;
    const settle = () => {
      if (settled) {
        return;
      }
      settled = true;
      inFlight = Math.max(0, inFlight - 1);
      scheduleIdleRelease();
    };
    let upstream;
    let upstreamResponse = null;
    let clientAborted = false;
    const destroyUpstream = () => {
      if (upstreamResponse && !upstreamResponse.destroyed) {
        upstreamResponse.destroy();
      }
      if (upstream && !upstream.destroyed) {
        upstream.destroy();
      }
    };
    // The client (or the response stream) went away before the helper
    // exchange finished: stop talking to the helper and release the idle
    // clock right away instead of waiting for the helper to notice.
    const onResponseClose = () => {
      if (!response.writableEnded) {
        clientAborted = true;
        destroyUpstream();
      }
      settle();
    };
    response.once("close", onResponseClose);
    if (response.destroyed) {
      settle();
      return;
    }
    try {
      upstream = requestUpstream(
        target,
        {
          method: "POST",
          headers,
          timeout: requestTimeoutMs,
        },
        (incoming) => {
          upstreamResponse = incoming;
          if (response.destroyed || response.writableEnded) {
            incoming.resume();
            settle();
            return;
          }
          const responseHeaders = {};
          for (const [name, value] of Object.entries(incoming.headers)) {
            if (name === "connection" || name === "transfer-encoding") {
              continue;
            }
            if (value !== undefined) {
              responseHeaders[name] = value;
            }
          }
          response.writeHead(incoming.statusCode ?? 502, responseHeaders);
          // The helper died mid-response: the pipe never ends the downstream
          // response on its own, so destroy it so the client sees the failure
          // instead of hanging until its own timeout.
          const onUpstreamFailure = () => {
            if (!response.writableEnded && !response.destroyed) {
              response.destroy();
            }
            settle();
          };
          incoming.once("error", onUpstreamFailure);
          incoming.once("aborted", onUpstreamFailure);
          incoming.once("close", () => {
            if (!incoming.complete) {
              onUpstreamFailure();
            } else {
              settle();
            }
          });
          incoming.pipe(response);
          incoming.once("end", settle);
        },
      );
    } catch (error) {
      logger.error?.(
        "[prototype] Computer Use helper request could not be issued",
        errorMessage(error),
      );
      respondJson(response, 502, { error: "computer_use_helper_unavailable" });
      settle();
      return;
    }
    upstream.once("timeout", () => {
      upstream.destroy(new Error("Computer Use helper request timed out"));
    });
    upstream.once("error", (error) => {
      if (!clientAborted) {
        logger.error?.(
          "[prototype] Computer Use helper request failed",
          errorMessage(error),
        );
      }
      if (!response.headersSent) {
        respondJson(response, 502, {
          error: "computer_use_helper_unavailable",
        });
      } else if (!response.writableEnded && !response.destroyed) {
        response.destroy();
      }
      settle();
    });
    upstream.end(body);
  }

  async function handleMcpRequest(request, response) {
    if (!authorized(request)) {
      respondJson(response, 401, { error: "unauthorized" });
      return;
    }
    inFlight += 1;
    clearIdleTimer();
    let body;
    try {
      body = await readBody(request);
    } catch (error) {
      inFlight = Math.max(0, inFlight - 1);
      scheduleIdleRelease();
      const status =
        error?.code === "body-too-large"
          ? 413
          : error?.code === "body-timeout"
            ? 408
            : 400;
      respondJson(
        response,
        status,
        { error: error?.code ?? "invalid_request" },
      );
      return;
    }
    if (response.destroyed) {
      inFlight = Math.max(0, inFlight - 1);
      scheduleIdleRelease();
      return;
    }
    let environment;
    try {
      // Concurrent requests share the supervisor's single admission, so a
      // burst starts exactly one helper.
      environment = await supervisor.start();
    } catch (error) {
      inFlight = Math.max(0, inFlight - 1);
      scheduleIdleRelease();
      logger.error?.(
        "[prototype] Computer Use helper start failed",
        errorMessage(error),
      );
      respondJson(response, 503, { error: "computer_use_helper_unavailable" });
      return;
    }
    if (response.destroyed) {
      inFlight = Math.max(0, inFlight - 1);
      scheduleIdleRelease();
      return;
    }
    forwardToHelper({ body, request, response, environment });
  }

  function handleRequest(request, response) {
    if (stopped) {
      if (response.headersSent || response.destroyed) {
        return;
      }
      response.writeHead(503, { "Content-Length": "0", Connection: "close" });
      response.end();
      return;
    }
    // Mirror the helper: only `POST /mcp` is served. In particular the
    // optional GET SSE stream gets the same 400 "no common stream" the helper
    // returns, so rmcp downgrades it instead of treating it as an expired
    // session.
    if (request.method !== "POST" || request.url !== COMPUTER_USE_HTTP_PATH) {
      if (response.headersSent || response.destroyed) {
        return;
      }
      response.writeHead(400, { "Content-Length": "0", Connection: "close" });
      response.end();
      return;
    }
    void handleMcpRequest(request, response);
  }

  async function start() {
    if (server && endpoint) {
      return endpoint;
    }
    if (starting) {
      return starting;
    }
    // A failed quit leaves the app running after `stop()` closed the listener.
    // Reopen on the same port and token so the already-spawned app-server keeps
    // talking to the endpoint it was configured with.
    stopped = false;
    starting = (async () => {
      const nextToken = endpoint?.token ?? randomToken();
      if (typeof nextToken !== "string" || nextToken.length < 32) {
        throw new Error("Computer Use HTTP proxy bearer token is too short");
      }
      const created = createServer(handleRequest);
      created.on("connection", (socket) => {
        sockets.add(socket);
        socket.once("close", () => sockets.delete(socket));
      });
      await new Promise((resolve, reject) => {
        const onError = (error) => {
          created.removeListener("listening", onListening);
          reject(error);
        };
        const onListening = () => {
          created.removeListener("error", onError);
          resolve();
        };
        created.once("error", onError);
        created.once("listening", onListening);
        created.listen({
          host: COMPUTER_USE_HTTP_HOST,
          port: endpoint?.port ?? 0,
          exclusive: true,
        });
      });
      const address = created.address();
      const port = typeof address === "object" && address ? address.port : null;
      if (!Number.isInteger(port) || port < 1) {
        created.close();
        throw new Error("Computer Use HTTP proxy received an invalid port");
      }
      if (stopped) {
        // `stop()` raced the listen: do not resurrect a closed proxy.
        await new Promise((resolve) => created.close(() => resolve()));
        throw new Error("Computer Use HTTP proxy was stopped while starting");
      }
      server = created;
      token = nextToken;
      endpoint ??= {
        url: `http://${COMPUTER_USE_HTTP_HOST}:${port}${COMPUTER_USE_HTTP_PATH}`,
        token: nextToken,
        port,
      };
      return endpoint;
    })();
    try {
      return await starting;
    } finally {
      starting = null;
    }
  }

  async function stop() {
    stopped = true;
    clearIdleTimer();
    const exactServer = server;
    server = null;
    if (exactServer) {
      // Start closing first, then destroy the sockets: anything accepted in
      // between is still tracked in `sockets` and swept below, so `close()`
      // cannot be left waiting on a connection nobody destroys.
      const closed = new Promise((resolve) => {
        try {
          exactServer.close(() => resolve());
        } catch {
          resolve();
        }
      });
      for (const socket of sockets) {
        socket.destroy();
      }
      sockets.clear();
      exactServer.closeAllConnections?.();
      await Promise.race([
        closed,
        new Promise((resolve) => {
          const timer = setTimeoutFn(resolve, stopCloseTimeoutMs);
          timer.unref?.();
        }),
      ]);
    } else {
      for (const socket of sockets) {
        socket.destroy();
      }
      sockets.clear();
    }
    return { stopped: true };
  }

  return {
    start,
    stop,
    get url() {
      return endpoint?.url ?? null;
    },
    get token() {
      return token;
    },
  };
}

function idleTimeoutMsFromEnvironment(environment = process.env) {
  const raw = environment.MORPHEUS_COMPUTER_USE_IDLE_TIMEOUT_SEC;
  if (raw === undefined || raw === "") {
    return DEFAULT_IDLE_TIMEOUT_MS;
  }
  const seconds = Number(raw);
  if (!Number.isFinite(seconds) || seconds < 0) {
    return DEFAULT_IDLE_TIMEOUT_MS;
  }
  return Math.round(seconds * 1_000);
}

// `MORPHEUS_COMPUTER_USE_DISABLED=1` is the single off switch: no helper, no
// proxy, and app-server drops the MCP server.
function isComputerUseDisabled(environment = process.env) {
  return environment.MORPHEUS_COMPUTER_USE_DISABLED === "1";
}

module.exports = {
  DEFAULT_IDLE_TIMEOUT_MS,
  createComputerUseHttpProxy,
  idleTimeoutMsFromEnvironment,
  isComputerUseDisabled,
};
