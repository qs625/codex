"use strict";

const { errorMessage } = require("./errorMessage.cjs");
const { SELF_PROJECT_ID } = require("./selfProject.cjs");
const {
  closeSqliteQuietly,
  defaultGenerateId,
  openSqliteStore,
  storeError,
} = require("./storeResult.cjs");

// Client-owned project task store.
//
// Project tasks belong to the desktop client, not to app-server: the user
// rejected coupling this feature to backend persistence. This store owns its
// own SQLite file under the Electron `userData` directory and never touches
// app-server state, rollouts, or `state_5.sqlite`.
//
// Authority rules (from the approved design):
// - Tasks are scoped by normalized project path; cwds never see each other.
// - Creates are idempotent per (project_path, idempotency_key).
// - Status is exactly todo | doing | done.
// - Progress records are append-only.
// - `needs_decision` + `decision_prompt` are an overlay, never a 4th status.
// - Every mutation bumps a per-project monotonic version.

const path = require("node:path");

const PROJECT_TASK_STATUSES = ["todo", "doing", "done"];

const MAX_TITLE_CHARS = 200;
const MAX_DESCRIPTION_CHARS = 4000;
const MAX_PROGRESS_TEXT_CHARS = 2000;
const MAX_DECISION_PROMPT_CHARS = 1000;
const MAX_AUTHOR_CHARS = 80;
const MAX_IDEMPOTENCY_KEY_CHARS = 200;
const MAX_CREATOR_THREAD_ID_CHARS = 200;
const MAX_CREATOR_AGENT_PATH_CHARS = 400;

const SCHEMA = `
CREATE TABLE IF NOT EXISTS project_tasks (
  id TEXT PRIMARY KEY NOT NULL,
  project_path TEXT NOT NULL,
  title TEXT NOT NULL,
  description TEXT,
  status TEXT NOT NULL DEFAULT 'todo'
    CHECK (status IN ('todo', 'doing', 'done')),
  needs_decision INTEGER NOT NULL DEFAULT 0,
  decision_prompt TEXT,
  position INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS project_tasks_project_path
  ON project_tasks (project_path, status, position, created_at);
CREATE TABLE IF NOT EXISTS project_task_idempotency (
  project_path TEXT NOT NULL,
  idempotency_key TEXT NOT NULL,
  task_id TEXT NOT NULL REFERENCES project_tasks (id) ON DELETE CASCADE,
  PRIMARY KEY (project_path, idempotency_key)
);
CREATE TABLE IF NOT EXISTS project_task_progress (
  task_id TEXT NOT NULL REFERENCES project_tasks (id) ON DELETE CASCADE,
  seq INTEGER NOT NULL,
  text TEXT NOT NULL,
  author TEXT,
  at INTEGER NOT NULL,
  PRIMARY KEY (task_id, seq)
);
CREATE TABLE IF NOT EXISTS project_task_versions (
  project_path TEXT PRIMARY KEY NOT NULL,
  version INTEGER NOT NULL
);
`;

// Columns added after the first release. `CREATE TABLE IF NOT EXISTS` does not
// touch an existing table, so older stores are upgraded in place with an
// idempotent ALTER TABLE. Every column is nullable: rows written before this
// migration keep NULL and are treated as root-thread history.
const ADDED_COLUMNS = [
  ["project_tasks", "creator_thread_id", "TEXT"],
  ["project_tasks", "creator_agent_path", "TEXT"],
];

function ensureAddedColumns(db) {
  for (const [table, column, type] of ADDED_COLUMNS) {
    const columns = db.prepare(`PRAGMA table_info(${table})`).all();
    if (columns.some((entry) => entry.name === column)) {
      continue;
    }
    try {
      db.exec(`ALTER TABLE ${table} ADD COLUMN ${column} ${type}`);
    } catch (error) {
      // A concurrent opener may have added it between the check and the ALTER.
      const after = db.prepare(`PRAGMA table_info(${table})`).all();
      if (!after.some((entry) => entry.name === column)) {
        throw error;
      }
    }
  }
}

