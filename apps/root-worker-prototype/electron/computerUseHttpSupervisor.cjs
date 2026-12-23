"use strict";

const { errorMessage } = require("./errorMessage.cjs");
const { delay } = require("./delay.cjs");

const crypto = require("node:crypto");
const http = require("node:http");
const net = require("node:net");
const { spawn } = require("node:child_process");
const { createInterface } = require("node:readline");

const COMPUTER_USE_HTTP_URL_ENV = "MORPHEUS_COMPUTER_USE_HTTP_URL";
const COMPUTER_USE_HTTP_TOKEN_ENV = "MORPHEUS_COMPUTER_USE_HTTP_BEARER_TOKEN";
const COMPUTER_USE_HTTP_PORT_ENV = "MORPHEUS_COMPUTER_USE_HTTP_PORT";
const COMPUTER_USE_HTTP_HOST = "127.0.0.1";
const COMPUTER_USE_HTTP_PATH = "/mcp";
const COMPUTER_USE_HEALTH_PATH = "/health";

function createComputerUseHttpSupervisor({
  executablePath,
  spawnProcess = spawn,
  reservePort = reserveLoopbackPort,
  requestHealth = requestHelperHealth,
  randomToken = () => crypto.randomBytes(32).toString("base64url"),
  environment = process.env,
  logger = console,
  readyTimeoutMs = 10_000,
  healthPollIntervalMs = 50,
  closeTimeoutMs = 1_000,
} = {}) {
  if (typeof executablePath !== "string" || executablePath.length === 0) {
    throw new Error("Computer Use HTTP helper executable is required");
  }

  let running = null;
  let runningAdmitted = false;
  let endpoint = null;
  let token = null;
  let starting = null;
  let stopping = null;
  let desiredRunning = false;
  let restartPending = false;
  let retryDelayMs = healthPollIntervalMs;

  async function ensureEndpoint() {
    if (endpoint) {
      return;
    }
    const port = await reservePort(COMPUTER_USE_HTTP_HOST);
    token = randomToken();
    if (!Number.isInteger(port) || port < 1 || port > 65_535) {
      throw new Error("Computer Use HTTP helper received an invalid loopback port");
    }
    if (typeof token !== "string" || token.length < 32) {
      throw new Error("Computer Use HTTP helper bearer token is too short");
    }
    endpoint = {
      host: COMPUTER_USE_HTTP_HOST,
      port,
      url: `http://${COMPUTER_USE_HTTP_HOST}:${port}${COMPUTER_USE_HTTP_PATH}`,
      healthUrl: `http://${COMPUTER_USE_HTTP_HOST}:${port}${COMPUTER_USE_HEALTH_PATH}`,
    };
  }

  function appServerEnvironment() {
    if (!endpoint || !token) {
      throw new Error("Computer Use HTTP helper has not started");
    }
    return {
      [COMPUTER_USE_HTTP_URL_ENV]: endpoint.url,
      [COMPUTER_USE_HTTP_TOKEN_ENV]: token,
    };
  }

  async function spawnAndAwaitReady() {
    await ensureEndpoint();
    if (running) {
      if (runningAdmitted) {
        return appServerEnvironment();
      }
      const error = new Error(
        "Computer Use HTTP helper has an unadmitted direct child awaiting cleanup",
      );
      error.code = "computer-use-helper-cleanup-blocked";
      throw error;
    }
    const spawned = spawnProcess(executablePath, ["http-server"], {
      env: {
        ...environment,
        [COMPUTER_USE_HTTP_PORT_ENV]: String(endpoint.port),
        [COMPUTER_USE_HTTP_TOKEN_ENV]: token,
      },
      // stdin is the anonymous parent-control channel. Root Worker owns the
      // write end; helper EOF means its direct parent is gone.
      stdio: ["pipe", "pipe", "pipe"],
    });
    running = spawned;
    runningAdmitted = false;
    const readyIdentity = waitForReadyLine(spawned, readyTimeoutMs);
    spawned.stderr?.on("data", (chunk) => {
      logger.warn?.("[prototype] Computer Use HTTP helper", String(chunk).trim());
    });
    spawned.once("exit", (code, signal) => {
      if (running !== spawned) {
        return;
      }
      running = null;
      runningAdmitted = false;
      if (!desiredRunning) {
        return;
      }
      logger.error?.(
        `[prototype] Computer Use HTTP helper exited (${code ?? "null"} / ${signal ?? "null"})`,
      );
      scheduleRestart();
    });
    spawned.once("error", (error) => {
      if (running === spawned && spawned.pid == null) {
        running = null;
        runningAdmitted = false;
      }
      logger.error?.(
        "[prototype] Computer Use HTTP helper failed",
        errorMessage(error),
      );
    });
    try {
      const identity = await readyIdentity;
      const healthIdentity = await waitForHealth({
        child: spawned,
        healthUrl: endpoint.healthUrl,
        token,
        requestHealth,
        readyTimeoutMs,
        healthPollIntervalMs,
      });
      if (
        identity.pid !== spawned.pid ||
        healthIdentity.pid !== identity.pid ||
        healthIdentity.instanceId !== identity.instanceId
      ) {
        throw new Error("Computer Use HTTP helper readiness identity mismatch");
      }
      runningAdmitted = true;
    } catch (error) {
      await terminateAndProveExit(spawned, closeTimeoutMs);
      if (running === spawned) {
        running = null;
        runningAdmitted = false;
      }
      throw error;
    }
    return appServerEnvironment();
  }

  async function start() {
    desiredRunning = true;
    await stopping?.catch(() => {});
    if (starting) {
      return starting;
    }
    starting = (async () => {
      while (desiredRunning) {
        try {
          const admitted = await spawnAndAwaitReady();
          retryDelayMs = healthPollIntervalMs;
          return admitted;
        } catch (error) {
          if (!desiredRunning) {
            throw error;
          }
          logger.error?.(
            "[prototype] Computer Use HTTP helper admission failed; retrying",
            errorMessage(error),
          );
          await delay(retryDelayMs, { unref: true });
          retryDelayMs = Math.min(Math.max(retryDelayMs * 2, 100), 1_000);
        }
      }
      throw new Error("Computer Use HTTP helper start was cancelled");
    })().finally(() => {
      starting = null;
    });
    return starting;
  }

  function scheduleRestart() {
    if (restartPending || !desiredRunning || stopping) {
      return;
    }
    restartPending = true;
    queueMicrotask(() => {
      restartPending = false;
      if (!desiredRunning || stopping || running || starting) {
        return;
      }
      void start().catch((error) => {
        logger.error?.(
          "[prototype] Computer Use HTTP helper restart failed",
          errorMessage(error),
        );
      });
    });
  }

  async function stop() {
    desiredRunning = false;
    if (stopping) {
      return stopping;
    }
    stopping = (async () => {
      await starting?.catch(() => {});
      const exactChild = running;
      if (!exactChild) {
        return { stopped: true, pid: null };
      }
      const pid = exactChild.pid ?? null;
      await terminateAndProveExit(exactChild, closeTimeoutMs);
      if (running === exactChild) {
        running = null;
        runningAdmitted = false;
      }
      // The helper is gone, so its reserved loopback port is released. Drop
      // the endpoint too: the next start reserves a fresh port instead of
      // retrying forever against a port another process may have taken.
      endpoint = null;
      token = null;
      return { stopped: true, pid };
    })().finally(() => {
      stopping = null;
    });
    return stopping;
  }

  async function restart() {
    const stopped = await stop();
    const env = await start();
    return { ...stopped, env, pid: running?.pid ?? null };
  }

  return {
    appServerEnvironment,
    restart,
    start,
    stop,
    get pid() {
      return running?.pid ?? null;
    },
  };
}

