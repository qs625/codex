"use strict";

const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const { randomUUID } = require("node:crypto");
const {
  appendBoundedLineFrames,
} = require("./boundedLineFraming.cjs");

const COMPUTER_USE_OVERLAY_SOCKET_ENV =
  "MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH";
const DEFAULT_OVERLAY_BRIDGE_TIMEOUT_MS = 3000;
const MAX_OVERLAY_BRIDGE_MESSAGE_BYTES = 256 * 1024;

function defaultComputerUseOverlaySocketPath({
  tmpDir = os.tmpdir(),
  uid = typeof process.getuid === "function" ? process.getuid() : "nouid",
  pid = process.pid,
} = {}) {
  return path.join(
    tmpDir,
    `morpheus-computer-use-overlay-${uid}`,
    `overlay-${pid}.sock`,
  );
}

function createComputerUseOverlayBridgeServer({
  socketPath = defaultComputerUseOverlaySocketPath(),
  overlayControllerFactory,
  scopeRequest = null,
  beforeUpdate = null,
  logger = console,
} = {}) {
  if (typeof overlayControllerFactory !== "function") {
    throw new Error("Computer Use overlay bridge requires an overlay controller factory");
  }
  let controller = null;
  let server = null;
  let started = false;
  const activeSockets = new Set();

  async function controllerForRequest() {
    if (!controller) {
      controller = await overlayControllerFactory();
    }
    return controller;
  }

  async function handleMessage(message) {
    if (!message || typeof message !== "object") {
      throw new Error("Overlay bridge message must be an object");
    }
    if (message.type === "update") {
      await beforeUpdate?.();
      const overlay = await controllerForRequest();
      const result = await overlay.update(message.payload ?? {});
      return result ?? { available: true, visible: true };
    }
    if (message.type === "destroy") {
      const result = await controller?.destroy?.(message.payload ?? {});
      return result ?? { available: true, visible: false, destroyed: true };
    }
    if (message.type === "scope") {
      if (typeof scopeRequest !== "function") {
        throw new Error("Computer Use scope controller is unavailable");
      }
      validateScopeBridgeMessage(message);
      return await scopeRequest(message.operation, message.arguments);
    }
    throw new Error(`Unsupported overlay bridge message: ${String(message.type)}`);
  }

  async function start() {
    if (started) {
      return { socketPath };
    }
    prepareOverlaySocketPath(socketPath);
    server = net.createServer((socket) => {
      let buffer = Buffer.alloc(0);
      activeSockets.add(socket);
      socket.once("close", () => activeSockets.delete(socket));
      socket.on("data", (chunk) => {
        let decoded;
        try {
          decoded = appendBoundedLineFrames(
            buffer,
            chunk,
            MAX_OVERLAY_BRIDGE_MESSAGE_BYTES,
            "Computer Use bridge request is too large",
          );
        } catch {
          socket.destroy();
          return;
        }
        buffer = decoded.remainder;
        for (const frame of decoded.frames) {
          const line = frame.toString("utf8");
          if (!line.trim()) {
            continue;
          }
          void respondToLine(socket, line, handleMessage);
        }
      });
    });
    server.on("error", (error) => {
      logger.warn?.("Computer Use overlay bridge error", error);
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
    await controller?.destroy?.({ force: true });
    controller = null;
    if (!server) {
      return;
    }
    const closingServer = server;
    server = null;
    for (const socket of activeSockets) {
      socket.destroy();
    }
    await new Promise((resolve) => {
      const timer = setTimeout(resolve, 1_000);
      timer.unref?.();
      closingServer.close(() => {
        clearTimeout(timer);
        resolve();
      });
    });
    started = false;
    try {
      fs.rmSync(socketPath, { force: true });
    } catch {}
  }

  return {
    close,
    async destroyOverlay(payload = { force: true }) {
      const result = await controller?.destroy?.(payload);
      return result ?? { available: true, visible: false, destroyed: true };
    },
    get socketPath() {
      return socketPath;
    },
    start,
  };
}

function validateScopeBridgeMessage(message) {
  const id = message?.id;
  if (
    typeof id !== "string" ||
    id.length < 1 ||
    id.length > 128 ||
    !/^[A-Za-z0-9:._-]+$/.test(id)
  ) {
    throw new Error("Invalid Computer Use scope request id");
  }
  const operation = message?.operation;
  const schemas = {
    observe: {
      allowed: new Set(["scopeRef", "query", "maxMatches"]),
      valid: (args) => typeof args.scopeRef === "string",
    },
    start: {
      allowed: new Set(["targetRef", "prepareForeground"]),
      valid: (args) =>
        typeof args.targetRef === "string" &&
        (args.prepareForeground === undefined ||
          typeof args.prepareForeground === "boolean"),
    },
    act: {
      allowed: new Set(["scopeRef", "action", "actions"]),
      valid: (args) =>
        typeof args.scopeRef === "string" &&
        (isPlainObject(args.action) !== Array.isArray(args.actions)),
    },
    stop: {
      allowed: new Set(["scopeRef"]),
      valid: (args) => typeof args.scopeRef === "string",
    },
  };
  const schema = schemas[operation];
  if (!schema) {
    throw new Error("Unsupported Computer Use scope bridge operation");
  }
  const args = message?.arguments;
  if (!args || typeof args !== "object" || Array.isArray(args)) {
    throw new Error("Computer Use scope bridge arguments must be an object");
  }
  if (
    Object.keys(args).some((key) => !schema.allowed.has(key)) ||
    !schema.valid(args)
  ) {
    throw new Error("Invalid Computer Use scope bridge arguments");
  }
  if (
    Buffer.byteLength(JSON.stringify(message), "utf8") >
    MAX_OVERLAY_BRIDGE_MESSAGE_BYTES
  ) {
    throw new Error("Computer Use scope bridge request is too large");
  }
}

function isPlainObject(value) {
  return Boolean(value && typeof value === "object" && !Array.isArray(value));
}

function createComputerUseOverlayBridgeClient({
  socketPath = process.env[COMPUTER_USE_OVERLAY_SOCKET_ENV],
  timeoutMs = DEFAULT_OVERLAY_BRIDGE_TIMEOUT_MS,
} = {}) {
  if (!socketPath) {
    return createUnavailableOverlayClient(
      "Computer Use overlay bridge is unavailable for this session.",
    );
  }
  return {
    async update(payload) {
      return requestOverlayBridge(socketPath, { type: "update", payload }, timeoutMs);
    },
    async destroy(payload = {}) {
      return requestOverlayBridge(
        socketPath,
        { type: "destroy", payload },
        timeoutMs,
      );
    },
  };
}

function createUnavailableOverlayClient(reason) {
  return {
    async update() {
      return { available: false, visible: false, reason };
    },
    async destroy() {
      return { available: false, visible: false, reason };
    },
  };
}

async function requestOverlayBridge(socketPath, message, timeoutMs) {
  try {
    validateOverlaySocketPath(socketPath);
  } catch (error) {
    return unavailableResult(error);
  }
  const id = randomUUID();
  return await new Promise((resolve) => {
    const socket = net.createConnection(socketPath);
    let settled = false;
    let buffer = "";
    const timer = setTimeout(() => {
      settle({ available: false, visible: false, reason: "Computer Use overlay bridge timed out." });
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
      socket.write(`${JSON.stringify({ id, ...message })}\n`);
    });
    socket.on("data", (chunk) => {
      buffer += chunk;
      while (buffer.includes("\n")) {
        const index = buffer.indexOf("\n");
        const line = buffer.slice(0, index);
        buffer = buffer.slice(index + 1);
        if (!line.trim()) {
          continue;
        }
        try {
          const response = JSON.parse(line);
          if (response.id !== id) {
            continue;
          }
          if (response.ok) {
            const { ok, id: _id, ...result } = response;
            settle(result);
          } else {
            settle({
              available: false,
              visible: false,
              reason: response.error || "Computer Use overlay bridge returned an error.",
            });
          }
        } catch (error) {
          settle(unavailableResult(error));
        }
      }
    });
    socket.on("error", (error) => settle(unavailableResult(error)));
    socket.on("close", () => {
      settle({
        available: false,
        visible: false,
        reason: "Computer Use overlay bridge closed before responding.",
      });
    });
  });
}

async function respondToLine(socket, line, handler) {
  let message;
  try {
    message = JSON.parse(line);
    const result = await handler(message);
    socket.write(`${JSON.stringify({ id: message.id ?? null, ok: true, ...result })}\n`);
  } catch (error) {
    socket.write(
      `${JSON.stringify({
        id: message?.id ?? null,
        ok: false,
        code: error?.code ?? null,
        error: errorMessage(error),
      })}\n`,
    );
  }
}

function prepareOverlaySocketPath(socketPath) {
  if (!path.isAbsolute(socketPath)) {
    throw new Error("Computer Use overlay bridge socket path must be absolute");
  }
  const dir = path.dirname(socketPath);
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  const stat = fs.lstatSync(dir);
  if (!stat.isDirectory() || stat.isSymbolicLink()) {
    throw new Error("Computer Use overlay bridge socket parent must be a real directory");
  }
  if (typeof process.getuid === "function" && stat.uid !== process.getuid()) {
    throw new Error("Computer Use overlay bridge socket parent must be owned by the current user");
  }
  if ((stat.mode & 0o077) !== 0) {
    fs.chmodSync(dir, 0o700);
  }
  try {
    fs.rmSync(socketPath, { force: true });
  } catch {}
}

function validateOverlaySocketPath(socketPath) {
  if (!path.isAbsolute(socketPath)) {
    throw new Error("Computer Use overlay bridge socket path must be absolute");
  }
  const dir = path.dirname(socketPath);
  const dirStat = fs.lstatSync(dir);
  if (!dirStat.isDirectory() || dirStat.isSymbolicLink()) {
    throw new Error("Computer Use overlay bridge socket parent must be a real directory");
  }
  if (typeof process.getuid === "function" && dirStat.uid !== process.getuid()) {
    throw new Error("Computer Use overlay bridge socket parent must be owned by the current user");
  }
  if ((dirStat.mode & 0o077) !== 0) {
    throw new Error("Computer Use overlay bridge socket parent must not be group/world accessible");
  }
  const socketStat = fs.lstatSync(socketPath);
  if (!socketStat.isSocket()) {
    throw new Error("Computer Use overlay bridge path is not a Unix socket");
  }
  if (typeof process.getuid === "function" && socketStat.uid !== process.getuid()) {
    throw new Error("Computer Use overlay bridge socket must be owned by the current user");
  }
}

function unavailableResult(error) {
  return {
    available: false,
    visible: false,
    reason: errorMessage(error),
  };
}

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}

module.exports = {
  COMPUTER_USE_OVERLAY_SOCKET_ENV,
  MAX_OVERLAY_BRIDGE_MESSAGE_BYTES,
  createComputerUseOverlayBridgeClient,
  createComputerUseOverlayBridgeServer,
  validateScopeBridgeMessage,
};
