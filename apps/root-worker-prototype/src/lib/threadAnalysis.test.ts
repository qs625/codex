import test from "node:test";
import assert from "node:assert/strict";
import { localeStore } from "../i18n";

import { buildThreadAnalysis } from "./threadAnalysis";
import type { Thread, ThreadLifecycleStatus } from "../types";

test("command monitor presentation changes language while status, command and identity stay raw", () => {
  const thread = { ...makeThread([], { type: "active", activeFlags: ["running"] }), activeCommandItems: [{
    type: "commandExecution", id: "RAW_COMMAND_ID", command: "printf RAW_COMMAND",
    cwd: "/raw/Provider_ID", status: "running", aggregatedOutput: "RAW_OUTPUT",
    exitCode: null, durationMs: null,
  }] } satisfies Thread;
  try {
    localeStore.setPreference("en");
    const en = buildThreadAnalysis(thread, 0).monitors.sections[0]!.monitors[0]!;
    localeStore.setPreference("zh-CN");
    const zh = buildThreadAnalysis(thread, 0).monitors.sections[0]!.monitors[0]!;
    assert.equal(zh.statusLabel, "运行中");
    assert.equal(en.statusLabel, "Running");
    const { statusLabel: _en, ...enFacts } = en;
    const { statusLabel: _zh, ...zhFacts } = zh;
    assert.deepEqual(zhFacts, enFacts);
    assert.equal(zh.status, "Running");
    assert.equal(zh.label, "printf RAW_COMMAND");
  } finally { localeStore.setPreference("en"); }
});

function makeThread(
  items: Thread["turns"][number]["items"],
  lifecycleStatus: ThreadLifecycleStatus = {
    type: "final",
    result: { type: "completed" },
  },
): Thread {
  return {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus,
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [
      {
        id: "turn-1",
        items,
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 1,
        durationMs: 0,
      },
    ],
  };
}

test("agenda invalid zones throw only when occurrence time labels are evaluated, including limit zero", () => {
  const thread = makeThread([{
    type: "builtinToolCall", id: "agenda", tool: "schedule_subscribe", status: "completed",
    arguments: { schedule: { kind: "once_at", run_at: "2026-03-07T01:00:00Z" } },
    output: { subscription_id: "sub-agenda" },
  }]);
  const options = { now: "2026-03-06T12:00:00Z", agendaTimeZone: "Invalid/Zone" };
  assert.throws(() => buildThreadAnalysis(thread, 0, null, options), RangeError);
  assert.throws(() => buildThreadAnalysis(thread, 0, null, { ...options, agendaLimit: 0 }), RangeError);
  assert.deepEqual(buildThreadAnalysis(makeThread([]), 0, null, options).monitors.scheduleAgenda, []);
  assert.deepEqual(buildThreadAnalysis(thread, 0, null, { ...options, now: "2026-03-08T00:00:00Z" }).monitors.scheduleAgenda, []);
  assert.deepEqual(buildThreadAnalysis(thread, 0, null, { ...options, agendaTimeZone: "UTC", agendaLimit: 0 }).monitors.scheduleAgenda, []);
});

test("agenda formatters sample locale and default zone independently on later builds", () => {
  const previousTZ = process.env.TZ;
  const previousLocale = localeStore.getSnapshot().preference;
  const thread = makeThread([{
    type: "builtinToolCall", id: "agenda", tool: "schedule_subscribe", status: "completed",
    arguments: { schedule: { kind: "once_at", run_at: "2026-03-07T01:00:00Z" } },
    output: { subscription_id: "sub-agenda" },
  }]);
  const options = { now: "2026-03-06T12:00:00Z" };
  try {
    process.env.TZ = "UTC";
    localeStore.setPreference("en");
    const en = buildThreadAnalysis(thread, 0, null, options).monitors.scheduleAgenda;
    localeStore.setPreference("zh-CN");
    const zh = buildThreadAnalysis(thread, 0, null, options).monitors.scheduleAgenda;
    assert.notEqual(en[0]!.dateLabel, zh[0]!.dateLabel);
    assert.deepEqual(
      en[0]!.items.map(({ rule: _rule, ...facts }) => facts),
      zh[0]!.items.map(({ rule: _rule, ...facts }) => facts),
    );
    process.env.TZ = "Asia/Shanghai";
    const local = buildThreadAnalysis(thread, 0, null, options).monitors.scheduleAgenda;
    assert.equal(en[0]!.items[0]!.timeLabel, "01:00");
    assert.equal(local[0]!.items[0]!.timeLabel, "09:00");
    assert.equal(local[0]!.items[0]!.id, en[0]!.items[0]!.id);
  } finally {
    localeStore.setPreference(previousLocale);
    if (previousTZ === undefined) delete process.env.TZ; else process.env.TZ = previousTZ;
  }
});

