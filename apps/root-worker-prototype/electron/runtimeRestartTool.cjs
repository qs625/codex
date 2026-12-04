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
/// only `/self` may restart the Runtime. On success it runs
/// `gracefulShutdownAppServer(reason, { runtimeRestart: {} })` then
/// `appExit(1)`. Every failure path returns a typed CallToolResult.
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
  if (typeof gracefulShutdownAppServer !== "function") {
    return restartErrorResult(
      "unavailable",
      "Runtime restart is unavailable: app-server shutdown is not wired.",
    );
  }
  const appExit = adapter?.appExit;
  if (typeof appExit !== "function") {
    return restartErrorResult(
      "unavailable",
      "Runtime restart is unavailable: payload exit is not wired.",
    );
  }
  const reason = normalizeReason(input.reason);
  try {
    const shutdown = await gracefulShutdownAppServer(
      reason ?? "Runtime restart",
      { runtimeRestart: {} },
    );
    if (shutdown && typeof shutdown === "object" && shutdown.ok === false) {
      return restartErrorResult(
        "shutdown_failed",
        shutdown.reason ?? "app-server graceful shutdown did not complete",
      );
    }
  } catch (error) {
    return restartErrorResult(
      "shutdown_failed",
      error instanceof Error ? error.message : String(error),
    );
  }
  try {
    await appExit(1);
  } catch (error) {
    return restartErrorResult(
      "exit_failed",
      error instanceof Error ? error.message : String(error),
    );
  }
  return restartOkResult({
    accepted: true,
    restarting: true,
    reason,
    message:
      "Runtime restart accepted: app-server shut down and the payload is exiting so the Launcher starts the selected Capsule.",
  });
}

module.exports = {
  REQUEST_RUNTIME_RESTART_TOOL_NAME,
  requestRuntimeRestartTool,
  executeRequestRuntimeRestartTool,
};
