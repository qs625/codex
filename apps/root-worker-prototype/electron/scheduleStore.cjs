"use strict";

// Client-owned schedule store + scheduler.
//
// Schedule subscriptions belong to the desktop client, not to app-server. This
// store owns its own SQLite file under the Electron `userData` directory and
// never touches backend state, rollouts, or `state_5.sqlite`. Persistence is
// required so schedules survive an App restart (the user explicitly rejected a
// memory-only timer).
//
// Durability + recovery rules (the parts that are easy to get wrong):
// - A schedule row records its next-fire instant (`next_fire_at_ms`). The
//   scheduler fires when now >= next_fire_at_ms, not by re-deriving from
//   "now", so a timer that fires late still fires.
// - On App restart, a one-shot schedule whose fire time already passed while
//   the App was closed fires immediately (catch-up), then is removed. It is
//   never dropped silently.
// - On App restart, a recurring schedule whose fire time passed advances to
//   the next future occurrence WITHOUT firing the missed historical ticks.
// - Delivery is bound to a live SSE connection for the owning thread. When the
//   thread is unreachable, the firing is NOT dropped: the row is marked
//   `pending_delivery` and retried as soon as that thread reconnects.
//
// Thread identity comes from the MCP connection's `initialize` `_meta.threadId`;
// the store never trusts a model-supplied thread id.

const {
  closeSqliteQuietly,
  defaultGenerateId,
  openSqliteStore,
  storeError,
} = require("./storeResult.cjs");

const SCHEMA = `
CREATE TABLE IF NOT EXISTS schedules (
  subscription_id TEXT PRIMARY KEY NOT NULL,
  thread_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  spec_json TEXT NOT NULL,
  label TEXT,
  message TEXT,
  one_shot INTEGER NOT NULL,
  next_fire_at_ms INTEGER NOT NULL,
  summary TEXT NOT NULL,
  pending_delivery INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS schedules_thread_id
  ON schedules (thread_id);
CREATE INDEX IF NOT EXISTS schedules_next_fire
  ON schedules (next_fire_at_ms);
`;

class ScheduleStore {
  /**
   * @param {object} options
   * @param {string} options.filePath Absolute path to the client-owned DB.
   * @param {() => number} [options.now] Injectable clock for tests.
   * @param {() => string} [options.generateId] Injectable id source for tests.
   * @param {typeof import("node:sqlite").DatabaseSync} [options.DatabaseSync]
   * @param {(entry: object) => boolean} [options.deliver] Delivery sink. Called
   *   with a row payload; returns true if the owning thread had a live SSE
   *   connection and accepted the push. Injected so the store stays
   *   transport-agnostic and testable.
   */
  constructor({ filePath, now = Date.now, generateId, DatabaseSync, deliver } = {}) {
    if (typeof filePath !== "string" || !filePath) {
      throw new Error("ScheduleStore requires a filePath");
    }
    this.now = now;
    this.generateId = generateId ?? defaultGenerateId;
    this.deliver = deliver ?? (() => false);
    this.db = openSqliteStore(filePath, { DatabaseSync, schema: SCHEMA });
    // Migration: an early build created `schedules` without the `summary`
    // column. Add it idempotently so an existing client DB keeps working instead
    // of failing every INSERT.
    const columns = this.db.prepare("PRAGMA table_info(schedules)").all();
    if (!columns.some((column) => column.name === "summary")) {
      this.db.exec("ALTER TABLE schedules ADD COLUMN summary TEXT NOT NULL DEFAULT ''");
    }
    this.timer = null;
  }

  close() {
    this.stop();
    closeSqliteQuietly(this.db);
  }

  /**
   * Create a schedule. `compiled` comes from `compileSchedule` and supplies the
   * validated spec plus next-fire math; `spec` is stored verbatim for recovery.
   */
  createSchedule({ threadId, spec, compiled, label = null, message = null }) {
    if (typeof threadId !== "string" || !threadId) {
      return storeError("thread_required", "A thread identity is required.");
    }
    const nowMs = this.now();
    let nextFireAtMs;
    let nextFireAt;
    let specJson;
    try {
      nextFireAtMs = compiled.nextFireAt(nowMs);
      // Validate/serialize everything before INSERT: a schedule that cannot be
      // rendered back to the model must never land in the DB and poison
      // `schedule_list` for the whole thread.
      nextFireAt = new Date(nextFireAtMs).toISOString();
      specJson = JSON.stringify(spec);
    } catch (error) {
      return storeError("invalid_schedule", error.message);
    }
    const subscriptionId = this.generateId();
    const createdAtMs = nowMs;
    this.db
      .prepare(
        `INSERT INTO schedules
           (subscription_id, thread_id, kind, spec_json, label, message,
            one_shot, next_fire_at_ms, summary, pending_delivery, created_at_ms)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?)`,
      )
      .run(
        subscriptionId,
        threadId,
        compiled.kind,
        specJson,
        label,
        message,
        compiled.oneShot ? 1 : 0,
        nextFireAtMs,
        compiled.summary,
        createdAtMs,
      );
    return {
      ok: true,
      schedule: {
        subscription_id: subscriptionId,
        next_fire_at: nextFireAt,
        schedule_summary: compiled.summary,
      },
    };
  }

