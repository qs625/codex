const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");

const shared = require("./terminalShellShared.cjs");

test("terminal shell shared constants keep their documented values", () => {
  assert.equal(shared.MAX_PENDING_TERMINAL_NOTIFICATIONS, 4096);
  assert.equal(
    shared.CLOSED_CONNECTION_ERROR,
    "Cloud thread connection closed; reconnect to continue using the terminal.",
  );
  assert.equal(
    shared.REMOTE_NOT_CONNECTED_MESSAGE,
    "Cloud thread connection is not open; reconnect and retry.",
  );
});

test("normalizeTerminalSize clamps and defaults rows and cols", () => {
  assert.deepEqual(shared.normalizeTerminalSize(undefined), {
    rows: 24,
    cols: 80,
  });
  assert.deepEqual(shared.normalizeTerminalSize({ rows: 0, cols: 0 }), {
    rows: 24,
    cols: 80,
  });
  assert.deepEqual(shared.normalizeTerminalSize({ rows: 99999, cols: -4 }), {
    rows: 65535,
    cols: 1,
  });
  assert.deepEqual(shared.normalizeTerminalSize({ rows: "31", cols: 120.6 }), {
    rows: 31,
    cols: 121,
  });
});

test("candidateProcessIdIsPlaceholder only matches a non-empty equal id", () => {
  assert.equal(shared.candidateProcessIdIsPlaceholder("call-1", "call-1"), true);
  assert.equal(shared.candidateProcessIdIsPlaceholder("call-1", "call-2"), false);
  assert.equal(shared.candidateProcessIdIsPlaceholder("", ""), false);
  assert.equal(shared.candidateProcessIdIsPlaceholder(null, "call-1"), false);
});

test("terminalControlTarget picks the panel thread for user tabs and the tab thread for model tabs", () => {
  const resumeTokens = new Map([["shell-1", "resume-1"]]);
  const panel = { threadId: "thread-a", userTerminalResumeTokens: resumeTokens };
  const userTab = {
    sessionId: "user:shell-1",
    generation: "g1",
    origin: "user",
    threadId: null,
    commandItemId: null,
    processId: "shell-1",
  };
  assert.equal(shared.terminalControlThreadId(panel, userTab), "thread-a");
  assert.deepEqual(shared.terminalControlTarget(panel, userTab), {
    sessionId: "user:shell-1",
    generation: "g1",
    origin: "user",
    threadId: "thread-a",
    commandItemId: null,
    processId: "shell-1",
    resumeToken: "resume-1",
  });

  const modelTab = {
    sessionId: "model:thread-b:call-1:call-1",
    generation: "call-1",
    origin: "model",
    threadId: "thread-b",
    commandItemId: "call-1",
    processId: "call-1",
  };
  assert.equal(shared.terminalControlThreadId(panel, modelTab), "thread-b");
  assert.deepEqual(shared.terminalControlTarget(panel, modelTab), {
    sessionId: "model:thread-b:call-1:call-1",
    generation: "call-1",
    origin: "model",
    threadId: "thread-b",
    commandItemId: "call-1",
    processId: "call-1",
    resumeToken: null,
  });
});

test("electron shells consume the shared constants instead of redefining them", () => {
  const main = readFileSync(join(__dirname, "main.cjs"), "utf8");
  const terminalTransport = readFileSync(
    join(__dirname, "terminalTransport.cjs"),
    "utf8",
  );
  const workspaceConfigTransport = readFileSync(
    join(__dirname, "workspaceConfigTransport.cjs"),
    "utf8",
  );
  for (const [name, source] of [
    ["main.cjs", main],
    ["terminalTransport.cjs", terminalTransport],
    ["workspaceConfigTransport.cjs", workspaceConfigTransport],
  ]) {
    assert.match(source, /require\("\.\/terminalShellShared\.cjs"\)/, name);
    assert.doesNotMatch(
      source,
      /const (?:MAX_PENDING_TERMINAL_NOTIFICATIONS|CLOSED_CONNECTION_ERROR|REMOTE_NOT_CONNECTED_MESSAGE) =/,
      name,
    );
  }
  assert.doesNotMatch(main, /function normalizeTerminalSize\(/);
  assert.doesNotMatch(main, /function candidateProcessIdIsPlaceholder\(/);
  assert.doesNotMatch(main, /function terminalControlThreadId\(/);
  assert.doesNotMatch(main, /function terminalControlTarget\(/);
});

test("cacheTerminalNotification stores deltas and clears completed commands", () => {
  const { commandOutputCache } = require("./terminalPanel.cjs").createTerminalPanelState();
  const owner = { commandOutputCache };
  shared.cacheTerminalNotification(owner, {
    method: "item/commandExecution/outputDelta",
    params: {
      threadId: "t1",
      itemId: "c1",
      deltaBase64: Buffer.from("hi").toString("base64"),
      sequence: 1,
    },
  });
  assert.ok(owner.commandOutputCache.size > 0);
  shared.cacheTerminalNotification(owner, {
    method: "item/completed",
    params: { threadId: "t1", item: { type: "commandExecution", id: "c1" } },
  });
  // Completion removes the cache entry for that command item.
  const after = [...owner.commandOutputCache.keys()];
  assert.equal(after.some((key) => key.includes("c1")), false);
});

test("terminalNotificationNeedsFallbackRefresh only matches a live model tab awaiting a session", () => {
  const state = require("./terminalPanel.cjs").createTerminalPanelState();
  const panel = { state };
  const notification = {
    method: "item/commandExecution/outputDelta",
    params: { threadId: "t1", itemId: "c1" },
  };
  assert.equal(shared.terminalNotificationNeedsFallbackRefresh(panel, notification), false);
  assert.equal(
    shared.terminalNotificationNeedsFallbackRefresh(panel, {
      method: "command/exec/outputDelta",
      params: { processId: "p1", generation: "g1" },
    }),
    false,
  );
});
