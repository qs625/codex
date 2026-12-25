// Normalizes the control service's cloud task-board responses into the same
// shapes the local task board already uses (`ProjectTaskSnapshotResult` /
// `ProjectTaskCreateResult`).
//
// The desktop IPC handlers and the web bridge both return a typed envelope
// `{ok, code?, message?, structured?}` where `structured` is the control
// service's JSON body. Anything malformed is reported as a typed failure so
// the board shows a sync error instead of inventing an empty board.

import type {
  ProjectTask,
  ProjectTaskCreateResult,
  ProjectTaskProgress,
  ProjectTaskSnapshotResult,
  ProjectTaskStatus,
} from "../types";

export type CloudProjectTaskRawResult = {
  ok: boolean;
  code?: string;
  message?: string;
  structured?: unknown;
};

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function failure(
  code: string,
  message: string,
): { ok: false; error: { code: string; message: string } } {
  return { ok: false, error: { code, message } };
}

function envelopeFailure(
  raw: CloudProjectTaskRawResult,
  fallbackCode: string,
  fallbackMessage: string,
): { ok: false; error: { code: string; message: string } } {
  const code = typeof raw.code === "string" && raw.code ? raw.code : fallbackCode;
  const message =
    typeof raw.message === "string" && raw.message
      ? raw.message
      : fallbackMessage;
  return failure(code, message);
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

const PROJECT_TASK_STATUSES: ReadonlySet<string> = new Set([
  "todo",
  "doing",
  "done",
]);

/// One wire task -> `ProjectTask`, or null when required fields are missing.
/// Never invents a title/status: a malformed row fails the whole snapshot.
function normalizeProjectTask(value: unknown): ProjectTask | null {
  const task = asRecord(value);
  if (
    !task ||
    typeof task.id !== "string" ||
    !task.id ||
    typeof task.title !== "string" ||
    typeof task.status !== "string" ||
    !PROJECT_TASK_STATUSES.has(task.status) ||
    !Array.isArray(task.progress)
  ) {
    return null;
  }
  const progress: ProjectTaskProgress[] = [];
  for (const entry of task.progress) {
    const row = asRecord(entry);
    if (!row || typeof row.text !== "string") {
      return null;
    }
    progress.push({
      seq: isFiniteNumber(row.seq) ? row.seq : 0,
      text: row.text,
      author: typeof row.author === "string" ? row.author : null,
      at: isFiniteNumber(row.at) ? row.at : 0,
    });
  }
  return {
    id: task.id,
    title: task.title,
    description: typeof task.description === "string" ? task.description : "",
    status: task.status as ProjectTaskStatus,
    needsDecision: task.needsDecision === true,
    decisionPrompt:
      typeof task.decisionPrompt === "string" ? task.decisionPrompt : null,
    creatorThreadId:
      typeof task.creatorThreadId === "string" ? task.creatorThreadId : null,
    creatorAgentPath:
      typeof task.creatorAgentPath === "string" ? task.creatorAgentPath : null,
    createdAt: isFiniteNumber(task.createdAt) ? task.createdAt : 0,
    updatedAt: isFiniteNumber(task.updatedAt) ? task.updatedAt : 0,
    progress,
  };
}

function mapTasks(value: unknown): ProjectTask[] | null {
  if (!Array.isArray(value)) {
    return null;
  }
  const tasks: ProjectTask[] = [];
  for (const raw of value) {
    const task = normalizeProjectTask(raw);
    if (!task) {
      return null;
    }
    tasks.push(task);
  }
  return tasks;
}

/// Maps a cloud snapshot response to the local snapshot result shape.
export function cloudProjectTaskSnapshotResult(
  raw: unknown,
): ProjectTaskSnapshotResult {
  const value = asRecord(raw) as CloudProjectTaskRawResult | null;
  if (!value || value.ok !== true) {
    return envelopeFailure(
      value ?? { ok: false },
      "project_tasks_failed",
      "Could not read the project task board.",
    );
  }
  const data = asRecord(value.structured);
  if (!data) {
    return failure(
      "invalid_response",
      "The control service returned no task snapshot.",
    );
  }
  if (data.ok === false) {
    return failure(
      typeof data.code === "string" && data.code ? data.code : "project_tasks_failed",
      typeof data.message === "string" && data.message
        ? data.message
        : "Could not read the project task board.",
    );
  }
  const projectPath = typeof data.projectPath === "string" ? data.projectPath : "";
  if (!projectPath) {
    return failure(
      "invalid_response",
      "The control service returned no project path for the task board.",
    );
  }
  const tasks = mapTasks(data.tasks);
  if (!tasks) {
    return failure(
      "invalid_response",
      "The control service returned a malformed task list.",
    );
  }
  return {
    ok: true,
    version: isFiniteNumber(data.version) ? data.version : 0,
    projectPath,
    tasks,
  };
}

/// Maps a cloud create response to the local create result shape.
export function cloudProjectTaskCreateResult(
  raw: unknown,
): ProjectTaskCreateResult {
  const value = asRecord(raw) as CloudProjectTaskRawResult | null;
  if (!value || value.ok !== true) {
    return envelopeFailure(
      value ?? { ok: false },
      "project_tasks_failed",
      "Could not create the task.",
    );
  }
  const data = asRecord(value.structured);
  if (!data) {
    return failure(
      "invalid_response",
      "The control service returned no created task.",
    );
  }
  if (data.ok === false) {
    return failure(
      typeof data.code === "string" && data.code ? data.code : "project_tasks_failed",
      typeof data.message === "string" && data.message
        ? data.message
        : "Could not create the task.",
    );
  }
  const task = normalizeProjectTask(data.task);
  if (!task) {
    return failure(
      "invalid_response",
      "The control service returned no created task.",
    );
  }
  return {
    ok: true,
    version: isFiniteNumber(data.version) ? data.version : 0,
    ...(data.replayed === true ? { replayed: true } : {}),
    task,
  };
}