  /** Remove a schedule owned by `threadId`. Returns whether a row was removed. */
  unsubscribe(threadId, subscriptionId) {
    const result = this.db
      .prepare("DELETE FROM schedules WHERE subscription_id = ? AND thread_id = ?")
      .run(subscriptionId, threadId);
    return Number(result.changes ?? 0) > 0;
  }

  /** Active schedules for a thread, ordered by next fire. */
  listForThread(threadId) {
    return this.db
      .prepare(
        `SELECT * FROM schedules WHERE thread_id = ?
         ORDER BY next_fire_at_ms ASC, created_at_ms ASC`,
      )
      .all(threadId)
      .map(rowToEntry)
      .filter(Boolean);
  }

  /** Remove every schedule owned by a thread (archive/delete). */
  deleteForThread(threadId) {
    const result = this.db
      .prepare("DELETE FROM schedules WHERE thread_id = ?")
      .run(threadId);
    return Number(result.changes ?? 0);
  }

  row(subscriptionId) {
    const row = this.db
      .prepare("SELECT * FROM schedules WHERE subscription_id = ?")
      .get(subscriptionId);
    return row ? rowToEntry(row) : null;
  }

  /**
   * Run all due schedules once. Returns the ids fired. A one-shot that is
   * delivered is removed; a one-shot whose thread is unreachable stays with
   * `pending_delivery` set until the next attempt. A recurring schedule that is
   * delivered (or pending) advances to its next future occurrence.
   */
  tick(nextFireAt) {
    const nowMs = this.now();
    const due = this.db
      .prepare(
        "SELECT * FROM schedules WHERE next_fire_at_ms <= ? ORDER BY next_fire_at_ms ASC",
      )
      .all(nowMs)
      .map(rowToEntry)
      .filter(Boolean);
    const fired = [];
    for (const entry of due) {
      fired.push(entry.subscription_id);
      this.fireEntry(entry, nextFireAt, nowMs);
    }
    return fired;
  }

  fireEntry(entry, nextFireAt, nowMs) {
    const delivered = this.deliver(entry);
    if (entry.one_shot) {
      if (delivered) {
        this.db
          .prepare("DELETE FROM schedules WHERE subscription_id = ?")
          .run(entry.subscription_id);
      } else {
        // Keep the row so a reconnect re-delivers it; do not advance.
        this.db
          .prepare("UPDATE schedules SET pending_delivery = 1 WHERE subscription_id = ?")
          .run(entry.subscription_id);
      }
      return;
    }
    // Recurring: advance to the next future occurrence regardless of delivery,
    // so a missed tick never piles up. An undelivered recurring fire stays
    // pending until it is re-delivered on reconnect.
    let nextMs;
    try {
      nextMs = nextFireAt(entry, nowMs);
    } catch (error) {
      // Uncompilable stored spec: drop it rather than spin forever.
      console.warn(
        `[schedule] dropping recurring schedule ${entry.subscription_id}: ${error?.message ?? error}`,
      );
      this.db
        .prepare("DELETE FROM schedules WHERE subscription_id = ?")
        .run(entry.subscription_id);
      return;
    }
    this.db
      .prepare(
        "UPDATE schedules SET next_fire_at_ms = ?, pending_delivery = ? WHERE subscription_id = ?",
      )
      .run(nextMs, delivered ? 0 : 1, entry.subscription_id);
  }

  /**
   * Re-attempt delivery for rows flagged `pending_delivery` whose thread now
   * has a live connection. Called when a thread's SSE stream connects. Returns
   * the ids delivered.
   */
  flushPending(threadId) {
    const pending = this.db
      .prepare(
        "SELECT * FROM schedules WHERE thread_id = ? AND pending_delivery = 1 ORDER BY next_fire_at_ms ASC",
      )
      .all(threadId)
      .map(rowToEntry)
      .filter(Boolean);
    const delivered = [];
    for (const entry of pending) {
      if (this.deliver(entry)) {
        delivered.push(entry.subscription_id);
        if (entry.one_shot) {
          this.db
            .prepare("DELETE FROM schedules WHERE subscription_id = ?")
            .run(entry.subscription_id);
        } else {
          this.db
            .prepare(
              "UPDATE schedules SET pending_delivery = 0 WHERE subscription_id = ?",
            )
            .run(entry.subscription_id);
        }
      }
    }
    return delivered;
  }

