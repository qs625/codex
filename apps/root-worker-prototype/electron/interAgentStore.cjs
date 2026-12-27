"use strict";

const { errorMessage } = require("./errorMessage.cjs");
const { closeSqliteQuietly, openSqliteStore, storeError } = require("./storeResult.cjs");

// Client-owned inter-agent registry.
//
// Agent identity (path tree, parent/child links, nickname/role) belongs to the
// desktop client: the model's inter-agent tools run through the in-process
// `morpheus_browser` MCP server and land here, never in app-server state. The
// store owns its own SQLite file under the Electron `userData` directory.
//
// Authority rules:
// - The client assigns the agent path and it is immutable once written.
// - A child path is `<parent_path>/<task_name>`; task names follow the protocol
//   rule (lowercase letters, digits, underscores; `root`/`.`/`..` reserved).
// - Concurrent duplicate names get a deterministic numeric suffix (`_2`,
//   `_3`, ...) under a single SQLite transaction, so a name is never silently
//   reused.
// - Closing an agent is recorded here and mirrored to app-server by the caller;
//   this store does not duplicate thread lifecycle state.

const SCHEMA = `
CREATE TABLE IF NOT EXISTS inter_agents (
  agent_path TEXT PRIMARY KEY NOT NULL,
  thread_id TEXT NOT NULL DEFAULT '',
  parent_thread_id TEXT,
  task_name TEXT NOT NULL,
  nickname TEXT,
  agent_role TEXT,
  created_at INTEGER NOT NULL,
  closed_at INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS inter_agents_thread_id
  ON inter_agents (thread_id) WHERE thread_id <> '';
CREATE INDEX IF NOT EXISTS inter_agents_parent
  ON inter_agents (parent_thread_id);
`;

const TASK_NAME_PATTERN = /^[a-z0-9_]+$/;
const RESERVED_TASK_NAMES = new Set(["root", ".", ".."]);
const MAX_TASK_NAME_CHARS = 64;

function normalizeTaskName(value) {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > MAX_TASK_NAME_CHARS) {
    return null;
  }
  if (RESERVED_TASK_NAMES.has(trimmed) || !TASK_NAME_PATTERN.test(trimmed)) {
    return null;
  }
  return trimmed;
}

function normalizeAgentPath(value) {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  if (!trimmed.startsWith("/") || trimmed.endsWith("/") || trimmed === "/") {
    return null;
  }
  for (const segment of trimmed.slice(1).split("/")) {
    if (!normalizeTaskName(segment)) {
      return null;
    }
  }
  return trimmed;
}

class InterAgentStore {
  /**
   * @param {object} options
   * @param {string} options.filePath Absolute path to the client-owned DB.
   * @param {() => number} [options.now] Injectable clock for tests.
   * @param {typeof import("node:sqlite").DatabaseSync} [options.DatabaseSync]
   */
  constructor({ filePath, now = Date.now, DatabaseSync } = {}) {
    if (typeof filePath !== "string" || !filePath) {
      throw new Error("InterAgentStore requires a filePath");
    }
    this.now = now;
    this.db = openSqliteStore(filePath, { DatabaseSync, schema: SCHEMA });
  }

  /// Reserves the exact path `<parentPath>/<taskName>` for the caller.
  ///
  /// The caller-supplied name is authoritative: we never silently rename it.
  /// If a live agent already holds that path we return a `name_taken` error so
  /// the caller can pick another name explicitly. A path held only by a closed
  /// row is reclaimed in place (reset to a fresh placeholder) so closing an
  /// agent frees its name. Runs inside one transaction, so two concurrent
  /// spawns can never both claim the same path.
  allocatePath({ parentPath, taskName }) {
    const base = normalizeTaskName(taskName);
    if (!base) {
      return storeError(
        "invalid_task_name",
        "task_name must use only lowercase letters, digits, and underscores, and must not be reserved.",
      );
    }
    const normalizedParent = parentPath == null ? null : normalizeAgentPath(parentPath);
    if (parentPath != null && !normalizedParent) {
      return storeError("invalid_parent", "Parent agent path is not a valid agent path.");
    }
    const agentPath = normalizedParent ? `${normalizedParent}/${base}` : `/${base}`;
    try {
      this.db.exec("BEGIN IMMEDIATE");
      const existing = this.db
        .prepare("SELECT closed_at FROM inter_agents WHERE agent_path = ?")
        .get(agentPath);
      if (existing && existing.closed_at == null) {
        this.db.exec("ROLLBACK");
        return storeError(
          "name_taken",
          `Agent path ${agentPath} is already in use by a live agent; choose a different task_name.`,
        );
      }
      if (existing) {
        // Reclaim a closed row in place: reset it to a fresh placeholder so the
        // path is reused without a suffix and without stale thread/parent links.
        this.db
          .prepare(
            `UPDATE inter_agents
               SET thread_id = '', parent_thread_id = NULL, task_name = ?,
                   nickname = NULL, agent_role = NULL, created_at = ?,
                   closed_at = NULL
             WHERE agent_path = ?`,
          )
          .run(base, this.now(), agentPath);
        this.db.exec("COMMIT");
        return { ok: true, taskName: base, agentPath };
      }
      this.db
        .prepare(
          `INSERT INTO inter_agents
             (agent_path, thread_id, parent_thread_id, task_name, nickname, agent_role, created_at, closed_at)
           VALUES (?, '', NULL, ?, NULL, NULL, ?, NULL)`,
        )
        .run(agentPath, base, this.now());
      this.db.exec("COMMIT");
      return { ok: true, taskName: base, agentPath };
    } catch (error) {
      this.rollback();
      return storeError(
        "store_error",
        errorMessage(error),
      );
    }
  }

