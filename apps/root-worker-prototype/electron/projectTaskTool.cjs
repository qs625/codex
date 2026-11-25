"use strict";

// Client-side `manage_project_tasks` tool.
//
// The tool spec is published by the in-process `morpheus_browser` MCP server
// (`browserMcpTools.cjs`), so a schema change reaches existing threads after
// the app-server restarts and re-runs `tools/list` — unlike a dynamic tool,
// which is frozen into thread state at `thread/start`. Execution still lands in
// this module: it calls the Electron main process's own SQLite store, with no
// backend task service. Project tasks are a client-owned feature.
//
// The renderer reads whole snapshots over IPC. The model can also read the
// same snapshot through the read-only `list` action; every other action
// performs a write.

const PROJECT_TASK_TOOL_NAME = "manage_project_tasks";

const { normalizeProjectPath } = require("./projectTaskStore.cjs");

const PROJECT_TASK_TOOL_DESCRIPTION =
  "Maintain the current project's task board. Use list to read the current tasks (id, title, status, decision flag, progress) without changing anything. Use create to add a task, set_status to advance a task through todo -> doing -> done, append_progress to record one progress note, and request_decision / resolve_decision to set or clear a decision overlay. Pass author on every append_progress: the UI shows the latest progress author as the agent currently handling the task, so name the agent doing the work (for example owner_dev); without it the board shows Unassigned. Statuses only move forward; a decision is not a fourth status.";

const PROJECT_TASK_ACTIONS = [
  "list",
  "create",
  "set_status",
  "append_progress",
  "request_decision",
  "resolve_decision",
];

const PROJECT_TASK_INPUT_SCHEMA = {
  type: "object",
  additionalProperties: false,
  required: ["action"],
  properties: {
    action: {
      type: "string",
      enum: PROJECT_TASK_ACTIONS,
      description:
        "Which task-board operation to perform. list is read-only; every other action mutates.",
    },
    cwd: {
      type: "string",
      description:
        "Project directory the task belongs to. Defaults to the current session cwd.",
    },
    taskId: {
      type: "string",
      description: "Target task id. Required except for create and list.",
    },
    title: {
      type: "string",
      description: "Task title. Required for create.",
    },
    description: {
      type: "string",
      description: "Optional task description. Used by create.",
    },
    idempotencyKey: {
      type: "string",
      description:
        "Caller-supplied key that makes create safe to retry. Replaying the same key returns the same task.",
    },
    status: {
      type: "string",
      enum: ["todo", "doing", "done"],
      description: "Target status for set_status.",
    },
    text: {
      type: "string",
      description: "Progress note text for append_progress.",
    },
    author: {
      type: "string",
      description:
        "The name of the agent doing the work (for example owner_dev). Pass it on append_progress: the board shows the latest progress author as the task's current agent, and shows Unassigned when omitted.",
    },
    prompt: {
      type: "string",
      description: "The concrete question for request_decision.",
    },
  },
};

function buildProjectTaskToolSpec() {
  return {
    name: PROJECT_TASK_TOOL_NAME,
    description: PROJECT_TASK_TOOL_DESCRIPTION,
    inputSchema: PROJECT_TASK_INPUT_SCHEMA,
  };
}

function toolErrorResponse(code, message) {
  return {
    success: false,
    contentItems: [
      {
        type: "inputText",
        text: JSON.stringify({ ok: false, error: { code, message } }),
      },
    ],
  };
}

function toolSuccessResponse(payload) {
  return {
    success: true,
    contentItems: [
      { type: "inputText", text: JSON.stringify({ ok: true, ...payload }) },
    ],
  };
}

// Execute one `manage_project_tasks` call against the store.
//
// Returns `{ response, mutatedProject }` and never throws: the caller awaits
// the response with no timeout, so every failure path must produce a typed
// result. `mutatedProject` is `{ projectPath, version }` when a write landed,
// so the Host can broadcast a change notification; it is null otherwise.
function executeProjectTaskTool(args, { store, defaultCwd = null } = {}) {
  const outcome = runProjectTaskTool(args, { store, defaultCwd });
  return outcome;
}