test("agenda format and formatToParts errors propagate and do not poison later builds", () => {
  const Native = Intl.DateTimeFormat;
  const thread = makeThread([{
    type: "builtinToolCall", id: "agenda", tool: "schedule_subscribe", status: "completed",
    arguments: { schedule: { kind: "once_at", run_at: "2026-03-07T01:00:00Z" } },
    output: { subscription_id: "sub-agenda" },
  }]);
  const options = { now: "2026-03-06T12:00:00Z", agendaTimeZone: "UTC" };
  const expected = buildThreadAnalysis(thread, 0, null, options);
  for (const method of ["format", "formatToParts"] as const) {
    const failure = new RangeError(`fixture ${method}`);
    try {
      Intl.DateTimeFormat = new Proxy(Native, {
        construct(target, args) {
          const formatter = Reflect.construct(target, args, target);
          Object.defineProperty(formatter, method, { value: () => { throw failure; } });
          return formatter;
        },
      });
      assert.throws(() => buildThreadAnalysis(thread, 0, null, options), error => error === failure);
    } finally { Intl.DateTimeFormat = Native; }
    assert.deepEqual(buildThreadAnalysis(thread, 0, null, options), expected);
  }
});

test("returns command and schedule monitor sections when no thread is selected", () => {
  const analysis = buildThreadAnalysis(null, 4);

  assert.equal(analysis.runtime.lifetimeLabel, "Unavailable");
  assert.equal(analysis.runtime.compactionCount, 0);
  assert.equal(analysis.contextUsage.totalSkills, 4);
  assert.equal(analysis.monitors.totalCount, 0);
  assert.deepEqual(
    analysis.monitors.sections.map((section) => [
      section.kind,
      section.title,
      section.emptyLabel,
      section.monitors,
    ]),
    [
      ["command", "Live Commands", "No live commands.", []],
      ["schedule", "Schedules", "No scheduled listeners.", []],
    ],
  );
});

test("formats thread lifetime from createdAt seconds and fixed now", () => {
  const analysis = buildThreadAnalysis(makeThread([]), 4, null, {
    now: new Date("1970-01-02T03:06:01.000Z"),
  });

  assert.equal(analysis.runtime.lifetimeLabel, "1d 3h");
});

test("reports unavailable lifetime for invalid createdAt values", () => {
  const thread = {
    ...makeThread([]),
    createdAt: Number.NaN,
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4, null, {
    now: new Date("1970-01-02T00:00:00.000Z"),
  });

  assert.equal(analysis.runtime.lifetimeLabel, "Unavailable");
});

test("uses durable compaction count before scanning visible turns", () => {
  const thread = {
    ...makeThread([
      {
        type: "contextCompaction",
        id: "compact-latest",
      },
    ]),
    stats: { compactionCount: 3 },
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4);

  assert.equal(analysis.runtime.compactionCount, 3);
});

test("falls back to visible context compaction items when stats are unavailable", () => {
  const thread = makeThread([
    {
      type: "contextCompaction",
      id: "compact-1",
    },
    {
      type: "contextCompaction",
      id: "compact-2",
    },
  ]);

  const analysis = buildThreadAnalysis(thread, 4);

  assert.equal(analysis.runtime.compactionCount, 2);
});

test("builds schedule monitors from active subscription current state items", () => {
  const thread = {
    ...makeThread([]),
    turns: [] as Thread["turns"],
    activeSubscriptionItems: [
      {
        type: "builtinToolCall",
        id: "active-subscription:sub-schedule",
        tool: "schedule_subscribe",
        arguments: {
          label: "daily digest",
          schedule: { kind: "every_interval", interval_ms: 21_600_000 },
        },
        status: "completed",
        output: {
          subscription_id: "sub-schedule",
          schedule_summary: "every 21600000 ms",
        },
      },
    ],
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4);

  assert.deepEqual(
    thread.turns.flatMap((turn) => turn.items.map((item) => item.id)),
    [],
  );
  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "schedule")
      ?.monitors,
    [
      {
        id: "active-subscription:sub-schedule",
        subscriptionId: "sub-schedule",
        kind: "schedule",
        label: "daily digest",
        detail: "every_interval 6h",
        status: "Listening",
        statusLabel: "Listening",
        eventCount: 0,
        latestEvent: null,
      },
    ],
  );
});