  /// Fills in the reserved row once `thread/start` returns. `agent_path` never
  /// changes; only the thread link, parent link and metadata are written.
  attachThread({
    agentPath,
    threadId,
    parentThreadId = null,
    nickname = null,
    agentRole = null,
  }) {
    const input = requireAgentInput(agentPath, threadId);
    if (!input.ok) {
      return input;
    }
    const { normalizedPath } = input;
    try {
      this.db.exec("BEGIN IMMEDIATE");
      // Race guard: a concurrent list backfill can bind this just-started
      // thread to a *derived root* path (parent_thread_id IS NULL) before
      // spawn_agent attaches its real child path, which makes the unique
      // thread_id index reject the UPDATE. Spawn is authoritative here, so when
      // the existing binding is a parentless derived root at a different path,
      // drop that mis-registration and bind the reserved path instead.
      const existing = this.getByThreadId(threadId);
      if (
        existing &&
        existing.agentPath !== normalizedPath &&
        existing.parentThreadId == null
      ) {
        this.db
          .prepare("DELETE FROM inter_agents WHERE thread_id = ? AND parent_thread_id IS NULL AND agent_path <> ?")
          .run(threadId, normalizedPath);
      }
      const updated = this.db
        .prepare(
          `UPDATE inter_agents
              SET thread_id = ?, parent_thread_id = ?, nickname = ?, agent_role = ?
            WHERE agent_path = ? AND thread_id = ''`,
        )
        .run(threadId, parentThreadId ?? null, nickname ?? null, agentRole ?? null, normalizedPath);
      if (Number(updated.changes ?? 0) === 0) {
        // Roll back the race-guard delete too: otherwise the derived-root row
        // would be gone and every child pointing at this thread id would be
        // left without a parent.
        this.rollback();
        return storeError("not_reserved", "Agent path was not reserved or is already bound.");
      }
      this.db.exec("COMMIT");
      return { ok: true };
    } catch (error) {
      this.rollback();
      return storeError(
        "store_error",
        errorMessage(error),
      );
    }
  }

  /// Drops a reservation whose `thread/start` failed, so the name can be reused.
  releasePath(agentPath) {
    const normalizedPath = normalizeAgentPath(agentPath);
    if (!normalizedPath) {
      return { ok: true };
    }
    try {
      this.db
        .prepare("DELETE FROM inter_agents WHERE agent_path = ? AND thread_id = ''")
        .run(normalizedPath);
      return { ok: true };
    } catch (error) {
      return storeError(
        "store_error",
        errorMessage(error),
      );
    }
  }

  /// Registers a root (or any already-known) identity idempotently.
  ///
  /// Used for root threads and for lazy backfill of pre-existing threads. A
  /// row that already exists is never overwritten: identity is immutable, and
  /// re-registering the same thread must stay a no-op. The path is accepted
  /// even if the parent segment is not yet registered (roots have no parent).
  registerIdentity({
    agentPath,
    threadId,
    parentThreadId = null,
    nickname = null,
    agentRole = null,
  }) {
    const input = requireAgentInput(agentPath, threadId);
    if (!input.ok) {
      return input;
    }
    const { normalizedPath } = input;
    const taskName = normalizedPath.slice(normalizedPath.lastIndexOf("/") + 1);
    try {
      // `INSERT OR IGNORE` keeps identity immutable: an existing row (same
      // path or same thread id, both unique) is left untouched.
      this.db
        .prepare(
          `INSERT OR IGNORE INTO inter_agents
             (agent_path, thread_id, parent_thread_id, task_name, nickname, agent_role, created_at, closed_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, NULL)`,
        )
        .run(
          normalizedPath,
          threadId,
          parentThreadId ?? null,
          taskName,
          nickname ?? null,
          agentRole ?? null,
          this.now(),
        );
      return { ok: true, agentPath: normalizedPath };
    } catch (error) {
      return storeError(
        "store_error",
        errorMessage(error),
      );
    }
  }

