"use strict";

// Pure schedule compilation for the client-owned `schedule_subscribe` tool.
//
// This mirrors the semantics of the backend schedule implementation that was
// removed (validation rules, summaries, and next-fire math) so the model sees
// identical behavior now that scheduling lives in the desktop client. The only
// deliberate difference is implementation language: no IANA timezone crate, so
// wall-clock resolution uses `Intl` plus a two-pass UTC offset fixup.

const WEEKDAY_NAMES = {
  mon: "monday",
  tue: "tuesday",
  wed: "wednesday",
  thu: "thursday",
  fri: "friday",
  sat: "saturday",
  sun: "sunday",
};

const WEEKDAY_INDEX_FROM_MONDAY = {
  mon: 1,
  tue: 2,
  wed: 3,
  thu: 4,
  fri: 5,
  sat: 6,
  sun: 7,
};

const MAX_SAFE_DELAY_MS = 8_640_000_000_000_000; // 100_000_000 days in ms.
// `Date` (and therefore RFC 3339 serialization) cannot represent instants
// outside +/-8.64e15 ms from the epoch.
const MAX_DATE_MS = 8_640_000_000_000_000;

// RFC 3339 date-time: `2026-01-01T00:05:00Z`, optional fractional seconds and
// a numeric offset. `Date.parse` alone also accepts loose inputs like
// `2099-01-01` that the error message promises to reject.
const RFC3339_PATTERN =
  /^(\d{4})-(\d{2})-(\d{2})[Tt](\d{2}):(\d{2}):(\d{2})(\.\d+)?([Zz]|[+-]\d{2}:\d{2})$/;

function parseRfc3339(value) {
  const match = RFC3339_PATTERN.exec(value);
  if (!match) {
    return null;
  }
  const parsed = Date.parse(value);
  if (Number.isNaN(parsed)) {
    return null;
  }
  // Reject out-of-range calendar fields that Date.parse would silently roll
  // over (e.g. 2026-02-30) by comparing the parsed wall-clock fields back.
  const [, year, month, day, hour, minute, second, , offset] = match;
  const offsetMinutes = offset === "Z" || offset === "z"
    ? 0
    : (offset[0] === "-" ? -1 : 1) *
      (Number(offset.slice(1, 3)) * 60 + Number(offset.slice(4, 6)));
  const check = new Date(Date.UTC(
    Number(year), Number(month) - 1, Number(day),
    Number(hour), Number(minute), Number(second),
  ));
  if (
    check.getUTCFullYear() !== Number(year) ||
    check.getUTCMonth() !== Number(month) - 1 ||
    check.getUTCDate() !== Number(day) ||
    check.getUTCHours() !== Number(hour) ||
    check.getUTCMinutes() !== Number(minute) ||
    check.getUTCSeconds() !== Number(second) ||
    Math.abs(check.getTime() - (parsed + offsetMinutes * 60_000)) > 1000
  ) {
    return null;
  }
  return parsed;
}

function compileError(message) {
  return new Error(message);
}

