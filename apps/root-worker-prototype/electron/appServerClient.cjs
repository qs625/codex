const { errorMessage } = require("./errorMessage.cjs");
const { handleRpcMessage } = require("./appServerRpcMessage.cjs");
const {
  notify: sharedNotify,
  rejectPendingRequests: sharedRejectPendingRequests,
  rejectServerRequest: sharedRejectServerRequest,
  request: sharedRequest,
  resetReadyPromise: sharedResetReadyPromise,
  respondToServerRequest: sharedRespondToServerRequest,
  sendRequest: sharedSendRequest,
} = require("./appServerClientShared.cjs");

const { spawn } = require("node:child_process");
const crypto = require("node:crypto");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const { createInterface } = require("node:readline");
const { EventEmitter } = require("node:events");
const {
  buildDesktopEnvironment,
  currentResourcesPath,
  findUpwardFile,
} = require("./environment.cjs");
const { ensureMorpheusHomeDefaults } = require("./homeDefaults.cjs");
const { resolveMorpheusHome } = require("./morpheusHome.cjs");
const {
  ensureMorpheusSourceInstructionSync,
  ensureWorkspaceExistsSync,
  removeMorpheusSourceInstructionIfManagedSync,
  resolveDefaultWorkspace,
  resolveOperationalWorkspace,
} = require("./workspace.cjs");
const {
  ensureSelfProjectSync,
  removeSelfProjectIfManagedSync,
} = require("./selfProject.cjs");
const {
  COMPUTER_USE_HELPER_APP_NAME,
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
  COMPUTER_USE_HELPER_EXECUTABLE_RELATIVE_PATH,
  COMPUTER_USE_STABLE_HELPER_APP_PATH,
  isComputerUseHelperBundle: isInstalledArtifactComputerUseHelperBundle,
  materializeStableComputerUseHelperApp,
  runSyncCommand,
} = require("./installedArtifactUpdate.cjs");

const DEFAULT_MOBILE_LISTEN_URL = "ws://0.0.0.0:8910";
const MOBILE_LISTEN_PORT_FALLBACK_ATTEMPTS = 20;
const MOBILE_CONNECTION_REFRESH_INTERVAL_MS = 5_000;
// The graceful-shutdown acknowledgement must leave room for the forced stop
// that follows it: a wedged app-server has to be gone within 30s so a runtime
// restart can never leave the payload alive with a half-closed backend.
const DEFAULT_GRACEFUL_SHUTDOWN_TIMEOUT_MS = 20_000;
// stopChildProcess escalates at timeoutMs (SIGTERM) and 2*timeoutMs (SIGKILL),
// so 3s bounds the whole forced stop to 7s: 20s + 7s stays inside the 30s
// runtime-restart watchdog.
const DEFAULT_GRACEFUL_SHUTDOWN_STOP_TIMEOUT_MS = 3_000;
const PACKAGED_APP_SERVER_FILE_NAME =
  process.platform === "win32" ? "app-server.exe" : "app-server";
const PACKAGED_APP_SERVER_RELATIVE_PATH = path.join(
  "bin",
  PACKAGED_APP_SERVER_FILE_NAME,
);
class AppServerClient extends EventEmitter {
  constructor(options = {}) {
    super();
    this.spawnProcess = options.spawnProcess ?? spawn;
    this.onStderr = typeof options.onStderr === "function" ? options.onStderr : null;
    this.privateEnvironment = { ...(options.privateEnvironment ?? {}) };
    this.environmentOptions = { ...(options.environmentOptions ?? {}) };
    this.gracefulShutdownTimeoutMs =
      options.gracefulShutdownTimeoutMs ?? DEFAULT_GRACEFUL_SHUTDOWN_TIMEOUT_MS;
    this.gracefulShutdownStopTimeoutMs =
      options.gracefulShutdownStopTimeoutMs ??
      DEFAULT_GRACEFUL_SHUTDOWN_STOP_TIMEOUT_MS;
    this.child = null;
    this.childStop = null;
    this.lastExit = null;
    this.expectedExits = new WeakMap();
    this.pending = new Map();
    this.nextRequestId = 1;
    this.hostInstanceId = options.hostInstanceId ?? crypto.randomUUID();
    this.mobileConnection = {
      enabled: false,
      reason: "app-server is starting",
    };
    this.mobileConnectionRefreshEnv = {};
    this.mobileConnectionRefreshTimer = null;
    this.resetReadyPromise();
    if (options.autoStart !== false) {
      void this.start().catch((error) => {
        this.readyReject(
          error instanceof Error ? error : new Error(String(error)),
        );
      });
    }
  }

  resetReadyPromise() {
    sharedResetReadyPromise(this);
  }

  stopMobileConnectionRefresh() {
    if (this.mobileConnectionRefreshTimer) {
      clearInterval(this.mobileConnectionRefreshTimer);
      this.mobileConnectionRefreshTimer = null;
    }
  }

  startMobileConnectionRefresh() {
    this.stopMobileConnectionRefresh();
    if (!this.mobileConnection.enabled) {
      return;
    }
    if (this.mobileConnectionRefreshEnv.ROOT_WORKER_MOBILE_ENDPOINT) {
      return;
    }
    const tick = () => this.refreshMobileConnectionInfo();
    this.mobileConnectionRefreshTimer = setInterval(
      tick,
      MOBILE_CONNECTION_REFRESH_INTERVAL_MS,
    );
    this.mobileConnectionRefreshTimer.unref?.();
  }

