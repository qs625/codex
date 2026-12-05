"use strict";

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

function normalizeReason(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function restartOkResult(payload) {
  return {
    isError: false,
    content: [{ type: "text", text: JSON.stringify({ ok: true, ...payload }) }],
    structuredContent: { ok: true, ...payload },
  };
}

function restartErrorResult(code, message) {
  return {
    isError: true,
    content: [{ type: "text", text: JSON.stringify({ ok: false, error: { code, message } }) }],
    structuredContent: { ok: false, error: { code, message } },
  };
}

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
    return restartErrorResult(
      "invalid_arguments",
      "request_runtime_restart expects an object argument.",
    );
  }
  if (typeof threadId !== "string" || !threadId) {
    return restartErrorResult(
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
    return restartErrorResult(
      "unauthorized",
      "Only the /self thread may request a Runtime restart.",
    );
  }
  const gracefulShutdownAppServer = adapter?.gracefulShutdownAppServer;
  const appExit = adapter?.appExit;
  if (typeof gracefulShutdownAppServer !== "function" ||
      typeof appExit !== "function") {
    return restartErrorResult(
      "unavailable",
      "Runtime restart is unavailable: app-server shutdown or payload exit is not wired.",
    );
  }
  const reason = normalizeReason(input.reason);
  try {
    scheduleRestart(reason ?? "Runtime restart", {
      gracefulShutdownAppServer,
      appExit,
    });
  } catch (error) {
    return restartErrorResult(
      "restart_failed",
      error instanceof Error ? error.message : String(error),
    );
  }
  return restartOkResult({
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
function scheduleRestart(reason, { gracefulShutdownAppServer, appExit }) {
  setImmediate(() => {
    Promise.resolve()
      .then(() => gracefulShutdownAppServer(reason))
      .then((shutdown) => {
        if (shutdown && typeof shutdown === "object" && shutdown.ok === false) {
          // Exiting without a completed graceful shutdown would drop the
          // interrupted-turn record. Leave the runtime up and report the
          // failure instead of silently losing durable state.
          console.error(
            "[prototype] runtime restart graceful shutdown failed",
            JSON.stringify({ reason, shutdown }),
          );
          return;
        }
        return appExit(1);
      })
      .catch((error) => {
        console.error(
          "[prototype] runtime restart failed",
          JSON.stringify({
            reason,
            error: error instanceof Error ? error.message : String(error),
          }),
        );
      });
  });
}

module.exports = {
  REQUEST_RUNTIME_RESTART_TOOL_NAME,
  requestRuntimeRestartTool,
  executeRequestRuntimeRestartTool,
};
