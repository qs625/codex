import test from "node:test";
import assert from "node:assert/strict";
import { buildScheduleAgendaPresentation } from "./scheduleAgendaPresentation";
import type { ScheduleAgendaGroup } from "./threadAnalysis";

function groups(starts: string[]): ScheduleAgendaGroup[] {
  return starts.map((startsAt, i) => ({
    dateKey: `original-group-${i}`, dateLabel: "Original label",
    items: [{ id: `occurrence-${i}`, subscriptionId: "subscription", startsAt,
      label: "same label", rule: "Original rule (not a timezone source)", timeLabel: "Original time" }],
  }));
}

test("agenda date display retains all original occurrence facts and order", () => {
  const source = groups(["2026-11-10T16:05:00Z", "2026-11-10T17:05:00Z"]);
  const before = JSON.stringify(source);
  const result = buildScheduleAgendaPresentation(source, { locale: "zh-CN", timeZone: "Asia/Shanghai" });
  assert.equal(result.timeZone, "Asia/Shanghai");
  assert.equal(result.yearLabel, "2026年");
  assert.match(result.items[0]!.shortDateTime, /11.*11.*00:05/);
  assert.doesNotMatch(result.items[0]!.shortDateTime, /2026/);
  assert.match(result.items[0]!.fullDateTime, /2026.*11.*11/);
  assert.match(result.items[0]!.fullDateTime, /Asia\/Shanghai/);
  assert.equal(result.items.length, 2);
  result.items.forEach(({ shortDateTime: _, fullDateTime: __, ...item }, i) => assert.deepEqual(item, source[i]!.items[0]));
  assert.equal(JSON.stringify(source), before);
});

test("cross-year local dates show the year in every event and one effective-zone header", () => {
  const result = buildScheduleAgendaPresentation(groups(["2027-01-01T04:30:00Z", "2027-01-01T05:30:00Z"]), {
    locale: "en-US", timeZone: "America/New_York",
  });
  assert.equal(result.yearLabel, "2026 / 2027");
  assert.match(result.items[0]!.shortDateTime, /12\/31\/2026/);
  assert.match(result.items[1]!.shortDateTime, /1\/1\/2027/);
  assert.match(result.items[0]!.shortDateTime, /23:30/);
  assert.match(result.items[1]!.shortDateTime, /00:30/);
  for (const item of result.items) assert.match(item.fullDateTime, /America\/New_York/);
});

test("DST repeated hours remain separate and the accessible zone identifies the offset transition", () => {
  const result = buildScheduleAgendaPresentation(groups(["2026-10-25T00:30:00Z", "2026-10-25T01:30:00Z"]), {
    locale: "en-US", timeZone: "Europe/Paris",
  });
  assert.equal(result.items.length, 2);
  for (const item of result.items) assert.match(item.shortDateTime, /02:30/);
  assert.match(result.items[0]!.fullDateTime, /Summer/);
  assert.match(result.items[1]!.fullDateTime, /Standard/);
  assert.notEqual(result.items[0]!.id, result.items[1]!.id);
});
