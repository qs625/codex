"use strict";

const { spawn } = require("node:child_process");
const { EventEmitter } = require("node:events");
const { DEFAULT_PROMPT_IDLE_MS } = require("./acpShared.cjs");

const DEFAULT_TIMEOUTS = {
  initializeMs: 60_000,
  newSessionMs: 60_000,
  promptIdleMs: DEFAULT_PROMPT_IDLE_MS,
  resumeMs: 60_000,
  closeMs: 5_000,
};

const MAX_STDERR_CHARS = 8_000;
/// Upper bound on one buffered stdout line. A child that never emits a
/// newline (or a runaway adapter) must not grow `stdoutBuffer` without bound:
/// an oversized line is dropped up to its terminating newline and reported
/// without echoing its contents.
const MAX_STDOUT_LINE_CHARS = 16 * 1024 * 1024;
/// Slack above the line cap for the partially-buffered (not yet
/// newline-terminated) stdout, so the whole buffer stays bounded too.
const MAX_STDOUT_BUFFER_SLACK_CHARS = 64 * 1024;
const SECRET_PATTERNS = [
  /Bearer\s+[A-Za-z0-9._~+/=-]+/gi,
  /("?(?:token|authorization|adminToken|accessToken|refreshToken)"?\s*[:=]\s*"?)[^"\s,}]+/gi,
  // `x-api-key: …` / `"x-api-key":"…"` and bare `…_TOKEN=…` / `…_KEY=…`
  // (e.g. MORPHEUS_BROWSER_MCP_ADMIN_TOKEN=…, ANTHROPIC_API_KEY=…). The
  // named-field pattern above only matches exact keys, so a prefixed name
  // would otherwise survive redaction when it is not a known literal secret.
  /("?x-api-key"?\s*[:=]\s*"?)[^"\s,}]+/gi,
  /(\b[A-Z][A-Z0-9_]*(?:TOKEN|API_KEY|SECRET)\s*[:=]\s*"?)[^"\s,}]+/g,
];

function acpError(code, message, extra = {}) {
  const error = new Error(message);
  error.code = code;
  Object.assign(error, extra);
  return error;
}

function redactSecrets(value, secrets = []) {
  let text = typeof value === "string" ? value : String(value ?? "");
  for (const secret of secrets) {
    if (typeof secret !== "string" || !secret) continue;
    text = text.split(secret).join("[redacted]");
  }
  for (const pattern of SECRET_PATTERNS) {
    text = text.replace(pattern, (match, prefix) =>
      prefix ? `${prefix}[redacted]` : "Bearer [redacted]",
    );
  }
  return text;
}