function normalizeProjectPath(projectPath) {
  if (typeof projectPath !== "string" || !projectPath.trim()) {
    return null;
  }
  // Normalize separators and drop a trailing separator so `/a/b` and `/a/b/`
  // are the same project. Do not resolve symlinks: the cwd the client reports
  // is the identity the user sees.
  let normalized = path.normalize(projectPath.trim());
  if (normalized.length > 1 && normalized.endsWith(path.sep)) {
    normalized = normalized.slice(0, -1);
  }
  return normalized || null;
}

function boundedText(value, maxChars) {
  if (typeof value !== "string") {
    return "";
  }
  const trimmed = value.trim();
  return trimmed.length > maxChars ? trimmed.slice(0, maxChars) : trimmed;
}

function nonEmptyText(value, maxChars) {
  const text = boundedText(value, maxChars);
  return text.length > 0 ? text : null;
}

// Upper bound on the `list` description summary. The model only needs a short
// gist to tell tasks apart; the full description stays available through the
// renderer's `snapshot` IPC and the detail view.
const MAX_LIST_DESCRIPTION_SUMMARY_CHARS = 280;

// Upper bound on each progress note returned by `list`, and how many of the
// most recent notes to include. Three notes cover the per-task
// start / submit / review-PASS trail the PM reads when accepting work, and 400
// chars already carry the branch, commit SHA, and the verdict. The full,
// untruncated history stays available through the renderer's `snapshot` IPC.
const MAX_LIST_PROGRESS_TEXT_CHARS = 400;
const MAX_LIST_PROGRESS_ENTRIES = 3;

// First prose-ish slice of a description for the `list` projection: collapse
// whitespace, keep the leading text, and mark truncation with an ellipsis so a
// reader can tell the summary is not the whole description.
function summarizeDescription(description) {
  const text = typeof description === "string" ? description : "";
  const collapsed = text.replace(/\s+/g, " ").trim();
  if (collapsed.length <= MAX_LIST_DESCRIPTION_SUMMARY_CHARS) {
    return collapsed;
  }
  return `${collapsed.slice(0, MAX_LIST_DESCRIPTION_SUMMARY_CHARS - 1).trimEnd()}\u2026`;
}

// Truncate a progress note for the `list` projection, marking the cut with an
// ellipsis. Unlike the description summary this keeps original spacing: a note
// like `branch X; commit Y; PASS` is already dense and collapsing whitespace
// buys little.
function truncateProgressText(text) {
  const value = typeof text === "string" ? text : "";
  if (value.length <= MAX_LIST_PROGRESS_TEXT_CHARS) {
    return value;
  }
  return `${value.slice(0, MAX_LIST_PROGRESS_TEXT_CHARS - 1).trimEnd()}\u2026`;
}

function requireProject(projectPath) {
  const project = normalizeProjectPath(projectPath);
  return project
    ? { ok: true, project }
    : storeError("invalidProjectPath", "A project path is required.");
}

function toProgressEntry(entry, truncateText = false) {
  return {
    seq: Number(entry.seq),
    text: truncateText ? truncateProgressText(entry.text) : entry.text,
    author: entry.author ?? null,
    at: Number(entry.at),
  };
}

function projectTaskRow(row, progress, description = row.description ?? "") {
  return {
    id: row.id,
    title: row.title,
    description,
    status: row.status,
    needsDecision: Number(row.needs_decision) === 1,
    decisionPrompt: row.decision_prompt ?? null,
    creatorThreadId: row.creator_thread_id ?? null,
    creatorAgentPath: row.creator_agent_path ?? null,
    createdAt: Number(row.created_at),
    updatedAt: Number(row.updated_at),
    progress,
  };
}

class ProjectTaskStore {
  /**
   * @param {object} options
   * @param {string} options.filePath Absolute path to the client-owned DB.
   * @param {() => number} [options.now] Injectable clock for tests.
   * @param {() => string} [options.generateId] Injectable id source for tests.
   * @param {typeof import("node:sqlite").DatabaseSync} [options.DatabaseSync]
   */
  constructor({ filePath, now = Date.now, generateId, DatabaseSync } = {}) {
    if (typeof filePath !== "string" || !filePath) {
      throw new Error("ProjectTaskStore requires a filePath");
    }
    this.now = now;
    this.generateId = generateId ?? defaultGenerateId;
    this.db = openSqliteStore(filePath, {
      DatabaseSync,
      pragmas: ["PRAGMA foreign_keys = ON;"],
      schema: SCHEMA,
    });
    ensureAddedColumns(this.db);
  }

