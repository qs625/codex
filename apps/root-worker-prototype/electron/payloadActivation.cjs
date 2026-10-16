"use strict";

const net = require("node:net");

const ENVIRONMENT_KEYS = Object.freeze({
  releaseId: "RUNTIME_CAPSULE_RELEASE_ID",
  launchInstanceId: "RUNTIME_CAPSULE_LAUNCH_INSTANCE_ID",
  spawnAttemptId: "RUNTIME_CAPSULE_SPAWN_ATTEMPT_ID",
  socketPath: "RUNTIME_CAPSULE_ACTIVATION_SOCKET_PATH",
  token: "RUNTIME_CAPSULE_ACTIVATION_TOKEN",
});

function createPayloadActivation({
  app,
  env = process.env,
  netModule = net,
  pid = process.pid,
  logger = console,
  authenticationTimeoutMs = 10_000,
  setTimeoutFn = setTimeout,
  clearTimeoutFn = clearTimeout,
} = {}) {
  let generation = null;
  let socket = null;
  let buffer = "";
  let authenticated = false;
  let ready = false;
  let pendingActivationSequence = 0;
  let activationInProgress = false;
  let activationHandler = null;
  let authenticationPromise = null;
  let channelFailed = false;

  function claimLaunch() {
    if (!app?.isPackaged) {
      return { ok: true, enabled: false };
    }
    generation = readGenerationEnvironment(env);
    if (!generation) {
      return {
        ok: false,
        enabled: true,
        reason: "missing trusted Runtime Launcher activation environment",
      };
    }
    const hasLock = app.requestSingleInstanceLock?.({
      releaseId: generation.releaseId,
      launchInstanceId: generation.launchInstanceId,
    });
    if (hasLock !== true) {
      return {
        ok: false,
        enabled: true,
        reason: "another payload instance owns the Electron single-instance lock",
      };
    }
    app.on?.("second-instance", () => {
      logger.warn?.(
        "[prototype] ignored untrusted secondary payload activation; Launcher remains authoritative",
      );
    });
    return { ok: true, enabled: true };
  }

  function authenticate() {
    if (!generation) {
      return Promise.resolve();
    }
    if (authenticationPromise) {
      return authenticationPromise;
    }
    authenticationPromise = new Promise((resolve, reject) => {
      let settled = false;
      const timeout = setTimeoutFn(() => {
        finish(
          new Error("Runtime Launcher activation authentication timed out"),
        );
      }, authenticationTimeoutMs);
      function finish(error) {
        if (settled) {
          return;
        }
        settled = true;
        clearTimeoutFn(timeout);
        if (error) {
          socket?.destroy();
          reject(error);
        } else {
          resolve();
        }
      }

      socket = netModule.createConnection(generation.socketPath);
      socket.setEncoding?.("utf8");
      socket.on("connect", () => {
        writeMessage({
          type: "hello",
          version: 1,
          releaseId: generation.releaseId,
          launchInstanceId: generation.launchInstanceId,
          spawnAttemptId: generation.spawnAttemptId,
          pid,
          token: generation.token,
        });
      });
      socket.on("data", (chunk) => {
        buffer += chunk;
        if (buffer.length > 16 * 1024) {
          finish(new Error("Runtime Launcher activation frame was oversized"));
          return;
        }
        for (;;) {
          const newline = buffer.indexOf("\n");
          if (newline === -1) {
            break;
          }
          const frame = buffer.slice(0, newline);
          buffer = buffer.slice(newline + 1);
          let message;
          try {
            message = JSON.parse(frame);
          } catch {
            finish(new Error("Runtime Launcher activation frame was invalid"));
            return;
          }
          if (message?.type === "accepted" && message.version === 1) {
            authenticated = true;
            finish();
            continue;
          }
          if (
            message?.type === "activate" &&
            authenticated &&
            Number.isSafeInteger(message.sequence) &&
            message.sequence > 0 &&
            matchesGeneration(message, generation)
          ) {
            requestWindowActivation(message.sequence);
            continue;
          }
          finish(new Error("Runtime Launcher activation message was rejected"));
          return;
        }
      });
      socket.on("error", (error) => {
        if (authenticated) {
          failChannel(error);
        } else {
          finish(error);
        }
      });
      socket.on("close", () => {
        if (authenticated) {
          failChannel(
            new Error("Runtime Launcher activation channel closed unexpectedly"),
          );
        } else {
          finish(
            new Error(
              "Runtime Launcher closed the activation channel before authentication",
            ),
          );
        }
      });
    });
    return authenticationPromise;
  }

  function setActivationHandler(handler) {
    activationHandler = handler;
    flushPendingActivation();
  }

  function markReady() {
    ready = true;
    if (generation) {
      if (!authenticated) {
        throw new Error(
          "cannot mark payload activation ready before Launcher authentication",
        );
      }
      writeMessage({ type: "ready" });
    }
    flushPendingActivation();
  }

  function requestWindowActivation(sequence = 1) {
    pendingActivationSequence = Math.max(
      pendingActivationSequence,
      sequence,
    );
    flushPendingActivation();
  }

  function flushPendingActivation() {
    if (
      channelFailed ||
      !ready ||
      pendingActivationSequence === 0 ||
      activationInProgress ||
      !activationHandler
    ) {
      return;
    }
    const sequence = pendingActivationSequence;
    pendingActivationSequence = 0;
    activationInProgress = true;
    Promise.resolve()
      .then(() => activationHandler())
      .then(() => {
        if (generation) {
          writeMessage({ type: "activated", sequence });
        }
      })
      .catch((error) => {
        logger.error?.(
          "[prototype] Runtime Launcher activation failed",
          error instanceof Error ? error.message : String(error),
        );
        if (generation) {
          failChannel(error);
        }
      })
      .finally(() => {
        activationInProgress = false;
        flushPendingActivation();
      });
  }

  function failChannel(error) {
    if (channelFailed) {
      return;
    }
    channelFailed = true;
    logger.error?.(
      "[prototype] Runtime Launcher activation channel failed",
      error instanceof Error ? error.message : String(error),
    );
    app.exit?.(1);
  }

  function writeMessage(message) {
    socket?.write(`${JSON.stringify(message)}\n`);
  }

  return {
    authenticate,
    claimLaunch,
    markReady,
    requestWindowActivation,
    setActivationHandler,
  };
}

function readGenerationEnvironment(env) {
  const generation = Object.fromEntries(
    Object.entries(ENVIRONMENT_KEYS).map(([field, key]) => [
      field,
      typeof env?.[key] === "string" ? env[key].trim() : "",
    ]),
  );
  return Object.values(generation).every(Boolean) ? generation : null;
}

function matchesGeneration(message, generation) {
  return (
    message.releaseId === generation.releaseId &&
    message.launchInstanceId === generation.launchInstanceId &&
    message.spawnAttemptId === generation.spawnAttemptId
  );
}

module.exports = {
  ENVIRONMENT_KEYS,
  createPayloadActivation,
  readGenerationEnvironment,
};
