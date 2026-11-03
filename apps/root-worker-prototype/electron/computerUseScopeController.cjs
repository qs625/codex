"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { spawn } = require("node:child_process");
const { randomUUID } = require("node:crypto");
const {
  appendBoundedLineFrames,
} = require("./boundedLineFraming.cjs");

const MAX_SCOPE_CONTROLLER_MESSAGE_BYTES = 256 * 1024;
const SCOPE_CONTROLLER_OPERATIONS = new Set([
  "act",
  "handshake",
  "observe",
  "prepareQuit",
  "prepareRestart",
  "start",
  "stop",
]);

function createComputerUseScopeController({
  executablePath,
  leasePath,
  overlaySocketPath,
  spawnProcess = spawn,
  logger = console,
  requestTimeoutMs = 5_000,
  closeTimeoutMs = 1_000,
  environment = process.env,
} = {}) {
  validateControllerConfiguration({ executablePath, leasePath, overlaySocketPath });
  let child = null;
  let stdoutBuffer = Buffer.alloc(0);
  let generation = 0;
  let nextRequestId = 1;
  let restartAttempted = false;
  let closing = false;
  let closeBlocked = false;
  let safelyClosed = true;
  let admission = {
    mode: "unavailable",
    recovery: null,
  };
  const pending = new Map();
  const crashListeners = new Set();

  function rejectPending(reason) {
    for (const entry of pending.values()) {
      clearTimeout(entry.timer);
      entry.reject(new Error(reason));
    }
    pending.clear();
  }

  function spawnController() {
    safelyClosed = false;
    generation += 1;
    const spawned = spawnProcess(
      executablePath,
      ["scope-controller", "--lease-path", leasePath],
      {
        env: {
          ...environment,
          MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH: overlaySocketPath,
        },
        stdio: ["pipe", "pipe", "pipe"],
      },
    );
    child = spawned;
    stdoutBuffer = Buffer.alloc(0);
    spawned.stdout.on("data", (chunk) => {
      let decoded;
      try {
        decoded = appendBoundedLineFrames(
          stdoutBuffer,
          chunk,
          MAX_SCOPE_CONTROLLER_MESSAGE_BYTES,
          "Computer Use scope controller response is too large",
        );
      } catch {
        terminateChild("returned an oversized protocol response");
        return;
      }
      stdoutBuffer = decoded.remainder;
      for (const frame of decoded.frames) {
        const line = frame.toString("utf8");
        if (line.trim()) {
          handleLine(line);
        }
      }
    });
    spawned.stderr?.on("data", (chunk) => {
      logger.warn?.(
        "[prototype] Computer Use scope controller",
        String(chunk).trim(),
      );
    });
    spawned.once("exit", (code, signal) => {
      if (child !== spawned) {
        return;
      }
      child = null;
      stdoutBuffer = Buffer.alloc(0);
      admission = {
        mode: "recovery-blocked",
        recovery: {
          reason: "scope-controller-exited",
          code,
          signal,
        },
      };
      rejectPending("Computer Use scope controller exited");
      for (const listener of crashListeners) {
        listener({ code, signal });
      }
    });
    spawned.once("error", (error) => {
      if (child === spawned) {
        child = null;
        stdoutBuffer = Buffer.alloc(0);
        rejectPending(error instanceof Error ? error.message : String(error));
        for (const listener of crashListeners) {
          listener({ code: null, signal: null, error });
        }
      }
    });
    return spawned;
  }

  function handleLine(line) {
    let response;
    try {
      response = JSON.parse(line);
    } catch {
      terminateChild("invalid protocol response");
      return;
    }
    const id = response?.id;
    const entry = pending.get(id);
    if (!entry) {
      return;
    }
    pending.delete(id);
    clearTimeout(entry.timer);
    if (response.ok === true) {
      entry.resolve(response.result ?? {});
    } else {
      const error = new Error(
        typeof response.error === "string"
          ? response.error
          : "Computer Use scope controller rejected the request",
      );
      error.code =
        typeof response.code === "string" || typeof response.code === "number"
          ? response.code
          : "controller-error";
      entry.reject(error);
    }
  }

  function terminateChild(reason) {
    logger.error?.(`[prototype] Computer Use scope controller ${reason}`);
    child?.kill?.("SIGTERM");
  }

  async function request(operation, argumentsValue = {}) {
    validateScopeRequest(operation, argumentsValue);
    if (!child?.stdin?.writable) {
      const error = new Error("Computer Use scope controller is unavailable");
      error.code = "scope-controller-unavailable";
      throw error;
    }
    const id = `${generation}:${nextRequestId++}`;
    const message = JSON.stringify({
      id,
      operation,
      arguments: argumentsValue,
    });
    if (Buffer.byteLength(message, "utf8") > MAX_SCOPE_CONTROLLER_MESSAGE_BYTES) {
      const error = new Error("Computer Use scope request is too large");
      error.code = "scope-request-too-large";
      throw error;
    }
    return await new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        pending.delete(id);
        const error = new Error("Computer Use scope controller timed out");
        error.code = "scope-controller-timeout";
        reject(error);
      }, requestTimeoutMs);
      timer.unref?.();
      pending.set(id, { resolve, reject, timer });
      child.stdin.write(`${message}\n`, (error) => {
        if (!error) {
          return;
        }
        const entry = pending.get(id);
        if (!entry) {
          return;
        }
        pending.delete(id);
        clearTimeout(entry.timer);
        reject(error);
      });
    });
  }

  async function start() {
    if (child) {
      return admission;
    }
    closing = false;
    spawnController();
    const handshake = await request("handshake", {
      protocolVersion: 1,
      electronProcessId: process.pid,
    });
    admission = normalizeAdmission(handshake);
    return admission;
  }

  async function restartAfterCrash() {
    if (closing || restartAttempted || child) {
      return admission;
    }
    restartAttempted = true;
    try {
      return await start();
    } catch (error) {
      admission = {
        mode: "recovery-blocked",
        recovery: {
          reason:
            error instanceof Error ? error.message : String(error),
        },
      };
      return admission;
    }
  }

  async function close({ force = false } = {}) {
    const running = child;
    if (!running) {
      return {
        closed: safelyClosed && !closeBlocked,
        terminal: safelyClosed && !closeBlocked,
      };
    }
    if (!force) {
      try {
        const preparation = await request("prepareQuit", {
          quitTakeover: true,
        });
        if (preparation?.flushed !== true || preparation?.terminal !== true) {
          return {
            closed: false,
            terminal: false,
            preparation,
          };
        }
      } catch (error) {
        logger.warn?.(
          "[prototype] Computer Use scope controller quit flush failed",
          error instanceof Error ? error.message : String(error),
        );
        return {
          closed: false,
          terminal: false,
          error,
        };
      }
    }
    closing = true;
    child = null;
    stdoutBuffer = Buffer.alloc(0);
    rejectPending("Computer Use scope controller closed");
    running.kill?.("SIGTERM");
    const exited = await waitForChildExit(running, closeTimeoutMs);
    if (!exited) {
      running.kill?.("SIGKILL");
      const reaped = await waitForChildExit(running, closeTimeoutMs);
      if (!reaped) {
        closeBlocked = true;
        admission = {
          mode: "recovery-blocked",
          recovery: { reason: "scope-controller-child-did-not-exit" },
        };
        logger.error?.(
          "[prototype] Computer Use scope controller child did not exit after SIGKILL",
        );
        return {
          closed: false,
          terminal: true,
        };
      }
    }
    closeBlocked = false;
    safelyClosed = true;
    return {
      closed: true,
      terminal: true,
    };
  }

  return {
    close,
    get admission() {
      return admission;
    },
    onCrash(listener) {
      crashListeners.add(listener);
      return () => crashListeners.delete(listener);
    },
    request,
    restartAfterCrash,
    start,
  };
}

