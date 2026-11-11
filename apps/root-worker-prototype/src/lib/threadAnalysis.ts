import {
  buildContextUsageAnalysis,
  type ContextUsageAnalysis,
} from "./contextUsage";
import type { Thread, ThreadItem, Turn } from "../types";
import { analysisText } from "../i18n/catalogs/analysis";
import { localeStore } from "../i18n";
import {
  isRunningCommandExecutionStatus,
  selectActiveCommandItems,
} from "./activeCommands";
import {
  buildScheduleOccurrences,
  formatScheduleArgument,
  formatScheduleRule,
} from "./scheduleDisplay";

type MonitorKind = "command" | "schedule";

export type MonitorSummary = {
  id: string;
  subscriptionId: string | null;
  kind: MonitorKind;
  label: string;
  detail: string;
  status: string;
  statusLabel?: string;
  eventCount: number;
  latestEvent: string | null;
};

type InternalMonitorSummary = MonitorSummary & {
  schedule?: unknown;
  scheduleRule?: string | null;
  nextFireAt?: string | null;
};

type MonitorSection = {
  kind: MonitorKind;
  title: string;
  emptyLabel: string;
  monitors: MonitorSummary[];
};

export type ChangedFileSummary = {
  path: string;
  displayPath: string;
  kind: string;
};

export type ThreadAnalysis = {
  runtime: {
    lifetimeLabel: string;
    compactionCount: number;
  };
  contextUsage: ContextUsageAnalysis;
  monitors: {
    totalCount: number;
    sections: MonitorSection[];
    scheduleAgenda: ScheduleAgendaGroup[];
  };
  changedFiles: ChangedFileSummary[];
};

export type ScheduleAgendaGroup = {
  dateKey: string;
  dateLabel: string;
  items: ScheduleAgendaItem[];
};

type ScheduleAgendaItem = {
  id: string;
  subscriptionId: string | null;
  label: string;
  rule: string;
  startsAt: string;
  timeLabel: string;
};

type ThreadAnalysisOptions = {
  now?: Date | string | number;
  agendaLimit?: number;
  agendaHorizonDays?: number;
  agendaTimeZone?: string;
};

type MonitorEvent = {
  displayText: string;
  matchText: string;
};

const MONITOR_TOOLS = {
  schedule_subscribe: "schedule",
} as const satisfies Record<string, MonitorKind>;

const UNSUBSCRIBE_TOOLS = {
  schedule_unsubscribe: "schedule",
} as const satisfies Record<string, MonitorKind>;

const MONITOR_SECTIONS: Array<{
  kind: MonitorKind;
  title: string;
  emptyLabel: string;
}> = [
  {
    kind: "command",
    title: "Live Commands",
    emptyLabel: "No live commands.",
  },
  {
    kind: "schedule",
    title: "Schedules",
    emptyLabel: "No scheduled listeners.",
  },
];

export function buildThreadAnalysis(
  thread: Thread | null,
  totalSkillMetadataCount: number,
  modelContextWindowOverride?: number | null,
  options: ThreadAnalysisOptions = {},
): ThreadAnalysis {
  const contextUsage = buildContextUsageAnalysis(
    thread,
    totalSkillMetadataCount,
    modelContextWindowOverride,
  );
  const monitors = buildMonitorSections(thread, options);

  return {
    runtime: buildRuntimeSummary(thread, options),
    contextUsage,
    monitors,
    changedFiles: buildChangedFiles(thread),
  };
}

function buildRuntimeSummary(
  thread: Thread | null,
  options: ThreadAnalysisOptions,
): ThreadAnalysis["runtime"] {
  return {
    lifetimeLabel: formatThreadLifetime(thread?.createdAt, options.now),
    compactionCount: countThreadCompactions(thread),
  };
}

