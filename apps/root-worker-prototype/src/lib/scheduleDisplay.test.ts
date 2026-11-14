import test from "node:test";
import assert from "node:assert/strict";

import {
  buildScheduleOccurrences,
  formatScheduleArgument,
  formatScheduleRule,
  normalizeDate,
} from "./scheduleDisplay";

test("normalizeDate preserves Date identity and normalizes explicit clock inputs", () => {
  const date = new Date("2026-01-01T00:00:00.000Z");
  assert.equal(normalizeDate(date), date);
  assert.equal(normalizeDate(new Date(Number.NaN)), null);
  assert.deepEqual(normalizeDate("2026-01-01T00:00:00.000Z"), date);
  assert.deepEqual(normalizeDate(date.getTime()), date);
  assert.equal(normalizeDate(undefined), null);
});

test("formatScheduleArgument preserves raw strings and object fallbacks", () => {
  assert.equal(formatScheduleArgument(" every 5m "), "every 5m");
  assert.equal(formatScheduleArgument(null), null);
  assert.equal(
    formatScheduleArgument({ label: "custom" }),
    '{"label":"custom"}',
  );
  assert.equal(
    formatScheduleArgument({ kind: "unknown_kind" }),
    "unknown_kind",
  );
});

test("formatScheduleArgument and formatScheduleRule project schedule variants", () => {
  assert.equal(
    formatScheduleArgument({ kind: "every_interval", interval_ms: 90_000 }),
    "every_interval 90s",
  );
  assert.equal(
    formatScheduleRule({ kind: "every_interval", interval_ms: 86_400_000 }),
    "Every 1 day",
  );
  assert.equal(
    formatScheduleArgument({ kind: "once_after", delay_ms: 3_600_000 }),
    "once_after 1h",
  );
  assert.equal(
    formatScheduleRule({ kind: "once_after", delay_ms: 1_500 }),
    "Once after 1500 milliseconds",
  );
  assert.equal(
    formatScheduleArgument({
      kind: "every_week_at",
      weekdays: ["mon", "wednesday"],
      time: "09:30",
      timezone: "UTC",
    }),
    "every_week_at mon,wednesday 09:30 UTC",
  );
  assert.equal(
    formatScheduleRule({
      kind: "every_day_at",
      time: "17:45",
      timezone: "Asia/Shanghai",
    }),
    "Daily 17:45 Asia/Shanghai",
  );
  assert.equal(
    formatScheduleArgument({
      kind: "once_at",
      run_at: "2026-01-01T00:00:00.000Z",
    }),
    "once_at 2026-01-01T00:00:00.000Z",
  );
  assert.equal(formatScheduleRule({ kind: "once_at" }), "Once");
});

test("buildScheduleOccurrences advances interval schedules from stale next fire times", () => {
  const occurrences = buildScheduleOccurrences(
    { kind: "every_interval", interval_ms: 60_000 },
    {
      now: "2026-01-01T00:05:30.000Z",
      nextFireAt: "2026-01-01T00:03:00.000Z",
      limit: 3,
      horizonDays: 1,
    },
  );

  assert.deepEqual(occurrences, [
    { startsAt: "2026-01-01T00:06:00.000Z" },
    { startsAt: "2026-01-01T00:07:00.000Z" },
    { startsAt: "2026-01-01T00:08:00.000Z" },
  ]);
});

test("buildScheduleOccurrences prefers nextFireAt for once_after schedules", () => {
  const occurrences = buildScheduleOccurrences(
    { kind: "once_after", delay_ms: 3_600_000 },
    {
      now: "2026-01-01T00:00:00.000Z",
      nextFireAt: "2026-01-01T00:10:00.000Z",
      horizonDays: 1,
    },
  );

  assert.deepEqual(occurrences, [{ startsAt: "2026-01-01T00:10:00.000Z" }]);
});

test("buildScheduleOccurrences filters one-shot dates outside the active window", () => {
  assert.deepEqual(
    buildScheduleOccurrences(
      { kind: "once_at", run_at: "2026-01-01T00:00:00.000Z" },
      { now: "2026-01-01T00:00:00.000Z", horizonDays: 1 },
    ),
    [],
  );
  assert.deepEqual(
    buildScheduleOccurrences(
      { kind: "once_at", run_at: "2026-01-03T00:00:01.000Z" },
      { now: "2026-01-01T00:00:00.000Z", horizonDays: 2 },
    ),
    [],
  );
});

test("buildScheduleOccurrences projects daily schedules in the requested timezone", () => {
  const occurrences = buildScheduleOccurrences(
    { kind: "every_day_at", time: "09:30", timezone: "UTC" },
    {
      now: "2026-01-01T09:29:00.000Z",
      limit: 2,
      horizonDays: 2,
    },
  );

  assert.deepEqual(occurrences, [
    { startsAt: "2026-01-01T09:30:00.000Z" },
    { startsAt: "2026-01-02T09:30:00.000Z" },
  ]);
});