test("builds command monitors from active command current state items", () => {
  const thread = {
    ...makeThread([], { type: "active", activeFlags: ["running"] }),
    turns: [] as Thread["turns"],
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-1",
        command: "cargo test",
        cwd: "/tmp/project",
        processId: "process-1",
        source: "agent",
        status: "inProgress",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4);

  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "command")
      ?.monitors,
    [
      {
        id: "exec-1",
        subscriptionId: "exec-1",
        kind: "command",
        label: "cargo test",
        detail: "/tmp/project",
        status: "Running",
        statusLabel: "Running",
        eventCount: 0,
        latestEvent: null,
      },
    ],
  );
});

test("lists only running commands that outlive the exec_command wait window", () => {
  const nowMs = 100_000;
  const thread = {
    ...makeThread([], { type: "active", activeFlags: ["running"] }),
    turns: [] as Thread["turns"],
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "long-running",
        command: "sleep 60",
        cwd: "/repo",
        status: "running",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
        startedAtMs: nowMs - 30_000,
      },
      {
        type: "commandExecution",
        id: "short-lived",
        command: "echo hi",
        cwd: "/repo",
        status: "inProgress",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
        startedAtMs: nowMs - 3_000,
      },
    ],
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 0, null, { now: nowMs });
  const commandSection = analysis.monitors.sections.find(
    (section) => section.kind === "command",
  );
  assert.deepEqual(
    commandSection?.monitors.map((monitor) => monitor.id),
    ["long-running"],
  );
  assert.equal(analysis.monitors.totalCount, 1);

  // Once the short-lived command also crosses the 10s threshold it shows up
  // on the next tick, without any new thread event.
  const later = buildThreadAnalysis(thread, 0, null, { now: nowMs + 8_000 });
  assert.deepEqual(
    later.monitors.sections
      .find((section) => section.kind === "command")
      ?.monitors.map((monitor) => monitor.id),
    ["long-running", "short-lived"],
  );
});

test("command monitor threshold is configurable and snapshot commands use createdAtMs", () => {
  const nowMs = 50_000;
  const thread = {
    ...makeThread([], { type: "active", activeFlags: ["running"] }),
    turns: [] as Thread["turns"],
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "snapshot",
        command: "sleep 60",
        cwd: "/repo",
        status: "inProgress",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
        createdAtMs: nowMs - 4_000,
      },
    ],
  } satisfies Thread;

  assert.equal(
    buildThreadAnalysis(thread, 0, null, { now: nowMs }).monitors.totalCount,
    0,
  );
  assert.equal(
    buildThreadAnalysis(thread, 0, null, {
      now: nowMs,
      liveCommandMinAgeMs: 2_000,
    }).monitors.totalCount,
    1,
  );
});

test("shows active command monitors when lifecycle status has not caught up", () => {
  const thread = {
    ...makeThread([], { type: "waiting", reason: "eventSubscription" }),
    turns: [] as Thread["turns"],
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-1",
        command: "pnpm package:root-worker-prototype:mac",
        cwd: "/repo",
        processId: "process-1",
        status: "running",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4);

  assert.equal(analysis.monitors.totalCount, 1);
  assert.equal(
    analysis.monitors.sections.find((section) => section.kind === "command")
      ?.monitors[0]?.label,
    "pnpm package:root-worker-prototype:mac",
  );
});

test("does not build live command monitors from historical command items", () => {
  const thread = makeThread(
    [
      {
        type: "commandExecution",
        id: "exec-1",
        command: "cargo test",
        cwd: "/tmp/project",
        processId: "process-1",
        source: "agent",
        status: "inProgress",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
      },
    ],
    { type: "active", activeFlags: ["running"] },
  );

  const analysis = buildThreadAnalysis(thread, 4);

  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "command")
      ?.monitors,
    [],
  );
});

test("deduplicates repeated active command current state items", () => {
  const command = {
    type: "commandExecution",
    id: "exec-1",
    command: "cargo test",
    cwd: "/tmp/project",
    processId: "process-1",
    source: "agent",
    status: "inProgress",
    notifyOn: "exit",
    aggregatedOutput: null,
    exitCode: null,
    durationMs: null,
  } as const satisfies Extract<
    Thread["turns"][number]["items"][number],
    { type: "commandExecution" }
  >;
  const thread = {
    ...makeThread([], { type: "active", activeFlags: ["running"] }),
    activeCommandItems: [command, command],
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4);

  assert.deepEqual(
    analysis.monitors.sections
      .find((section) => section.kind === "command")
      ?.monitors.map((monitor) => monitor.id),
    ["exec-1"],
  );
});

