"use strict";

const crypto = require("node:crypto");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");

const COMPUTER_USE_ACTIVATION_SOCKET_ENV =
  "MORPHEUS_COMPUTER_USE_ACTIVATION_SOCKET_PATH";
const COMPUTER_USE_ACTIVATION_SECRET_ENV =
  "MORPHEUS_COMPUTER_USE_ACTIVATION_SECRET";
const DEFAULT_ACTIVATION_TIMEOUT_MS = 1500;
const ACTIVATION_REQUEST_READ_TIMEOUT_MS = 1500;
const MAX_ACTIVATION_MESSAGE_BYTES = 16 * 1024;
const MAX_ACTIVATION_CLOCK_SKEW_MS = 2000;
const REPLAY_RETENTION_MS = 30_000;
const ACTIVATION_LEASE_RETENTION_MS = 30_000;
const UUID_PATTERN =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

function defaultComputerUseActivationSocketPath({
  tmpDir = os.tmpdir(),
  uid = typeof process.getuid === "function" ? process.getuid() : "nouid",
  pid = process.pid,
} = {}) {
  return path.join(
    tmpDir,
    `morpheus-computer-use-activation-${uid}`,
    `activation-${pid}.sock`,
  );
}

function createComputerUseActivationBridgeServer({
  socketPath = defaultComputerUseActivationSocketPath(),
  secret,
  activationAuthority,
  sourceWindowFact,
  clock = () => Date.now(),
  logger = console,
} = {}) {
  requireSecret(secret);
  if (!activationAuthority) {
    throw new Error("Computer Use activation bridge requires a native authority");
  }
  if (typeof sourceWindowFact !== "function") {
    throw new Error("Computer Use activation bridge requires a source window fact provider");
  }
  let server = null;
  let started = false;
  const sockets = new Set();
  const replay = new Map();
  const leases = new Map();
  const completedLeases = new Map();
  const activationResults = new Map();

  function pruneReplay(now) {
    for (const [actionId, expiresAt] of replay) {
      if (expiresAt <= now) {
        replay.delete(actionId);
      }
    }
    for (const [leaseId, lease] of leases) {
      if (lease.expiresAt <= now) {
        leases.delete(leaseId);
      }
    }
    for (const [leaseId, completed] of completedLeases) {
      if (completed.expiresAt <= now) {
        completedLeases.delete(leaseId);
      }
    }
    for (const [actionId, completed] of activationResults) {
      if (completed.expiresAt <= now) {
        activationResults.delete(actionId);
      }
    }
  }

  function handleMessage(message) {
    const request = validateSignedRequest(message, secret, clock());
    pruneReplay(clock());
    if (replay.has(request.actionId)) {
      throw new Error("Computer Use activation actionId was already used");
    }
    replay.set(request.actionId, clock() + REPLAY_RETENTION_MS);
    if (
      Math.abs(clock() - request.issuedAtMs) > MAX_ACTIVATION_CLOCK_SKEW_MS
    ) {
      throw activationError("activation-request-expired");
    }
    let source;
    let result;
    if (request.mode === "query") {
      const completed = activationResults.get(request.leaseId);
      return completed?.result ?? {
        ok: false,
        status: "pending-or-unknown",
        code: "activation-result-not-terminal",
        leaseId: request.leaseId,
      };
    }
    if (request.mode === "activate") {
      source = requireWindowFact(sourceWindowFact());
      result = activationAuthority.cooperativeActivateExistingTarget({
        actionId: request.actionId,
        source,
        target: request.target,
      });
    } else {
      const lease = leases.get(request.leaseId);
      const completed = completedLeases.get(request.leaseId);
      if (completed && sameWindowFact(completed.target, request.target)) {
        return completed.result;
      }
      if (!lease || !sameWindowFact(lease.target, request.target)) {
        throw activationError("activation-lease-invalid");
      }
      source = lease.source;
      result = activationAuthority.restoreSourceApplication({
        actionId: request.actionId,
        source,
        target: request.target,
      });
    }
    if (!result || result.ok !== true) {
      const yieldUnreconciled =
        result?.code ===
        "activation-cooperative-request-rejected-yield-unreconciled";
      const rejected = {
        ok: false,
        status: yieldUnreconciled
          ? "reconciliation-required"
          : "rejected",
        code: result?.code ?? "native-activation-rejected",
        ...(yieldUnreconciled ? { retrySafe: false } : {}),
      };
      if (request.mode === "activate") {
        activationResults.set(request.actionId, {
          result: rejected,
          expiresAt: clock() + ACTIVATION_LEASE_RETENTION_MS,
        });
      }
      return rejected;
    }
    if (request.mode === "activate") {
      leases.set(request.actionId, {
        source,
        target: request.target,
        expiresAt: clock() + ACTIVATION_LEASE_RETENTION_MS,
      });
    }
    const response = {
      ok: true,
      status: request.mode === "activate" ? "activated" : "restored",
      actionId: request.actionId,
      ...(request.mode === "activate"
        ? { leaseId: request.actionId }
        : {}),
      source: result.source,
      target: result.target,
      evidence: result.evidence ?? {},
    };
    if (request.mode === "restore") {
      leases.delete(request.leaseId);
      completedLeases.set(request.leaseId, {
        target: request.target,
        result: response,
        expiresAt: clock() + ACTIVATION_LEASE_RETENTION_MS,
      });
    }
    if (request.mode === "activate") {
      activationResults.set(request.actionId, {
        result: response,
        expiresAt: clock() + ACTIVATION_LEASE_RETENTION_MS,
      });
    }
    return response;
  }

  async function start() {
    if (started) {
      return { socketPath };
    }
    prepareSocketPath(socketPath);
    server = net.createServer((socket) => {
      sockets.add(socket);
      let buffer = "";
      let handled = false;
      socket.setEncoding("utf8");
      socket.setTimeout(ACTIVATION_REQUEST_READ_TIMEOUT_MS, () => {
        if (!handled) {
          handled = true;
          writeResponse(socket, secret, null, false, {
            code: "activation-request-timeout",
          });
        }
      });
      socket.on("close", () => {
        sockets.delete(socket);
      });
      socket.on("data", (chunk) => {
        if (handled) {
          socket.destroy();
          return;
        }
        buffer += chunk;
        if (Buffer.byteLength(buffer, "utf8") > MAX_ACTIVATION_MESSAGE_BYTES) {
          handled = true;
          writeResponse(socket, secret, null, false, {
            code: "activation-request-too-large",
          });
          return;
        }
        const newline = buffer.indexOf("\n");
        if (newline < 0) {
          return;
        }
        handled = true;
        const line = buffer.slice(0, newline);
        let message;
        try {
          message = JSON.parse(line);
          const result = handleMessage(message);
          writeResponse(
            socket,
            secret,
            message.id,
            result.ok === true,
            result,
          );
        } catch (error) {
          writeResponse(socket, secret, message?.id ?? null, false, {
            code: activationErrorCode(error),
          });
        }
      });
    });
    server.on("error", (error) => {
      logger.warn?.("Computer Use activation bridge error", error);
    });
    await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(socketPath, () => {
        server.off("error", reject);
        started = true;
        resolve();
      });
    });
    return { socketPath };
  }

  async function close() {
    replay.clear();
    leases.clear();
    completedLeases.clear();
    activationResults.clear();
    if (!server) {
      return;
    }
    for (const socket of sockets) {
      socket.destroy();
    }
    sockets.clear();
    await new Promise((resolve) => server.close(() => resolve()));
    server = null;
    started = false;
    try {
      fs.rmSync(socketPath, { force: true });
    } catch {}
  }

  return {
    close,
    start,
    get socketPath() {
      return socketPath;
    },
  };
}

