import test from "node:test";
import assert from "node:assert/strict";

import {
  extractEventDrivenSummaryDetails,
  formatCommandExecutionDetails,
  formatEventCommandCallDetails,
  formatStructuredToolDetails,
  summarizeCommandExecution,
  summarizeCommandWait,
  summarizeCommandWriteStdin,
  summarizeEventCommandCall,
  summarizeEventCommandEvent,
  toolCategoryForName,
} from "./conversationToolPresentation";
import type { ThreadItem } from "../types";
import { localeStore } from "../i18n";
import { formatToolStatusLabel } from "./conversationFormatting";

type CommandExecutionItem = Extract<ThreadItem, { type: "commandExecution" }>;

function commandExecution(
  overrides: Partial<CommandExecutionItem> = {},
): CommandExecutionItem {
  return {
    type: "commandExecution",
    id: "cmd-1",
    command: "npm test",
    cwd: "/work/project",
    status: "inProgress",
    aggregatedOutput: null,
    exitCode: null,
    durationMs: 1234,
    initialWaitMs: 1000,
    notifyOn: "output",
    ...overrides,
  };
}

test("projects command execution summaries and details without changing labels", () => {
  const running = commandExecution();
  const completed = commandExecution({
    status: "completed",
    exitCode: 2,
    durationMs: 2500,
  });

  assert.equal(summarizeCommandExecution(running), "work/project • running");
  assert.equal(summarizeCommandExecution(completed), "work/project • exit 2");
  assert.equal(
    formatCommandExecutionDetails(completed),
    [
      "Command\nnpm test",
      "Cwd\n/work/project",
      "Status\ncompleted",
      "Initial Wait\n1000 ms",
      "Notify On\noutput",
      "Duration\n2500 ms",
      "Exit Code\n2",
    ].join("\n\n"),
  );
});

test("projects command wait and stdin event summaries", () => {
  assert.equal(
    summarizeCommandWait({
      type: "commandWait",
      id: "wait-1",
      commandId: "7",
      status: "completed",
      notification: "exit",
      exitCode: 0,
      wallTimeSeconds: 1.25,
      waitTimeoutMs: 300_000,
      createdAtMs: 2000,
    }),
    "Waited for command 7: completed. Timeout: 5m. Notification: exit. Exit code: 0. Elapsed: 1.25s.",
  );
  assert.equal(
    summarizeCommandWriteStdin({
      type: "commandWriteStdin",
      id: "stdin-1",
      commandId: "7",
      bytesWritten: 4,
      containsNewline: true,
      createdAtMs: 3000,
    }),
    "Wrote 4 bytes to command 7 including newline.",
  );
});

test("command UI reprojects from raw facts while command, status and output remain unchanged", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  const item = commandExecution({ command: "echo 原始 && printf 'RAW'", cwd: "/work/原始" });
  const raw = JSON.stringify(item);
  try {
    for (const locale of ["zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      assert.ok(summarizeCommandExecution(item).endsWith(locale === "en" ? "running" : "运行中"));
      const details = formatCommandExecutionDetails(item);
      assert.ok(details.includes(locale === "en" ? "Command\n" : "命令\n"));
      assert.ok(details.includes(item.command));
      assert.ok(details.includes("inProgress"));
      assert.equal(formatStructuredToolDetails({ raw: "Original key" }, null).includes('"Original key"'), true);
      assert.equal(JSON.stringify(item), raw);
      assert.equal(formatToolStatusLabel("constructor"), "constructor");
      assert.equal(formatToolStatusLabel("Vendor_RAW_状态"), "Vendor_RAW_状态");
    }
  } finally { localeStore.setPreference(previousLocale); }
});

test("projects event command call details and event summaries", () => {
  const call = {
    type: "eventCommandCall" as const,
    id: "monitor-1",
    subscriptionId: "sub-1",
    command: "cargo test -p app-server",
    cwd: "/tmp/project",
    label: "app-server tests",
    status: "completed",
    output: { ok: true },
  };

  assert.equal(
    summarizeEventCommandCall(call),
    "app-server tests • cargo test -p app-server",
  );
  assert.equal(
    formatEventCommandCallDetails(call),
    [
      "Command\ncargo test -p app-server",
      "Directory\n/tmp/project",
      "Label\napp-server tests",
      "Subscription\nsub-1",
      'Output\n{\n  "ok": true\n}',
    ].join("\n\n"),
  );
  assert.equal(
    summarizeEventCommandEvent({
      type: "eventCommandEvent",
      id: "event-1",
      subscriptionId: "sub-1",
      kind: "output",
      label: "app-server tests",
      command: "cargo test -p app-server",
      cwd: "/tmp/project",
      line: "running 1 test",
      sequence: 1,
      exitCode: null,
      signal: null,
      message: null,
      truncated: false,
      createdAt: 4,
    }),
    "app-server tests: running 1 test",
  );
});

test("projects structured tool details and event-driven summary metadata", () => {
  assert.equal(
    formatStructuredToolDetails({ path: "/tmp" }, { ok: true }),
    ['Arguments\n{\n  "path": "/tmp"\n}', 'Output\n{\n  "ok": true\n}'].join(
      "\n\n",
    ),
  );
  assert.equal(
    extractEventDrivenSummaryDetails("process_exit_subscribe", {
      session_id: 42,
    }),
    "session 42",
  );
  assert.equal(
    extractEventDrivenSummaryDetails("fs_subscribe", {
      label: "repo",
      path: "/work/project",
    }),
    "repo • /work/project",
  );
  assert.equal(
    extractEventDrivenSummaryDetails("schedule_subscribe", {
      label: "daily digest",
      schedule: "every_interval 6h",
    }),
    "daily digest • every_interval 6h",
  );
});

test("classifies built-in tool categories without changing fallback behavior", () => {
  assert.equal(toolCategoryForName("read_agent"), "multiAgent");
  assert.equal(
    toolCategoryForName("process_exit_subscribe"),
    "eventDrivenSubscription",
  );
  assert.equal(toolCategoryForName("unknown_tool", "namespace"), "external");
});