  refreshMobileConnectionInfo(options = {}) {
    const next = refreshMobileConnectionInfo(
      this.mobileConnection,
      this.mobileConnectionRefreshEnv,
      options,
    );
    if (mobileConnectionInfoEqual(next, this.mobileConnection)) {
      return false;
    }
    this.mobileConnection = next;
    this.emit("status", this.status);
    return true;
  }

  async ready() {
    return this.readyPromise;
  }

  async restart(reason = null) {
    const restartReason = reason ?? "app-server restart requested";
    this.emit("status", {
      ...this.status,
      restarting: true,
      reason: restartReason,
    });
    const stopped = await this.stopForRestart(restartReason);
    if (!stopped.ok) {
      return {
        ok: false,
        restarted: false,
        reason: stopped.reason,
      };
    }
    this.resetReadyPromise();
    try {
      await this.start();
      await this.ready();
      return {
        ok: true,
        restarted: true,
        pid: this.child?.pid ?? null,
        reason: restartReason,
      };
    } catch (error) {
      const restartError =
        error instanceof Error ? error : new Error(String(error));
      this.readyReject(restartError);
      this.readyPromise.catch(() => {});
      return {
        ok: false,
        restarted: false,
        reason: restartError.message,
      };
    }
  }

  async stopForRestart(reason) {
    return this.stop(reason, `app-server restarting: ${reason}`);
  }

  async stop(reason = "app-server stop requested", pendingMessage = `app-server stopping: ${reason}`) {
    return this.stopChildProcess({
      reason,
      pendingMessage,
      timeoutMs: 5_000,
      forceKill: true,
    });
  }

  async gracefulShutdown(reason = "app-server shutdown") {
    if (!isAppServerChildRunning(this.child)) {
      return { ok: true, skipped: true, reason: "app-server is not running" };
    }
    const timeoutMs = this.gracefulShutdownTimeoutMs;
    let response;
    try {
      response = await withTimeout(
        this.request("client/lifecycle/shutdown", { reason }).then(
          (response) => ({
            ok: Boolean(response?.shutdown),
            response,
            reason,
          }),
        ),
        timeoutMs,
        `Timed out waiting ${timeoutMs} ms for app-server graceful shutdown`,
      );
    } catch (error) {
      response = {
        ok: false,
        timedOut: isShutdownTimeoutError(error),
        reason: errorMessage(error),
      };
    }
    if (!response.ok) {
      if (!isAppServerChildRunning(this.child)) {
        // The app-server exited while the acknowledgement was in flight (for
        // example it finished teardown and closed the transport first).
        return {
          ok: true,
          skipped: true,
          exited: true,
          reason: "app-server exited during graceful shutdown",
        };
      }
      // A runtime restart must not wedge on an app-server that never
      // acknowledges: force-stop the owned child (SIGTERM, then SIGKILL) so
      // the caller can still exit the payload.
      const stopped = await this.stopChildProcess({
        reason,
        pendingMessage: `app-server force-stopped after failed graceful shutdown: ${reason}`,
        timeoutMs: this.gracefulShutdownStopTimeoutMs,
        forceKill: true,
      });
      return {
        ...response,
        forced: true,
        stopped,
        ok: false,
        reason:
          stopped.ok === false
            ? `${response.reason}; ${stopped.reason ?? "force stop failed"}`
            : response.reason,
      };
    }
    const stopped = await this.stop(reason, `app-server completing graceful shutdown: ${reason}`);
    return {
      ...response,
      ...stopped,
      ok: response.ok && stopped.ok !== false,
      reason: stopped.reason ?? response.reason,
    };
  }

  async stopChildProcess({
    reason,
    pendingMessage,
    timeoutMs = 5_000,
    forceKill = true,
  } = {}) {
    const child = this.child;
    this.stopMobileConnectionRefresh();
    this.rejectPendingRequests(new Error(pendingMessage ?? reason));
    if (!isAppServerChildRunning(child)) {
      if (this.child === child) {
        this.child = null;
      }
      return { ok: true };
    }
    if (this.childStop?.child === child) {
      return this.childStop.promise;
    }
    // Record the intent on this exact child so supervision can tell a
    // Host-initiated quit/restart apart from an unexpected crash, and so a
    // failed stop cannot mislabel a later crash of a different child.
    this.expectedExits.set(child, reason);
    const promise = Promise.resolve().then(() => new Promise((resolve) => {
      let settled = false;
      let forced = false;
      let terminationSent = false;
      const finish = (result = { ok: true }) => {
        if (settled) {
          return;
        }
        settled = true;
        clearTimeout(terminateTimeout);
        clearTimeout(timeout);
        clearTimeout(forceTimeout);
        child.removeListener("exit", onExit);
        child.stdin?.removeListener?.("error", terminate);
        if (result.ok && this.child === child) {
          this.child = null;
        }
        resolve(result);
      };
      const terminate = () => {
        clearTimeout(terminateTimeout);
        if (settled || terminationSent || typeof child.kill !== "function") {
          return;
        }
        terminationSent = true;
        if (child.kill() === false) {
          finish({ ok: false, reason: "Failed to stop app-server process" });
        }
      };
      const terminateTimeout = setTimeout(terminate, timeoutMs);
      terminateTimeout.unref?.();
      const timeout = setTimeout(
        () => {
          if (!forceKill || typeof child.kill !== "function") {
            finish({
              ok: false,
              reason: "Timed out waiting for app-server process to exit",
            });
            return;
          }
          forced = true;
          if (child.kill("SIGKILL") === false) {
            finish({
              ok: false,
              reason: "Failed to force stop app-server process",
            });
          }
        },
        timeoutMs * 2,
      );
      timeout.unref?.();
      const forceTimeout = setTimeout(
        () =>
          finish({
            ok: false,
            reason: "Timed out waiting for force-stopped app-server process",
          }),
        timeoutMs * 2 + 1_000,
      );
      forceTimeout.unref?.();
      const onExit = () => finish({ ok: true, forced });
      child.once("exit", onExit);
      if (!isAppServerChildRunning(child)) {
        onExit();
        return;
      }
      if (typeof child.stdin?.end === "function" && !child.stdin.destroyed) {
        child.stdin.once?.("error", terminate);
        try {
          child.stdin.end();
        } catch {
          terminate();
        }
      } else {
        terminate();
      }
    })).finally(() => {
      if (this.childStop?.promise === promise) this.childStop = null;
      // If the stop never proved the child exited, the child is still alive and
      // may crash later. Drop the intent so that crash is not misread as a
      // Host-requested exit.
      if (isAppServerChildRunning(child)) {
        this.expectedExits.delete(child);
      }
    });
    this.childStop = { child, promise };
    return promise;
  }