function createAcpClient({
  command,
  args = [],
  cwd,
  env,
  timeouts = {},
  onNotification = () => {},
  onPermissionRequest = () => {},
  onUnexpectedRequest = () => {},
  onExit = () => {},
  onStderr = () => {},
  warn = (...args) => console.warn(...args),
  spawnImpl = spawn,
  secrets = [],
  clientInfo = { name: "morpheus-desktop", version: "0.1.0" },
  maxStdoutLineChars = MAX_STDOUT_LINE_CHARS,
} = {}) {
  if (typeof command !== "string" || !command.trim()) {
    throw new Error("createAcpClient requires a command");
  }
  if (typeof cwd !== "string" || !cwd.trim()) {
    throw new Error("createAcpClient requires a cwd");
  }

  const limits = { ...DEFAULT_TIMEOUTS, ...timeouts };
  const child = spawnImpl(command, args, {
    cwd,
    env: { ...env },
    stdio: ["pipe", "pipe", "pipe"],
  });
  const pending = new Map();
  const requestTimeouts = new Map();
  const clientSecrets = [...secrets];
  let nextRequestId = 1;
  let stdoutBuffer = "";
  let stderrTail = "";
  let closed = false;
  let closing = false;
  let exited = false;
  let exitFacts = null;
  let closePromise = null;

  function rememberSecret(value) {
    if (typeof value === "string" && value && !clientSecrets.includes(value)) {
      clientSecrets.push(value);
    }
  }

  function write(message) {
    if (closed || exited || !child.stdin || child.stdin.destroyed) {
      throw acpError("acp_transport_closed", "ACP adapter stdin is closed");
    }
    const line = `${JSON.stringify(message)}\n`;
    child.stdin.write(line);
  }

  function clearPending(requestId, error) {
    const entry = pending.get(requestId);
    if (!entry) return false;
    pending.delete(requestId);
    const timer = requestTimeouts.get(requestId);
    if (timer) {
      clearTimeout(timer);
      requestTimeouts.delete(requestId);
    }
    entry.reject(error);
    return true;
  }

  function sendRequest(method, params, { timeoutMs, phase = method, onActivity } = {}) {
    const id = nextRequestId++;
    return new Promise((resolve, reject) => {
      const entry = {
        method,
        phase,
        resolve: (value) => {
          const timer = requestTimeouts.get(id);
          if (timer) clearTimeout(timer);
          requestTimeouts.delete(id);
          resolve(value);
        },
        reject: (error) => {
          const timer = requestTimeouts.get(id);
          if (timer) clearTimeout(timer);
          requestTimeouts.delete(id);
          reject(error);
        },
      };
      pending.set(id, entry);
      try {
        write({ jsonrpc: "2.0", id, method, params });
      } catch (error) {
        pending.delete(id);
        reject(error);
        return;
      }
      const effectiveTimeout =
        typeof timeoutMs === "number" && timeoutMs > 0 ? timeoutMs : null;
      if (effectiveTimeout) {
        const arm = () => {
          const previous = requestTimeouts.get(id);
          if (previous) clearTimeout(previous);
          const timer = setTimeout(() => {
            if (!pending.has(id)) return;
            pending.delete(id);
            requestTimeouts.delete(id);
            const error = acpError(
              "acp_timeout",
              `${method} timed out after ${Math.ceil(effectiveTimeout / 1000)}s`,
              { phase, timeoutMs: effectiveTimeout, timedOut: true },
            );
            entry.reject(error);
          }, effectiveTimeout);
          timer.unref?.();
          requestTimeouts.set(id, timer);
        };
        arm();
        if (typeof onActivity === "function") {
          entry.touch = arm;
        }
      }
    });
  }

  function sendNotification(method, params) {
    write({ jsonrpc: "2.0", method, params });
  }

  function respond(id, result) {
    write({ jsonrpc: "2.0", id, result });
  }

  function reject(id, message, code = -32601) {
    write({
      jsonrpc: "2.0",
      id,
      error: { code, message },
    });
  }

  function touchActiveRequests() {
    for (const entry of pending.values()) {
      if (typeof entry.touch === "function") entry.touch();
    }
  }

  function handleResponse(message) {
    const entry = pending.get(message.id);
    if (!entry) return;
    pending.delete(message.id);
    if (message.error) {
      const messageText =
        typeof message.error?.message === "string"
          ? redactSecrets(message.error.message, clientSecrets)
          : "ACP JSON-RPC error";
      entry.reject(
        acpError("acp_rpc_error", messageText, {
          phase: entry.phase,
          rpcCode: message.error.code,
          rpcMessage: messageText,
        }),
      );
      return;
    }
    entry.resolve(message.result ?? {});
  }

  function handleIncomingRequest(message) {
    const params = message.params && typeof message.params === "object"
      ? message.params
      : {};
    if (message.method === "session/request_permission") {
      Promise.resolve()
        .then(() => onPermissionRequest({ id: message.id, params }))
        .then((result) => {
          if (closed || exited) return;
          respond(
            message.id,
            result && typeof result === "object"
              ? result
              : { outcome: { outcome: "cancelled" } },
          );
        })
        .catch((error) => {
          if (closed || exited) return;
          try {
            respond(message.id, { outcome: { outcome: "cancelled" } });
          } catch {
            // The adapter may have exited while the permission was pending.
          }
          warn(
            "[acp] permission request failed",
            redactSecrets(error?.message ?? error, clientSecrets),
          );
        });
      return;
    }
    Promise.resolve()
      .then(() => onUnexpectedRequest({ id: message.id, method: message.method, params }))
      .catch(() => {});
    reject(message.id, `client does not implement ${message.method}`, -32601);
  }

  function handleLine(line) {
    if (!line.trim()) return;
    let message;
    try {
      message = JSON.parse(line);
    } catch {
      warn("[acp] ignored non-JSON stdout line");
      return;
    }
    if (!message || typeof message !== "object") return;

    if (message.method) {
      if (message.id !== undefined && message.id !== null) {
        handleIncomingRequest(message);
        return;
      }
      if (message.method === "session/update") {
        touchActiveRequests();
        try {
          onNotification(message.params ?? {}, message.method);
        } catch (error) {
          warn(
            "[acp] notification handler failed",
            redactSecrets(error?.message ?? error, clientSecrets),
          );
        }
        return;
      }
      try {
        onNotification(message.params ?? {}, message.method);
      } catch (error) {
        warn(
          "[acp] notification handler failed",
          redactSecrets(error?.message ?? error, clientSecrets),
        );
      }
      return;
    }

    if (message.id !== undefined && message.id !== null) {
      handleResponse(message);
    }
  }

  child.stdout.setEncoding("utf8");
  const stdoutBufferCap = maxStdoutLineChars + MAX_STDOUT_BUFFER_SLACK_CHARS;
  let droppingOversizedLine = false;
  child.stdout.on("data", (chunk) => {
    let incoming = String(chunk);
    while (incoming.length > 0) {
      if (droppingOversizedLine) {
        // Discard everything up to and including the oversized line's newline.
        const newline = incoming.indexOf("\n");
        if (newline < 0) return;
        droppingOversizedLine = false;
        incoming = incoming.slice(newline + 1);
        continue;
      }
      const newline = incoming.indexOf("\n");
      if (newline < 0) {
        stdoutBuffer += incoming;
        if (stdoutBuffer.length > stdoutBufferCap) {
          // The partial line alone exceeds the hard cap: drop it and swallow
          // input until the next newline so parsing resumes cleanly.
          stdoutBuffer = "";
          droppingOversizedLine = true;
          warn("[acp] dropped oversized stdout line");
        }
        return;
      }
      const piece = incoming.slice(0, newline);
      incoming = incoming.slice(newline + 1);
      if (stdoutBuffer.length + piece.length > maxStdoutLineChars) {
        stdoutBuffer = "";
        warn("[acp] dropped oversized stdout line");
        continue;
      }
      const line = stdoutBuffer + piece;
      stdoutBuffer = "";
      handleLine(line);
    }
  });

  child.stderr.setEncoding("utf8");
  child.stderr.on("data", (chunk) => {
    const redacted = redactSecrets(chunk, clientSecrets);
    stderrTail = `${stderrTail}${redacted}`.slice(-MAX_STDERR_CHARS);
    try {
      onStderr(redacted);
    } catch {
      // Diagnostics must not affect the ACP connection.
    }
  });

  function markExited(code, signal, error) {
    if (exited) return;
    exited = true;
    closed = true;
    exitFacts = { code, signal, error: error ?? null };
    const reason = error
      ? redactSecrets(error.message ?? error, clientSecrets)
      : `ACP adapter exited (code=${code ?? "null"}, signal=${signal ?? "null"})`;
    const failure = acpError(
      closing ? "acp_closed" : "acp_process_exited",
      reason,
      { exitCode: code, signal, stderrTail },
    );
    for (const id of [...pending.keys()]) {
      clearPending(id, failure);
    }
    try {
      onExit({ ...exitFacts, stderrTail, closing });
    } catch {
      // Exit handling must not throw from an EventEmitter callback.
    }
  }

  child.on("error", (error) => {
    markExited(null, null, error);
  });
  child.on("exit", (code, signal) => {
    markExited(code, signal, null);
  });
  child.stdin.on("error", (error) => {
    if (!closing) {
      markExited(null, null, error);
    }
  });

  async function initialize() {
    return sendRequest(
      "initialize",
      {
        protocolVersion: 1,
        clientCapabilities: {},
        clientInfo,
      },
      { timeoutMs: limits.initializeMs, phase: "initialize" },
    );
  }

  async function close({ sendSessionClose = true } = {}) {
    if (closePromise) return closePromise;
    closing = true;
    closePromise = (async () => {
      if (exited) return;
      if (sendSessionClose) {
        try {
          await sendRequest("session/close", { sessionId: "" }, {
            timeoutMs: limits.closeMs,
            phase: "close",
          });
        } catch {
          // Best-effort; the adapter may not implement session/close.
        }
      }
      try {
        child.stdin.end();
      } catch {
        // Ignore a broken pipe.
      }
      const waitForExit = (ms) =>
        new Promise((resolve) => {
          if (exited) return resolve(true);
          const timer = setTimeout(() => resolve(false), ms);
          timer.unref?.();
          child.once("exit", () => {
            clearTimeout(timer);
            resolve(true);
          });
        });
      if (await waitForExit(500)) return;
      try {
        child.kill("SIGTERM");
      } catch {
        // Already gone.
      }
      if (await waitForExit(2_000)) return;
      try {
        child.kill("SIGKILL");
      } catch {
        // Already gone.
      }
    })();
    return closePromise;
  }

  return {
    child,
    pending,
    limits,
    initialize,
    request: sendRequest,
    notify: sendNotification,
    respond,
    reject,
    close,
    rememberSecret,
    get pid() {
      return child.pid ?? null;
    },
    get exited() {
      return exited;
    },
    get stderrTail() {
      return stderrTail;
    },
    get exitFacts() {
      return exitFacts;
    },
  };
}

module.exports = {
  acpError,
  createAcpClient,
  redactSecrets,
};