function isPlainObject(value) {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function parseTime(value) {
  if (typeof value !== "string") {
    throw compileError("time must be HH:MM or HH:MM:SS");
  }
  const match = /^(\d{1,2}):(\d{2})(?::(\d{2}))?$/.exec(value.trim());
  if (!match) {
    throw compileError("time must be HH:MM or HH:MM:SS");
  }
  const hour = Number(match[1]);
  const minute = Number(match[2]);
  const second = match[3] === undefined ? 0 : Number(match[3]);
  if (hour > 23 || minute > 59 || second > 59) {
    throw compileError("time must be HH:MM or HH:MM:SS");
  }
  return { hour, minute, second };
}

function parseTimezone(value) {
  if (typeof value !== "string" || !value.trim()) {
    throw compileError(`timezone must be a valid IANA timezone: ${value}`);
  }
  const timezone = value.trim();
  try {
    // Throws RangeError for an unknown zone.
    new Intl.DateTimeFormat("en-US", { timeZone: timezone });
  } catch {
    throw compileError(`timezone must be a valid IANA timezone: ${timezone}`);
  }
  return timezone;
}

function formatTime({ hour, minute, second }) {
  const pad = (value) => String(value).padStart(2, "0");
  return `${pad(hour)}:${pad(minute)}:${pad(second)}`;
}

// RFC 3339 in the backend's `to_rfc3339()` shape: `...T00:05:00+00:00` (no
// fractional seconds when they are zero), so model-visible summaries match.
function toRfc3339(ms) {
  if (!Number.isFinite(ms) || Math.abs(ms) > MAX_DATE_MS) {
    throw compileError("time is out of range");
  }
  const iso = new Date(ms).toISOString();
  // `2026-01-01T00:05:00.000Z` -> `2026-01-01T00:05:00+00:00`
  return iso.replace(/\.000Z$/, "+00:00").replace(/Z$/, "+00:00");
}

// Local wall-clock parts for an instant in a timezone.
function localParts(ms, timezone) {
  const formatter = new Intl.DateTimeFormat("en-US", {
    timeZone: timezone,
    hourCycle: "h23",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
  const parts = formatter.formatToParts(new Date(ms));
  const out = {};
  for (const part of parts) {
    if (part.type !== "literal") {
      out[part.type] = part.value;
    }
  }
  return {
    year: Number(out.year),
    month: Number(out.month),
    day: Number(out.day),
    hour: Number(out.hour),
    minute: Number(out.minute),
    second: Number(out.second),
  };
}

function timezoneOffsetMs(ms, timezone) {
  const p = localParts(ms, timezone);
  const asUtc = Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute, p.second);
  return asUtc - ms;
}

// Resolve a local wall-clock date/time in `timezone` to a UTC instant. Two
// passes handle the offset shifting across a DST boundary.
//
// Note: for a local time skipped by a DST spring-forward (e.g. 02:30 when the
// clock jumps 02:00 -> 03:00), this resolves to the instant just after the gap
// rather than skipping that day. The backend (chrono `LocalResult::None`)
// skipped it. This only affects the rare day of a spring-forward transition and
// is documented here rather than reproducing chrono's exact gap handling.
function resolveLocalToUtc(timezone, year, month, day, hour, minute, second) {
  const guess = Date.UTC(year, month - 1, day, hour, minute, second);
  const firstOffset = timezoneOffsetMs(guess, timezone);
  let utc = guess - firstOffset;
  const secondOffset = timezoneOffsetMs(utc, timezone);
  if (secondOffset !== firstOffset) {
    utc = guess - secondOffset;
  }
  return utc;
}

function addDays(year, month, day, offset) {
  const shifted = new Date(Date.UTC(year, month - 1, day + offset));
  return {
    year: shifted.getUTCFullYear(),
    month: shifted.getUTCMonth() + 1,
    day: shifted.getUTCDate(),
  };
}

// Monday-based weekday (1=Mon..7=Sun) for a local calendar date.
function mondayWeekday(year, month, day) {
  const sundayBased = new Date(Date.UTC(year, month - 1, day)).getUTCDay();
  return sundayBased === 0 ? 7 : sundayBased;
}

function nextDailyFire(afterMs, time, timezone) {
  const next = nextMatchingFire(afterMs, time, timezone, 366, () => true);
  if (next === null) {
    throw compileError("failed to find the next daily schedule occurrence");
  }
  return next;
}

function nextWeeklyFire(afterMs, weekdays, time, timezone) {
  const wanted = new Set(weekdays.map((weekday) => WEEKDAY_INDEX_FROM_MONDAY[weekday]));
  const next = nextMatchingFire(afterMs, time, timezone, 14, (date) =>
    wanted.has(mondayWeekday(date.year, date.month, date.day)),
  );
  if (next === null) {
    throw compileError("failed to find the next weekly schedule occurrence");
  }
  return next;
}

function nextMatchingFire(afterMs, time, timezone, maxOffsetDays, matchesDate) {
  const local = localParts(afterMs, timezone);
  for (let offset = 0; offset <= maxOffsetDays; offset += 1) {
    const date = addDays(local.year, local.month, local.day, offset);
    if (!matchesDate(date)) {
      continue;
    }
    const candidate = resolveLocalToUtc(
      timezone,
      date.year,
      date.month,
      date.day,
      time.hour,
      time.minute,
      time.second,
    );
    if (candidate > afterMs) {
      return candidate;
    }
  }
  return null;
}

// Compile a structured schedule spec into a normalized rule with next-fire math.
// Throws an Error with the same message text the backend used. `nowMs` is
// injectable so tests and the scheduler share one clock.
function compileSchedule(spec, nowMs = Date.now()) {
  if (!isPlainObject(spec)) {
    throw compileError("schedule must be an object");
  }
  switch (spec.kind) {
    case "once_after": {
      const delayMs = spec.delay_ms;
      if (!Number.isSafeInteger(delayMs) || delayMs <= 0) {
        throw compileError("delay_ms must be greater than zero");
      }
      if (delayMs > MAX_SAFE_DELAY_MS) {
        throw compileError("delay_ms is too large");
      }
      if (nowMs + delayMs > MAX_DATE_MS) {
        throw compileError("delay_ms is too large");
      }
      return {
        kind: "once_after",
        oneShot: true,
        runAtMs: nowMs + delayMs,
        summary: `once at ${toRfc3339(nowMs + delayMs)}`,
        nextFireAt() {
          return nowMs + delayMs;
        },
      };
    }
    case "once_at": {
      const raw = spec.run_at;
      if (typeof raw !== "string") {
        throw compileError("run_at must be RFC 3339");
      }
      const parsed = parseRfc3339(raw.trim());
      if (parsed === null) {
        throw compileError("run_at must be RFC 3339");
      }
      if (parsed <= nowMs) {
        throw compileError("run_at must be in the future");
      }
      const runAtMs = parsed;
      return {
        kind: "once_at",
        oneShot: true,
        runAtMs,
        summary: `once at ${toRfc3339(runAtMs)}`,
        nextFireAt() {
          return runAtMs;
        },
      };
    }
    case "every_interval": {
      const intervalMs = spec.interval_ms;
      if (!Number.isSafeInteger(intervalMs) || intervalMs <= 0) {
        throw compileError("interval_ms must be greater than zero");
      }
      if (intervalMs > MAX_SAFE_DELAY_MS || nowMs + intervalMs > MAX_DATE_MS) {
        throw compileError("interval_ms is too large");
      }
      return {
        kind: "every_interval",
        oneShot: false,
        intervalMs,
        summary: `every ${intervalMs} ms`,
        nextFireAt(afterMs) {
          return afterMs + intervalMs;
        },
      };
    }
    case "every_day_at": {
      const time = parseTime(spec.time);
      const timezone = parseTimezone(spec.timezone);
      return {
        kind: "every_day_at",
        oneShot: false,
        time,
        timezone,
        summary: `every day at ${formatTime(time)} ${timezone}`,
        nextFireAt(afterMs) {
          return nextDailyFire(afterMs, time, timezone);
        },
      };
    }
    case "every_week_at": {
      const weekdays = spec.weekdays;
      if (!Array.isArray(weekdays) || weekdays.length === 0) {
        throw compileError("weekdays must not be empty");
      }
      for (const weekday of weekdays) {
        if (!Object.hasOwn(WEEKDAY_NAMES, weekday)) {
          throw compileError(`weekdays must be valid weekday names: ${weekday}`);
        }
      }
      const time = parseTime(spec.time);
      const timezone = parseTimezone(spec.timezone);
      const weekdayList = weekdays.map((weekday) => WEEKDAY_NAMES[weekday]).join(", ");
      return {
        kind: "every_week_at",
        oneShot: false,
        weekdays: [...weekdays],
        time,
        timezone,
        summary: `every week on ${weekdayList} at ${formatTime(time)} ${timezone}`,
        nextFireAt(afterMs) {
          return nextWeeklyFire(afterMs, weekdays, time, timezone);
        },
      };
    }
    default:
      throw compileError(`unknown schedule kind: ${spec.kind}`);
  }
}

const MAX_SCHEDULE_MESSAGE_CHARS = 4000;

function boundedScheduleMessage(message) {
  const trimmed = String(message).trim();
  const chars = [...trimmed];
  if (chars.length <= MAX_SCHEDULE_MESSAGE_CHARS) {
    return trimmed;
  }
  return `${chars.slice(0, MAX_SCHEDULE_MESSAGE_CHARS).join("")}\n... truncated ...`;
}

function normalizeScheduleMessage(message) {
  if (typeof message !== "string") {
    return null;
  }
  const bounded = boundedScheduleMessage(message);
  return bounded.length > 0 ? bounded : null;
}

function scheduleTriggerText(label, summary, message) {
  const labelPart = label ? ` (${label})` : "";
  const base = `[Schedule subscription${labelPart}] Trigger fired: ${summary}`;
  if (!message) {
    return base;
  }
  return `${base}\n\nTask:\n${message}`;
}

// Re-derive the next fire instant for a stored row from its persisted spec.
// Used by the store's tick/recovery paths so the store never imports compile
// logic directly. `entry` carries `spec` (the original spec) and is compiled
// fresh; a bad spec throws so the store can drop the row.
function recomputeNextFire(entry, afterMs) {
  const compiled = compileSchedule(entry.spec, afterMs);
  return compiled.nextFireAt(afterMs);
}

module.exports = {
  compileSchedule,
  recomputeNextFire,
  normalizeScheduleMessage,
  scheduleTriggerText,
};