function formatThreadLifetime(
  createdAt: number | null | undefined,
  nowValue: Date | string | number | undefined,
) {
  const seconds = calculateThreadLifetimeSeconds(createdAt, nowValue);
  if (seconds === null) {
    return analysisText()("unavailable");
  }
  if (seconds >= 86_400) {
    const days = Math.floor(seconds / 86_400);
    const hours = Math.floor((seconds % 86_400) / 3_600);
    return hours > 0 ? `${days}d ${hours}h` : `${days}d`;
  }
  if (seconds >= 3_600) {
    const hours = Math.floor(seconds / 3_600);
    const minutes = Math.floor((seconds % 3_600) / 60);
    return minutes > 0 ? `${hours}h ${minutes}m` : `${hours}h`;
  }
  if (seconds >= 60) {
    return `${Math.floor(seconds / 60)}m`;
  }
  return `${Math.max(0, Math.floor(seconds))}s`;
}

function calculateThreadLifetimeSeconds(
  createdAt: number | null | undefined,
  nowValue: Date | string | number | undefined,
) {
  if (typeof createdAt !== "number" || !Number.isFinite(createdAt)) {
    return null;
  }
  const nowMs = coerceTimeMs(nowValue ?? Date.now());
  if (nowMs === null) {
    return null;
  }
  const elapsedSeconds = Math.floor(nowMs / 1000 - createdAt);
  if (!Number.isFinite(elapsedSeconds)) {
    return null;
  }
  return Math.max(0, elapsedSeconds);
}

function coerceTimeMs(value: Date | string | number) {
  const timeMs =
    value instanceof Date
      ? value.getTime()
      : typeof value === "number"
        ? value
        : new Date(value).getTime();
  return Number.isFinite(timeMs) ? timeMs : null;
}

function countThreadCompactions(thread: Thread | null) {
  const durableCount = thread?.stats?.compactionCount;
  if (
    typeof durableCount === "number" &&
    Number.isFinite(durableCount) &&
    durableCount >= 0
  ) {
    return Math.floor(durableCount);
  }
  return (
    thread?.turns.reduce(
      (count, turn) =>
        count +
        turn.items.filter((item) => item.type === "contextCompaction").length,
      0,
    ) ?? 0
  );
}

function buildMonitorSections(
  thread: Thread | null,
  options: ThreadAnalysisOptions,
): ThreadAnalysis["monitors"] {
  const inventory = MonitorInventory.fromThread(thread);
  const activeMonitors = inventory.activeMonitors();
  const publicMonitors = activeMonitors.map(toPublicMonitorSummary);
  const sections = MONITOR_SECTIONS.map((section) => ({
    ...section,
    title: analysisText()(section.kind === "command" ? "commands" : "schedules"),
    emptyLabel: analysisText()(section.kind === "command" ? "noCommands" : "noSchedules"),
    monitors: publicMonitors.filter((monitor) => monitor.kind === section.kind),
  }));

  return {
    totalCount: activeMonitors.length,
    sections,
    scheduleAgenda: buildScheduleAgenda(activeMonitors, options),
  };
}

function buildChangedFiles(thread: Thread | null): ChangedFileSummary[] {
  if (!thread) {
    return [];
  }

  const changedFilesByPath = new Map<
    string,
    ChangedFileSummary & { lastSeenOrder: number }
  >();
  let changeOrder = 0;

  for (const turn of getAnalysisTurns(thread)) {
    for (const item of turn.items) {
      if (item.type !== "fileChange" || item.status !== "completed") {
        continue;
      }

      for (const change of item.changes) {
        const filePath = stringOrNull(change.path);
        if (!filePath) {
          continue;
        }

        changeOrder += 1;
        changedFilesByPath.set(filePath, {
          path: filePath,
          displayPath: displayThreadFilePath(thread.cwd, filePath),
          kind: stringOrNull(change.kind) ?? "modified",
          lastSeenOrder: changeOrder,
        });
      }
    }
  }

  return [...changedFilesByPath.values()]
    .sort(
      (left, right) =>
        right.lastSeenOrder - left.lastSeenOrder ||
        left.displayPath.localeCompare(right.displayPath),
    )
    .map(({ lastSeenOrder: _lastSeenOrder, ...file }) => file);
}

class MonitorInventory {
  private readonly monitors: InternalMonitorSummary[] = [];
  private readonly eventsByTool = new Map<string, MonitorEvent[]>();