test("historical empty list_commands snapshot does not hide active command monitors", () => {
  const thread = {
    ...makeThread(
      [
        {
          type: "builtinToolCall",
          id: "builtin-list-commands",
          tool: "list_commands",
          arguments: {},
          status: "completed",
          output: { commands: [] },
        },
      ],
      { type: "active", activeFlags: ["running"] },
    ),
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-1",
        command: "cargo test",
        cwd: "/tmp/project",
        processId: "process-1",
        source: "agent",
        status: "inProgress",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4);

  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "command")
      ?.monitors,
    [
      {
        id: "exec-1",
        subscriptionId: "exec-1",
        kind: "command",
        label: "cargo test",
        detail: "/tmp/project",
        status: "Running",
        statusLabel: "Running",
        eventCount: 0,
        latestEvent: null,
      },
    ],
  );
});

test("terminal active command current state clears stale running command monitors", () => {
  const thread = {
    ...makeThread(
      [
        {
          type: "commandExecution",
          id: "exec-1",
          command: "cargo test",
          cwd: "/tmp/project",
          processId: "process-1",
          source: "agent",
          status: "inProgress",
          notifyOn: "exit",
          aggregatedOutput: null,
          exitCode: null,
          durationMs: null,
        },
      ],
      { type: "active", activeFlags: ["running"] },
    ),
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-1",
        command: "cargo test",
        cwd: "/tmp/project",
        processId: "process-1",
        source: "agent",
        status: "completed",
        notifyOn: "exit",
        aggregatedOutput: "done\n",
        exitCode: 0,
        durationMs: 250,
      },
    ],
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4);

  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "command")
      ?.monitors,
    [],
  );
});

test("running active command current state replaces stale running command monitors", () => {
  const thread = {
    ...makeThread(
      [
        {
          type: "commandExecution",
          id: "exec-1",
          command: "cargo test",
          cwd: "/tmp/project",
          processId: "process-1",
          source: "agent",
          status: "inProgress",
          notifyOn: "exit",
          aggregatedOutput: "old output\n",
          exitCode: null,
          durationMs: null,
        },
      ],
      { type: "active", activeFlags: ["running"] },
    ),
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-1",
        command: "cargo test --watch",
        cwd: "/tmp/project",
        processId: "process-1",
        source: "agent",
        status: "inProgress",
        notifyOn: "exit",
        aggregatedOutput: "new output\n",
        exitCode: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4);

  assert.deepEqual(
    analysis.monitors.sections.find((section) => section.kind === "command")
      ?.monitors,
    [
      {
        id: "exec-1",
        subscriptionId: "exec-1",
        kind: "command",
        label: "cargo test --watch",
        detail: "/tmp/project",
        status: "Running",
        statusLabel: "Running",
        eventCount: 0,
        latestEvent: null,
      },
    ],
  );
});

test("keeps schedule and command monitors with matching ids separate", () => {
  const thread = {
    ...makeThread([], { type: "active", activeFlags: ["running"] }),
    activeSubscriptionItems: [
      {
        type: "builtinToolCall",
        id: "active-subscription:exec-1",
        tool: "schedule_subscribe",
        arguments: {
          label: "dev loop",
          schedule: { kind: "every_interval", interval_ms: 60_000 },
        },
        status: "completed",
        output: {
          subscription_id: "exec-1",
          schedule_summary: "every 60000 ms",
        },
      },
    ],
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-1",
        command: "bun dev",
        cwd: "/tmp/project",
        processId: "process-1",
        source: "agent",
        status: "inProgress",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4);

  assert.deepEqual(
    analysis.monitors.sections.map((section) => [
      section.kind,
      section.monitors.map((monitor) => [
        monitor.id,
        monitor.subscriptionId,
        monitor.kind,
      ]),
    ]),
    [
      ["command", [["exec-1", "exec-1", "command"]]],
      ["schedule", [["active-subscription:exec-1", "exec-1", "schedule"]]],
    ],
  );
});

test("uses schedule event fallback only when there is one schedule monitor", () => {
  const singleSchedule = buildThreadAnalysis(
    makeThread([
      {
        type: "builtinToolCall",
        id: "schedule-1",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "every_interval", interval_ms: 60_000 },
          label: "daily digest",
        },
        status: "completed",
        output: {
          subscription_id: "sub-schedule",
          schedule_summary: "every 60000 ms",
        },
      },
      {
        type: "eventDrivenTool",
        id: "schedule-event-1",
        tool: "schedule_subscribe",
        title: "Schedule triggered",
        text: "unmatched event text",
      },
    ]),
    0,
  );

  assert.equal(
    singleSchedule.monitors.sections[1]?.monitors[0]?.latestEvent,
    "unmatched event text",
  );

  const twoSchedules = buildThreadAnalysis(
    makeThread([
      {
        type: "builtinToolCall",
        id: "schedule-1",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "every_interval", interval_ms: 60_000 },
          label: "daily digest",
        },
        status: "completed",
        output: {
          subscription_id: "sub-schedule-1",
          schedule_summary: "every 60000 ms",
        },
      },
      {
        type: "builtinToolCall",
        id: "schedule-2",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "every_interval", interval_ms: 120_000 },
          label: "nightly build",
        },
        status: "completed",
        output: {
          subscription_id: "sub-schedule-2",
          schedule_summary: "every 120000 ms",
        },
      },
      {
        type: "eventDrivenTool",
        id: "schedule-event-1",
        tool: "schedule_subscribe",
        title: "Schedule triggered",
        text: "unmatched event text",
      },
    ]),
    0,
  );

  assert.deepEqual(
    twoSchedules.monitors.sections[1]?.monitors.map((monitor) => [
      monitor.eventCount,
      monitor.latestEvent,
    ]),
    [
      [0, null],
      [0, null],
    ],
  );
});

