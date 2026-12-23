"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");

const { ScheduleStore } = require("./scheduleStore.cjs");
const { executeScheduleTool } = require("./scheduleTool.cjs");

function makeStore() {
  let counter = 0;
  const clock = 1_000;
  return new ScheduleStore({
    filePath: ":memory:",
    now: () => clock,
    generateId: () => `sub-${++counter}`,
    deliver: () => true,
  });
}

test("schedule_subscribe persists and returns id + summary", () => {
  const store = makeStore();
  const result = executeScheduleTool(
    "schedule_subscribe",
    { schedule: { kind: "every_interval", interval_ms: 5_000 }, label: "tick" },
    { store, threadId: "thread-1" },
  );
  assert.equal(result.isError, false);
  assert.equal(result.structuredContent.ok, true);
  assert.equal(result.structuredContent.subscription_id, "sub-1");
  assert.match(result.structuredContent.schedule_summary, /every 5000 ms/);
  assert.equal(store.listForThread("thread-1").length, 1);
  store.close();
});

test("schedule_subscribe surfaces validation errors as typed tool errors", () => {
  const store = makeStore();
  const result = executeScheduleTool(
    "schedule_subscribe",
    { schedule: { kind: "every_interval", interval_ms: 0 } },
    { store, threadId: "thread-1" },
  );
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "invalid_schedule");
  assert.match(result.structuredContent.error.message, /interval_ms must be greater than zero/);
  store.close();
});

test("schedule_unsubscribe only removes the owning thread's schedule", () => {
  const store = makeStore();
  executeScheduleTool(
    "schedule_subscribe",
    { schedule: { kind: "every_interval", interval_ms: 5_000 } },
    { store, threadId: "thread-1" },
  );
  const wrong = executeScheduleTool(
    "schedule_unsubscribe",
    { subscription_id: "sub-1" },
    { store, threadId: "thread-2" },
  );
  assert.equal(wrong.structuredContent.unsubscribed, false);
  const right = executeScheduleTool(
    "schedule_unsubscribe",
    { subscription_id: "sub-1" },
    { store, threadId: "thread-1" },
  );
  assert.equal(right.structuredContent.unsubscribed, true);
  store.close();
});

test("schedule_list reports the thread's active schedules", () => {
  const store = makeStore();
  executeScheduleTool(
    "schedule_subscribe",
    { schedule: { kind: "every_interval", interval_ms: 5_000 }, label: "tick" },
    { store, threadId: "thread-1" },
  );
  const listed = executeScheduleTool("schedule_list", {}, { store, threadId: "thread-1" });
  assert.equal(listed.structuredContent.schedules.length, 1);
  assert.equal(listed.structuredContent.schedules[0].label, "tick");
  assert.match(listed.structuredContent.schedules[0].schedule_summary, /every 5000 ms/);
  store.close();
});

test("schedule tools reject a missing thread identity", () => {
  const store = makeStore();
  const result = executeScheduleTool(
    "schedule_subscribe",
    { schedule: { kind: "every_interval", interval_ms: 5_000 } },
    { store, threadId: null },
  );
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "thread_required");
  store.close();
});