test("buildScheduleOccurrences projects weekly schedules with aliases and limit", () => {
  const occurrences = buildScheduleOccurrences(
    {
      kind: "every_week_at",
      weekdays: ["tue", "friday"],
      time: "12:00",
      timezone: "UTC",
    },
    {
      now: "2026-01-05T00:00:00.000Z",
      limit: 2,
      horizonDays: 7,
    },
  );

  assert.deepEqual(occurrences, [
    { startsAt: "2026-01-06T12:00:00.000Z" },
    { startsAt: "2026-01-09T12:00:00.000Z" },
  ]);
});

test("buildScheduleOccurrences rejects invalid schedules without falling back", () => {
  assert.deepEqual(buildScheduleOccurrences("every day"), []);
  assert.deepEqual(
    buildScheduleOccurrences(
      { kind: "every_interval", interval_ms: 0 },
      { now: "2026-01-01T00:00:00.000Z" },
    ),
    [],
  );
  assert.deepEqual(
    buildScheduleOccurrences(
      { kind: "every_day_at", time: "25:00", timezone: "UTC" },
      { now: "2026-01-01T00:00:00.000Z" },
    ),
    [],
  );
});

test("daily NY projection retains the existing gap and fold choices", () => {
  const schedule = { kind: "every_day_at", time: "02:30", timezone: "America/New_York" };
  assert.deepEqual(buildScheduleOccurrences(schedule, { now: "2026-03-07T00:00:00Z", horizonDays: 3 }), [
    { startsAt: "2026-03-07T07:30:00.000Z" },
    { startsAt: "2026-03-08T06:30:00.000Z" },
    { startsAt: "2026-03-09T06:30:00.000Z" },
  ]);
  assert.deepEqual(buildScheduleOccurrences({ ...schedule, time: "01:30" }, { now: "2026-10-31T00:00:00Z", horizonDays: 3 }), [
    { startsAt: "2026-10-31T05:30:00.000Z" },
    { startsAt: "2026-11-01T05:30:00.000Z" },
    { startsAt: "2026-11-02T06:30:00.000Z" },
  ]);
});

test("invalid zones retain local-parts fallback and later builds observe the current local zone", () => {
  const previous = process.env.TZ;
  try {
    const outputs = [];
    for (const zone of ["UTC", "Asia/Shanghai"]) {
      process.env.TZ = zone;
      const options = { now: "2026-03-06T12:00:00Z", horizonDays: 1 };
      outputs.push(buildScheduleOccurrences({ kind: "every_day_at", time: "09:30", timezone: "Invalid/Zone" }, options));
      assert.deepEqual(
        buildScheduleOccurrences({ kind: "every_day_at", time: "09:30" }, options),
        buildScheduleOccurrences({ kind: "every_day_at", time: "09:30", timezone: zone }, options),
      );
    }
    assert.notDeepEqual(outputs[0], outputs[1]);
  } finally {
    if (previous === undefined) delete process.env.TZ; else process.env.TZ = previous;
  }
});

test("transient Intl construction and format failures fall back without preventing later reads", () => {
  const previous = process.env.TZ;
  const Native = Intl.DateTimeFormat;
  const nativeParts = Native.prototype.formatToParts;
  try {
    process.env.TZ = "UTC";
    const schedule = { kind: "every_day_at", time: "09:30", timezone: "UTC" };
    const options = { now: "2026-03-06T12:00:00Z", horizonDays: 1 };
    const expected = buildScheduleOccurrences(schedule, options);
    let failedConstruction = false;
    let recoveredConstruction = false;
    Intl.DateTimeFormat = new Proxy(Native, {
      construct(target, args) {
        if (!failedConstruction) { failedConstruction = true; throw new RangeError("transient fixture"); }
        recoveredConstruction = true;
        return Reflect.construct(target, args, target);
      },
    });
    assert.deepEqual(buildScheduleOccurrences(schedule, options), expected);
    assert.equal(recoveredConstruction, true);
    Intl.DateTimeFormat = Native;
    let failedFormat = false;
    let recoveredFormat = false;
    Native.prototype.formatToParts = function (date) {
      if (!failedFormat) { failedFormat = true; throw new RangeError("transient fixture"); }
      recoveredFormat = true;
      return nativeParts.call(this, date);
    };
    assert.deepEqual(buildScheduleOccurrences(schedule, options), expected);
    assert.equal(recoveredFormat, true);
  } finally {
    Intl.DateTimeFormat = Native;
    Native.prototype.formatToParts = nativeParts;
    if (previous === undefined) delete process.env.TZ; else process.env.TZ = previous;
  }
});
