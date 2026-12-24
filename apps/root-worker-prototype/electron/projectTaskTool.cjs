"use strict";

const { errorMessage } = require("./errorMessage.cjs");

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
//
// Project identity comes from the agent path, not the cwd: a sub-agent runs in
// its own dev checkout but belongs to its parent project. `/self/owner_dev`
// therefore shares the `/self` board, while the cwd would have split it. A
// valid agent path therefore outranks a model-supplied cwd; only generated
// chat roots keep explicit-cwd precedence.

const PROJECT_TASK_TOOL_NAME = "manage_project_tasks";

const { normalizeProjectPath } = require("./projectTaskStore.cjs");

// Map an agent path to its project id: the first path segment.
// `/self`, `/self/owner_dev`, `/self/owner_dev/reviewer` -> `/self`.
// `/psm_analysis/x` -> `/psm_analysis`. Anything that is not an absolute,
// non-empty path yields null so the caller can fall back to the cwd.
function projectPathFromAgentPath(agentPath) {
  if (typeof agentPath !== "string") {
    return null;
  }
  const trimmed = agentPath.trim();
  if (!trimmed.startsWith("/")) {
    return null;
  }
  const [firstSegment] = trimmed.slice(1).split("/");
  if (!firstSegment) {
    return null;
  }
  return `/${firstSegment}`;
}

// Last segment of an agent path: the agent doing the work.
// `/self` -> `self`, `/self/owner_dev` -> `owner_dev`,
// `/self/owner_dev/reviewer` -> `reviewer`. Non-absolute/empty -> null.
function authorFromAgentPath(agentPath) {
  if (typeof agentPath !== "string") {
    return null;
  }
  const trimmed = agentPath.trim();
  if (!trimmed.startsWith("/")) {
    return null;
  }
  const segments = trimmed.split("/").filter(Boolean);
  return segments.length > 0 ? segments[segments.length - 1] : null;
}

// Attribution for append_progress.
//
// Attribution is owned by the calling thread's agent path, never by the model:
// the path's last segment wins, and a missing or unparsable path records
// "unassigned" instead of trusting a self-reported name.
//
// Chat threads DO have a path in the thread store (`/chat_<uuid>`), but a chat
// thread is not an agent doing project work: the design records those writes as
// unassigned rather than showing an opaque chat id as the current agent.
function agentAuthor(agentPath) {
  if (typeof agentPath === "string" && isGeneratedChatAgentPath(agentPath.trim())) {
    return null;
  }
  return authorFromAgentPath(agentPath);
}

// Mirror of the protocol's `is_generated_chat_root_agent_path`
// (codex-rs/protocol/src/agent_path.rs): only `/chat_` + exactly 32 hex digits
// is a generated chat root. A project whose directory is named `chat_tools`
// yields `/chat_tools`, which must keep normal attribution.
function isGeneratedChatAgentPath(agentPath) {
  const match = /^\/chat_([0-9a-fA-F]{32})$/.exec(agentPath);
  return match !== null;
}

// Trimmed agent path for the chat-root check; non-strings become "" so the
// generated-chat predicate simply returns false.
function trimmedAgentPath(agentPath) {
  return typeof agentPath === "string" ? agentPath.trim() : "";
}

const PROJECT_TASK_TOOL_DESCRIPTION =
  "Maintain the current project's task board. Use list to read the current tasks without changing anything: each task returns id, title, status, decision flag, a short description summary, and its latest three progress notes (truncated, oldest-to-newest; the newest author is the current handling agent). Use create to add a task, update to correct a task's title or description (without changing status or progress), set_status to advance a task through todo -> doing -> done, append_progress to record one progress note, and request_decision / resolve_decision to set or clear a decision overlay. append_progress is attributed to the calling agent thread automatically: the board shows the latest progress author as the agent currently handling the task, and shows Unassigned for chat threads or threads without an agent path. Statuses only move forward; a decision is not a fourth status.";