  private constructor(private readonly allowLiveCommandMonitors: boolean) {}

  static fromThread(thread: Thread | null) {
    const inventory = new MonitorInventory(
      threadAllowsLiveCommandMonitors(thread),
    );
    if (!thread) {
      return inventory;
    }

    for (const item of thread.activeSubscriptionItems ?? []) {
      inventory.applyItem(item, {
        allowCommandExecutionMonitors: false,
      });
    }
    for (const turn of getAnalysisTurns(thread)) {
      for (const item of turn.items) {
        inventory.applyItem(item, {
          allowCommandExecutionMonitors: false,
        });
      }
    }
    for (const item of selectActiveCommandItems(thread)) {
      inventory.applyItem(item, {
        allowCommandExecutionMonitors: true,
      });
    }
    return inventory;
  }

  activeMonitors() {
    return this.monitors.map((monitor) => this.withObservedEvents(monitor));
  }

  private applyItem(
    item: ThreadItem,
    options: { allowCommandExecutionMonitors: boolean },
  ) {
    if (isMonitorToolCall(item)) {
      const monitor = buildMonitorSummary(item);
      if (monitor) {
        this.upsertMonitor(monitor);
      }
      return;
    }

    if (isUnsubscribeToolCall(item)) {
      this.removeUnsubscribedMonitor(item);
      return;
    }

    if (item.type === "eventDrivenTool" && isMonitorTool(item.tool)) {
      const events = this.eventsByTool.get(item.tool) ?? [];
      events.push(buildMonitorEvent(item));
      this.eventsByTool.set(item.tool, events);
      return;
    }

    if (item.type === "commandExecution") {
      this.applyCommandItem(item, options.allowCommandExecutionMonitors);
    }
  }

  private applyCommandItem(
    item: Extract<ThreadItem, { type: "commandExecution" }>,
    allowCommandExecutionMonitors: boolean,
  ) {
    if (!allowCommandExecutionMonitors) {
      return;
    }
    if (!isRunningCommandExecutionStatus(item.status)) {
      this.removeCommandMonitor(item.id);
      return;
    }
    const commandMonitor = buildCommandMonitorSummary(
      item,
      this.allowLiveCommandMonitors,
    );
    if (commandMonitor) {
      this.upsertMonitor(commandMonitor);
    }
  }

  private withObservedEvents(
    monitor: InternalMonitorSummary,
  ): InternalMonitorSummary {
    const observedEvents = this.observedEventsFor(monitor);
    if (observedEvents.length === 0) {
      return monitor;
    }
    return {
      ...monitor,
      eventCount: observedEvents.length,
      latestEvent: observedEvents.at(-1)?.displayText ?? null,
    };
  }

  private observedEventsFor(monitor: MonitorSummary) {
    const tool = toolFromMonitorKind(monitor.kind);
    const events = tool ? (this.eventsByTool.get(tool) ?? []) : [];
    const matchingEvents = events.filter((event) =>
      monitorMatchesEvent(monitor, event.matchText),
    );
    if (matchingEvents.length > 0) {
      return matchingEvents;
    }
    return this.monitorCountForKind(monitor.kind) === 1 ? events : [];
  }

  private monitorCountForKind(kind: MonitorKind) {
    return this.monitors.filter((candidate) => candidate.kind === kind).length;
  }

  private removeCommandMonitor(commandId: string) {
    for (let index = this.monitors.length - 1; index >= 0; index -= 1) {
      const monitor = this.monitors[index];
      if (monitor?.kind === "command" && monitor.id === commandId) {
        this.monitors.splice(index, 1);
      }
    }
  }

  private removeUnsubscribedMonitor(
    item: Extract<
      ThreadItem,
      { type: "eventDrivenToolCall" | "builtinToolCall" }
    >,
  ) {
    if (
      item.status !== "completed" ||
      objectRecord(item.output).unsubscribed !== true
    ) {
      return;
    }
    const args = objectRecord(item.arguments);
    const subscriptionId = stringOrNull(args.subscription_id);
    if (!subscriptionId) {
      return;
    }

    const monitorIndex = this.monitors.findIndex(
      (monitor) =>
        monitor.kind === "schedule" &&
        monitor.subscriptionId === subscriptionId,
    );
    if (monitorIndex !== -1) {
      this.monitors.splice(monitorIndex, 1);
    }
  }