function createComputerUseActivationBridgeClient({
  socketPath = process.env[COMPUTER_USE_ACTIVATION_SOCKET_ENV],
  secret = process.env[COMPUTER_USE_ACTIVATION_SECRET_ENV],
  timeoutMs = DEFAULT_ACTIVATION_TIMEOUT_MS,
  clock = () => Date.now(),
} = {}) {
  if (!socketPath || !secret) {
    return unavailableActivationClient();
  }
  requireSecret(secret);
  return {
    activate(target) {
      return requestActivation(socketPath, secret, "activate", target, null, {
        timeoutMs,
        clock,
      });
    },
    async restore(target, leaseId) {
      const first = await requestActivation(
        socketPath,
        secret,
        "restore",
        target,
        leaseId,
        {
          timeoutMs,
          clock,
        },
      );
      if (first?.code !== "activation-bridge-timeout") {
        return first;
      }
      const retry = await requestActivation(
        socketPath,
        secret,
        "restore",
        target,
        leaseId,
        {
          timeoutMs,
          clock,
        },
      );
      if (retry?.code !== "activation-bridge-timeout") {
        return {
          ...retry,
          reconciliation: {
            status: "replayed-after-timeout",
            originalActionId: first.actionId,
          },
        };
      }
      return {
        ...retry,
        status: "reconciliation-required",
        code: "activation-restore-reconciliation-required",
        reconciliation: {
          originalActionId: first.actionId,
          retryActionId: retry.actionId,
        },
      };
    },
    query(target, activationActionId) {
      return requestActivation(
        socketPath,
        secret,
        "query",
        target,
        activationActionId,
        { timeoutMs, clock },
      );
    },
  };
}