function reserveLoopbackPort(host = COMPUTER_USE_HTTP_HOST) {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.unref?.();
    server.once("error", reject);
    server.listen({ host, port: 0, exclusive: true }, () => {
      const address = server.address();
      const port = typeof address === "object" && address ? address.port : null;
      server.close((error) => {
        if (error) {
          reject(error);
        } else {
          resolve(port);
        }
      });
    });
  });
}

function requestHelperHealth({ healthUrl, token, timeoutMs = 500 }) {
  return new Promise((resolve) => {
    const request = http.get(
      healthUrl,
      {
        headers: { Authorization: `Bearer ${token}` },
        timeout: timeoutMs,
      },
      (response) => {
        const chunks = [];
        response.on("data", (chunk) => chunks.push(chunk));
        response.once("end", () => {
          if (response.statusCode !== 200) {
            resolve(null);
            return;
          }
          try {
            const health = JSON.parse(Buffer.concat(chunks).toString("utf8"));
            resolve(
              health?.ok === true &&
                Number.isInteger(health.pid) &&
                typeof health.instanceId === "string" &&
                health.instanceId.length > 0
                ? { pid: health.pid, instanceId: health.instanceId }
                : null,
            );
          } catch {
            resolve(null);
          }
        });
      },
    );
    request.once("timeout", () => request.destroy());
    request.once("error", () => resolve(false));
  });
}

