import type { ScheduleAgendaGroup } from "./threadAnalysis";

/** Presentation only: occurrence identity, order and counts stay with the builder. */
export function buildScheduleAgendaPresentation(
  groups: ScheduleAgendaGroup[],
  options: { locale?: string; timeZone?: string } = {},
) {
  const resolved = new Intl.DateTimeFormat(options.locale, {
    timeZone: options.timeZone,
  }).resolvedOptions();
  const { locale, timeZone } = resolved;
  const items = groups.flatMap((group) => group.items);
  const year = new Intl.DateTimeFormat(locale, { year: "numeric", timeZone });
  const years = [...new Set(items.map((item) => year.format(new Date(item.startsAt))))];
  const short = new Intl.DateTimeFormat(locale, {
    timeZone, year: years.length > 1 ? "numeric" : undefined,
    month: "numeric", day: "numeric", weekday: "short",
    hour: "2-digit", minute: "2-digit", hourCycle: "h23",
  });
  const full = new Intl.DateTimeFormat(locale, {
    timeZone, year: "numeric", month: "long", day: "numeric", weekday: "long",
    hour: "2-digit", minute: "2-digit", hourCycle: "h23", timeZoneName: "long",
  });
  return {
    locale, timeZone, yearLabel: years.join(" / "),
    items: items.map((item) => ({
      ...item,
      shortDateTime: short.format(new Date(item.startsAt)),
      fullDateTime: `${full.format(new Date(item.startsAt))} (${timeZone})`,
    })),
  };
}