  rejectPendingRequests(error) {
    sharedRejectPendingRequests(this, error);
  }

  async request(method, params, options) {
    return sharedRequest(this, method, params, options);
  }

  async notify(method, params) {
    return sharedNotify(this, method, params);
  }

  async respondToServerRequest(id, result) {
    return sharedRespondToServerRequest(this, id, result);
  }

  async rejectServerRequest(id, message, code = -32601) {
    return sharedRejectServerRequest(this, id, message, code);
  }

  get status() {
    return {
      connected: isAppServerChildRunning(this.child),
      pid: this.child?.pid ?? null,
      mobileConnection: this.mobileConnection,
      ...(!isAppServerChildRunning(this.child) && this.lastExit
        ? { lastExit: this.lastExit }
        : {}),
    };
  }

  getMobileConnectionInfo() {
    return this.mobileConnection;
  }

  async start() {
    const env = withAllocationStackTraceFlag({
      ...buildAppServerEnvironment(process.env, this.environmentOptions),
      ...this.privateEnvironment,
    });
    const morpheusHome = env.MORPHEUS_HOME;
    ensureMorpheusHomeDefaults(morpheusHome, { warn: console.warn });
    const appServerCwd = prepareAppServerWorkspace(env, {
      cwd: process.cwd(),
      warn: console.warn,
    });
    const launch = await resolveAppServerLaunch(process.env, {
      resourcesPath: currentResourcesPath(),
      morpheusHome,
      randomToken: () => crypto.randomBytes(32).toString("base64url"),
      writeTokenFile,
      checkListenAvailable: canBindWebSocketListenUrl,
    });
    this.mobileConnection = launch.mobileConnection;
    this.mobileConnectionRefreshEnv = launch.mobileConnectionEnv ?? {};
    const spawnOptions = {
      cwd: appServerCwd,
      env,
      shell: true,
      stdio: "pipe",
    };
    if (launch.diagnostic) {
      delete env.MORPHEUS_DIAGNOSTIC_MALLOC_BINARY;
      delete env.MORPHEUS_DIAGNOSTIC_MALLOC_SHA256;
      delete env.MallocStackLoggingNoCompact;
      delete env.MallocStackLoggingDirectory;
      env.MallocStackLogging = "1";
      this.child = this.spawnProcess(launch.diagnostic.file, launch.diagnostic.args, {
        ...spawnOptions,
        shell: false,
      });
    } else {
      this.child = this.spawnProcess(launch.command, spawnOptions);
    }

    const child = this.child;

    child.stderr.on("data", (chunk) => {
      process.stderr.write(chunk);
      if (this.onStderr) {
        try {
          this.onStderr(chunk, {
            pid: typeof child.pid === "number" ? child.pid : null,
          });
        } catch {
          // Diagnostics must never break the app-server stdio plumbing.
        }
      }
    });

    // The stream can report EPIPE after the process has emitted exit.
    child.stdin?.on?.("error", () => {});
    let exitRecorded = false;
    let transportClosedReason = null;
    const noteTransportClosed = (reason) => {
      if (exitRecorded || this.child !== child || transportClosedReason) {
        return;
      }
      if (this.expectedExits.has(child)) {
        // A Host-requested stop closes stdio as part of the normal exit.
        return;
      }
      transportClosedReason = reason;
      console.warn(`[prototype] ${reason}`);
      // The pipe is gone even if the process is still alive. Reject waiters
      // now instead of leaving every renderer IPC to hit its RPC timeout, and
      // terminate the orphan so Host supervision can restart it.
      this.rejectPendingRequests(new Error(reason));
      if (isAppServerChildRunning(child) && typeof child.kill === "function") {
        try {
          if (child.kill("SIGTERM") !== false) {
            const forceTimer = setTimeout(() => {
              if (isAppServerChildRunning(child)) {
                try {
                  child.kill("SIGKILL");
                } catch {
                  // Process is already gone.
                }
              }
            }, 1_000);
            forceTimer.unref?.();
          }
        } catch {
          // Best effort; the supervisor still observes the exit.
        }
      }
    };
    const recordChildExit = (code, signal, reasonOverride = null) => {
      if (this.child === child) {
        this.child = null;
      }
      this.stopMobileConnectionRefresh();
      if (exitRecorded) {
        return;
      }
      exitRecorded = true;
      const reason =
        reasonOverride ??
        transportClosedReason ??
        `app-server exited (${code ?? "null"} / ${signal ?? "null"})`;
      const error = new Error(reason);
      this.rejectPendingRequests(error);
      // Typed exit facts let the Host supervision layer decide whether this
      // was expected (quit/restart) or a crash worth recovering from.
      this.lastExit = {
        code: typeof code === "number" ? code : null,
        signal: typeof signal === "string" ? signal : null,
        pid: typeof child.pid === "number" ? child.pid : null,
        at: Date.now(),
        expected: this.expectedExits.has(child),
      };
      this.expectedExits.delete(child);
      this.emit("exit", { ...this.lastExit, reason });
      this.emit("status", { connected: false, reason });
    };
    child.on("exit", (code, signal) => {
      recordChildExit(code, signal);
    });
    // A spawn failure (for example ENOENT/EACCES on the direct diagnostic
    // launch) emits `error` without necessarily emitting `exit`. Treat it as a
    // typed exit so Host supervision can recover or escalate instead of an
    // unhandled error crashing Main. Errors after a successful spawn (such as a
    // failed kill) are left to the real exit event. Registered for every spawn
    // because some post-spawn ChildProcess errors are emitted more than once.
    child.on?.("error", (error) => {
      if (child.pid != null) {
        console.error(
          "[prototype] app-server child error",
          errorMessage(error),
        );
        return;
      }
      recordChildExit(null, null, `app-server failed to start: ${errorMessage(error)}`);
    });

    const stdout = createInterface({ input: child.stdout });
    stdout.on("close", () => {
      noteTransportClosed("app-server stdio transport closed unexpectedly");
    });
    // readline forwards stream errors through the Interface as well as the
    // underlying stream; without this listener an EPIPE becomes an unhandled
    // exception before the transport-closed path can reject pending RPCs.
    stdout.on("error", (error) => {
      console.warn(
        "[prototype] app-server stdout interface error",
        errorMessage(error),
      );
      noteTransportClosed("app-server stdio transport errored");
    });
    child.stdout?.on?.("error", () => {
      noteTransportClosed("app-server stdio transport errored");
    });
    stdout.on("line", (line) => {
      if (!line.trim()) {
        return;
      }
      try {
        this.handleMessage(JSON.parse(line));
      } catch (error) {
        console.error("Failed to parse app-server message", line, error);
      }
    });

    void this.initialize();
    this.startMobileConnectionRefresh();
  }