  private upsertMonitor(monitor: InternalMonitorSummary) {
    const existingIndex = this.monitors.findIndex(
      (existing) =>
        existing.kind === monitor.kind &&
        existing.subscriptionId === monitor.subscriptionId,
    );
    if (existingIndex === -1) {
      this.monitors.push(monitor);
      return;
    }
    this.monitors[existingIndex] = monitor;
  }
}

function getAnalysisTurns(thread: Thread): Turn[] {
  const latestCompact = findLatestCompactPosition(thread.turns);
  if (latestCompact === null) {
    return thread.turns;
  }
  const compactTurn = thread.turns[latestCompact.turnIndex];
  if (!compactTurn) {
    return thread.turns.slice(latestCompact.turnIndex);
  }
  return [
    {
      ...compactTurn,
      items: compactTurn.items.slice(latestCompact.itemIndex),
    },
    ...thread.turns.slice(latestCompact.turnIndex + 1),
  ];
}

function findLatestCompactPosition(turns: readonly Turn[]) {
  for (let turnIndex = turns.length - 1; turnIndex >= 0; turnIndex -= 1) {
    const turn = turns[turnIndex];
    if (!turn) {
      continue;
    }
    for (
      let itemIndex = turn.items.length - 1;
      itemIndex >= 0;
      itemIndex -= 1
    ) {
      if (turn.items[itemIndex]?.type === "contextCompaction") {
        return { turnIndex, itemIndex };
      }
    }
  }
  return null;
}

function buildCommandMonitorSummary(
  item: Extract<ThreadItem, { type: "commandExecution" }>,
  allowLiveCommandMonitors: boolean,
): InternalMonitorSummary | null {
  const status = statusLabel(item.status);
  if (
    !allowLiveCommandMonitors ||
    !isRunningCommandExecutionStatus(item.status)
  ) {
    return null;
  }
  return {
    id: item.id,
    subscriptionId: item.id,
    kind: "command",
    label: item.command,
    detail: item.cwd,
    status,
    statusLabel: localizedStatusLabel(item.status),
    eventCount: 0,
    latestEvent: null,
  };
}

function threadAllowsLiveCommandMonitors(thread: Thread | null) {
  if (!thread) {
    return false;
  }
  if (thread.lifecycleStatus.type === "final") {
    return false;
  }
  if (
    thread.lifecycleStatus.type === "active" &&
    thread.lifecycleStatus.activeFlags.includes("waitingOnApproval") &&
    !thread.lifecycleStatus.activeFlags.includes("running")
  ) {
    return false;
  }
  return true;
}

function buildMonitorSummary(
  item: Extract<
    ThreadItem,
    { type: "eventDrivenToolCall" | "builtinToolCall" }
  >,
): InternalMonitorSummary | null {
  const subscriptionId = subscriptionIdFromOutput(item.output);
  if (item.status !== "completed" || !subscriptionId) {
    return null;
  }
  const args = objectRecord(item.arguments);
  const output = objectRecord(item.output);
  const kind = MONITOR_TOOLS[item.tool as keyof typeof MONITOR_TOOLS];
  const schedule = args.schedule;

  return {
    id: item.id,
    subscriptionId,
    kind,
    label: monitorLabel(kind, args),
    detail: monitorDetail(kind, args, item.output),
    status:
      item.status === "completed" ? "Listening" : statusLabel(item.status),
    statusLabel: item.status === "completed" ? analysisText()("listening") : localizedStatusLabel(item.status),
    eventCount: 0,
    latestEvent: null,
    schedule,
    scheduleRule: kind === "schedule" ? formatScheduleRule(schedule) : null,
    nextFireAt: kind === "schedule" ? stringOrNull(output.next_fire_at) : null,
  };
}