test("schedule unsubscribe does not remove command monitor with matching id", () => {
  const thread = {
    ...makeThread(
      [
        {
          type: "builtinToolCall",
          id: "schedule-1",
          tool: "schedule_subscribe",
          arguments: {
            label: "dev loop",
            schedule: { kind: "every_interval", interval_ms: 60_000 },
          },
          status: "completed",
          output: {
            subscription_id: "exec-1",
            schedule_summary: "every 60000 ms",
          },
        },
        {
          type: "builtinToolCall",
          id: "schedule-unsub-1",
          tool: "schedule_unsubscribe",
          arguments: { subscription_id: "exec-1" },
          status: "completed",
          output: { subscription_id: "exec-1", unsubscribed: true },
        },
      ],
      { type: "active", activeFlags: ["running"] },
    ),
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "exec-1",
        command: "bun dev",
        cwd: "/tmp/project",
        processId: "process-1",
        source: "agent",
        status: "inProgress",
        notifyOn: "exit",
        aggregatedOutput: null,
        exitCode: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;

  const analysis = buildThreadAnalysis(thread, 4);

  assert.deepEqual(
    analysis.monitors.sections.map((section) => [
      section.kind,
      section.monitors.map((monitor) => [
        monitor.id,
        monitor.subscriptionId,
        monitor.kind,
      ]),
    ]),
    [
      ["command", [["exec-1", "exec-1", "command"]]],
      ["schedule", []],
    ],
  );
});

test("keeps running command active without exposing latest output", () => {
  const analysis = buildThreadAnalysis(
    {
      ...makeThread([], { type: "active", activeFlags: ["running"] }),
      activeCommandItems: [
        {
          type: "commandExecution",
          id: "command-1",
          command: "tail -f /tmp/build.log",
          cwd: "/repo",
          status: "running",
          aggregatedOutput: "starting\nchanged:/tmp/build.log\n",
          exitCode: null,
          durationMs: null,
        },
      ],
    },
    0,
  );

  assert.equal(analysis.monitors.totalCount, 1);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, [
    {
      id: "command-1",
      subscriptionId: "command-1",
      kind: "command",
      label: "tail -f /tmp/build.log",
      detail: "/repo",
      status: "Running",
      statusLabel: "Running",
      eventCount: 0,
      latestEvent: null,
    },
  ]);
});

test("keeps in-progress command statuses active", () => {
  const analysis = buildThreadAnalysis(
    {
      ...makeThread([], { type: "waiting", reason: "command" }),
      activeCommandItems: [
        {
          type: "commandExecution",
          id: "command-1",
          command: "rtk cargo test",
          cwd: "/repo",
          status: "inProgress",
          aggregatedOutput: null,
          exitCode: null,
          durationMs: null,
        },
        {
          type: "commandExecution",
          id: "command-2",
          command: "rtk pnpm test",
          cwd: "/repo",
          status: "in_progress",
          aggregatedOutput: null,
          exitCode: null,
          durationMs: null,
        },
      ],
    },
    0,
  );

  assert.equal(analysis.monitors.totalCount, 2);
  assert.equal(analysis.monitors.sections[0]?.monitors[0]?.status, "Running");
  assert.equal(analysis.monitors.sections[0]?.monitors[1]?.status, "Running");
});

test("keeps live commands visible while thread waits on a child", () => {
  const analysis = buildThreadAnalysis(
    {
      ...makeThread([], { type: "waiting", reason: "child" }),
      activeCommandItems: [
        {
          type: "commandExecution",
          id: "command-1",
          command: "rtk tail -f /tmp/build.log",
          cwd: "/repo",
          status: "running",
          aggregatedOutput: null,
          exitCode: null,
          durationMs: null,
        },
      ],
    },
    0,
  );

  assert.equal(analysis.monitors.totalCount, 1);
  assert.equal(
    analysis.monitors.sections[0]?.monitors[0]?.label,
    "rtk tail -f /tmp/build.log",
  );
});

