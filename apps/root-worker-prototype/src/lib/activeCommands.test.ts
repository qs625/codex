import test from "node:test";
import assert from "node:assert/strict";

import type { Thread } from "../types";
import {
  LIVE_RUNNING_COMMAND_MIN_AGE_MS,
  commandExecutionStartedAtMs,
  findActiveCommandItem,
  hasYoungRunningCommandExecution,
  isLongRunningCommandExecution,
  isRunningCommandExecutionStatus,
  selectActiveCommandItems,
  selectRunningActiveCommandItems,
  type CommandExecutionItem,
} from "./activeCommands";

function command(
  id: string,
  status: string,
  processId?: string | null,
): CommandExecutionItem {
  return {
    type: "commandExecution",
    id,
    command: `run ${id}`,
    cwd: "/repo",
    processId,
    source: "agent",
    status,
    notifyOn: null,
    aggregatedOutput: null,
    exitCode: null,
    durationMs: null,
  };
}

test("active command selectors keep latest command item by id", () => {
  const first = command("cmd-1", "running", "pid-1");
  const replacement = command("cmd-1", "inProgress", "pid-2");
  const second = command("cmd-2", "completed", "pid-3");
  const thread = {
    activeCommandItems: [
      first,
      {
        type: "agentMessage",
        id: "message-1",
        text: "ignored",
        phase: null,
        memoryCitation: null,
      },
      replacement,
      second,
    ],
  } satisfies Pick<Thread, "activeCommandItems">;

  assert.deepEqual(selectActiveCommandItems(thread), [replacement, second]);
  assert.equal(findActiveCommandItem(thread, "cmd-1"), replacement);
  assert.equal(findActiveCommandItem(thread, "missing"), null);
});

test("running active command selector normalizes legacy status spellings", () => {
  assert.equal(isRunningCommandExecutionStatus("running"), true);
  assert.equal(isRunningCommandExecutionStatus("inProgress"), true);
  assert.equal(isRunningCommandExecutionStatus("in_progress"), true);
  assert.equal(isRunningCommandExecutionStatus("in-progress"), true);
  assert.equal(isRunningCommandExecutionStatus("completed"), false);

  const thread = {
    activeCommandItems: [
      command("running", "running", "pid-1"),
      command("in-progress", "in-progress", "pid-2"),
      command("done", "completed", "pid-3"),
    ],
  } satisfies Pick<Thread, "activeCommandItems">;

  assert.deepEqual(
    selectRunningActiveCommandItems(thread).map((item) => item.id),
    ["running", "in-progress"],
  );
});


test("long-running command filter keeps only commands past the exec wait window", () => {
  const nowMs = 100_000;
  assert.equal(LIVE_RUNNING_COMMAND_MIN_AGE_MS, 10_000);
  assert.equal(
    isLongRunningCommandExecution(command("fresh", "running", "pid-1"), nowMs),
    true,
    "a command without a recorded start time stays visible",
  );
  assert.equal(
    isLongRunningCommandExecution(
      { ...command("young", "running", "pid-2"), startedAtMs: nowMs - 4_000 },
      nowMs,
    ),
    false,
  );
  assert.equal(
    isLongRunningCommandExecution(
      { ...command("edge", "running", "pid-3"), startedAtMs: nowMs - 10_000 },
      nowMs,
    ),
    true,
  );
  assert.equal(
    isLongRunningCommandExecution(
      { ...command("snapshot", "inProgress", "pid-4"), createdAtMs: nowMs - 15_000 },
      nowMs,
    ),
    true,
  );
  assert.equal(
    isLongRunningCommandExecution(
      { ...command("young-snapshot", "inProgress", "pid-5"), createdAtMs: nowMs - 2_000 },
      nowMs,
    ),
    false,
  );
  assert.equal(
    isLongRunningCommandExecution(
      { ...command("custom", "running", "pid-6"), startedAtMs: nowMs - 3_000 },
      nowMs,
      2_000,
    ),
    true,
  );
  assert.equal(
    commandExecutionStartedAtMs({
      ...command("prefer-started", "running", "pid-7"),
      startedAtMs: 20,
      createdAtMs: 10,
    }),
    20,
  );
});


test("only a running command still inside the wait window keeps the panel clock ticking", () => {
  const nowMs = 100_000;
  const young = { ...command("young", "running", "pid-1"), startedAtMs: nowMs - 1_000 };
  const old = { ...command("old", "running", "pid-2"), startedAtMs: nowMs - 60_000 };
  const done = { ...command("done", "completed", "pid-3"), startedAtMs: nowMs - 1_000 };

  assert.equal(
    hasYoungRunningCommandExecution({ activeCommandItems: [young, old] }, nowMs),
    true,
  );
  assert.equal(
    hasYoungRunningCommandExecution({ activeCommandItems: [old] }, nowMs),
    false,
  );
  assert.equal(
    hasYoungRunningCommandExecution({ activeCommandItems: [done] }, nowMs),
    false,
  );
  assert.equal(
    hasYoungRunningCommandExecution({ activeCommandItems: [young] }, nowMs + 9_000),
    false,
  );
  assert.equal(hasYoungRunningCommandExecution(null, nowMs), false);
});