function createUnavailableComputerUseScopeController(reason) {
  const unavailable = async () => {
    const error = new Error(reason);
    error.code = "scope-controller-unavailable";
    throw error;
  };
  return {
    admission: {
      mode: "recovery-blocked",
      recovery: { reason },
    },
    close: async () => ({ closed: true, terminal: true }),
    onCrash: () => () => {},
    request: unavailable,
    restartAfterCrash: unavailable,
    start: unavailable,
  };
}

function validateControllerConfiguration({
  executablePath,
  leasePath,
  overlaySocketPath,
}) {
  for (const [name, value] of Object.entries({
    executablePath,
    leasePath,
    overlaySocketPath,
  })) {
    if (typeof value !== "string" || !path.isAbsolute(value)) {
      throw new Error(`Computer Use scope controller ${name} must be absolute`);
    }
  }
  const leaseParent = path.dirname(leasePath);
  fs.mkdirSync(leaseParent, { recursive: true, mode: 0o700 });
  const stat = fs.lstatSync(leaseParent);
  if (!stat.isDirectory() || stat.isSymbolicLink()) {
    throw new Error("Computer Use scope lease parent must be a real directory");
  }
  if (typeof process.getuid === "function" && stat.uid !== process.getuid()) {
    throw new Error("Computer Use scope lease parent must be user-owned");
  }
  if ((stat.mode & 0o077) !== 0) {
    fs.chmodSync(leaseParent, 0o700);
  }
}

function validateScopeRequest(operation, argumentsValue) {
  if (!SCOPE_CONTROLLER_OPERATIONS.has(operation)) {
    const error = new Error("Unsupported Computer Use scope operation");
    error.code = "unsupported-scope-operation";
    throw error;
  }
  if (
    !argumentsValue ||
    typeof argumentsValue !== "object" ||
    Array.isArray(argumentsValue)
  ) {
    const error = new Error("Computer Use scope arguments must be an object");
    error.code = "invalid-scope-arguments";
    throw error;
  }
}

function normalizeAdmission(handshake) {
  const mode =
    handshake?.admissionMode === "ready" &&
    handshake?.watcherEstablished === true
      ? "ready"
      : "recovery-blocked";
  return {
    mode,
    recovery:
      handshake?.recovery && typeof handshake.recovery === "object"
        ? handshake.recovery
        : null,
    controllerGeneration:
      typeof handshake?.controllerGeneration === "string"
        ? handshake.controllerGeneration
        : randomUUID(),
  };
}

function waitForChildExit(child, timeoutMs) {
  if (
    (child?.exitCode !== null && child?.exitCode !== undefined) ||
    (child?.signalCode !== null && child?.signalCode !== undefined)
  ) {
    return Promise.resolve(true);
  }
  return new Promise((resolve) => {
    let settled = false;
    const finish = (value) => {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timer);
      child?.removeListener?.("exit", onExit);
      resolve(value);
    };
    const onExit = () => finish(true);
    const timer = setTimeout(() => finish(false), timeoutMs);
    timer.unref?.();
    child?.once?.("exit", onExit);
  });
}

module.exports = {
  MAX_SCOPE_CONTROLLER_MESSAGE_BYTES,
  SCOPE_CONTROLLER_OPERATIONS,
  createComputerUseScopeController,
  createUnavailableComputerUseScopeController,
  validateScopeRequest,
};