  /**
   * One-time, idempotent migration of tasks created before project identity
   * moved from cwd to agent path.
   *
   * Older clients scoped the `/self` board by the self workspace's absolute
   * path. Now `/self` is the project id, so any task whose `project_path` is
   * that absolute workspace is moved to `/self`. Only `project_path` changes:
   * task ids, progress, and the per-project version are untouched. A failure
   * must never prevent the store from opening, so it is logged and skipped.
   *
   * @param {string | null} selfWorkspace Absolute self workspace, or null when
   *   there is no managed self project (then nothing is migrated).
   * @returns {{ ok: boolean, migrated: number }}
   */
  migrateSelfProjectPath(selfWorkspace) {
    const source = normalizeProjectPath(selfWorkspace);
    if (!source || source === SELF_PROJECT_ID) {
      return { ok: true, migrated: 0 };
    }
    try {
      this.db.exec("BEGIN");
      const tasks = this.db
        .prepare(
          "UPDATE project_tasks SET project_path = ? WHERE project_path = ?",
        )
        .run(SELF_PROJECT_ID, source);
      const migrated = Number(tasks.changes ?? 0);
      // Idempotency rows are keyed by (project_path, key); copy with OR IGNORE
      // so a target row with the same key wins, then drop the source rows.
      this.db
        .prepare(
          `INSERT OR IGNORE INTO project_task_idempotency
             (project_path, idempotency_key, task_id)
           SELECT ?, idempotency_key, task_id
             FROM project_task_idempotency
            WHERE project_path = ?`,
        )
        .run(SELF_PROJECT_ID, source);
      this.db
        .prepare("DELETE FROM project_task_idempotency WHERE project_path = ?")
        .run(source);
      // Keep the version monotonic: the target keeps whichever version is
      // higher, so a board already at `/self` never rolls back.
      const sourceVersion = this.db
        .prepare(
          "SELECT version FROM project_task_versions WHERE project_path = ?",
        )
        .get(source);
      if (sourceVersion) {
        this.db
          .prepare(
            `INSERT INTO project_task_versions (project_path, version)
             VALUES (?, ?)
             ON CONFLICT (project_path) DO UPDATE
               SET version = MAX(version, excluded.version)`,
          )
          .run(SELF_PROJECT_ID, Number(sourceVersion.version));
        this.db
          .prepare("DELETE FROM project_task_versions WHERE project_path = ?")
          .run(source);
      }
      this.db.exec("COMMIT");
      return { ok: true, migrated };
    } catch (error) {
      try {
        this.db.exec("ROLLBACK");
      } catch {
        // A failed rollback must not mask the original migration failure.
      }
      console.warn(
        "[project-tasks] self project path migration skipped:",
        errorMessage(error),
      );
      return { ok: false, migrated: 0 };
    }
  }

  close() {
    closeSqliteQuietly(this.db);
  }

  /** Monotonic per-project version, starting at 1 after the first mutation. */
  getVersion(projectPath) {
    const project = normalizeProjectPath(projectPath);
    if (!project) {
      return 0;
    }
    const row = this.db
      .prepare("SELECT version FROM project_task_versions WHERE project_path = ?")
      .get(project);
    return row ? Number(row.version) : 0;
  }

  bumpVersion(project) {
    const row = this.db
      .prepare(
        `INSERT INTO project_task_versions (project_path, version)
         VALUES (?, 1)
         ON CONFLICT (project_path) DO UPDATE SET version = version + 1
         RETURNING version`,
      )
      .get(project);
    return Number(row.version);
  }