test("omits failed completed commands from live command index", () => {
  const analysis = buildThreadAnalysis(
    makeThread([
      {
        type: "commandExecution",
        id: "command-1",
        command: "cargo test -p codex-tui",
        cwd: "/repo",
        status: "completed",
        aggregatedOutput: "test failed\n",
        exitCode: 101,
        durationMs: 1200,
      },
    ]),
    0,
  );

  assert.equal(analysis.monitors.totalCount, 0);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, []);
});

test("keeps command notifications out of live command summaries", () => {
  const analysis = buildThreadAnalysis(
    {
      ...makeThread(
        [
          {
            type: "commandExecutionNotification",
            id: "command-1:notification:output:1",
            commandItemId: "command-1",
            kind: "output",
            message: "Command output notification received.",
            output: "fresh notification",
            exitCode: null,
            createdAtMs: 1,
          },
        ],
        { type: "waiting", reason: "command" },
      ),
      activeCommandItems: [
        {
          type: "commandExecution",
          id: "command-1",
          command: "tail -f /tmp/build.log",
          cwd: "/repo",
          status: "running",
          aggregatedOutput: "older output\n",
          exitCode: null,
          durationMs: null,
        },
      ],
    },
    0,
  );

  assert.equal(analysis.monitors.sections[0]?.monitors[0]?.eventCount, 0);
  assert.equal(analysis.monitors.sections[0]?.monitors[0]?.latestEvent, null);
});

test("ignores stale running command residue after reload when thread is complete", () => {
  const analysis = buildThreadAnalysis(
    makeThread([
      {
        type: "commandExecution",
        id: "command-1",
        command: "rtk cargo test -p app-server",
        cwd: "/repo",
        status: "running",
        aggregatedOutput: "Compiling app-server\n",
        exitCode: null,
        durationMs: null,
      },
    ]),
    0,
  );

  assert.equal(analysis.monitors.totalCount, 0);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, []);
});

test("ignores stale running command residue after terminal errors", () => {
  const analysis = buildThreadAnalysis(
    {
      ...makeThread([], {
        type: "final",
        result: { type: "errored", message: "command failed" },
      }),
      activeCommandItems: [
        {
          type: "commandExecution",
          id: "command-1",
          command: "rtk cargo test -p app-server",
          cwd: "/repo",
          status: "running",
          aggregatedOutput: "Compiling app-server\n",
          exitCode: null,
          durationMs: null,
        },
      ],
    },
    0,
  );

  assert.equal(analysis.monitors.totalCount, 0);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, []);
});

test("ignores stale running command residue when thread is only waiting on approval", () => {
  const analysis = buildThreadAnalysis(
    makeThread(
      [
        {
          type: "commandExecution",
          id: "command-1",
          command: "rtk cargo test -p app-server",
          cwd: "/repo",
          status: "running",
          aggregatedOutput: "Awaiting approval\n",
          exitCode: null,
          durationMs: null,
        },
      ],
      { type: "active", activeFlags: ["waitingOnApproval"] },
    ),
    0,
  );

  assert.equal(analysis.monitors.totalCount, 0);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, []);
});

test("omits successful completed commands from live command index", () => {
  const analysis = buildThreadAnalysis(
    makeThread([
      {
        type: "commandExecution",
        id: "command-1",
        command: "cargo test -p codex-tui",
        cwd: "/repo",
        status: "completed",
        aggregatedOutput: "ok\n",
        exitCode: 0,
        durationMs: 1200,
      },
    ]),
    0,
  );

  assert.equal(analysis.monitors.totalCount, 0);
  assert.deepEqual(analysis.monitors.sections[0]?.monitors, []);
});

test("does not restore legacy fs or process monitors as active", () => {
  const analysis = buildThreadAnalysis(
    makeThread([
      {
        type: "eventDrivenToolCall",
        id: "fs-1",
        tool: "fs_subscribe",
        arguments: { path: "/tmp/out.log" },
        status: "completed",
        output: { subscription_id: "sub-fs" },
      },
      {
        type: "eventDrivenToolCall",
        id: "process-1",
        tool: "process_exit_subscribe",
        arguments: { session_id: 42 },
        status: "completed",
        output: { subscription_id: "sub-process" },
      },
    ]),
    0,
  );

  assert.equal(analysis.monitors.totalCount, 0);
  assert.deepEqual(
    analysis.monitors.sections.flatMap((section) => section.monitors),
    [],
  );
});