  async initialize() {
    try {
      const initializeResult = await this.request("initialize", {
        clientInfo: {
          name: "root_worker_prototype_electron",
          title: "Root Worker Prototype",
          version: "0.1.0",
        },
        capabilities: {
          experimentalApi: true,
        },
      });
      await this.notify("initialized", {});
      const registration = await this.sendRequest("client/lifecycle/register", {
        hostId: this.hostInstanceId,
      });
      if (!registration?.registered) {
        throw new Error(
          registration?.reason ??
            "app-server did not register this client as the Host lifecycle consumer",
        );
      }
      this.readyResolve();
      this.emit("status", { ...this.status, initializeResult });
    } catch (error) {
      this.readyReject(
        error instanceof Error ? error : new Error(String(error)),
      );
    }
  }

  write(message) {
    if (!this.child) {
      throw new Error("app-server process is not running");
    }
    this.child.stdin.write(`${JSON.stringify(message)}\n`);
  }

  sendRequest(method, params, options = {}) {
    return sharedSendRequest(this, method, params, {
      removePendingOnWriteError: true,
      ...options,
    });
  }

  handleMessage(message) {
    handleRpcMessage(this, message, "app-server");
  }
}

module.exports = {
  AppServerClient,
  findPackagedComputerUseHelper,
  materializeCurrentComputerUseHelperApp,
};

module.exports.__test = {
  buildAppServerEnvironment,
  withAllocationStackTraceFlag,
  buildDefaultAppServerCommand,
  buildMobileConnectionLaunch,
  prepareAppServerWorkspace,
  readTokenFile,
  resolveDefaultAppServerBinary,
  resolveAppServerLaunch,
  refreshMobileConnectionInfo,
  resolveLanEndpoint,
  writeTokenFile,
};

function withTimeout(promise, timeoutMs, message) {
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      const error = new Error(message);
      error.code = "timeout";
      error.timedOut = true;
      reject(error);
    }, timeoutMs);
    timeout.unref?.();
    Promise.resolve(promise).then(
      (value) => {
        clearTimeout(timeout);
        resolve(value);
      },
      (error) => {
        clearTimeout(timeout);
        reject(error);
      },
    );
  });
}

function isShutdownTimeoutError(error) {
  return Boolean(
    error &&
      (error.timedOut === true ||
        error.code === "timeout" ||
        error.name === "TimeoutError"),
  );
}

function isAppServerChildRunning(child) {
  return Boolean(
    child &&
      child.exitCode == null &&
      child.signalCode == null,
  );
}

function withAllocationStackTraceFlag(env, readFileSync = fs.readFileSync) {
  try {
    // Same exact-byte convention as provider-phase-trace.flag; no truthy values
    // or newline trimming. Only the spawned app-server environment is changed.
    const flag = readFileSync(
      path.join(env.MORPHEUS_HOME, "diagnostics", "allocation-stack-trace.flag"),
    );
    if (flag.equals(Buffer.from("1"))) {
      return { ...env, MallocStackLogging: "lite" };
    }
  } catch {
    // Missing/unreadable diagnostics opt out without logging environment data.
  }
  return env;
}