  /** Whole-project snapshot in server order, plus the current version. */
  getSnapshot(projectPath) {
    const projectResult = requireProject(projectPath);
    if (!projectResult.ok) {
      return projectResult;
    }
    const { project } = projectResult;
    const rows = this.db
      .prepare(
        `SELECT id, title, description, status, needs_decision, decision_prompt,
                position, creator_thread_id, creator_agent_path, created_at, updated_at
           FROM project_tasks
          WHERE project_path = ?
          ORDER BY position ASC, created_at ASC, id ASC`,
      )
      .all(project);
    const progressStmt = this.db.prepare(
      `SELECT seq, text, author, at
         FROM project_task_progress
        WHERE task_id = ?
        ORDER BY seq DESC`,
    );
    const tasks = rows.map((row) =>
      projectTaskRow(
        row,
        progressStmt.all(row.id).map((entry) => toProgressEntry(entry)),
      ),
    );
    return {
      ok: true,
      version: this.getVersion(project),
      projectPath: project,
      tasks,
    };
  }

  /**
   * Lean projection of the same tasks for the model-facing `list` action.
   *
   * The full snapshot is what the renderer's board renders (complete
   * description + every progress entry), but a model reading `list` only needs
   * enough to tell tasks apart, see their status/decision state and the latest
   * progress. Returning the whole snapshot over MCP wrote ~1.08MB per call into
   * the rollout, so `list` reads this projection instead:
   * - `description` is truncated to a short summary (the full text is not
   *   needed to identify a task);
   * - `progress` keeps the three most recent entries, each truncated to a
   *   short prefix, returned oldest-to-newest. Three notes preserve the
   *   start / submit / review-PASS trail the PM reads when accepting work, and
   *   the prefix still carries the branch, commit SHA, and verdict;
   * - `decisionPrompt` stays full because it is the decision the model must
   *   act on.
   *
   * Ordering contract: `getListProjection` returns `progress` oldest-to-newest,
   * whereas `getSnapshot` and the write operations return it newest-first. Code
   * that wants the current owner (renderer's `progress[0]`) must read the
   * newest-first surfaces, never this projection.
   *
   * The renderer's `snapshot` IPC keeps using `getSnapshot`, unchanged.
   */
  getListProjection(projectPath) {
    const projectResult = requireProject(projectPath);
    if (!projectResult.ok) {
      return projectResult;
    }
    const { project } = projectResult;
    const rows = this.db
      .prepare(
        `SELECT id, title, description, status, needs_decision, decision_prompt,
                creator_thread_id, creator_agent_path, created_at, updated_at
           FROM project_tasks
          WHERE project_path = ?
          ORDER BY position ASC, created_at ASC, id ASC`,
      )
      .all(project);
    // The three most recent progress entries per task. `seq` is monotonic per
    // task, so DESC + LIMIT 3 selects the newest three; we reverse to ascending
    // before returning so the model reads them in chronological order. Note the
    // `list` projection is oldest-to-newest, unlike the newest-first progress on
    // tasks returned by the write operations (`getTask`) and the renderer
    // `snapshot`; consumers that want the current owner read `progress[0]` from
    // those newest-first surfaces, not from `list`.
    const recentProgressStmt = this.db.prepare(
      `SELECT seq, text, author, at
         FROM project_task_progress
        WHERE task_id = ?
        ORDER BY seq DESC
        LIMIT ?`,
    );
    const tasks = rows.map((row) =>
      projectTaskRow(
        row,
        recentProgressStmt
          .all(row.id, MAX_LIST_PROGRESS_ENTRIES)
          .map((entry) => toProgressEntry(entry, true))
          .reverse(),
        summarizeDescription(row.description),
      ),
    );
    return {
      ok: true,
      version: this.getVersion(project),
      projectPath: project,
      tasks,
    };
  }