test("keeps schedule subscriptions separate from command sessions", () => {
  const analysis = buildThreadAnalysis(
    makeThread([
      {
        type: "builtinToolCall",
        id: "schedule-1",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "every_interval", interval_ms: 21_600_000 },
          label: "standup ping",
        },
        status: "completed",
        output: {
          subscription_id: "sub-schedule",
          schedule_summary: "every 21600000 ms",
          next_fire_at: "2026-07-13T09:35:37.570867+00:00",
        },
      },
      {
        type: "eventDrivenTool",
        id: "schedule-event-1",
        tool: "schedule_subscribe",
        title: "Schedule triggered",
        text: "[Schedule subscription (standup ping)] Trigger fired",
      },
    ]),
    0,
    null,
    {
      now: "2026-07-13T08:00:00Z",
      agendaTimeZone: "UTC",
      agendaLimit: 3,
      agendaHorizonDays: 1,
    },
  );

  assert.equal(analysis.monitors.totalCount, 1);
  assert.deepEqual(analysis.monitors.scheduleAgenda, [
    {
      dateKey: "2026-07-13",
      dateLabel: "Today",
      items: [
        {
          id: "schedule-1:2026-07-13T09:35:37.570Z",
          subscriptionId: "sub-schedule",
          label: "standup ping",
          rule: "Every 6 hours",
          startsAt: "2026-07-13T09:35:37.570Z",
          timeLabel: "09:35",
        },
        {
          id: "schedule-1:2026-07-13T15:35:37.570Z",
          subscriptionId: "sub-schedule",
          label: "standup ping",
          rule: "Every 6 hours",
          startsAt: "2026-07-13T15:35:37.570Z",
          timeLabel: "15:35",
        },
        {
          id: "schedule-1:2026-07-13T21:35:37.570Z",
          subscriptionId: "sub-schedule",
          label: "standup ping",
          rule: "Every 6 hours",
          startsAt: "2026-07-13T21:35:37.570Z",
          timeLabel: "21:35",
        },
      ],
    },
  ]);
  assert.deepEqual(analysis.monitors.sections[1]?.monitors, [
    {
      id: "schedule-1",
      subscriptionId: "sub-schedule",
      kind: "schedule",
      label: "standup ping",
      detail: "every_interval 6h",
      status: "Listening",
      statusLabel: "Listening",
      eventCount: 1,
      latestEvent: "[Schedule subscription (standup ping)] Trigger fired",
    },
  ]);
});

test("falls back to schedule output summary when arguments are unavailable", () => {
  const analysis = buildThreadAnalysis(
    makeThread([
      {
        type: "builtinToolCall",
        id: "schedule-1",
        tool: "schedule_subscribe",
        arguments: {
          label: "legacy schedule",
        },
        status: "completed",
        output: {
          subscription_id: "sub-schedule",
          schedule_summary: "every 21600000 ms",
        },
      },
    ]),
    0,
  );

  assert.equal(
    analysis.monitors.sections[1]?.monitors[0]?.detail,
    "every 21600000 ms",
  );
  assert.deepEqual(analysis.monitors.scheduleAgenda, []);
});

test("skips stale interval occurrences without iterative catch-up", () => {
  const analysis = buildThreadAnalysis(
    makeThread([
      {
        type: "builtinToolCall",
        id: "schedule-1",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "every_interval", interval_ms: 21_600_000 },
          label: "cleanup",
        },
        status: "completed",
        output: {
          subscription_id: "sub-schedule",
          next_fire_at: "2026-07-01T00:00:00Z",
        },
      },
    ]),
    0,
    null,
    {
      now: "2026-07-13T08:00:00Z",
      agendaTimeZone: "UTC",
      agendaLimit: 2,
      agendaHorizonDays: 1,
    },
  );

  assert.deepEqual(
    analysis.monitors.scheduleAgenda.flatMap((group) =>
      group.items.map((item) => item.startsAt),
    ),
    ["2026-07-13T12:00:00.000Z", "2026-07-13T18:00:00.000Z"],
  );
});