function unavailableActivationClient() {
  const unavailable = async () => ({
    ok: false,
    status: "unavailable",
    code: "activation-bridge-unavailable",
  });
  return { activate: unavailable, query: unavailable, restore: unavailable };
}

async function requestActivation(
  socketPath,
  secret,
  mode,
  target,
  leaseId,
  { timeoutMs, clock },
) {
  validateSocketPath(socketPath);
  const actionId = crypto.randomUUID();
  const issuedAtMs = clock();
  const body = {
    version: 1,
    actionId,
    issuedAtMs,
    mode,
    target: requireWindowFact(target),
    ...(["restore", "query"].includes(mode) ? { leaseId } : {}),
  };
  const message = {
    id: crypto.randomUUID(),
    ...body,
    mac: activationMac(secret, body),
  };
  return await new Promise((resolve) => {
    const socket = net.createConnection(socketPath);
    let settled = false;
    let buffer = "";
    const timer = setTimeout(() => {
      settle({
        ok: false,
        status: "timeout",
        code: "activation-bridge-timeout",
        actionId,
        ...(mode === "activate" ? { leaseId: actionId } : { leaseId }),
      });
    }, timeoutMs);
    function settle(result) {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timer);
      socket.destroy();
      resolve(result);
    }
    socket.setEncoding("utf8");
    socket.on("connect", () => {
      socket.write(`${JSON.stringify(message)}\n`);
    });
    socket.on("data", (chunk) => {
      buffer += chunk;
      if (Buffer.byteLength(buffer, "utf8") > MAX_ACTIVATION_MESSAGE_BYTES) {
        settle({
          ok: false,
          status: "rejected",
          code: "activation-response-too-large",
        });
        return;
      }
      const newline = buffer.indexOf("\n");
      if (newline < 0) {
        return;
      }
      try {
        const response = JSON.parse(buffer.slice(0, newline));
        if (response.id !== message.id) {
          settle({
            ok: false,
            status: "rejected",
            code: "activation-response-correlation-mismatch",
          });
          return;
        }
        const verified = verifyResponse(response, secret);
        settle(verified);
      } catch (error) {
        settle({
          ok: false,
          status: "rejected",
          code:
            error?.activationCode === "activation-response-unauthorized"
              ? error.activationCode
              : "activation-response-invalid",
        });
      }
    });
    socket.on("error", () => {
      settle({
        ok: false,
        status: "unavailable",
        code: "activation-bridge-unavailable",
      });
    });
    socket.on("close", () => {
      settle({
        ok: false,
        status: "unavailable",
        code: "activation-bridge-closed",
      });
    });
  });
}

function validateSignedRequest(message, secret, now) {
  if (!message || typeof message !== "object" || Array.isArray(message)) {
    throw activationError("activation-request-invalid");
  }
  const allowed = new Set([
    "id",
    "version",
    "actionId",
    "issuedAtMs",
    "mode",
    "target",
    "leaseId",
    "mac",
  ]);
  if (Object.keys(message).some((key) => !allowed.has(key))) {
    throw activationError("activation-request-unknown-field");
  }
  if (
    message.version !== 1 ||
    typeof message.id !== "string" ||
    !UUID_PATTERN.test(message.id) ||
    typeof message.actionId !== "string" ||
    !UUID_PATTERN.test(message.actionId) ||
    !Number.isSafeInteger(message.issuedAtMs) ||
    !["activate", "restore", "query"].includes(message.mode) ||
    (message.mode === "activate" && message.leaseId !== undefined) ||
    (["restore", "query"].includes(message.mode) &&
      !UUID_PATTERN.test(message.leaseId ?? "")) ||
    typeof message.mac !== "string"
  ) {
    throw activationError("activation-request-invalid");
  }
  if (Math.abs(now - message.issuedAtMs) > MAX_ACTIVATION_CLOCK_SKEW_MS) {
    throw activationError("activation-request-expired");
  }
  const target = requireWindowFact(message.target);
  const body = {
    version: message.version,
    actionId: message.actionId,
    issuedAtMs: message.issuedAtMs,
    mode: message.mode,
    target,
    ...(["restore", "query"].includes(message.mode)
      ? { leaseId: message.leaseId }
      : {}),
  };
  const expected = Buffer.from(activationMac(secret, body), "hex");
  const actual = Buffer.from(message.mac, "hex");
  if (
    actual.length !== expected.length ||
    !crypto.timingSafeEqual(actual, expected)
  ) {
    throw activationError("activation-request-unauthorized");
  }
  return body;
}