  /**
   * Catch-up on startup: any row whose fire time already passed while the App
   * was closed must not be silently dropped.
   * - one-shot: fire immediately (pending if thread unreachable).
   * - recurring: advance to the next FUTURE occurrence without firing history.
   * Returns the ids that fired now.
   */
  recoverOnStartup(nextFireAt) {
    const nowMs = this.now();
    const stale = this.db
      .prepare(
        "SELECT * FROM schedules WHERE next_fire_at_ms <= ? ORDER BY next_fire_at_ms ASC",
      )
      .all(nowMs)
      .map(rowToEntry)
      .filter(Boolean);
    const firedNow = [];
    for (const entry of stale) {
      if (entry.one_shot) {
        firedNow.push(entry.subscription_id);
        this.fireEntry(entry, nextFireAt, nowMs);
        continue;
      }
      let nextMs;
      try {
        nextMs = nextFutureFire(entry, nextFireAt, nowMs);
      } catch (error) {
        console.warn(
          `[schedule] dropping unrecoverable schedule ${entry.subscription_id}: ${error?.message ?? error}`,
        );
        this.db
          .prepare("DELETE FROM schedules WHERE subscription_id = ?")
          .run(entry.subscription_id);
        continue;
      }
      this.db
        .prepare("UPDATE schedules SET next_fire_at_ms = ? WHERE subscription_id = ?")
        .run(nextMs, entry.subscription_id);
    }
    return firedNow;
  }

  /**
   * Start a periodic tick. `intervalMs` is small (e.g. 1000ms); the actual fire
   * granularity is bounded by it. Tests call `tick` directly instead.
   */
  start(nextFireAt, { intervalMs = 1000 } = {}) {
    this.stop();
    this.timer = setInterval(() => {
      try {
        this.tick(nextFireAt);
      } catch {
        // A single bad row must not kill the scheduler loop.
      }
    }, intervalMs);
    if (typeof this.timer.unref === "function") {
      this.timer.unref();
    }
  }

  stop() {
    if (this.timer) {
      clearInterval(this.timer);
      this.timer = null;
    }
  }
}

function rowToEntry(row) {
  let spec;
  try {
    spec = JSON.parse(row.spec_json);
  } catch (error) {
    // A single corrupt row must not block every other schedule in the same
    // batch (tick/recoverOnStartup/flushPending/listForThread).
    console.warn(
      `[schedule] skipping schedule ${row.subscription_id} with invalid spec_json: ${error?.message ?? error}`,
    );
    return null;
  }
  const nextFireAtMs = Number(row.next_fire_at_ms);
  if (!Number.isFinite(nextFireAtMs) || Math.abs(nextFireAtMs) > 8_640_000_000_000_000) {
    console.warn(
      `[schedule] skipping schedule ${row.subscription_id} with invalid next_fire_at_ms: ${row.next_fire_at_ms}`,
    );
    return null;
  }
  return {
    subscription_id: String(row.subscription_id),
    thread_id: String(row.thread_id),
    kind: String(row.kind),
    spec,
    label: row.label ?? null,
    message: row.message ?? null,
    one_shot: Number(row.one_shot) === 1,
    next_fire_at_ms: nextFireAtMs,
    summary: String(row.summary),
    pending_delivery: Number(row.pending_delivery) === 1,
    created_at_ms: Number(row.created_at_ms),
  };
}

// Advance a recurring row strictly into the future (skip missed history).
function nextFutureFire(entry, nextFireAt, nowMs) {
  // Fast path for fixed intervals: jump straight past `now` instead of
  // iterating one interval at a time, which could exhaust the guard for a
  // short interval left closed for a long time (and wrongly drop the row).
  if (entry.spec?.kind === "every_interval") {
    const interval = entry.spec.interval_ms;
    if (Number.isSafeInteger(interval) && interval > 0) {
      const base = entry.next_fire_at_ms;
      if (base > nowMs) return base;
      const missed = Math.floor((nowMs - base) / interval) + 1;
      return base + missed * interval;
    }
  }
  let candidate = nextFireAt(entry, entry.next_fire_at_ms);
  let guard = 0;
  while (candidate <= nowMs) {
    const previous = candidate;
    candidate = nextFireAt(entry, candidate);
    if (candidate <= previous) {
      throw new Error("schedule did not advance");
    }
    guard += 1;
    if (guard > 100_000) {
      throw new Error("schedule advance did not converge");
    }
  }
  return candidate;
}

module.exports = { ScheduleStore };