  /**
   * Create a task. Replaying the same idempotency key returns the same task
   * without inserting anything new.
   */
  createTask({
    projectPath,
    title,
    description = "",
    idempotencyKey,
    creatorThreadId = null,
    creatorAgentPath = null,
  } = {}) {
    const projectResult = requireProject(projectPath);
    if (!projectResult.ok) {
      return projectResult;
    }
    const { project } = projectResult;
    const normalizedTitle = nonEmptyText(title, MAX_TITLE_CHARS);
    if (!normalizedTitle) {
      return storeError("invalidTitle", "A task title is required.");
    }
    const key = nonEmptyText(idempotencyKey, MAX_IDEMPOTENCY_KEY_CHARS);
    if (!key) {
      return storeError(
        "invalidIdempotencyKey",
        "Creating a task requires an idempotency key.",
      );
    }
    const normalizedDescription = boundedText(
      description,
      MAX_DESCRIPTION_CHARS,
    );
    const normalizedCreatorThreadId = nonEmptyText(
      creatorThreadId,
      MAX_CREATOR_THREAD_ID_CHARS,
    );
    const normalizedCreatorAgentPath = nonEmptyText(
      creatorAgentPath,
      MAX_CREATOR_AGENT_PATH_CHARS,
    );

    const existing = this.db
      .prepare(
        `SELECT task_id FROM project_task_idempotency
          WHERE project_path = ? AND idempotency_key = ?`,
      )
      .get(project, key);
    if (existing) {
      return {
        ok: true,
        replayed: true,
        version: this.getVersion(project),
        task: this.getTask(project, existing.task_id),
      };
    }

    const id = this.generateId();
    const now = this.now();
    // New tasks sort to the top of "todo": positions are per project and
    // descending insertion keeps the newest first without renumbering.
    const minPositionRow = this.db
      .prepare(
        "SELECT MIN(position) AS minPosition FROM project_tasks WHERE project_path = ?",
      )
      .get(project);
    const position =
      minPositionRow?.minPosition == null
        ? 0
        : Number(minPositionRow.minPosition) - 1;

    try {
      this.db.exec("BEGIN IMMEDIATE");
      this.db
        .prepare(
          `INSERT INTO project_tasks
             (id, project_path, title, description, status, needs_decision,
              decision_prompt, position, creator_thread_id, creator_agent_path,
              created_at, updated_at)
           VALUES (?, ?, ?, ?, 'todo', 0, NULL, ?, ?, ?, ?, ?)`,
        )
        .run(
          id,
          project,
          normalizedTitle,
          normalizedDescription,
          position,
          normalizedCreatorThreadId,
          normalizedCreatorAgentPath,
          now,
          now,
        );
      this.db
        .prepare(
          `INSERT INTO project_task_idempotency
             (project_path, idempotency_key, task_id)
           VALUES (?, ?, ?)`,
        )
        .run(project, key, id);
      const version = this.bumpVersion(project);
      this.db.exec("COMMIT");
      return {
        ok: true,
        replayed: false,
        version,
        task: this.getTask(project, id),
      };
    } catch (error) {
      this.rollback();
      // A concurrent create with the same key wins the unique index; replay it
      // instead of surfacing a constraint error to the model.
      const winner = this.db
        .prepare(
          `SELECT task_id FROM project_task_idempotency
            WHERE project_path = ? AND idempotency_key = ?`,
        )
        .get(project, key);
      if (winner) {
        return {
          ok: true,
          replayed: true,
          version: this.getVersion(project),
          task: this.getTask(project, winner.task_id),
        };
      }
      return storeError(
        "createFailed",
        errorMessage(error),
      );
    }
  }

  /** Advance a task through todo -> doing -> done. Illegal moves are rejected. */
  setStatus({ projectPath, taskId, status } = {}) {
    const projectResult = requireProject(projectPath);
    if (!projectResult.ok) {
      return projectResult;
    }
    const { project } = projectResult;
    if (!PROJECT_TASK_STATUSES.includes(status)) {
      return storeError(
        "invalidStatus",
        `Status must be one of ${PROJECT_TASK_STATUSES.join(", ")}.`,
      );
    }
    const taskResult = this.requireTask(project, taskId);
    if (!taskResult.ok) {
      return taskResult;
    }
    const task = taskResult.task;
    const fromIndex = PROJECT_TASK_STATUSES.indexOf(task.status);
    const toIndex = PROJECT_TASK_STATUSES.indexOf(status);
    // Re-asserting the current status is a no-op, not an error: a model retry
    // must not fail on an already-satisfied write.
    if (toIndex === fromIndex) {
      return { ok: true, version: this.getVersion(project), task, unchanged: true };
    }
    if (toIndex <= fromIndex) {
      return storeError(
        "invalidStatusTransition",
        `Cannot move a task from ${task.status} to ${status}.`,
      );
    }
    try {
      this.db.exec("BEGIN IMMEDIATE");
      const updated = this.db
        .prepare(
          `UPDATE project_tasks
              SET status = ?, updated_at = ?
            WHERE id = ? AND project_path = ?`,
        )
        .run(status, this.now(), taskId, project);
      if (!updated.changes) {
        // The task vanished between read and write; treat it as not found.
        this.rollback();
        return storeError("taskNotFound", "Task does not exist in this project.");
      }
      const version = this.bumpVersion(project);
      this.db.exec("COMMIT");
      return { ok: true, version, task: this.getTask(project, taskId) };
    } catch (error) {
      this.rollback();
      return storeError(
        "setStatusFailed",
        errorMessage(error),
      );
    }
  }