function buildAppServerEnvironment(baseEnv = process.env, environmentOptions = {}) {
  const home = baseEnv.HOME ?? environmentOptions.home ?? os.homedir();
  const env = buildDesktopEnvironment(
    {
      ...baseEnv,
      HOME: home,
    },
    {
      ...environmentOptions,
      home,
    },
  );
  env.HOME = home;
  env.MORPHEUS_HOME = resolveMorpheusHome(env);
  for (const name of [
    "MORPHEUS_COMPUTER_USE_HELPER_MODE",
    "MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE",
    "MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID",
    "MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH",
    "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH",
  ]) {
    delete env[name];
  }
  return env;
}

function materializeCurrentComputerUseHelperApp(options = {}) {
  const platform = options.platform ?? process.platform;
  const resourcesPath = options.resourcesPath ?? currentResourcesPath();
  const shouldAttempt =
    options.selfHealComputerUseHelper ?? options.resourcesPath === undefined;
  if (!shouldAttempt || platform !== "darwin" || !resourcesPath) {
    return {
      status: "skipped",
      reason: "stable Computer Use helper self-healing is unavailable",
    };
  }
  const stableHelperAppPath =
    options.stableComputerUseHelperAppPath ??
    COMPUTER_USE_STABLE_HELPER_APP_PATH;
  const sourceAppPath = path.join(
    resourcesPath,
    COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  );
  const runCommand =
    options.runCommand ??
    ((command, args, commandOptions) =>
      runSyncCommand(command, args, commandOptions));
  try {
    const result = materializeStableComputerUseHelperApp({
      runCommand,
      sourceAppPath,
      targetAppPath: stableHelperAppPath,
    });
    if (
      result.status === "skipped" &&
      result.reason !== "source app is not the packaged Computer Use helper"
    ) {
      warnComputerUseHelperSelfHeal(options.warn, result.reason);
    }
    return result;
  } catch (error) {
    const message = errorMessage(error);
    warnComputerUseHelperSelfHeal(
      options.warn,
      `stable Computer Use helper materialization failed: ${message}`,
    );
    return {
      status: "failed",
      reason: message,
      sourceAppPath,
      targetAppPath: stableHelperAppPath,
    };
  }
}

function warnComputerUseHelperSelfHeal(warn, message) {
  const logger = warn === undefined ? console.warn : warn;
  if (typeof logger === "function") {
    logger(`[Computer Use] ${message}`);
  }
}

function prepareAppServerWorkspace(env, options = {}) {
  let appServerCwd = options.cwd ?? process.cwd();
  const packagedBinary = findPackagedAppServerBinaryPath(options);
  if (!packagedBinary) {
    return appServerCwd;
  }
  const sourceWorkspace = resolveDefaultWorkspace(env, {
    ...options,
    isPackagedApp: true,
    sourceOnly: true,
  });
  if (sourceWorkspace) {
    ensureMorpheusSourceInstructionSync(env, sourceWorkspace, options);
    ensureSelfProjectSync(env, sourceWorkspace, options);
    env.ROOT_WORKER_WORKSPACE = sourceWorkspace;
    return sourceWorkspace;
  }
  appServerCwd = resolveOperationalWorkspace(env);
  ensureWorkspaceExistsSync(appServerCwd);
  removeMorpheusSourceInstructionIfManagedSync(env, options);
  removeSelfProjectIfManagedSync(env, options);
  delete env.ROOT_WORKER_WORKSPACE;
  return appServerCwd;
}

async function resolveAppServerLaunch(baseEnv = process.env, options = {}) {
  const customCommand = baseEnv.APP_SERVER_CMD ?? baseEnv.CODEX_APP_SERVER_CMD;
  const capsulePin = readCapsuleDiagnosticPin(options.resourcesPath);
  const diagnosticFile = capsulePin?.file ?? baseEnv.MORPHEUS_DIAGNOSTIC_MALLOC_BINARY;
  const diagnosticHash = capsulePin?.sha256 ?? baseEnv.MORPHEUS_DIAGNOSTIC_MALLOC_SHA256;
  if (capsulePin && (baseEnv.MORPHEUS_DIAGNOSTIC_MALLOC_BINARY ||
      baseEnv.MORPHEUS_DIAGNOSTIC_MALLOC_SHA256)) {
    throw new Error("Capsule diagnostic pin cannot be overridden by environment");
  }
  if (diagnosticFile || diagnosticHash) {
    if (customCommand) {
      throw new Error("Diagnostic malloc launch cannot use a custom app-server command");
    }
    validateDiagnosticExecutable(diagnosticFile, diagnosticHash);
  }
  if (customCommand) {
    return {
      command: customCommand,
      mobileConnection: {
        enabled: false,
        reason:
          "Mobile listener is unavailable when APP_SERVER_CMD overrides app-server launch.",
      },
      mobileConnectionEnv: captureMobileConnectionEnv(baseEnv),
    };
  }
  const mobileLaunch = await buildMobileConnectionLaunch(baseEnv, options);
  return {
    ...(diagnosticFile ? {
      diagnostic: {
        file: diagnosticFile,
        args: buildAppServerArgs(mobileLaunch),
      },
    } : {}),
    command: buildDefaultAppServerCommand({
      appServerBinary: resolveDefaultAppServerBinary(options),
      mobileLaunch,
    }),
    mobileConnection: mobileLaunch.info,
    mobileConnectionEnv: captureMobileConnectionEnv(baseEnv),
  };
}