test("builds agenda entries for one-shot daily and weekly schedules", () => {
  const analysis = buildThreadAnalysis(
    makeThread([
      {
        type: "builtinToolCall",
        id: "once",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "once_at", run_at: "2026-07-13T08:30:00Z" },
          label: "deploy",
        },
        status: "completed",
        output: { subscription_id: "once-sub" },
      },
      {
        type: "builtinToolCall",
        id: "daily",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "every_day_at", time: "09:00:15", timezone: "UTC" },
          label: "daily digest",
        },
        status: "completed",
        output: { subscription_id: "daily-sub" },
      },
      {
        type: "builtinToolCall",
        id: "weekly",
        tool: "schedule_subscribe",
        arguments: {
          schedule: {
            kind: "every_week_at",
            weekdays: ["mon", "wed"],
            time: "10:00:30",
            timezone: "UTC",
          },
          label: "weekly sync",
        },
        status: "completed",
        output: { subscription_id: "weekly-sub" },
      },
      {
        type: "builtinToolCall",
        id: "past-once",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "once_at", run_at: "2026-07-13T07:00:00Z" },
          label: "past deploy",
        },
        status: "completed",
        output: { subscription_id: "past-once-sub" },
      },
    ]),
    0,
    null,
    {
      now: "2026-07-13T08:00:00Z",
      agendaTimeZone: "UTC",
      agendaLimit: 5,
      agendaHorizonDays: 3,
    },
  );

  assert.deepEqual(
    analysis.monitors.scheduleAgenda.flatMap((group) =>
      group.items.map(
        (item) =>
          `${group.dateKey} ${item.timeLabel} ${item.label} ${item.rule}`,
      ),
    ),
    [
      "2026-07-13 08:30 deploy Once",
      "2026-07-13 09:00 daily digest Daily 09:00:15 UTC",
      "2026-07-13 10:00 weekly sync Weekly mon,wed 10:00:30 UTC",
      "2026-07-14 09:00 daily digest Daily 09:00:15 UTC",
      "2026-07-15 09:00 daily digest Daily 09:00:15 UTC",
    ],
  );
  assert.deepEqual(
    analysis.monitors.scheduleAgenda
      .slice(0, 2)
      .map((group) => group.dateLabel),
    ["Today", "Tomorrow"],
  );
  assert.deepEqual(
    analysis.monitors.scheduleAgenda.flatMap((group) =>
      group.items.map((item) => item.startsAt),
    ),
    [
      "2026-07-13T08:30:00.000Z",
      "2026-07-13T09:00:15.000Z",
      "2026-07-13T10:00:30.000Z",
      "2026-07-14T09:00:15.000Z",
      "2026-07-15T09:00:15.000Z",
    ],
  );
});

test("removes builtin schedule subscriptions after unsubscribe", () => {
  const analysis = buildThreadAnalysis(
    makeThread([
      {
        type: "builtinToolCall",
        id: "schedule-1",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "every_interval", interval_ms: 21_600_000 },
          label: "cargo clean",
        },
        status: "completed",
        output: {
          subscription_id: "sub-schedule",
          schedule_summary: "every 21600000 ms",
        },
      },
      {
        type: "builtinToolCall",
        id: "schedule-unsub-1",
        tool: "schedule_unsubscribe",
        arguments: {
          subscription_id: "sub-schedule",
        },
        status: "completed",
        output: {
          subscription_id: "sub-schedule",
          unsubscribed: true,
        },
      },
    ]),
    0,
  );

  assert.equal(analysis.monitors.totalCount, 0);
  assert.deepEqual(analysis.monitors.sections[1]?.monitors, []);
  assert.deepEqual(analysis.monitors.scheduleAgenda, []);
});

test("keeps schedules active while unsubscribe has not succeeded", () => {
  const analysis = buildThreadAnalysis(
    makeThread([
      {
        type: "builtinToolCall",
        id: "schedule-1",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "every_interval", interval_ms: 21_600_000 },
          label: "cargo clean",
        },
        status: "completed",
        output: {
          subscription_id: "sub-schedule",
          schedule_summary: "every 21600000 ms",
        },
      },
      {
        type: "builtinToolCall",
        id: "schedule-unsub-started",
        tool: "schedule_unsubscribe",
        arguments: { subscription_id: "sub-schedule" },
        status: "inProgress",
        output: null,
      },
      {
        type: "builtinToolCall",
        id: "schedule-unsub-failed",
        tool: "schedule_unsubscribe",
        arguments: { subscription_id: "sub-schedule" },
        status: "failed",
        output: { subscription_id: "sub-schedule", error: "not removed" },
      },
      {
        type: "builtinToolCall",
        id: "schedule-unsub-false",
        tool: "schedule_unsubscribe",
        arguments: { subscription_id: "sub-schedule" },
        status: "completed",
        output: { subscription_id: "sub-schedule", unsubscribed: false },
      },
      {
        type: "builtinToolCall",
        id: "schedule-failed",
        tool: "schedule_subscribe",
        arguments: {
          schedule: { kind: "once_after", delay_ms: 0 },
          label: "bad schedule",
        },
        status: "failed",
        output: { error: "delay_ms must be greater than zero" },
      },
    ]),
    0,
  );

  assert.equal(analysis.monitors.totalCount, 1);
  assert.equal(
    analysis.monitors.sections[1]?.monitors[0]?.subscriptionId,
    "sub-schedule",
  );
  assert.equal(
    analysis.monitors.sections[1]?.monitors[0]?.label,
    "cargo clean",
  );
});