  /**
   * Correct a task's title and/or description.
   *
   * Only the fields present in the call change; status, decision, and progress
   * have their own actions. An empty description clears it, but an empty title
   * is rejected (a task always needs a title). A call that changes nothing is
   * an `unchanged` no-op: no version bump, no broadcast.
   */
  updateTask({ projectPath, taskId, title, description } = {}) {
    const projectResult = requireProject(projectPath);
    if (!projectResult.ok) {
      return projectResult;
    }
    const { project } = projectResult;
    // `null` means "not provided", same as an absent key: a stray JSON null
    // must never silently clear a description.
    const hasTitle = title !== undefined && title !== null;
    const hasDescription = description !== undefined && description !== null;
    if (!hasTitle && !hasDescription) {
      return storeError(
        "nothingToUpdate",
        "Provide a title and/or description to update.",
      );
    }
    let normalizedTitle;
    if (hasTitle) {
      normalizedTitle = nonEmptyText(title, MAX_TITLE_CHARS);
      if (!normalizedTitle) {
        return storeError("invalidTitle", "A task title is required.");
      }
    }
    // An explicit empty (or whitespace-only) description is allowed: it clears
    // the field. Any other text is trimmed and bounded.
    const normalizedDescription = hasDescription
      ? boundedText(description, MAX_DESCRIPTION_CHARS)
      : undefined;
    const taskResult = this.requireTask(project, taskId);
    if (!taskResult.ok) {
      return taskResult;
    }
    const task = taskResult.task;
    const nextTitle = hasTitle ? normalizedTitle : task.title;
    const nextDescription = hasDescription
      ? normalizedDescription
      : task.description;
    // No actual change: match setStatus's same-state no-op (no bump, no notify).
    if (nextTitle === task.title && nextDescription === task.description) {
      return {
        ok: true,
        version: this.getVersion(project),
        task,
        unchanged: true,
      };
    }
    try {
      this.db.exec("BEGIN IMMEDIATE");
      const updated = this.db
        .prepare(
          `UPDATE project_tasks
              SET title = ?, description = ?, updated_at = ?
            WHERE id = ? AND project_path = ?`,
        )
        .run(nextTitle, nextDescription, this.now(), taskId, project);
      if (!updated.changes) {
        // The task vanished between read and write; treat it as not found.
        this.rollback();
        return storeError("taskNotFound", "Task does not exist in this project.");
      }
      const version = this.bumpVersion(project);
      this.db.exec("COMMIT");
      return { ok: true, version, task: this.getTask(project, taskId) };
    } catch (error) {
      this.rollback();
      return storeError(
        "updateFailed",
        errorMessage(error),
      );
    }
  }