const PROJECT_TASK_ACTIONS = [
  "list",
  "create",
  "update",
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
        "Project directory. Ignored when the thread has a project agent path (project membership comes from the agent path); generated chat threads still honour it. Defaults to the current session cwd otherwise.",
    },
    taskId: {
      type: "string",
      description: "Target task id. Required except for create and list.",
    },
    title: {
      type: "string",
      description:
        "Task title. Required for create; optional for update (cannot be cleared).",
    },
    description: {
      type: "string",
      description:
        "Task description. Optional for create and update; an empty or whitespace-only string on update clears it.",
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
        "Ignored: progress attribution always comes from the calling agent thread's path. Chat threads and threads without an agent path are recorded as Unassigned.",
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
function executeProjectTaskTool(
  args,
  { store, defaultCwd = null, agentPath = null, threadId = null } = {},
) {
  const outcome = runProjectTaskTool(args, {
    store,
    defaultCwd,
    agentPath,
    threadId,
  });
  return outcome;
}

function runProjectTaskTool(
  args,
  { store, defaultCwd = null, agentPath = null, threadId = null },
) {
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
    // Project membership is owned by the agent path, so a valid agent path wins
    // over a caller-supplied cwd: a sub-agent's cwd is its own dev checkout, and
    // letting that win splits its writes onto an empty board. Generated chat
    // roots keep their previous precedence (explicit cwd first) so chat threads
    // are unchanged. Without an agent path, explicit cwd then the session cwd
    // apply as before.
    const agentProjectPath = projectPathFromAgentPath(agentPath);
    const explicitCwd = resolveCwd(args.cwd, null);
    const projectPath = isGeneratedChatAgentPath(trimmedAgentPath(agentPath))
      ? (explicitCwd ?? agentProjectPath ?? resolveCwd(null, defaultCwd))
      : (agentProjectPath ?? explicitCwd ?? resolveCwd(null, defaultCwd));
    if (!projectPath) {
      return failure(
        "missingCwd",
        "manage_project_tasks needs a project or agent path.",
      );
    }

    // `list` is read-only: it reads a lean projection of the board (not the
    // full renderer snapshot), touches no rows, and therefore never broadcasts
    // a change notification. The projection shortens each description and keeps
    // only the newest three progress notes (truncated), which is what made each
    // `list` ~1.08MB in the rollout. The renderer's `snapshot` IPC still uses
    // `getSnapshot`.
    if (action === "list") {
      const readProjection =
        typeof store.getListProjection === "function"
          ? () => store.getListProjection(projectPath)
          : () => store.getSnapshot(projectPath);
      const projection = readProjection();
      if (!projection || projection.ok !== true) {
        const error = projection?.error ?? {
          code: "unknown",
          message: "Could not read project tasks.",
        };
        return failure(error.code, error.message);
      }
      return {
        response: toolSuccessResponse({
          version: projection.version,
          projectPath: projection.projectPath,
          tasks: projection.tasks,
        }),
        mutatedProject: null,
      };
    }

    let result;
    switch (action) {
      case "create":
        result = store.createTask({
          projectPath,
          title: args.title,
          description: args.description,
          idempotencyKey: args.idempotencyKey,
          // The creating thread is recorded so the board can show each
          // thread its own tasks instead of every task in the project.
          creatorThreadId: threadId,
          creatorAgentPath: agentPath,
        });
        break;
      case "update":
        result = store.updateTask({
          projectPath,
          taskId: args.taskId,
          title: args.title,
          description: args.description,
        });
        break;
      case "set_status":
        result = store.setStatus({
          projectPath,
          taskId: args.taskId,
          status: args.status,
        });
        break;
      case "append_progress":
        result = store.appendProgress({
          projectPath,
          taskId: args.taskId,
          text: args.text,
          // Attribution is owned by the calling agent thread, not the model:
          // the last path segment overwrites any self-reported author, and
          // chat/absent paths record Unassigned instead of a self-report.
          author: agentAuthor(agentPath),
        });
        break;
      case "request_decision":
        result = store.requestDecision({
          projectPath,
          taskId: args.taskId,
          prompt: args.prompt,
        });
        break;
      case "resolve_decision":
        result = store.resolveDecision({
          projectPath,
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
        : { projectPath: normalizeProjectPath(projectPath) ?? projectPath, version: result.version },
    };
  } catch (error) {
    // The model must always receive a typed response, even on an unexpected
    // throw, or the turn stalls forever waiting for this reply.
    return failure(
      "internalError",
      errorMessage(error),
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
  PROJECT_TASK_TOOL_NAME,
  buildProjectTaskToolSpec,
  executeProjectTaskTool,
  projectPathFromAgentPath,
};
