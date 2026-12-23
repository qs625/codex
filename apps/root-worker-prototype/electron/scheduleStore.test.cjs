"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");

const { ScheduleStore } = require("./scheduleStore.cjs");
const { compileSchedule, recomputeNextFire } = require("./scheduleSpec.cjs");

function makeStore({ nowRef, delivered = true } = {}) {
  let counter = 0;
  const store = new ScheduleStore({
    filePath: ":memory:",
    now: () => nowRef.value,
    generateId: () => `sub-${++counter}`,
    deliver: () => delivered,
  });
  return store;
}

function create(store, spec, nowMs, extra = {}) {
  const compiled = compileSchedule(spec, nowMs);
  return store.createSchedule({
    threadId: "thread-1",
    spec,
    compiled,
    ...extra,
  });
}

test("create persists a schedule with its next fire instant", () => {
  const nowRef = { value: 1_000 };
  const store = makeStore({ nowRef });
  const result = create(store, { kind: "every_interval", interval_ms: 5_000 }, nowRef.value);
  assert.equal(result.ok, true);
  assert.equal(result.schedule.subscription_id, "sub-1");
  assert.equal(result.schedule.next_fire_at, new Date(6_000).toISOString());
  const rows = store.listForThread("thread-1");
  assert.equal(rows.length, 1);
  assert.equal(rows[0].next_fire_at_ms, 6_000);
  store.close();
});

test("recurring tick fires and advances to the next interval", () => {
  const nowRef = { value: 1_000 };
  let delivered = 0;
  let counter = 0;
  const store = new ScheduleStore({
    filePath: ":memory:",
    now: () => nowRef.value,
    generateId: () => `sub-${++counter}`,
    deliver: () => {
      delivered += 1;
      return true;
    },
  });
  create(store, { kind: "every_interval", interval_ms: 1_000 }, nowRef.value);
  nowRef.value = 2_000;
  const fired = store.tick(recomputeNextFire);
  assert.deepEqual(fired, ["sub-1"]);
  assert.equal(delivered, 1);
  const row = store.row("sub-1");
  assert.equal(row.next_fire_at_ms, 3_000);
  store.close();
});

test("one-shot that fires while reachable is delivered and removed", () => {
  const nowRef = { value: 1_000 };
  const store = makeStore({ nowRef, delivered: true });
  create(store, { kind: "once_after", delay_ms: 1_000 }, nowRef.value);
  nowRef.value = 2_000;
  store.tick(recomputeNextFire);
  assert.equal(store.row("sub-1"), null);
  store.close();
});

test("one-shot whose thread is unreachable stays pending, then delivers on reconnect", () => {
  const nowRef = { value: 1_000 };
  let reachable = false;
  let counter = 0;
  const store = new ScheduleStore({
    filePath: ":memory:",
    now: () => nowRef.value,
    generateId: () => `sub-${++counter}`,
    deliver: () => reachable,
  });
  create(store, { kind: "once_after", delay_ms: 1_000 }, nowRef.value);
  nowRef.value = 2_000;
  store.tick(recomputeNextFire);
  const pendingRow = store.row("sub-1");
  assert.equal(pendingRow.pending_delivery, true);
  reachable = true;
  const delivered = store.flushPending("thread-1");
  assert.deepEqual(delivered, ["sub-1"]);
  assert.equal(store.row("sub-1"), null);
  store.close();
});

test("startup catch-up fires a missed one-shot immediately", () => {
  const nowRef = { value: 1_000 };
  let delivered = 0;
  let counter = 0;
  const store = new ScheduleStore({
    filePath: ":memory:",
    now: () => nowRef.value,
    generateId: () => `sub-${++counter}`,
    deliver: () => {
      delivered += 1;
      return true;
    },
  });
  create(store, { kind: "once_after", delay_ms: 1_000 }, nowRef.value);
  nowRef.value = 60_000; // App restarts a minute later.
  const fired = store.recoverOnStartup(recomputeNextFire);
  assert.deepEqual(fired, ["sub-1"]);
  assert.equal(delivered, 1);
  assert.equal(store.row("sub-1"), null);
  store.close();
});

test("startup catch-up advances a missed recurring schedule without firing history", () => {
  const nowRef = { value: 1_000 };
  let delivered = 0;
  let counter = 0;
  const store = new ScheduleStore({
    filePath: ":memory:",
    now: () => nowRef.value,
    generateId: () => `sub-${++counter}`,
    deliver: () => {
      delivered += 1;
      return true;
    },
  });
  create(store, { kind: "every_interval", interval_ms: 1_000 }, nowRef.value);
  nowRef.value = 10_500; // App closed; many ticks missed.
  const fired = store.recoverOnStartup(recomputeNextFire);
  assert.deepEqual(fired, []); // recurring catch-up does NOT fire history
  assert.equal(delivered, 0);
  const row = store.row("sub-1");
  assert.ok(row.next_fire_at_ms > nowRef.value);
  assert.equal(row.next_fire_at_ms, 11_000);
  store.close();
});

test("unsubscribe only removes the owning thread's schedule", () => {
  const nowRef = { value: 1_000 };
  const store = makeStore({ nowRef });
  create(store, { kind: "every_interval", interval_ms: 5_000 }, nowRef.value);
  assert.equal(store.unsubscribe("thread-2", "sub-1"), false);
  assert.equal(store.unsubscribe("thread-1", "sub-1"), true);
  assert.equal(store.row("sub-1"), null);
  store.close();
});