async function waitForHealth({
  child,
  healthUrl,
  token,
  requestHealth,
  readyTimeoutMs,
  healthPollIntervalMs,
}) {
  const deadline = Date.now() + readyTimeoutMs;
  while (Date.now() < deadline) {
    if (child.exitCode != null || child.signalCode != null) {
      throw new Error("Computer Use HTTP helper exited before becoming ready");
    }
    const identity = await requestHealth({ healthUrl, token });
    if (identity) {
      return identity;
    }
    await delay(healthPollIntervalMs, { unref: true });
  }
  child.kill?.("SIGTERM");
  throw new Error("Timed out waiting for Computer Use HTTP helper health");
}

function waitForChildExit(child, timeoutMs) {
  if (child.exitCode != null || child.signalCode != null) {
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
      child.removeListener?.("exit", onExit);
      resolve(value);
    };
    const onExit = () => finish(true);
    const timer = setTimeout(() => finish(false), timeoutMs);
    timer.unref?.();
    child.once?.("exit", onExit);
  });
}

async function terminateAndProveExit(child, timeoutMs) {
  child.kill?.("SIGTERM");
  let exited = await waitForChildExit(child, timeoutMs);
  if (!exited) {
    child.kill?.("SIGKILL");
    exited = await waitForChildExit(child, timeoutMs);
  }
  if (!exited) {
    const error = new Error(
      `Computer Use HTTP helper PID ${String(child.pid ?? "unknown")} did not exit`,
    );
    error.code = "computer-use-helper-exit-unproven";
    throw error;
  }
}

function waitForReadyLine(child, timeoutMs) {
  return new Promise((resolve, reject) => {
    const lines = createInterface({ input: child.stdout });
    let settled = false;
    const finish = (error, identity) => {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timer);
      lines.close();
      child.removeListener?.("exit", onExit);
      child.removeListener?.("error", onError);
      if (error) {
        reject(error);
      } else {
        resolve(identity);
      }
    };
    const onExit = () =>
      finish(new Error("Computer Use HTTP helper exited before READY"));
    const onError = (error) =>
      finish(
        error instanceof Error
          ? error
          : new Error(`Computer Use HTTP helper spawn failed: ${String(error)}`),
      );
    const timer = setTimeout(
      () => finish(new Error("Timed out waiting for Computer Use HTTP helper READY")),
      timeoutMs,
    );
    timer.unref?.();
    child.once?.("exit", onExit);
    child.once?.("error", onError);
    lines.once("line", (line) => {
      let ready;
      try {
        ready = JSON.parse(line);
      } catch {
        finish(new Error("Computer Use HTTP helper returned invalid READY JSON"));
        return;
      }
      if (
        ready?.ready !== true ||
        !Number.isInteger(ready.pid) ||
        typeof ready.instanceId !== "string" ||
        ready.instanceId.length === 0
      ) {
        finish(new Error("Computer Use HTTP helper returned invalid READY identity"));
        return;
      }
      finish(null, { pid: ready.pid, instanceId: ready.instanceId });
    });
  });
}

module.exports = {
  COMPUTER_USE_HTTP_HOST,
  COMPUTER_USE_HTTP_PATH,
  COMPUTER_USE_HTTP_TOKEN_ENV,
  COMPUTER_USE_HTTP_URL_ENV,
  createComputerUseHttpSupervisor,
};

module.exports.__test = { COMPUTER_USE_HTTP_PORT_ENV };