  /// Claims a root path for a freshly created thread.
  ///
  /// Root paths are client-owned and globally unique (agent paths are the
  /// client's namespace; backend agents never see them). Unlike the idempotent
  /// backfill path in `registerIdentity`, creating a second live root at the
  /// same path is a typed conflict: two roots for the same cwd would otherwise
  /// silently share `/source_workspace`. A row already bound to the same
  /// thread is an idempotent no-op; a closed row (archived/deleted thread) is
  /// reclaimed in place so the path stays usable.
  claimRootIdentity({
    agentPath,
    threadId,
    parentThreadId = null,
    nickname = null,
    agentRole = null,
  }) {
    const input = requireAgentInput(agentPath, threadId);
    if (!input.ok) {
      return input;
    }
    const { normalizedPath } = input;
    const taskName = normalizedPath.slice(normalizedPath.lastIndexOf("/") + 1);
    try {
      this.db.exec("BEGIN IMMEDIATE");
      const existingForThread = this.getByThreadId(threadId);
      if (existingForThread) {
        this.db.exec("COMMIT");
        return { ok: true, agentPath: existingForThread.agentPath };
      }
      const existingForPath = this.getByPath(normalizedPath);
      if (existingForPath && existingForPath.threadId !== threadId) {
        if (existingForPath.closedAt == null) {
          this.rollback();
          return storeError(
            "agent_path_conflict",
            `Agent path ${normalizedPath} is already in use by another thread.`,
          );
        }
        this.db
          .prepare(
            `UPDATE inter_agents
               SET thread_id = ?, parent_thread_id = ?, task_name = ?,
                   nickname = ?, agent_role = ?, created_at = ?, closed_at = NULL
             WHERE agent_path = ?`,
          )
          .run(
            threadId,
            parentThreadId ?? null,
            taskName,
            nickname ?? null,
            agentRole ?? null,
            this.now(),
            normalizedPath,
          );
        this.db.exec("COMMIT");
        return { ok: true, agentPath: normalizedPath };
      }
      this.db
        .prepare(
          `INSERT INTO inter_agents
             (agent_path, thread_id, parent_thread_id, task_name, nickname, agent_role, created_at, closed_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, NULL)`,
        )
        .run(
          normalizedPath,
          threadId,
          parentThreadId ?? null,
          taskName,
          nickname ?? null,
          agentRole ?? null,
          this.now(),
        );
      this.db.exec("COMMIT");
      return { ok: true, agentPath: normalizedPath };
    } catch (error) {
      this.rollback();
      return storeError(
        "store_error",
        errorMessage(error),
      );
    }
  }

  /// Nesting depth of an agent: root = 0, its child = 1, and so on. Walks the
  /// client-owned `parent_thread_id` chain, so it never needs server depth.
  depthOf(agentPath) {
    const normalized = normalizeAgentPath(agentPath);
    if (!normalized) {
      return 0;
    }
    // Path-derived depth is a hard floor: `/self/a/b` is depth 2 regardless of
    // whether intermediate rows still exist. A broken parent chain (a missing
    // ancestor row) must never *lower* the depth, or the spawn depth cap could
    // be bypassed by a gap in the client table.
    const pathDepth = normalized.slice(1).split("/").length - 1;
    let record = this.getByPath(normalized);
    let walkedDepth = 0;
    const visited = new Set();
    while (record && record.parentThreadId && !visited.has(record.parentThreadId)) {
      visited.add(record.parentThreadId);
      const parent = this.getByThreadId(record.parentThreadId);
      if (!parent) {
        break;
      }
      walkedDepth += 1;
      record = parent;
    }
    // Use whichever is larger: the walked chain or the path segment count.
    return Math.max(walkedDepth, pathDepth);
  }

  getByPath(agentPath) {
    const normalized = normalizeAgentPath(agentPath);
    if (!normalized) {
      return null;
    }
    return this.row(this.db.prepare("SELECT * FROM inter_agents WHERE agent_path = ?").get(normalized));
  }

  getByThreadId(threadId) {
    if (typeof threadId !== "string" || !threadId) {
      return null;
    }
    return this.row(this.db.prepare("SELECT * FROM inter_agents WHERE thread_id = ?").get(threadId));
  }