function readCapsuleDiagnosticPin(resourcesPath) {
  if (!resourcesPath) return null;
  const file = path.join(resourcesPath, "morpheus-diagnostic-malloc.json");
  let fd;
  try {
    fd = fs.openSync(file, fs.constants.O_RDONLY | fs.constants.O_NOFOLLOW);
  } catch (error) {
    if (error.code === "ENOENT") return null;
    throw error;
  }
  try {
    const stat = fs.fstatSync(fd);
    if (!stat.isFile() || stat.size > 1024) throw new Error("Invalid Capsule diagnostic pin");
    const buffer = Buffer.alloc(stat.size);
    if (fs.readSync(fd, buffer, 0, buffer.length, 0) !== buffer.length) {
      throw new Error("Incomplete Capsule diagnostic pin");
    }
    const pin = JSON.parse(buffer.toString("utf8"));
    if (Object.keys(pin).sort().join(",") !== "binary,sha256" ||
        pin.binary !== "bin/app-server" || !/^[a-f0-9]{64}$/.test(pin.sha256)) {
      throw new Error("Invalid Capsule diagnostic pin");
    }
    const binary = path.join(resourcesPath, "bin", "app-server");
    // Only the current payload's own fixed native resource, never an arbitrary path.
    if (fs.realpathSync(resourcesPath) !== resourcesPath ||
        fs.realpathSync(binary) !== binary) throw new Error("Escaping Capsule diagnostic binary");
    return { file: binary, sha256: pin.sha256 };
  } finally {
    fs.closeSync(fd);
  }
}

function validateDiagnosticExecutable(file, expectedHash) {
  if (process.platform !== "darwin" || !file || !path.isAbsolute(file) ||
      !/^[a-f0-9]{64}$/.test(expectedHash ?? "") ||
      fs.realpathSync(file) !== file || !fs.statSync(file).isFile()) {
    throw new Error("Diagnostic malloc launch requires a pinned native macOS executable");
  }
  fs.accessSync(file, fs.constants.X_OK);
  const fd = fs.openSync(file, "r");
  const hash = crypto.createHash("sha256");
  const buffer = Buffer.alloc(64 * 1024);
  try {
    const count = fs.readSync(fd, buffer, 0, buffer.length, null);
    // Thin 64-bit Mach-O only; scripts, shell wrappers and fat launchers fail closed.
    if (count < 32 || buffer.readUInt32LE(0) !== 0xfeedfacf ||
        buffer.readUInt32LE(12) !== 2) {
      throw new Error("Diagnostic malloc executable must be a thin native Mach-O");
    }
    hash.update(buffer.subarray(0, count));
    for (let n; (n = fs.readSync(fd, buffer, 0, buffer.length, null)) > 0;) {
      hash.update(buffer.subarray(0, n));
    }
  } finally {
    fs.closeSync(fd);
  }
  if (hash.digest("hex") !== expectedHash) {
    throw new Error("Diagnostic malloc executable hash mismatch");
  }
}

function buildAppServerArgs(mobileLaunch) {
  return [
    "--listen", "stdio://",
    ...(mobileLaunch.enabled ? [
      "--mobile-listen", mobileLaunch.listenUrl,
      "--ws-auth", "capability-token",
      "--ws-token-file", mobileLaunch.tokenFile,
    ] : []),
  ];
}

function buildDefaultAppServerCommand({ appServerBinary, mobileLaunch }) {
  const base = `${appServerBinary} --listen stdio://`;
  if (!mobileLaunch.enabled) {
    return base;
  }
  return [
    base,
    "--mobile-listen",
    shellQuote(mobileLaunch.listenUrl),
    "--ws-auth capability-token",
    "--ws-token-file",
    shellQuote(mobileLaunch.tokenFile),
  ].join(" ");
}

async function buildMobileConnectionLaunch(baseEnv = process.env, options = {}) {
  const listenUrl = baseEnv.ROOT_WORKER_MOBILE_LISTEN ?? DEFAULT_MOBILE_LISTEN_URL;
  if (listenUrl === "off") {
    return {
      enabled: false,
      info: {
        enabled: false,
        reason: "Mobile listener is disabled by ROOT_WORKER_MOBILE_LISTEN=off.",
      },
    };
  }
  const parsedListenUrl = parseMobileWebSocketListenUrl(listenUrl);
  if (!parsedListenUrl) {
    return {
      enabled: false,
      info: {
        enabled: false,
        reason: "ROOT_WORKER_MOBILE_LISTEN must be a ws://IP:PORT bind URL.",
      },
    };
  }
  const chosenListenUrl = await resolveAvailableMobileListenUrl(
    listenUrl,
    parsedListenUrl,
    baseEnv,
    options,
  );
  if (!chosenListenUrl) {
    return {
      enabled: false,
      info: {
        enabled: false,
        reason: buildUnavailableMobileListenReason(listenUrl, baseEnv),
      },
    };
  }
  const morpheusHome = options.morpheusHome ?? resolveMorpheusHome(baseEnv);
  const tokenFile =
    options.tokenFile ??
    path.join(morpheusHome, "root-worker-mobile-ws-token");
  // Reuse the persisted token when no explicit override is configured.
  // app-server reads this file once at startup, so rotating it on every
  // launch/restart silently invalidates every connected mobile client and
  // any second Host instance sharing the same file.
  const envToken = baseEnv.ROOT_WORKER_MOBILE_TOKEN;
  const persistedToken =
    envToken == null
      ? (options.readTokenFile ?? readTokenFile)(tokenFile)
      : null;
  const token = envToken ?? persistedToken ?? options.randomToken?.();
  if (!token) {
    return {
      enabled: false,
      info: {
        enabled: false,
        reason: "Mobile listener token generation failed.",
      },
    };
  }
  options.writeTokenFile?.(tokenFile, token);
  const endpoint = resolveLanEndpoint(chosenListenUrl, baseEnv, options);
  return {
    enabled: true,
    listenUrl: chosenListenUrl,
    token,
    tokenFile,
    info: {
      enabled: true,
      bindEndpoint: chosenListenUrl,
      endpoint,
      token,
      auth: "capability-token",
    },
  };
}