function requireWindowFact(value) {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw activationError("activation-window-fact-invalid");
  }
  const allowed = new Set([
    "processIdentifier",
    "bundleIdentifier",
    "windowId",
    "geometry",
  ]);
  if (Object.keys(value).some((key) => !allowed.has(key))) {
    throw activationError("activation-window-fact-unknown-field");
  }
  const processIdentifier = Number(value.processIdentifier);
  const windowId = Number(value.windowId);
  const bundleIdentifier = value.bundleIdentifier;
  const geometry = value.geometry;
  if (
    !Number.isSafeInteger(processIdentifier) ||
    processIdentifier <= 0 ||
    !Number.isSafeInteger(windowId) ||
    windowId <= 0 ||
    typeof bundleIdentifier !== "string" ||
    bundleIdentifier.length < 3 ||
    bundleIdentifier.length > 255 ||
    !validGeometry(geometry)
  ) {
    throw activationError("activation-window-fact-invalid");
  }
  return {
    processIdentifier,
    bundleIdentifier,
    windowId,
    geometry: {
      x: geometry.x,
      y: geometry.y,
      width: geometry.width,
      height: geometry.height,
    },
  };
}

function requireSecret(secret) {
  if (typeof secret !== "string" || secret.length < 32 || secret.length > 256) {
    throw new Error("Computer Use activation secret is invalid");
  }
}

function validGeometry(value) {
  return (
    value &&
    typeof value === "object" &&
    !Array.isArray(value) &&
    Object.keys(value).length === 4 &&
    ["x", "y", "width", "height"].every(
      (key) => Number.isFinite(value[key]),
    ) &&
    value.width > 0 &&
    value.height > 0
  );
}

function sameWindowFact(left, right) {
  return (
    left.processIdentifier === right.processIdentifier &&
    left.bundleIdentifier === right.bundleIdentifier &&
    left.windowId === right.windowId &&
    left.geometry.x === right.geometry.x &&
    left.geometry.y === right.geometry.y &&
    left.geometry.width === right.geometry.width &&
    left.geometry.height === right.geometry.height
  );
}

function activationMac(secret, body) {
  return crypto
    .createHmac("sha256", secret)
    .update(JSON.stringify(body))
    .digest("hex");
}

function prepareSocketPath(socketPath) {
  if (!path.isAbsolute(socketPath)) {
    throw new Error("Computer Use activation socket path must be absolute");
  }
  const dir = path.dirname(socketPath);
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  const stat = fs.lstatSync(dir);
  if (!stat.isDirectory() || stat.isSymbolicLink()) {
    throw new Error("Computer Use activation socket parent must be a real directory");
  }
  if (typeof process.getuid === "function" && stat.uid !== process.getuid()) {
    throw new Error("Computer Use activation socket parent must be user-owned");
  }
  fs.chmodSync(dir, 0o700);
  try {
    fs.rmSync(socketPath, { force: true });
  } catch {}
}

function validateSocketPath(socketPath) {
  if (!path.isAbsolute(socketPath)) {
    throw new Error("Computer Use activation socket path must be absolute");
  }
  const dirStat = fs.lstatSync(path.dirname(socketPath));
  const socketStat = fs.lstatSync(socketPath);
  if (
    !dirStat.isDirectory() ||
    dirStat.isSymbolicLink() ||
    (dirStat.mode & 0o077) !== 0 ||
    !socketStat.isSocket() ||
    (typeof process.getuid === "function" &&
      (dirStat.uid !== process.getuid() || socketStat.uid !== process.getuid()))
  ) {
    throw new Error("Computer Use activation socket is not private and user-owned");
  }
}

function writeResponse(socket, secret, id, ok, result) {
  const body = { id, ok, ...result };
  socket.end(
    `${JSON.stringify({ ...body, mac: activationMac(secret, body) })}\n`,
  );
}

function verifyResponse(response, secret) {
  if (
    !response ||
    typeof response !== "object" ||
    Array.isArray(response) ||
    typeof response.mac !== "string"
  ) {
    throw activationError("activation-response-invalid");
  }
  const body = { ...response };
  delete body.mac;
  const expected = Buffer.from(activationMac(secret, body), "hex");
  const actual = Buffer.from(response.mac, "hex");
  if (
    actual.length !== expected.length ||
    !crypto.timingSafeEqual(actual, expected)
  ) {
    throw activationError("activation-response-unauthorized");
  }
  return body;
}

function activationError(code) {
  const error = new Error(code);
  error.activationCode = code;
  return error;
}

function activationErrorCode(error) {
  return error?.activationCode ?? "activation-request-rejected";
}

module.exports = {
  COMPUTER_USE_ACTIVATION_SECRET_ENV,
  COMPUTER_USE_ACTIVATION_SOCKET_ENV,
  createComputerUseActivationBridgeClient,
  createComputerUseActivationBridgeServer,
  defaultComputerUseActivationSocketPath,
};
