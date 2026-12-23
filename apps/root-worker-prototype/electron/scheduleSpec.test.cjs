"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");

const { compileSchedule, scheduleTriggerText } = require("./scheduleSpec.cjs");

test("once_after rejects non-positive delay", () => {
  assert.throws(
    () => compileSchedule({ kind: "once_after", delay_ms: 0 }, 1_000),
    /delay_ms must be greater than zero/,
  );
});

test("once_at rejects timestamps that are not in the future", () => {
  const now = Date.parse("2026-01-01T00:00:00Z");
  assert.throws(
    () =>
      compileSchedule(
        { kind: "once_at", run_at: "2025-01-01T00:00:00Z" },
        now,
      ),
    /run_at must be in the future/,
  );
});

test("once_at rejects malformed timestamps", () => {
  assert.throws(
    () => compileSchedule({ kind: "once_at", run_at: "not-a-date" }, 1_000),
    /run_at must be RFC 3339/,
  );
});

test("once_at requires a full RFC 3339 timestamp with time and offset", () => {
  const now = Date.parse("2026-01-01T00:00:00Z");
  for (const runAt of [
    "2099-01-01",
    "2099-01-01 00:00:00",
    "2099-01-01T00:00:00",
    "2026-02-30T00:00:00Z",
    "2099-13-01T00:00:00Z",
    "tomorrow",
  ]) {
    assert.throws(
      () => compileSchedule({ kind: "once_at", run_at: runAt }, now),
      /run_at must be RFC 3339/,
      runAt,
    );
  }
  for (const runAt of [
    "2099-01-01T00:00:00Z",
    "2099-01-01T00:00:00.250+08:00",
    "2099-01-01t00:00:00z",
  ]) {
    assert.doesNotThrow(
      () => compileSchedule({ kind: "once_at", run_at: runAt }, now),
      runAt,
    );
  }
});

test("every_interval rejects non-positive interval", () => {
  assert.throws(
    () => compileSchedule({ kind: "every_interval", interval_ms: 0 }, 1_000),
    /interval_ms must be greater than zero/,
  );
});

test("every_interval rejects intervals that overflow the Date range", () => {
  assert.throws(
    () => compileSchedule({ kind: "every_interval", interval_ms: 9e15 }, 1_000),
    /interval_ms is too large/,
  );
  assert.throws(
    () =>
      compileSchedule(
        { kind: "every_interval", interval_ms: 5_000 },
        8_640_000_000_000_000,
      ),
    /interval_ms is too large/,
  );
});

test("once_after rejects delays that push the fire time past the Date range", () => {
  assert.throws(
    () =>
      compileSchedule(
        { kind: "once_after", delay_ms: 8_640_000_000_000_000 },
        1_700_000_000_000,
      ),
    /delay_ms is too large/,
  );
  assert.throws(
    () =>
      compileSchedule(
        { kind: "once_after", delay_ms: 1_000 },
        8_640_000_000_000_000,
      ),
    /delay_ms is too large/,
  );
});

test("once_after accepts a delay that stays inside the Date range", () => {
  const compiled = compileSchedule(
    { kind: "once_after", delay_ms: 60_000 },
    1_700_000_000_000,
  );
  assert.equal(compiled.nextFireAt(), 1_700_000_060_000);
  assert.match(compiled.summary, /^once at 2023-11-1/);
});

test("every_week_at rejects an empty weekday list", () => {
  assert.throws(
    () =>
      compileSchedule(
        {
          kind: "every_week_at",
          weekdays: [],
          time: "09:30",
          timezone: "Asia/Shanghai",
        },
        1_000,
      ),
    /weekdays must not be empty/,
  );
});

test("every_day_at rejects an invalid timezone", () => {
  assert.throws(
    () =>
      compileSchedule(
        { kind: "every_day_at", time: "09:30", timezone: "Not/AZone" },
        1_000,
      ),
    /timezone must be a valid IANA timezone/,
  );
});

test("every_week_at computes the next future occurrence", () => {
  // Wednesday 2026-05-27T00:00:00Z; next Tue/Thu 09:30 Asia/Shanghai is Thu.
  const after = Date.parse("2026-05-27T00:00:00Z");
  const compiled = compileSchedule(
    {
      kind: "every_week_at",
      weekdays: ["tue", "thu"],
      time: "09:30",
      timezone: "Asia/Shanghai",
    },
    after,
  );
  assert.equal(new Date(compiled.nextFireAt(after)).toISOString(), "2026-05-28T01:30:00.000Z");
});

test("every_day_at advances to the next local wall-clock time", () => {
  const after = Date.parse("2026-05-27T00:00:00Z"); // 08:00 Asia/Shanghai
  const compiled = compileSchedule(
    { kind: "every_day_at", time: "09:30", timezone: "Asia/Shanghai" },
    after,
  );
  assert.equal(new Date(compiled.nextFireAt(after)).toISOString(), "2026-05-27T01:30:00.000Z");
});

test("trigger text matches the backend notification format", () => {
  assert.equal(
    scheduleTriggerText("daily", "Every day at 01:00", null),
    "[Schedule subscription (daily)] Trigger fired: Every day at 01:00",
  );
  assert.equal(
    scheduleTriggerText("daily", "Every day at 01:00", "Check the build"),
    "[Schedule subscription (daily)] Trigger fired: Every day at 01:00\n\nTask:\nCheck the build",
  );
});