async function resolveAvailableMobileListenUrl(
  listenUrl,
  parsedListenUrl,
  baseEnv,
  options,
) {
  if (!options.checkListenAvailable) {
    return listenUrl;
  }
  if (await options.checkListenAvailable(listenUrl)) {
    return listenUrl;
  }
  if (baseEnv.ROOT_WORKER_MOBILE_ENDPOINT) {
    return null;
  }
  for (
    let port = parsedListenUrl.port + 1, attempts = 0;
    port <= 65535 && attempts < MOBILE_LISTEN_PORT_FALLBACK_ATTEMPTS;
    port += 1, attempts += 1
  ) {
    const candidate = formatMobileWebSocketListenUrl(parsedListenUrl.host, port);
    if (await options.checkListenAvailable(candidate)) {
      return candidate;
    }
  }
  return null;
}

function buildUnavailableMobileListenReason(listenUrl, baseEnv) {
  if (baseEnv.ROOT_WORKER_MOBILE_ENDPOINT) {
    return `Mobile listener bind address is unavailable: ${listenUrl}. Automatic port fallback is disabled because ROOT_WORKER_MOBILE_ENDPOINT is set.`;
  }
  return `Mobile listener bind address is unavailable: ${listenUrl}. No fallback port was available.`;
}

function captureMobileConnectionEnv(baseEnv = process.env) {
  return {
    ROOT_WORKER_MOBILE_ENDPOINT: baseEnv.ROOT_WORKER_MOBILE_ENDPOINT,
  };
}

function refreshMobileConnectionInfo(info, baseEnv = process.env, options = {}) {
  if (!info?.enabled) {
    return info;
  }
  const endpoint = resolveLanEndpoint(info.bindEndpoint, baseEnv, options);
  if (endpoint === info.endpoint) {
    return info;
  }
  return {
    ...info,
    endpoint,
  };
}

function resolveLanEndpoint(listenUrl, baseEnv = process.env, options = {}) {
  const override = baseEnv.ROOT_WORKER_MOBILE_ENDPOINT;
  if (override) {
    return override;
  }
  let url;
  try {
    url = new URL(listenUrl);
  } catch {
    return listenUrl;
  }
  if (
    url.hostname === "0.0.0.0" ||
    url.hostname === "::" ||
    url.hostname === "[::]"
  ) {
    const lanAddress = firstLanIpv4Address(
      typeof options.networkInterfaces === "function"
        ? options.networkInterfaces()
        : options.networkInterfaces,
    ) ?? "127.0.0.1";
    url.hostname = lanAddress;
  }
  return url.toString();
}

function firstLanIpv4Address(networkInterfaces = os.networkInterfaces()) {
  for (const entries of Object.values(networkInterfaces)) {
    for (const entry of entries ?? []) {
      if (
        entry.family === "IPv4" &&
        !entry.internal &&
        typeof entry.address === "string"
      ) {
        return entry.address;
      }
    }
  }
  return null;
}

function mobileConnectionInfoEqual(left, right) {
  if (left === right) {
    return true;
  }
  return JSON.stringify(left) === JSON.stringify(right);
}

function readTokenFile(tokenFile) {
  try {
    const existing = fs.readFileSync(tokenFile, "utf8").trim();
    return existing || null;
  } catch {
    // Missing or unreadable file: the caller generates a fresh token.
    return null;
  }
}

function writeTokenFile(tokenFile, token) {
  const nextContents = `${token}\n`;
  // Only touch the file when the token actually changes, so repeated launches
  // (including supervisor restarts) do not churn mtime or risk a torn read.
  try {
    if (fs.readFileSync(tokenFile, "utf8") === nextContents) {
      fs.chmodSync(tokenFile, 0o600);
      return;
    }
  } catch {
    // Fall through and write.
  }
  fs.mkdirSync(path.dirname(tokenFile), { recursive: true });
  // Write to a sibling temp file and rename, so a concurrent reader (another
  // Host instance reusing the same token file) never observes a partial token.
  const tempFile = `${tokenFile}.${process.pid}.tmp`;
  try {
    fs.writeFileSync(tempFile, nextContents, { mode: 0o600 });
    fs.chmodSync(tempFile, 0o600);
    fs.renameSync(tempFile, tokenFile);
  } catch (error) {
    try {
      fs.unlinkSync(tempFile);
    } catch {
      // Best effort cleanup; the original error is what matters.
    }
    throw error;
  }
  fs.chmodSync(tokenFile, 0o600);
}