  /// Resolves a model-supplied target: an absolute agent path, or a thread id.
  /// Closed agents are no longer addressable.
  resolveTarget(target) {
    if (typeof target !== "string" || !target.trim()) {
      return null;
    }
    const trimmed = target.trim();
    const record = trimmed.startsWith("/") ? this.getByPath(trimmed) : this.getByThreadId(trimmed);
    // A reserved row has `thread_id = ''` until spawn_agent finishes
    // `thread/start`; it is not addressable yet (and must never be sent a
    // request with an empty thread id).
    return record && record.closedAt == null && record.threadId !== "" ? record : null;
  }

  list({ pathPrefix = null } = {}) {
    const order = "ORDER BY created_at ASC, agent_path ASC";
    let rows;
    if (pathPrefix) {
      const prefix = String(pathPrefix).replace(/\/+$/, "");
      rows = this.db
        .prepare(
          `SELECT * FROM inter_agents
             WHERE thread_id <> '' AND closed_at IS NULL
               AND (agent_path = ? OR (substr(agent_path, 1, ?) = ? AND substr(agent_path, ?, 1) = '/'))
             ${order}`,
        )
        .all(prefix, prefix.length, prefix, prefix.length + 1);
    } else {
      rows = this.db
        .prepare(`SELECT * FROM inter_agents WHERE thread_id <> '' AND closed_at IS NULL ${order}`)
        .all();
    }
    return rows.map((row) => this.row(row));
  }

  close(target) {
    const record = this.resolveTarget(target);
    if (!record) {
      return storeError("not_found", "No agent matches this target.");
    }
    try {
      const at = this.now();
      this.db
        .prepare("UPDATE inter_agents SET closed_at = ? WHERE agent_path = ?")
        .run(at, record.agentPath);
      return { ok: true, record: { ...record, closedAt: at } };
    } catch (error) {
      return storeError(
        "store_error",
        errorMessage(error),
      );
    }
  }

  /// Idempotently marks the record bound to `threadId` as closed.
  ///
  /// Manual archive/delete in the desktop client must retire the client-owned
  /// identity too, otherwise the archived agent still satisfies
  /// `closed_at IS NULL` and `list_agents` / `followup_task` / `read_agent` keep
  /// addressing a ghost thread. Unlike `close`, an already-closed or missing
  /// record is not an error: archive/delete are idempotent operations, and
  /// `close_agent` may have closed the row already.
  closeByThreadId(threadId) {
    if (typeof threadId !== "string" || !threadId) {
      return { ok: true, closed: false };
    }
    try {
      const record = this.getByThreadId(threadId);
      if (!record) {
        return { ok: true, closed: false };
      }
      if (record.closedAt != null) {
        return { ok: true, closed: false };
      }
      const at = this.now();
      this.db
        .prepare("UPDATE inter_agents SET closed_at = ? WHERE thread_id = ? AND closed_at IS NULL")
        .run(at, threadId);
      return { ok: true, closed: true, agentPath: record.agentPath };
    } catch (error) {
      return storeError(
        "store_error",
        errorMessage(error),
      );
    }
  }

  /// Thread id of the record at `threadId` plus every live descendant, walked
  /// through the client-owned `parent_thread_id` chain. Used so archiving a
  /// thread also retires the client identities of its subtree (the server-side
  /// archive cascades; the client identity table must match).
  subtreeThreadIds(threadId) {
    if (typeof threadId !== "string" || !threadId) {
      return [];
    }
    const ids = [];
    const seen = new Set();
    const queue = [threadId];
    const live = this.list();
    while (queue.length > 0) {
      const current = queue.shift();
      if (!current || seen.has(current)) {
        continue;
      }
      seen.add(current);
      ids.push(current);
      for (const child of live) {
        if (child.parentThreadId === current) {
          queue.push(child.threadId);
        }
      }
    }
    return ids;
  }

  row(value) {
    if (!value) {
      return null;
    }
    return {
      agentPath: value.agent_path,
      threadId: value.thread_id,
      parentThreadId: value.parent_thread_id ?? null,
      taskName: value.task_name,
      nickname: value.nickname ?? null,
      agentRole: value.agent_role ?? null,
      createdAt: Number(value.created_at),
      closedAt: value.closed_at == null ? null : Number(value.closed_at),
    };
  }

  rollback() {
    try {
      this.db.exec("ROLLBACK");
    } catch {
      // No transaction was open.
    }
  }

  dispose() {
    closeSqliteQuietly(this.db);
  }
}

function requireAgentInput(agentPath, threadId) {
  const normalizedPath = normalizeAgentPath(agentPath);
  if (!normalizedPath) {
    return storeError("invalid_agent_path", "agentPath is not a valid agent path.");
  }
  if (typeof threadId !== "string" || !threadId.trim()) {
    return storeError("invalid_thread", "threadId is required.");
  }
  return { ok: true, normalizedPath };
}

module.exports = {
  InterAgentStore,
};