  /** Append one progress record; history is never rewritten. */
  appendProgress({ projectPath, taskId, text, author = null } = {}) {
    const projectResult = requireProject(projectPath);
    if (!projectResult.ok) {
      return projectResult;
    }
    const { project } = projectResult;
    const taskResult = this.requireTask(project, taskId);
    if (!taskResult.ok) {
      return taskResult;
    }
    const normalizedText = nonEmptyText(text, MAX_PROGRESS_TEXT_CHARS);
    if (!normalizedText) {
      return storeError("invalidProgress", "Progress text is required.");
    }
    const normalizedAuthor = nonEmptyText(author, MAX_AUTHOR_CHARS);
    try {
      this.db.exec("BEGIN IMMEDIATE");
      const seqRow = this.db
        .prepare(
          "SELECT COALESCE(MAX(seq), 0) AS seq FROM project_task_progress WHERE task_id = ?",
        )
        .get(taskId);
      this.db
        .prepare(
          `INSERT INTO project_task_progress (task_id, seq, text, author, at)
           VALUES (?, ?, ?, ?, ?)`,
        )
        .run(taskId, Number(seqRow.seq) + 1, normalizedText, normalizedAuthor, this.now());
      const updated = this.db
        .prepare("UPDATE project_tasks SET updated_at = ? WHERE id = ?")
        .run(this.now(), taskId);
      if (!updated.changes) {
        // The task vanished between read and write. Rolling back also drops the
        // progress row inserted above, so no row can outlive its task.
        this.rollback();
        return storeError("taskNotFound", "Task does not exist in this project.");
      }
      const version = this.bumpVersion(project);
      this.db.exec("COMMIT");
      return { ok: true, version, task: this.getTask(project, taskId) };
    } catch (error) {
      this.rollback();
      return storeError(
        "appendProgressFailed",
        errorMessage(error),
      );
    }
  }

  /** Set the decision overlay. Does not change the three-state status. */
  requestDecision({ projectPath, taskId, prompt } = {}) {
    const projectResult = requireProject(projectPath);
    if (!projectResult.ok) {
      return projectResult;
    }
    const { project } = projectResult;
    const taskResult = this.requireTask(project, taskId);
    if (!taskResult.ok) {
      return taskResult;
    }
    const normalizedPrompt = nonEmptyText(prompt, MAX_DECISION_PROMPT_CHARS);
    if (!normalizedPrompt) {
      return storeError(
        "invalidDecisionPrompt",
        "A decision prompt is required.",
      );
    }
    return this.writeDecision(project, taskId, true, normalizedPrompt);
  }

  /** Clear the decision overlay. Does not change the three-state status. */
  resolveDecision({ projectPath, taskId } = {}) {
    const projectResult = requireProject(projectPath);
    if (!projectResult.ok) {
      return projectResult;
    }
    const { project } = projectResult;
    const taskResult = this.requireTask(project, taskId);
    if (!taskResult.ok) {
      return taskResult;
    }
    return this.writeDecision(project, taskId, false, null);
  }

  writeDecision(project, taskId, needsDecision, prompt) {
    try {
      this.db.exec("BEGIN IMMEDIATE");
      const updated = this.db
        .prepare(
          `UPDATE project_tasks
              SET needs_decision = ?, decision_prompt = ?, updated_at = ?
            WHERE id = ? AND project_path = ?`,
        )
        .run(needsDecision ? 1 : 0, prompt, this.now(), taskId, project);
      if (!updated.changes) {
        // The task vanished between read and write; treat it as not found.
        this.rollback();
        return storeError("taskNotFound", "Task does not exist in this project.");
      }
      const version = this.bumpVersion(project);
      this.db.exec("COMMIT");
      return { ok: true, version, task: this.getTask(project, taskId) };
    } catch (error) {
      this.rollback();
      return storeError(
        "decisionFailed",
        errorMessage(error),
      );
    }
  }

  getTask(project, taskId) {
    if (typeof taskId !== "string" || !taskId) {
      return null;
    }
    const row = this.db
      .prepare(
        `SELECT id, title, description, status, needs_decision, decision_prompt,
                creator_thread_id, creator_agent_path, created_at, updated_at
           FROM project_tasks
          WHERE id = ? AND project_path = ?`,
      )
      .get(taskId, project);
    if (!row) {
      return null;
    }
    const progress = this.db
      .prepare(
        `SELECT seq, text, author, at
           FROM project_task_progress
          WHERE task_id = ?
          ORDER BY seq DESC`,
      )
      .all(row.id)
      .map((entry) => toProgressEntry(entry));
    return projectTaskRow(row, progress);
  }

  requireTask(project, taskId) {
    const task = this.getTask(project, taskId);
    return task
      ? { ok: true, task }
      : storeError("taskNotFound", "Task does not exist in this project.");
  }

  rollback() {
    try {
      this.db.exec("ROLLBACK");
    } catch {
      // No transaction was open; nothing to undo.
    }
  }
}

module.exports = {
  ProjectTaskStore,
  normalizeProjectPath,
};
