"use strict";

const { errorMessage } = require("./errorMessage.cjs");
const { nullableTrimmed: normalizeReason } = require("./textNormalize.cjs");

const { errorResult, okResult } = require("./mcpResult.cjs");

// Client-side `request_runtime_restart` tool.
//
// Published by the in-process `morpheus_browser` MCP server
// (`browserMcpTools.cjs`), same path as `manage_project_tasks` /
// `schedule_*`. Restarting is a client-owned action: this module only asks the
// Host to gracefully shut the owned app-server down and then exit the payload,
// so the Runtime Capsule Launcher can start the currently selected Capsule.
// It never builds, selects a candidate, or spawns pnpm/cargo/packager.

const REQUEST_RUNTIME_RESTART_TOOL_NAME = "request_runtime_restart";
const AUTHORIZED_AGENT_PATH = "/self";
// Hard upper bound for one restart: the graceful shutdown plus its forced stop
// must finish well inside this, and the payload must exit even if a shutdown
// step never settles. Leaving the runtime alive after a restart request wedges
// every later MCP tool call, so this is a last-resort watchdog, not the normal
// path.
const RESTART_WATCHDOG_MS = 30_000;

const requestRuntimeRestartTool = {
  name: REQUEST_RUNTIME_RESTART_TOOL_NAME,
  description:
    "Restart the running Morpheus Runtime Capsule so it picks up the currently " +
    "selected Capsule. This only stops the app-server gracefully (durable " +
    "interrupted state is persisted) and exits the payload; the Launcher starts " +
    "the selected Capsule. It does not build anything. Use it after the relevant " +
    "frontend/backend builds needed for your changes have already completed.",
  inputSchema: {
    type: "object",
    properties: {
      reason: {
        type: "string",
        description: "Optional concise reason for restarting the running Morpheus Runtime Capsule.",
      },
    },
    required: [],
    additionalProperties: false,
  },
};

/// Execute one `request_runtime_restart` call.
///
/// Authorization is by the calling thread's agent path (never model-supplied):
/// only `/self` may restart the Runtime.
///
/// The restart is *scheduled*, not awaited. This tool is invoked from inside an
/// `exec` cell, and the app-server shutdown it requests waits for that same
/// cell to settle. Awaiting the shutdown here would deadlock: the cell waits
/// for the shutdown RPC, and the shutdown waits for the cell. Returning the
/// accepted result first lets the cell settle; the deferred scheduler then runs
/// `gracefulShutdownAppServer(reason)` (which persists active turns as
/// `interrupted`) followed by `appExit(1)`. The result is explicit that the
/// shutdown is only scheduled, so the model is never told it already completed.
async function executeRequestRuntimeRestartTool(
  input,
  { threadId, adapter } = {},
) {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    return errorResult(
      "invalid_arguments",
      "request_runtime_restart expects an object argument.",
    );
  }
  if (typeof threadId !== "string" || !threadId) {
    return errorResult(
      "thread_required",
      "Core thread metadata is required.",
    );
  }
  let agentPath = null;
  try {
    agentPath =
      typeof adapter?.threadAgentPath === "function"
        ? adapter.threadAgentPath(threadId)
        : null;
  } catch {
    agentPath = null;
  }
  if (agentPath !== AUTHORIZED_AGENT_PATH) {
    return errorResult(
      "unauthorized",
      "Only the /self thread may request a Runtime restart.",
    );
  }
  const gracefulShutdownAppServer = adapter?.gracefulShutdownAppServer;
  const appExit = adapter?.appExit;
  if (typeof gracefulShutdownAppServer !== "function" ||
      typeof appExit !== "function") {
    return errorResult(
      "unavailable",
      "Runtime restart is unavailable: app-server shutdown or payload exit is not wired.",
    );
  }
  const reason = normalizeReason(input.reason);
  scheduleRestart(reason ?? "Runtime restart", {
    gracefulShutdownAppServer,
    appExit,
    watchdogMs: adapter?.runtimeRestartWatchdogMs,
  });
  return okResult({
    accepted: true,
    restarting: true,
    shutdown: "scheduled",
    reason,
    message:
      "Runtime restart accepted: graceful shutdown is scheduled. Active turns are persisted as interrupted before the payload exits so the Launcher can start the selected Capsule.",
  });
}