function canBindWebSocketListenUrl(listenUrl) {
  const parsed = parseMobileWebSocketListenUrl(listenUrl);
  if (!parsed) {
    return Promise.resolve(false);
  }
  return new Promise((resolve) => {
    const server = net.createServer();
    let settled = false;
    const settle = (available) => {
      if (settled) {
        return;
      }
      settled = true;
      server.removeAllListeners();
      if (server.listening) {
        server.close(() => resolve(available));
      } else {
        resolve(available);
      }
    };
    server.once("error", () => settle(false));
    server.once("listening", () => settle(true));
    server.listen({
      host: parsed.host,
      port: parsed.port,
      exclusive: true,
    });
  });
}

function parseMobileWebSocketListenUrl(listenUrl) {
  if (!listenUrl.startsWith("ws://")) {
    return null;
  }
  const socketAddress = listenUrl.slice("ws://".length);
  if (
    !socketAddress ||
    socketAddress.includes("/") ||
    socketAddress.includes("?") ||
    socketAddress.includes("#")
  ) {
    return null;
  }

  let host;
  let portString;
  if (socketAddress.startsWith("[")) {
    const closingBracket = socketAddress.indexOf("]");
    if (closingBracket === -1 || socketAddress[closingBracket + 1] !== ":") {
      return null;
    }
    host = socketAddress.slice(1, closingBracket);
    portString = socketAddress.slice(closingBracket + 2);
  } else {
    const separator = socketAddress.lastIndexOf(":");
    if (separator === -1 || socketAddress.indexOf(":") !== separator) {
      return null;
    }
    host = socketAddress.slice(0, separator);
    portString = socketAddress.slice(separator + 1);
  }

  const port = Number(portString);
  if (
    net.isIP(host) === 0 ||
    !Number.isInteger(port) ||
    port < 1 ||
    port > 65535 ||
    String(port) !== portString
  ) {
    return null;
  }

  return { host, port };
}

function formatMobileWebSocketListenUrl(host, port) {
  const formattedHost = host.includes(":") ? `[${host}]` : host;
  return `ws://${formattedHost}:${port}`;
}

function resolveDefaultAppServerBinary(options = {}) {
  const packagedBinary = findPackagedAppServerBinaryPath(options);
  if (packagedBinary) {
    return shellQuote(packagedBinary);
  }
  return resolveWorkspaceAppServerBinary(options);
}

function findPackagedAppServerBinaryPath(options = {}) {
  const existsSync = options.existsSync ?? fs.existsSync;
  const resourcesPath = options.resourcesPath ?? currentResourcesPath();
  if (resourcesPath) {
    const packagedBinary = path.join(
      resourcesPath,
      PACKAGED_APP_SERVER_RELATIVE_PATH,
    );
    if (existsSync(packagedBinary)) {
      return packagedBinary;
    }
  }
  return null;
}

function findPackagedComputerUseHelper(options = {}) {
  const existsSync = options.existsSync ?? fs.existsSync;
  const readFileSync = options.readFileSync ?? fs.readFileSync;
  const resourcesPath = options.resourcesPath ?? currentResourcesPath();
  const stableHelperAppPath =
    options.stableComputerUseHelperAppPath ??
    COMPUTER_USE_STABLE_HELPER_APP_PATH;
  const stableExecutablePath = path.join(
    stableHelperAppPath,
    "Contents",
    "MacOS",
    COMPUTER_USE_HELPER_APP_NAME,
  );
  const stableExecutableExists = existsSync(stableExecutablePath);
  const stableHelperValid =
    !options.ignoreStableComputerUseHelperApp &&
    stableExecutableExists &&
    isInstalledArtifactComputerUseHelperBundle(stableHelperAppPath, { readFileSync });
  if (stableHelperValid) {
    return {
      executablePath: stableExecutablePath,
      bundleIdentifier: COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
      bundlePath: stableHelperAppPath,
      stableHelperAppPath,
      stable: true,
    };
  }
  const stableFallbackReason = options.ignoreStableComputerUseHelperApp
    ? "stable Computer Use helper materialization failed"
    : stableExecutableExists
      ? "stable Computer Use helper path contains a different app bundle"
      : "stable Computer Use helper app is unavailable";
  if (!resourcesPath) {
    return {
      stableHelperAppPath,
      fallbackReason: stableExecutableExists
        ? stableFallbackReason
        : "packaged runtime resources are unavailable",
    };
  }
  const executablePath = path.join(
    resourcesPath,
    COMPUTER_USE_HELPER_EXECUTABLE_RELATIVE_PATH,
  );
  if (!existsSync(executablePath)) {
    return {
      stableHelperAppPath,
      fallbackReason: "release-local Computer Use helper is unavailable",
    };
  }
  return {
    executablePath,
    bundleIdentifier: COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
    bundlePath: path.join(resourcesPath, COMPUTER_USE_HELPER_APP_RELATIVE_PATH),
    stableHelperAppPath,
    stable: false,
    fallbackReason: stableFallbackReason,
  };
}

function resolveWorkspaceAppServerBinary(options = {}) {
  const workspaceBinary = findUpwardFile(
    path.join("codex-rs", "target", "debug", "app-server"),
    options,
  );
  if (workspaceBinary) {
    return shellQuote(workspaceBinary);
  }
  const workspaceReleaseBinary = findUpwardFile(
    path.join("codex-rs", "target", "release", "app-server"),
    options,
  );
  if (workspaceReleaseBinary) {
    return shellQuote(workspaceReleaseBinary);
  }
  return "app-server";
}

function shellQuote(value) {
  return `"${value.replaceAll('"', '\\"')}"`;
}