function toPublicMonitorSummary(
  monitor: InternalMonitorSummary,
): MonitorSummary {
  const {
    schedule: _schedule,
    scheduleRule: _scheduleRule,
    nextFireAt: _nextFireAt,
    ...summary
  } = monitor;
  return summary;
}

function monitorLabel(_kind: MonitorKind, args: Record<string, unknown>) {
  const label = stringOrNull(args.label);
  if (label) {
    return label;
  }

  return "Schedule";
}

function monitorDetail(
  _kind: MonitorKind,
  args: Record<string, unknown>,
  output: unknown,
) {
  const outputRecord = objectRecord(output);
  return (
    formatScheduleArgument(args.schedule) ??
    stringOrNull(outputRecord.schedule_summary) ??
    displayUnknown(args.schedule) ??
    analysisText()("scheduleUnavailable")
  );
}

function buildScheduleAgenda(
  monitors: InternalMonitorSummary[],
  options: ThreadAnalysisOptions,
) {
  const now = normalizeDate(options.now) ?? new Date();
  const limit = options.agendaLimit ?? 20;
  const horizonDays = options.agendaHorizonDays ?? 7;
  const timeZone = options.agendaTimeZone;
  const items = monitors
    .filter((monitor) => monitor.kind === "schedule")
    .flatMap((monitor) => {
      const rule =
        monitor.scheduleRule ?? formatScheduleArgument(monitor.schedule);
      if (!rule) {
        return [];
      }
      return buildScheduleOccurrences(monitor.schedule, {
        now,
        nextFireAt: monitor.nextFireAt,
        limit,
        horizonDays,
      }).map((occurrence) => ({
        id: `${monitor.id}:${occurrence.startsAt}`,
        subscriptionId: monitor.subscriptionId,
        label: monitor.label,
        rule,
        startsAt: occurrence.startsAt,
        timeLabel: formatAgendaTime(occurrence.startsAt, timeZone),
      }));
    })
    .sort((left, right) => left.startsAt.localeCompare(right.startsAt))
    .slice(0, limit);

  const groups = new Map<string, ScheduleAgendaGroup>();
  for (const item of items) {
    const dateKey = formatAgendaDateKey(item.startsAt, timeZone);
    const existing = groups.get(dateKey);
    if (existing) {
      existing.items.push(item);
      continue;
    }
    groups.set(dateKey, {
      dateKey,
      dateLabel: formatAgendaDateLabel(item.startsAt, now, timeZone),
      items: [item],
    });
  }
  return [...groups.values()];
}

function formatAgendaTime(value: string, timeZone: string | undefined) {
  return new Intl.DateTimeFormat(localeStore.getSnapshot().locale, {
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
    timeZone,
  }).format(new Date(value));
}

function formatAgendaDateKey(value: string, timeZone: string | undefined) {
  const parts = agendaDateParts(new Date(value), timeZone);
  return `${parts.year}-${String(parts.month).padStart(2, "0")}-${String(parts.day).padStart(2, "0")}`;
}

function formatAgendaDateLabel(
  value: string,
  now: Date,
  timeZone: string | undefined,
) {
  const date = new Date(value);
  const dateKey = formatAgendaDateKey(value, timeZone);
  const todayKey = formatAgendaDateKey(now.toISOString(), timeZone);
  const tomorrowKey = formatAgendaDateKey(
    new Date(now.getTime() + 24 * 60 * 60 * 1000).toISOString(),
    timeZone,
  );
  if (dateKey === todayKey) {
    return analysisText()("today");
  }
  if (dateKey === tomorrowKey) {
    return analysisText()("tomorrow");
  }
  return new Intl.DateTimeFormat(localeStore.getSnapshot().locale, {
    weekday: "short",
    month: "short",
    day: "numeric",
    timeZone,
  }).format(date);
}

function agendaDateParts(date: Date, timeZone: string | undefined) {
  const formatter = new Intl.DateTimeFormat("en-US", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    timeZone,
  });
  const parts = Object.fromEntries(
    formatter
      .formatToParts(date)
      .filter((part) => part.type !== "literal")
      .map((part) => [part.type, Number(part.value)]),
  );
  return {
    year: parts.year,
    month: parts.month,
    day: parts.day,
  };
}