/// Defer `gracefulShutdownAppServer` + `appExit` past the current MCP reply.
///
/// `setImmediate` runs in the check phase, after the tool's HTTP response has
/// been written in the same event-loop turn. That unblocks the calling `exec`
/// cell (which is what the app-server shutdown waits on) before any shutdown
/// work starts, so the shutdown never waits on its own caller.
function scheduleRestart(
  reason,
  { gracefulShutdownAppServer, appExit, watchdogMs = RESTART_WATCHDOG_MS },
) {
  const effectiveWatchdogMs =
    Number.isFinite(watchdogMs) && watchdogMs > 0
      ? watchdogMs
      : RESTART_WATCHDOG_MS;
  // The watchdog is only cleared once appExit has resolved (the payload is
  // going away). Clearing it before appExit ran let a hung appExit wedge the
  // runtime on the old Capsule with no fallback left.
  let watchdog = null;
  let settled = false;
  let attempts = 0;
  let normalExitRequested = false;
  let watchdogFired = false;

  const clearWatchdog = () => {
    if (watchdog) {
      clearTimeout(watchdog);
      watchdog = null;
    }
  };
  const armWatchdog = () => {
    clearWatchdog();
    watchdog = setTimeout(() => {
      watchdog = null;
      if (settled || watchdogFired) {
        return;
      }
      watchdogFired = true;
      console.error(
        "[prototype] runtime restart watchdog fired; forcing payload exit",
        JSON.stringify({ reason, watchdogMs: effectiveWatchdogMs }),
      );
      // Bypass the normal-exit latch: an earlier appExit may be hung or may
      // have failed. This is the last chance to leave the old Capsule.
      void attemptExit("watchdog", { force: true });
    }, effectiveWatchdogMs);
    watchdog.unref?.();
  };
  const attemptExit = (cause, { force = false } = {}) => {
    if (settled) {
      return Promise.resolve();
    }
    attempts += 1;
    return Promise.resolve()
      .then(() => appExit(1))
      .then(() => {
        settled = true;
        clearWatchdog();
      })
      .catch((error) => {
        console.error(
          "[prototype] runtime restart exit failed",
          JSON.stringify({
            reason,
            cause,
            attempt: attempts,
            error: errorMessage(error),
          }),
        );
        // One retry: a blocked exit (for example a child stop that timed out)
        // must not leave the payload on the old Capsule. The watchdog stays
        // armed while the retry runs, so a hung retry is still forced out.
        if (!force && attempts < 2 && !settled) {
          return attemptExit(`${cause}-retry`);
        }
      });
  };
  const exitOnce = (cause) => {
    if (normalExitRequested || watchdogFired) {
      return Promise.resolve();
    }
    normalExitRequested = true;
    return attemptExit(cause);
  };
  // The shutdown path is bounded (graceful ack timeout + forced stop), but if
  // it somehow never settles the payload still has to exit so the Launcher can
  // start the selected Capsule.
  armWatchdog();
  setImmediate(() => {
    Promise.resolve()
      .then(() => gracefulShutdownAppServer(reason))
      .then((shutdown) => {
        if (shutdown && typeof shutdown === "object" && shutdown.ok === false) {
          // The graceful shutdown did not complete (app-server wedged, forced
          // stop, or transport failure). Leaving the payload alive would keep
          // the runtime up with a half-closed backend, so exit anyway and
          // record why the durable interrupted state may be missing.
          console.error(
            "[prototype] runtime restart graceful shutdown failed",
            JSON.stringify({ reason, shutdown }),
          );
          return exitOnce("shutdown-failed");
        }
        return exitOnce("shutdown-complete");
      })
      .catch((error) => {
        console.error(
          "[prototype] runtime restart failed",
          JSON.stringify({
            reason,
            error: errorMessage(error),
          }),
        );
        return exitOnce("shutdown-threw");
      });
  });
}

module.exports = {
  REQUEST_RUNTIME_RESTART_TOOL_NAME,
  requestRuntimeRestartTool,
  executeRequestRuntimeRestartTool,
};