test("startup catch-up of a short interval closed for a long time lands on a future tick", () => {
  const nowRef = { value: 1_000 };
  const store = makeStore({ nowRef });
  create(store, { kind: "every_interval", interval_ms: 1_000 }, nowRef.value);
  // App closed for ~3 hours; a one-by-one advance would exceed any sane guard.
  nowRef.value = 1_000 + 3 * 60 * 60 * 1_000 + 500;
  store.recoverOnStartup(recomputeNextFire);
  const row = store.row("sub-1");
  assert.ok(row, "short-interval row must not be dropped");
  assert.ok(row.next_fire_at_ms > nowRef.value);
  assert.equal((row.next_fire_at_ms - 1_000) % 1_000, 0);
  store.close();
});

test("a one-shot persists its trigger summary for delivery", () => {
  const nowRef = { value: Date.parse("2026-01-01T00:00:00Z") };
  const store = makeStore({ nowRef });
  create(store, { kind: "once_at", run_at: "2026-01-01T00:05:00Z" }, nowRef.value);
  const row = store.row("sub-1");
  assert.equal(row.summary, "once at 2026-01-01T00:05:00+00:00");
  store.close();
});

test("once_after persists the absolute fire time in its summary", () => {
  const nowRef = { value: Date.parse("2026-01-01T00:00:00Z") };
  const store = makeStore({ nowRef });
  create(store, { kind: "once_after", delay_ms: 60_000 }, nowRef.value);
  const row = store.row("sub-1");
  assert.equal(row.summary, "once at 2026-01-01T00:01:00+00:00");
  assert.equal(row.next_fire_at_ms, Date.parse("2026-01-01T00:01:00Z"));
  store.close();
});

test("deleteForThread removes only that thread's schedules", () => {
  const nowRef = { value: 1_000 };
  const store = makeStore({ nowRef });
  create(store, { kind: "every_interval", interval_ms: 5_000 }, nowRef.value, { threadId: "thread-1" });
  create(store, { kind: "every_interval", interval_ms: 5_000 }, nowRef.value, { threadId: "thread-2" });
  assert.equal(store.deleteForThread("thread-1"), 1);
  assert.equal(store.listForThread("thread-1").length, 0);
  assert.equal(store.listForThread("thread-2").length, 1);
  store.close();
});

function insertRawRow(store, overrides = {}) {
  const row = {
    subscription_id: "bad-1",
    thread_id: "thread-1",
    kind: "every_interval",
    spec_json: "{bad",
    label: null,
    message: null,
    one_shot: 0,
    next_fire_at_ms: 1_000,
    summary: "bad",
    pending_delivery: 0,
    created_at_ms: 1_000,
    ...overrides,
  };
  store.db
    .prepare(
      `INSERT INTO schedules
         (subscription_id, thread_id, kind, spec_json, label, message,
          one_shot, next_fire_at_ms, summary, pending_delivery, created_at_ms)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    )
    .run(
      row.subscription_id,
      row.thread_id,
      row.kind,
      row.spec_json,
      row.label,
      row.message,
      row.one_shot,
      row.next_fire_at_ms,
      row.summary,
      row.pending_delivery,
      row.created_at_ms,
    );
}

test("a corrupt spec_json row is skipped instead of blocking the rest of the batch", () => {
  const nowRef = { value: 1_000 };
  const store = makeStore({ nowRef });
  create(store, { kind: "every_interval", interval_ms: 1_000 }, nowRef.value);
  insertRawRow(store, { subscription_id: "bad-1", next_fire_at_ms: 1_000 });
  nowRef.value = 2_000;

  const fired = store.tick(recomputeNextFire);

  assert.deepEqual(fired, ["sub-1"]);
  assert.ok(store.row("sub-1"), "the healthy schedule must still be present");
  assert.equal(store.row("sub-1").next_fire_at_ms, 3_000);
  store.close();
});

test("listForThread skips rows with invalid spec_json or out-of-range fire times", () => {
  const nowRef = { value: 1_000 };
  const store = makeStore({ nowRef });
  create(store, { kind: "every_interval", interval_ms: 1_000 }, nowRef.value);
  insertRawRow(store, { subscription_id: "bad-spec", spec_json: "{bad" });
  insertRawRow(store, {
    subscription_id: "bad-time",
    spec_json: JSON.stringify({ kind: "every_interval", interval_ms: 1_000 }),
    next_fire_at_ms: 9e15,
  });

  const rows = store.listForThread("thread-1");

  assert.deepEqual(rows.map((row) => row.subscription_id), ["sub-1"]);
  store.close();
});

test("createSchedule does not insert a row whose fire time cannot be serialized", () => {
  const nowRef = { value: 1_000 };
  const store = makeStore({ nowRef });
  const result = store.createSchedule({
    threadId: "thread-1",
    spec: { kind: "every_interval", interval_ms: 9e15 },
    compiled: {
      kind: "every_interval",
      oneShot: false,
      summary: "every 9000000000000000 ms",
      nextFireAt: () => 9e15,
    },
  });

  assert.equal(result.ok, false);
  assert.equal(result.error.code, "invalid_schedule");
  assert.deepEqual(store.listForThread("thread-1"), []);
  store.close();
});