function buildMonitorEvent(
  item: Extract<ThreadItem, { type: "eventDrivenTool" }>,
) {
  const displayText = item.text || item.title;
  return {
    displayText,
    matchText: [item.title, item.text].filter(Boolean).join("\n"),
  };
}

function monitorMatchesEvent(monitor: MonitorSummary, event: string) {
  return event.includes(monitor.label) || event.includes(monitor.detail);
}

function statusLabel(status: string) {
  if (status === "completed") {
    return "Completed";
  }

  if (status === "failed") {
    return "Failed";
  }

  if (isRunningCommandExecutionStatus(status)) {
    return "Running";
  }

  return status || "Unknown";
}

function localizedStatusLabel(status: string) {
  const t = analysisText();
  if (status === "completed") return t("completed");
  if (status === "failed") return t("failed");
  if (isRunningCommandExecutionStatus(status)) return t("running");
  return status || t("unknown");
}

function isMonitorTool(tool: string): tool is keyof typeof MONITOR_TOOLS {
  return Object.prototype.hasOwnProperty.call(MONITOR_TOOLS, tool);
}

function isUnsubscribeTool(
  tool: string,
): tool is keyof typeof UNSUBSCRIBE_TOOLS {
  return Object.prototype.hasOwnProperty.call(UNSUBSCRIBE_TOOLS, tool);
}

function isMonitorToolCall(
  item: ThreadItem,
): item is Extract<
  ThreadItem,
  { type: "eventDrivenToolCall" | "builtinToolCall" }
> {
  return (
    (item.type === "eventDrivenToolCall" || item.type === "builtinToolCall") &&
    isMonitorTool(item.tool)
  );
}

function isUnsubscribeToolCall(
  item: ThreadItem,
): item is Extract<
  ThreadItem,
  { type: "eventDrivenToolCall" | "builtinToolCall" }
> {
  return (
    (item.type === "eventDrivenToolCall" || item.type === "builtinToolCall") &&
    isUnsubscribeTool(item.tool)
  );
}

function toolFromMonitorKind(kind: MonitorKind) {
  for (const [tool, toolKind] of Object.entries(MONITOR_TOOLS)) {
    if (toolKind === kind) {
      return tool;
    }
  }

  return null;
}

function objectRecord(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return {};
  }

  return value as Record<string, unknown>;
}

function stringOrNull(value: unknown) {
  return typeof value === "string" && value.trim().length > 0
    ? value.trim()
    : null;
}

function subscriptionIdFromOutput(output: unknown) {
  return stringOrNull(objectRecord(output).subscription_id);
}

function normalizeDate(value: Date | string | number | undefined) {
  if (value instanceof Date) {
    return Number.isNaN(value.getTime()) ? null : value;
  }
  if (typeof value === "string" || typeof value === "number") {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? null : date;
  }
  return null;
}

function displayUnknown(value: unknown) {
  if (typeof value === "string") {
    return stringOrNull(value);
  }

  if (!value || typeof value !== "object") {
    return null;
  }

  try {
    return JSON.stringify(value);
  } catch {
    return null;
  }
}

function displayThreadFilePath(threadCwd: string, filePath: string) {
  if (!isAbsoluteFilePath(filePath)) {
    return filePath;
  }

  const normalizedCwd = normalizeFilePath(threadCwd).replace(/\/+$/, "");
  const normalizedFilePath = normalizeFilePath(filePath);

  if (normalizedFilePath === normalizedCwd) {
    return normalizedFilePath.split("/").at(-1) ?? filePath;
  }

  const cwdPrefix = `${normalizedCwd}/`;
  if (normalizedCwd && normalizedFilePath.startsWith(cwdPrefix)) {
    return normalizedFilePath.slice(cwdPrefix.length);
  }

  return filePath;
}

function normalizeFilePath(value: string) {
  return value.replace(/\\/g, "/");
}

function isAbsoluteFilePath(value: string) {
  return value.startsWith("/") || /^[A-Za-z]:\//.test(normalizeFilePath(value));
}