function runProjectTaskTool(args, { store, defaultCwd = null }) {
  try {
    if (!store) {
      return failure(
        "storeUnavailable",
        "Project task storage is not available.",
      );
    }
    if (!args || typeof args !== "object" || Array.isArray(args)) {
      return failure(
        "invalidArguments",
        "manage_project_tasks expects an object argument.",
      );
    }
    const action = args.action;
    if (!PROJECT_TASK_ACTIONS.includes(action)) {
      return failure(
        "invalidAction",
        `action must be one of ${PROJECT_TASK_ACTIONS.join(", ")}.`,
      );
    }
    const cwd = resolveCwd(args.cwd, defaultCwd);
    if (!cwd) {
      return failure(
        "missingCwd",
        "manage_project_tasks needs a project cwd.",
      );
    }

    // `list` is read-only: it returns the same snapshot the renderer reads,
    // touches no rows, and therefore never broadcasts a change notification.
    if (action === "list") {
      const snapshot = store.getSnapshot(cwd);
      if (!snapshot || snapshot.ok !== true) {
        const error = snapshot?.error ?? {
          code: "unknown",
          message: "Could not read project tasks.",
        };
        return failure(error.code, error.message);
      }
      return {
        response: toolSuccessResponse({
          version: snapshot.version,
          projectPath: snapshot.projectPath,
          tasks: snapshot.tasks,
        }),
        mutatedProject: null,
      };
    }

    let result;
    switch (action) {
      case "create":
        result = store.createTask({
          projectPath: cwd,
          title: args.title,
          description: args.description,
          idempotencyKey: args.idempotencyKey,
        });
        break;
      case "set_status":
        result = store.setStatus({
          projectPath: cwd,
          taskId: args.taskId,
          status: args.status,
        });
        break;
      case "append_progress":
        result = store.appendProgress({
          projectPath: cwd,
          taskId: args.taskId,
          text: args.text,
          author: args.author,
        });
        break;
      case "request_decision":
        result = store.requestDecision({
          projectPath: cwd,
          taskId: args.taskId,
          prompt: args.prompt,
        });
        break;
      case "resolve_decision":
        result = store.resolveDecision({
          projectPath: cwd,
          taskId: args.taskId,
        });
        break;
      default:
        result = {
          ok: false,
          error: { code: "invalidAction", message: "Unsupported action." },
        };
    }

    if (!result || result.ok !== true) {
      const error = result?.error ?? {
        code: "unknown",
        message: "Task mutation failed.",
      };
      return failure(error.code, error.message);
    }
    return {
      response: toolSuccessResponse({
        version: result.version,
        task: result.task,
        ...(result.replayed ? { replayed: true } : {}),
      }),
      // A replayed create did not mutate anything, so it must not notify.
      mutatedProject: result.replayed || result.unchanged
        ? null
        // Broadcast the same normalized path the snapshot returns, or the
        // renderer's per-project filter would drop this update for a cwd that
        // differs only by a trailing separator.
        : { projectPath: normalizeProjectPath(cwd) ?? cwd, version: result.version },
    };
  } catch (error) {
    // The model must always receive a typed response, even on an unexpected
    // throw, or the turn stalls forever waiting for this reply.
    return failure(
      "internalError",
      error instanceof Error ? error.message : String(error),
    );
  }
}

function failure(code, message) {
  return { response: toolErrorResponse(code, message), mutatedProject: null };
}

function resolveCwd(explicitCwd, defaultCwd) {
  if (typeof explicitCwd === "string" && explicitCwd.trim()) {
    return explicitCwd.trim();
  }
  if (typeof defaultCwd === "string" && defaultCwd.trim()) {
    return defaultCwd.trim();
  }
  return null;
}

module.exports = {
  PROJECT_TASK_ACTIONS,
  PROJECT_TASK_TOOL_NAME,
  buildProjectTaskToolSpec,
  executeProjectTaskTool,
};
