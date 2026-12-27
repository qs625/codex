const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");

const terminalPanel = require("./terminalPanel.cjs");
const terminalReplay = require("./terminalReplay.cjs");
const {
  MAX_TERMINAL_REPLAY_BYTES,
  MAX_DETACHED_TERMINAL_SESSIONS,
  addUserTerminal,
  appendCommandOutputCache,
  appendTerminalOutput,
  applyCommandOutputCacheToDescriptor,
  closeTerminalTab,
  commandFocusDescriptorForTerminalFocus,
  commandFocusDescriptorFromRequest,
  commandFocusDescriptorFromLiveSession,
  createTerminalPanelState,
  createTerminalRefreshScheduler,
  deleteCommandOutputCache,
  focusCommandTerminal,
  isTerminalRelevantNotification,
  liveCommandSessionForTerminalFocus,
  markTerminalExited,
  markTerminalTabsLostForThread,
  mergeTerminalSessions,
  activeUserResumeTokens,
  pruneInactiveUserResumeTokens,
  pruneLostUserResumeTokens,
  replayBufferFromDescriptor,
  setTerminalTabSize,
  selectTerminalTab,
  terminalSafeTruncatedReplay,
  terminalPanelSnapshot,
  terminalCommandItemKey,
  detachedKeyMatchesUserProcessId,
  terminalSessionKey,
  terminalTabNeedsLiveSessionRefresh,
  terminalTabsNeedLiveSessionRefresh,
  terminalTabSupports,
} = terminalPanel;

test("terminal panel preserves replay exports from the dedicated owner", () => {
  for (const name of [
    "MAX_TERMINAL_REPLAY_BYTES",
    "appendCommandOutputCache",
    "appendTerminalOutput",
    "applyCommandOutputCacheToDescriptor",
    "deleteCommandOutputCache",
    "replayBufferFromDescriptor",
    "terminalSafeTruncatedReplay",
  ]) {
    assert.equal(terminalPanel[name], terminalReplay[name]);
  }

  const source = readFileSync(
    join(__dirname, "terminalPanel.cjs"),
    "utf8",
  );
  assert.doesNotMatch(source, /> MAX_TERMINAL_REPLAY_BYTES/);
});

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, resolve, reject };
}

function descriptor(overrides = {}) {
  return {
    sessionId: "model:thread:call:42",
    generation: "call",
    origin: "model",
    threadId: "thread",
    commandItemId: "call",
    processId: "42",
    title: "shell",
    cwd: "/tmp",
    replayBase64: null,
    replayTruncated: false,
    replayThroughSequence: 0,
    canResize: true,
    canWrite: true,
    canTerminate: true,
    ...overrides,
  };
}

function replayBufferForTab(tab) {
  const snapshot = terminalPanelSnapshot({
    activeTabId: tab.id,
    tabs: [tab],
    detachedSessionKeys: new Set(),
  });
  return Buffer.from(snapshot.tabs[0].replayBase64, "base64");
}

test("terminal notification routing accepts every command state and cache event", () => {
  for (const notification of [
    { method: "command/exec/started" },
    { method: "command/exec/outputDelta" },
    { method: "command/exec/exited" },
    { method: "item/commandExecution/outputDelta" },
    {
      method: "item/started",
      params: { item: { type: "commandExecution" } },
    },
    {
      method: "item/completed",
      params: { item: { type: "commandExecution" } },
    },
  ]) {
    assert.equal(
      isTerminalRelevantNotification(notification),
      true,
      notification.method,
    );
  }
});

test("terminal fallback refresh scheduler coalesces bursts into one trailing refresh", async () => {
  let now = 0;
  const timers = [];
  const refreshes = [];
  const scheduler = createTerminalRefreshScheduler({
    cooldownMs: 250,
    now: () => now,
    setTimer: (callback, delay) => {
      const timer = { callback, delay, cleared: false };
      timers.push(timer);
      return timer;
    },
    clearTimer: (timer) => {
      timer.cleared = true;
    },
    refresh: (threadId) => {
      const pending = deferred();
      refreshes.push({ threadId, pending });
      return pending.promise;
    },
  });

  scheduler.request("thread-a");
  scheduler.request("thread-a");
  scheduler.request("thread-a");
  assert.equal(refreshes.length, 1);

  refreshes[0].pending.resolve();
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(timers.length, 1);
  assert.equal(timers[0].delay, 250);

  now = 250;
  timers[0].callback();
  assert.equal(refreshes.length, 2);
  assert.deepEqual(
    refreshes.map(({ threadId }) => threadId),
    ["thread-a", "thread-a"],
  );

  refreshes[1].pending.resolve();
  await Promise.resolve();
  scheduler.dispose();
});

test("terminal fallback refresh scheduler preserves cooldown after a completed refresh", async () => {
  let now = 0;
  const timers = [];
  const refreshes = [];
  const scheduler = createTerminalRefreshScheduler({
    cooldownMs: 250,
    now: () => now,
    setTimer: (callback, delay) => {
      const timer = { callback, delay };
      timers.push(timer);
      return timer;
    },
    clearTimer: () => {},
    refresh: (threadId) => {
      refreshes.push(threadId);
    },
  });

  scheduler.request("thread-a");
  await Promise.resolve();
  await Promise.resolve();
  now = 100;
  scheduler.request("thread-a");

  assert.deepEqual(refreshes, ["thread-a"]);
  assert.equal(timers.length, 1);
  assert.equal(timers[0].delay, 150);

  now = 250;
  timers[0].callback();
  await Promise.resolve();
  assert.deepEqual(refreshes, ["thread-a", "thread-a"]);
  scheduler.dispose();
});

test("terminal fallback refresh scheduler isolates thread cooldowns", () => {
  const refreshes = [];
  const scheduler = createTerminalRefreshScheduler({
    refresh: (threadId) => {
      refreshes.push(threadId);
      return new Promise(() => {});
    },
  });

  scheduler.request("thread-a");
  scheduler.request("thread-b");

  assert.deepEqual(refreshes, ["thread-a", "thread-b"]);
  scheduler.dispose();
});

test("terminal fallback refresh scheduler cancels a trailing refresh on command completion", async () => {
  let now = 0;
  const timers = [];
  const refreshes = [];
  const scheduler = createTerminalRefreshScheduler({
    cooldownMs: 250,
    now: () => now,
    setTimer: (callback, delay) => {
      const timer = { callback, delay, cleared: false };
      timers.push(timer);
      return timer;
    },
    clearTimer: (timer) => {
      timer.cleared = true;
    },
    refresh: (threadId) => {
      refreshes.push(threadId);
    },
  });

  scheduler.request("thread-a");
  await Promise.resolve();
  await Promise.resolve();
  now = 100;
  scheduler.request("thread-a");
  scheduler.cancel("thread-a");

  assert.equal(timers.length, 1);
  assert.equal(timers[0].cleared, true);
  assert.deepEqual(refreshes, ["thread-a"]);
  scheduler.dispose();
});

test("terminal notification routing rejects unrelated and non-command items", () => {
  for (const notification of [
    null,
    {},
    { method: "thread/status/changed" },
    { method: "turn/completed" },
    { method: "item/started", params: { item: { type: "userMessage" } } },
    {
      method: "item/completed",
      params: { item: { type: "agentMessage" } },
    },
  ]) {
    assert.equal(
      isTerminalRelevantNotification(notification),
      false,
      notification?.method,
    );
  }
});

test("terminal routing caches before filtering panels and preserves global delivery", () => {
  const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");
  const routeStart = mainSource.indexOf(
    "function routeTerminalNotification(notification)",
  );
  const routeEnd = mainSource.indexOf(
    "function applyTerminalNotification(",
    routeStart,
  );
  const routeSource = mainSource.slice(routeStart, routeEnd);
  const listenerStart = mainSource.indexOf('appServerClient.on("notification"');
  const listenerEnd = mainSource.indexOf(
    'appServerClient.on("request"',
    listenerStart,
  );
  const listenerSource = mainSource.slice(listenerStart, listenerEnd);
  const requestEnd = mainSource.indexOf(
    'appServerClient.on("status"',
    listenerEnd,
  );
  const requestSource = mainSource.slice(listenerEnd, requestEnd);

  assert.notEqual(routeStart, -1);
  assert.notEqual(routeEnd, -1);
  assert.notEqual(listenerStart, -1);
  assert.notEqual(listenerEnd, -1);
  assert.notEqual(requestEnd, -1);
  assert.match(
    routeSource,
    /cacheTerminalNotification\(\{ commandOutputCache \}, notification\)/,
  );
  assert.match(routeSource, /isTerminalRelevantNotification\(notification\)/);
  assert.match(routeSource, /terminalPanels\(\)/);
  assert.ok(
    routeSource.indexOf("cacheTerminalNotification({ commandOutputCache }") <
      routeSource.indexOf("isTerminalRelevantNotification(notification)"),
  );
  assert.ok(
    routeSource.indexOf("isTerminalRelevantNotification(notification)") <
      routeSource.indexOf("terminalPanels()"),
  );
  assert.match(listenerSource, /normalizeNotification\(notification\)/);
  assert.match(listenerSource, /routeTerminalNotification/);
  assert.match(
    listenerSource,
    /normalizedNotification\.method === "command\/exec\/started"/,
  );
  assert.ok(
    listenerSource.indexOf("normalizeNotification(notification)") <
      listenerSource.indexOf(
        "routeTerminalNotification(normalizedNotification)",
      ),
  );
  assert.ok(
    listenerSource.indexOf(
      "routeTerminalNotification(normalizedNotification)",
    ) <
      listenerSource.indexOf(
        'normalizedNotification.method === "command/exec/started"',
      ),
  );
  assert.ok(
    listenerSource.indexOf(
      'normalizedNotification.method === "command/exec/started"',
    ) < listenerSource.indexOf('broadcast("codex:notification"'),
  );
  assert.match(listenerSource, /broadcast\("codex:notification"/);
  assert.doesNotMatch(listenerSource, /isTerminalRelevantNotification/);
  assert.doesNotMatch(requestSource, /isClientRelaunchNotification\(request\)/);
  // Client tools now ship through the morpheus_browser MCP server, so the
  // request listener no longer intercepts item/tool/call for artifacts.
  assert.doesNotMatch(requestSource, /isArtifactToolCall\(request\)/);
  assert.match(requestSource, /isApprovalServerRequest\(request\)/);
  assert.match(
    mainSource,
    /request\?\.method === "mcpServer\/elicitation\/request"/,
  );
  assert.ok(
    requestSource.indexOf("isApprovalServerRequest(request)") <
      requestSource.indexOf('broadcast("codex:request"'),
  );
});

test("merge restores live sessions and marks missing sessions lost", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(state, [descriptor()], "thread");
  assert.equal(state.tabs[0].status, "running");
  mergeTerminalSessions(state, [], "thread");
  assert.equal(state.tabs[0].status, "lost");
});

test("merge preserves live terminal size for width-sensitive replay", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [
      descriptor({
        replayBase64: Buffer.from("progress\rnext").toString("base64"),
        size: { rows: 31, cols: 97 },
      }),
    ],
    "thread",
  );

  assert.deepEqual(state.tabs[0].size, { rows: 31, cols: 97 });
  assert.deepEqual(terminalPanelSnapshot(state).tabs[0].size, {
    rows: 31,
    cols: 97,
  });

  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:42",
        size: { rows: 33, cols: 101 },
      }),
    ],
    "thread",
  );
  assert.deepEqual(state.tabs[0].size, { rows: 33, cols: 101 });
});

test("terminal resize updates tab size metadata used by future replay", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [descriptor({ size: { rows: 24, cols: 80 } })],
    "thread",
  );
  const tab = state.tabs[0];

  assert.equal(setTerminalTabSize(tab, { rows: 35, cols: 118 }), true);
  assert.deepEqual(tab.size, { rows: 35, cols: 118 });
  assert.deepEqual(terminalPanelSnapshot(state).tabs[0].size, {
    rows: 35,
    cols: 118,
  });
  assert.equal(setTerminalTabSize(tab, { rows: 0, cols: 0 }), false);
  assert.deepEqual(tab.size, { rows: 35, cols: 118 });
});

test("truncated terminal replay starts after a partial carriage-return progress line", () => {
  const replay = Buffer.from(
    "buildkit partial progress that lost its leading cursor state\r#20 DONE 0.2s\n#21 [stage-1 5/6] RUN printf '%s\\n'\n",
  );

  assert.equal(
    terminalSafeTruncatedReplay(replay).toString(),
    "#20 DONE 0.2s\n#21 [stage-1 5/6] RUN printf '%s\\n'\n",
  );
});

test("truncated terminal replay drops a wrapped leading line before later newlines", () => {
  const wrappedTail = Buffer.from(
    "ps/group-manager-bot/fly.toml\n#20 DONE 0.2s\n#21 [stage-1 5/6] RUN printf '%s\\n'\n",
  );
  const tab = focusCommandTerminal(
    createTerminalPanelState(),
    descriptor({
      replayBase64: wrappedTail.toString("base64"),
      replayTruncated: true,
      replayThroughSequence: 12,
    }),
  );

  assert.equal(
    replayBufferForTab(tab).toString(),
    "#20 DONE 0.2s\n#21 [stage-1 5/6] RUN printf '%s\\n'\n",
  );
  assert.equal(tab.replayTruncated, true);
  assert.equal(tab.lastSequence, 12);
});

test("complete terminal replay preserves carriage returns and wrapped lines", () => {
  const completeReplay = Buffer.from(
    "#20 [stage-1 4/6] RUN mkdir -p /app-runtime/apps/group-manager-bot\r#20 DONE 0.2s\n",
  );

  assert.equal(
    replayBufferFromDescriptor({
      replayBase64: completeReplay.toString("base64"),
      replayTruncated: false,
    }).toString(),
    completeReplay.toString(),
  );
});

test("truncated command output cache hydrate starts replay at a terminal boundary", () => {
  const state = createTerminalPanelState();
  appendCommandOutputCache(
    state,
    "thread",
    "call",
    Buffer.from("partial wrapped docker output\n#22 DONE 0.4s\n").toString(
      "base64",
    ),
    7,
  );
  const descriptorWithCache = applyCommandOutputCacheToDescriptor(
    state,
    commandFocusDescriptorFromRequest({
      threadId: "thread",
      commandItemId: "call",
      processId: "42",
      command: "docker build",
      cwd: "/repo",
      status: "running",
    }),
  );

  assert.equal(descriptorWithCache.replayTruncated, true);
  const tab = focusCommandTerminal(state, descriptorWithCache);

  assert.equal(replayBufferForTab(tab).toString(), "#22 DONE 0.4s\n");
  assert.equal(tab.lastSequence, 7);
});

test("output sequence is idempotent and reports gaps", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(state, [descriptor()], "thread");
  const tab = state.tabs[0];
  assert.equal(
    appendTerminalOutput(tab, Buffer.from("a").toString("base64"), 1),
    true,
  );
  assert.equal(
    appendTerminalOutput(tab, Buffer.from("a").toString("base64"), 1),
    false,
  );
  assert.equal(
    appendTerminalOutput(tab, Buffer.from("c").toString("base64"), 3),
    true,
  );
  assert.equal(tab.hasSequenceGap, true);
  assert.equal(
    Buffer.from(
      terminalPanelSnapshot(state).tabs[0].replayBase64,
      "base64",
    ).toString(),
    "ac",
  );
});

test("bounded replay retains the newest bytes and close only detaches", () => {
  const state = createTerminalPanelState();
  const tab = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:one",
      generation: "one",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "one",
    }),
  );
  appendTerminalOutput(
    tab,
    Buffer.alloc(MAX_TERMINAL_REPLAY_BYTES + 5, "x").toString("base64"),
    null,
  );
  assert.equal(replayBufferForTab(tab).length, MAX_TERMINAL_REPLAY_BYTES);
  assert.equal(tab.replayTruncated, true);
  assert.equal(closeTerminalTab(state, tab.id), true);
  assert.equal(state.tabs.length, 0);
  mergeTerminalSessions(state, [
    descriptor({
      sessionId: "user:one",
      generation: "one",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "one",
    }),
  ]);
  assert.equal(state.tabs.length, 0);
});

test("bounded replay appends 10 MiB without cumulative materialization", () => {
  const state = createTerminalPanelState();
  const tab = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:bounded",
      generation: "bounded",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "bounded",
    }),
  );
  const deltaBase64 = Buffer.alloc(1024, 0xab).toString("base64");
  const originalConcat = Buffer.concat;
  let concatCalls = 0;
  let materializedBytes = 0;
  Buffer.concat = (chunks, totalLength) => {
    concatCalls += 1;
    materializedBytes +=
      totalLength ?? chunks.reduce((sum, chunk) => sum + chunk.length, 0);
    return originalConcat(chunks, totalLength);
  };
  try {
    for (let sequence = 1; sequence <= 10 * 1024; sequence += 1) {
      assert.equal(
        appendTerminalOutput(tab, deltaBase64, sequence),
        true,
      );
    }
    assert.equal(concatCalls, 0);
    assert.equal(materializedBytes, 0);

    const replay = replayBufferForTab(tab);
    assert.equal(replay.length, MAX_TERMINAL_REPLAY_BYTES);
    assert.equal(concatCalls, 1);
    assert.equal(materializedBytes, MAX_TERMINAL_REPLAY_BYTES);
  } finally {
    Buffer.concat = originalConcat;
  }
});

test("bounded replay preserves binary split bytes and a large-chunk tail", () => {
  const state = createTerminalPanelState();
  const tab = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:binary",
      generation: "binary",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "binary",
    }),
  );
  const prefix = Buffer.from([0xf0, 0x9f]);
  const suffix = Buffer.from([0x92, 0xa9, 0x00, 0xff]);
  appendTerminalOutput(tab, prefix.toString("base64"), 1);
  appendTerminalOutput(tab, suffix.toString("base64"), 2);
  assert.deepEqual(replayBufferForTab(tab), Buffer.concat([prefix, suffix]));

  const oversized = Buffer.alloc(MAX_TERMINAL_REPLAY_BYTES + 17, 0x42);
  oversized.fill(0x24, 0, 17);
  appendTerminalOutput(tab, oversized.toString("base64"), 3);
  assert.deepEqual(
    replayBufferForTab(tab),
    oversized.subarray(oversized.length - MAX_TERMINAL_REPLAY_BYTES),
  );
  assert.equal(tab.replayTruncated, true);
});

test("bounded replay keeps exact cap untruncated and trims a partial head", () => {
  const state = createTerminalPanelState();
  const tab = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:partial-head",
      generation: "partial-head",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "partial-head",
    }),
  );
  const exactCap = Buffer.alloc(MAX_TERMINAL_REPLAY_BYTES, 0x61);
  appendTerminalOutput(tab, exactCap.toString("base64"), 1);
  assert.equal(replayBufferForTab(tab).length, MAX_TERMINAL_REPLAY_BYTES);
  assert.equal(tab.replayTruncated, false);

  const suffix = Buffer.from([1, 2, 3, 4, 5]);
  appendTerminalOutput(tab, suffix.toString("base64"), 2);
  const replay = replayBufferForTab(tab);
  assert.equal(replay.length, MAX_TERMINAL_REPLAY_BYTES);
  assert.deepEqual(
    replay.subarray(0, MAX_TERMINAL_REPLAY_BYTES - suffix.length),
    exactCap.subarray(suffix.length),
  );
  assert.deepEqual(replay.subarray(-suffix.length), suffix);
  assert.equal(tab.replayTruncated, true);
});

test("snapshot watermark replaces older deltas and rejects duplicates", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(state, [descriptor()], "thread");
  const tab = state.tabs[0];
  appendTerminalOutput(tab, Buffer.from("old").toString("base64"), 1);
  appendTerminalOutput(tab, Buffer.from("gap").toString("base64"), 3);
  assert.equal(tab.hasSequenceGap, true);

  mergeTerminalSessions(
    state,
    [
      descriptor({
        replayBase64: Buffer.from("snapshot").toString("base64"),
        replayThroughSequence: 3,
      }),
    ],
    "thread",
  );

  assert.equal(tab.lastSequence, 3);
  assert.equal(tab.hasSequenceGap, false);
  assert.equal(replayBufferForTab(tab).toString(), "snapshot");
  assert.equal(
    appendTerminalOutput(tab, Buffer.from("duplicate").toString("base64"), 3),
    false,
  );
  assert.equal(
    appendTerminalOutput(tab, Buffer.from("+delta").toString("base64"), 4),
    true,
  );
  assert.equal(replayBufferForTab(tab).toString(), "snapshot+delta");
});

test("server generation replaces the optimistic user terminal identity", () => {
  const state = createTerminalPanelState();
  const tab = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:one",
      generation: "one",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "one",
    }),
  );

  mergeTerminalSessions(state, [
    descriptor({
      sessionId: "user:one",
      generation: "runtime-generation",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "one",
    }),
  ]);

  assert.equal(state.tabs.length, 1);
  assert.equal(tab.generation, "runtime-generation");
  assert.equal(tab.status, "running");
});

test("user terminal titles stay neutral while model command titles keep text", () => {
  const state = createTerminalPanelState();
  const userTab = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:neutral",
      generation: "neutral",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "neutral",
      title: "",
    }),
  );
  const legacyUserTab = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:legacy",
      generation: "legacy",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "legacy",
      title: "fish",
    }),
  );
  const untitledState = createTerminalPanelState();
  const untitledUserTab = addUserTerminal(
    untitledState,
    descriptor({
      sessionId: "user:untitled",
      generation: "untitled",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "untitled",
      title: undefined,
    }),
  );
  mergeTerminalSessions(state, [descriptor({ title: "pnpm test" })], "thread");

  assert.equal(userTab.title, "");
  assert.equal(untitledUserTab.title, "");
  assert.equal(
    legacyUserTab.title,
    "fish",
    "pre-existing shell-name titles must stay readable instead of throwing",
  );
  assert.equal(
    state.tabs.find((tab) => tab.origin === "model").title,
    "pnpm test",
  );
});

test("new user shells are created without a shell-derived title", () => {
  const source = readFileSync(join(__dirname, "main.cjs"), "utf8");
  const createStart = source.indexOf('ipcMain.handle("codex:terminal:create"');
  const createEnd = source.indexOf(
    'ipcMain.handle("codex:terminal:select"',
    createStart,
  );
  assert.ok(createStart > 0 && createEnd > createStart);
  const createSource = source.slice(createStart, createEnd);

  assert.doesNotMatch(createSource, /path\.basename\(command\[0\]\)/);
  assert.match(createSource, /title: "",/);
});

test("focusing a non-PTY command creates a read-only output tab", () => {
  const state = createTerminalPanelState();
  const tab = focusCommandTerminal(
    state,
    descriptor({
      sessionId: "command:thread:call",
      processId: "call",
      replayBase64: Buffer.from("output").toString("base64"),
      canResize: false,
      canWrite: false,
      canTerminate: false,
    }),
  );

  assert.equal(tab.readOnlyOutput, true);
  assert.equal(tab.canResize, false);
  assert.equal(tab.canWrite, false);
  assert.equal(tab.canTerminate, false);
  assert.equal(terminalTabSupports(tab, "write"), false);
  assert.equal(terminalTabSupports(tab, "resize"), false);
  assert.equal(terminalTabSupports(tab, "terminate"), false);
  assert.equal(replayBufferForTab(tab).toString(), "output");
  assert.equal(state.activeTabId, tab.id);

  mergeTerminalSessions(state, [], "thread");
  assert.equal(tab.status, "running");
});

test("focusing an existing model terminal reuses and selects its tab", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(state, [descriptor()], "thread");
  const existing = state.tabs[0];

  const tab = focusCommandTerminal(
    state,
    descriptor({
      sessionId: "command:thread:call",
      canResize: false,
      canWrite: false,
      canTerminate: false,
    }),
  );

  assert.equal(tab, existing);
  assert.equal(state.tabs.length, 1);
  assert.equal(state.activeTabId, existing.id);
  assert.equal(existing.readOnlyOutput, undefined);
  assert.equal(terminalTabSupports(existing, "write"), true);
  assert.equal(terminalTabSupports(existing, "resize"), true);
  assert.equal(terminalTabSupports(existing, "terminate"), true);
});

test("command output cache hydrates focused running command replay", () => {
  const state = createTerminalPanelState();
  appendCommandOutputCache(
    state,
    "thread",
    "call",
    Buffer.from("first\n").toString("base64"),
    1,
  );
  appendCommandOutputCache(
    state,
    "thread",
    "call",
    Buffer.from("second\n").toString("base64"),
    2,
  );

  const descriptorWithCache = applyCommandOutputCacheToDescriptor(
    state,
    commandFocusDescriptorFromRequest({
      threadId: "thread",
      commandItemId: "call",
      processId: "42",
      command: "npm test",
      cwd: "/repo",
      status: "running",
    }),
  );
  const tab = focusCommandTerminal(state, descriptorWithCache);

  assert.equal(replayBufferForTab(tab).toString(), "first\nsecond\n");
  assert.equal(tab.lastSequence, 2);
  assert.equal(tab.canResize, false);
});

test("command output cache can be shared before terminal panel opens", () => {
  const sharedCache = new Map();
  const notificationOnlyState = { commandOutputCache: sharedCache };
  appendCommandOutputCache(
    notificationOnlyState,
    "thread",
    "call",
    Buffer.from("cached before open\n").toString("base64"),
    1,
  );

  const state = createTerminalPanelState(sharedCache);
  const descriptorWithCache = applyCommandOutputCacheToDescriptor(
    state,
    commandFocusDescriptorFromRequest({
      threadId: "thread",
      commandItemId: "call",
      processId: "42",
      command: "npm test",
      cwd: "/repo",
      status: "running",
    }),
  );
  const tab = focusCommandTerminal(state, descriptorWithCache);

  assert.equal(replayBufferForTab(tab).toString(), "cached before open\n");
});

test("command output cache marks tail-only hydrate truncated", () => {
  const state = createTerminalPanelState();
  appendCommandOutputCache(
    state,
    "thread",
    "call",
    Buffer.from("tail only\n").toString("base64"),
    3,
  );

  const descriptorWithCache = applyCommandOutputCacheToDescriptor(
    state,
    commandFocusDescriptorFromRequest({
      threadId: "thread",
      commandItemId: "call",
      processId: "42",
      command: "npm test",
      cwd: "/repo",
      status: "running",
    }),
  );

  assert.equal(
    Buffer.from(descriptorWithCache.replayBase64, "base64").toString(),
    "tail only\n",
  );
  assert.equal(descriptorWithCache.replayTruncated, true);
});

test("focused command replay keeps descriptor when cache is not newer", () => {
  const state = createTerminalPanelState();
  appendCommandOutputCache(
    state,
    "thread",
    "call",
    Buffer.from("cached\n").toString("base64"),
    1,
  );

  const descriptorWithCache = applyCommandOutputCacheToDescriptor(state, {
    ...descriptor({
      sessionId: "command:thread:call",
      processId: "42",
      replayBase64: Buffer.from("live\n").toString("base64"),
      replayThroughSequence: 1,
    }),
    canWrite: false,
    canTerminate: false,
  });

  assert.equal(
    Buffer.from(descriptorWithCache.replayBase64, "base64").toString(),
    "live\n",
  );
  assert.equal(descriptorWithCache.replayThroughSequence, 1);
});

test("focused command replay appends contiguous cache after descriptor", () => {
  const state = createTerminalPanelState();
  appendCommandOutputCache(
    state,
    "thread",
    "call",
    Buffer.from("tail\n").toString("base64"),
    3,
  );

  const descriptorWithCache = applyCommandOutputCacheToDescriptor(state, {
    ...descriptor({
      sessionId: "command:thread:call",
      processId: "42",
      replayBase64: Buffer.from("head\n").toString("base64"),
      replayThroughSequence: 2,
    }),
    canWrite: false,
    canTerminate: false,
  });

  assert.equal(
    Buffer.from(descriptorWithCache.replayBase64, "base64").toString(),
    "head\ntail\n",
  );
  assert.equal(descriptorWithCache.replayThroughSequence, 3);
});

test("focused command replay bounds a contiguous descriptor and cache merge", () => {
  const state = createTerminalPanelState();
  const descriptorReplay = Buffer.alloc(
    Math.floor(MAX_TERMINAL_REPLAY_BYTES * 0.75),
    0x61,
  );
  const cacheReplay = Buffer.alloc(
    Math.floor(MAX_TERMINAL_REPLAY_BYTES * 0.75),
    0x62,
  );
  appendCommandOutputCache(
    state,
    "thread",
    "call",
    cacheReplay.toString("base64"),
    3,
  );

  const merged = applyCommandOutputCacheToDescriptor(
    state,
    descriptor({
      replayBase64: descriptorReplay.toString("base64"),
      replayThroughSequence: 2,
    }),
  );
  const replay = Buffer.from(merged.replayBase64, "base64");

  assert.equal(replay.length, MAX_TERMINAL_REPLAY_BYTES);
  assert.equal(merged.replayTruncated, true);
  assert.deepEqual(
    replay.subarray(0, MAX_TERMINAL_REPLAY_BYTES - cacheReplay.length),
    descriptorReplay.subarray(
      descriptorReplay.length -
        (MAX_TERMINAL_REPLAY_BYTES - cacheReplay.length),
    ),
  );
  assert.deepEqual(replay.subarray(-cacheReplay.length), cacheReplay);
  assert.equal(merged.replayThroughSequence, 3);
});

test("focused command replay rejects non-contiguous newer cache over descriptor", () => {
  const state = createTerminalPanelState();
  appendCommandOutputCache(
    state,
    "thread",
    "call",
    Buffer.from("late\n").toString("base64"),
    4,
  );

  const descriptorWithCache = applyCommandOutputCacheToDescriptor(state, {
    ...descriptor({
      sessionId: "command:thread:call",
      processId: "42",
      replayBase64: Buffer.from("head\n").toString("base64"),
      replayThroughSequence: 2,
    }),
    canWrite: false,
    canTerminate: false,
  });

  assert.equal(
    Buffer.from(descriptorWithCache.replayBase64, "base64").toString(),
    "head\n",
  );
  assert.equal(descriptorWithCache.replayThroughSequence, 2);
});

test("command output cache can be deleted after command completion", () => {
  const state = createTerminalPanelState();
  appendCommandOutputCache(
    state,
    "thread",
    "call",
    Buffer.from("output\n").toString("base64"),
    1,
  );

  assert.equal(deleteCommandOutputCache(state, "thread", "call"), true);
  const descriptorWithCache = applyCommandOutputCacheToDescriptor(
    state,
    commandFocusDescriptorFromRequest({
      threadId: "thread",
      commandItemId: "call",
      processId: "42",
      command: "npm test",
      cwd: "/repo",
      status: "running",
    }),
  );

  assert.equal(descriptorWithCache.replayBase64, null);
});

test("live command session keeps focus available when active snapshot is stale", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:42",
        commandItemId: "call",
        processId: "42",
        title: "npm test",
        cwd: "/repo",
      }),
    ],
    "thread",
  );
  const command = {
    threadId: "thread",
    commandItemId: "call",
    processId: "stale-renderer-process",
  };

  const session = liveCommandSessionForTerminalFocus(state, command);
  assert.equal(session, state.tabs[0]);
  assert.deepEqual(
    commandFocusDescriptorForTerminalFocus(command, session, {
      liveSessionRefreshed: true,
    }),
    commandFocusDescriptorFromLiveSession(command, session),
  );
  const tab = focusCommandTerminal(
    state,
    commandFocusDescriptorFromLiveSession(command, session),
  );

  assert.equal(tab, state.tabs[0]);
  assert.equal(state.tabs.length, 1);
  assert.equal(state.activeTabId, tab.id);
  assert.equal(tab.readOnlyOutput, undefined);
});

test("background command output does not select or focus the command tab", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(state, [descriptor()], "thread");
  const commandTab = state.tabs[0];
  const shellTab = addUserTerminal(state, {
    sessionId: "user:local:process-1",
    generation: "process-1",
    origin: "user",
    threadId: null,
    commandItemId: null,
    processId: "process-1",
    title: "zsh",
    cwd: "/repo",
    replayBase64: null,
    replayTruncated: false,
    replayThroughSequence: 0,
    size: null,
    canResize: true,
    canWrite: true,
    canTerminate: true,
  });

  assert.equal(state.activeTabId, shellTab.id);
  assert.equal(
    appendTerminalOutput(
      commandTab,
      Buffer.from("tick\n").toString("base64"),
      1,
    ),
    true,
  );
  commandTab.backgroundActivity = state.activeTabId !== commandTab.id;

  assert.equal(state.activeTabId, shellTab.id);
  assert.equal(commandTab.backgroundActivity, true);
  assert.equal(selectTerminalTab(state, commandTab.id), true);
  assert.equal(state.activeTabId, commandTab.id);
  assert.equal(commandTab.backgroundActivity, false);
});

test("live command session wins over request fallback descriptor", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:42",
        commandItemId: "call",
        processId: "42",
        title: "npm test",
        cwd: "/repo",
      }),
    ],
    "thread",
  );
  const command = {
    threadId: "thread",
    commandItemId: "call",
    processId: null,
  };
  const session = liveCommandSessionForTerminalFocus(state, command);

  assert.deepEqual(
    commandFocusDescriptorForTerminalFocus(command, session, {
      liveSessionRefreshed: true,
    }),
    commandFocusDescriptorFromLiveSession(command, session),
  );
});

test("live command session cannot prove focus when session refresh failed", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(state, [descriptor()], "thread");
  const command = {
    threadId: "thread",
    commandItemId: "call",
    processId: "42",
  };
  const session = liveCommandSessionForTerminalFocus(state, command);

  assert.equal(session, state.tabs[0]);
  assert.equal(
    commandFocusDescriptorForTerminalFocus(command, session, {
      liveSessionRefreshed: false,
    }),
    null,
  );
});

test("renderer live command summary proves focus when session refresh failed", () => {
  const command = {
    threadId: "thread",
    commandItemId: "call",
    processId: "stale-renderer-process",
    command: "npm test",
    cwd: "/repo",
    status: "running",
  };

  assert.deepEqual(
    commandFocusDescriptorForTerminalFocus(command, null, {
      liveSessionRefreshed: false,
    }),
    commandFocusDescriptorFromRequest(command),
  );
});

test("renderer live command summary proves focus without process id or live session", () => {
  const command = {
    threadId: "thread",
    commandItemId: "call",
    processId: null,
    command: "npm test",
    cwd: "/repo",
    status: "inProgress",
  };

  assert.deepEqual(
    commandFocusDescriptorForTerminalFocus(command, null, {
      liveSessionRefreshed: true,
    }),
    commandFocusDescriptorFromRequest(command),
  );
});

test("renderer completed command summary does not prove focus", () => {
  assert.equal(
    commandFocusDescriptorForTerminalFocus(
      {
        threadId: "thread",
        commandItemId: "call",
        processId: null,
        command: "npm test",
        cwd: "/repo",
        status: "completed",
      },
      null,
      { liveSessionRefreshed: true },
    ),
    null,
  );
});

test("terminal command focus does not read full thread history", () => {
  const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");
  const handlerStart = mainSource.indexOf(
    'ipcMain.handle("codex:terminal:focusCommand"',
  );
  const handlerEnd = mainSource.indexOf(
    'ipcMain.handle("codex:terminal:close"',
    handlerStart,
  );
  const handlerSource = mainSource.slice(handlerStart, handlerEnd);

  assert.notEqual(handlerStart, -1);
  assert.notEqual(handlerEnd, -1);
  assert.match(handlerSource, /refreshTerminalPanelSessions/);
  assert.doesNotMatch(handlerSource, /readThread/);
});

test("live session merge upgrades a read-only request fallback", () => {
  const state = createTerminalPanelState();
  const command = {
    threadId: "thread",
    commandItemId: "call",
    processId: "42",
    command: "npm test",
    cwd: "/repo",
    status: "running",
  };
  const fallback = focusCommandTerminal(
    state,
    commandFocusDescriptorFromRequest(command),
  );

  assert.equal(fallback.readOnlyOutput, true);

  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:42",
        commandItemId: "call",
        processId: "42",
        title: "npm test",
        cwd: "/repo",
      }),
    ],
    "thread",
  );

  assert.equal(state.tabs.length, 1);
  assert.equal(state.tabs[0], fallback);
  assert.equal(fallback.readOnlyOutput, undefined);
  assert.equal(fallback.canWrite, true);
  assert.equal(
    liveCommandSessionForTerminalFocus(state, {
      threadId: "thread",
      commandItemId: "call",
      processId: "42",
    }),
    fallback,
  );
});

test("live session merge upgrades read-only fallback with placeholder process id", () => {
  const state = createTerminalPanelState();
  const command = {
    threadId: "thread",
    commandItemId: "call",
    processId: null,
    command: "npm test",
    cwd: "/repo",
    status: "running",
  };
  const fallback = focusCommandTerminal(
    state,
    commandFocusDescriptorFromRequest(command),
  );

  assert.equal(fallback.processId, "call");
  assert.equal(fallback.readOnlyOutput, true);
  assert.equal(fallback.canResize, false);

  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:42",
        generation: "call",
        commandItemId: "call",
        processId: "42",
        title: "npm test",
        cwd: "/repo",
      }),
    ],
    "thread",
  );

  assert.equal(state.tabs.length, 1);
  assert.equal(state.tabs[0], fallback);
  assert.equal(state.activeTabId, fallback.id);
  assert.equal(fallback.sessionId, "model:thread:call:42");
  assert.equal(fallback.processId, "42");
  assert.equal(fallback.readOnlyOutput, undefined);
  assert.equal(fallback.canResize, true);
  assert.equal(terminalTabSupports(fallback, "resize"), true);
});

test("live session merge finds read-only fallback after unrelated tabs", () => {
  const state = createTerminalPanelState();
  addUserTerminal(
    state,
    descriptor({
      sessionId: "user:one",
      generation: "one",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "one",
    }),
  );
  const fallback = focusCommandTerminal(
    state,
    commandFocusDescriptorFromRequest({
      threadId: "thread",
      commandItemId: "call",
      processId: null,
      command: "npm test",
      cwd: "/repo",
      status: "running",
    }),
  );

  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:runtime-process",
        generation: "call",
        commandItemId: "call",
        processId: "runtime-process",
        title: "npm test",
        cwd: "/repo",
      }),
    ],
    "thread",
  );

  assert.equal(state.tabs.length, 2);
  assert.equal(state.tabs[1], fallback);
  assert.equal(fallback.sessionId, "model:thread:call:runtime-process");
  assert.equal(fallback.processId, "runtime-process");
  assert.equal(fallback.readOnlyOutput, undefined);
});

test("live session merge preserves tab-order priority over exact session matches", () => {
  const fallbackState = createTerminalPanelState();
  const fallback = focusCommandTerminal(
    fallbackState,
    commandFocusDescriptorFromRequest({
      threadId: "thread",
      commandItemId: "call",
      processId: null,
      command: "npm test",
      cwd: "/repo",
      status: "running",
    }),
  );
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:runtime-process",
        generation: "call",
        commandItemId: "call",
        processId: "runtime-process",
      }),
    ],
    "thread",
  );
  const exactSessionTab = state.tabs[0];
  state.tabs.unshift(fallback);

  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:runtime-process",
        generation: "call",
        commandItemId: "call",
        processId: "runtime-process",
      }),
    ],
    "thread",
  );

  assert.equal(state.tabs.length, 2);
  assert.equal(state.tabs[0], fallback);
  assert.equal(state.tabs[1], exactSessionTab);
  assert.equal(fallback.sessionId, "model:thread:call:runtime-process");
  assert.equal(fallback.readOnlyOutput, undefined);

  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:runtime-process",
        generation: "call",
        commandItemId: "call",
        processId: "runtime-process",
        replayBase64: Buffer.from("fresh\n").toString("base64"),
      }),
    ],
    "thread",
  );

  assert.equal(state.tabs.length, 2);
  assert.equal(replayBufferForTab(fallback).toString(), "fresh\n");
  assert.equal(replayBufferForTab(exactSessionTab).toString(), "");
});

test("live session merge does not reuse upgraded fallback for a second process", () => {
  const state = createTerminalPanelState();
  focusCommandTerminal(
    state,
    commandFocusDescriptorFromRequest({
      threadId: "thread",
      commandItemId: "call",
      processId: null,
      command: "npm test",
      cwd: "/repo",
      status: "running",
    }),
  );

  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:runtime-one",
        generation: "call",
        commandItemId: "call",
        processId: "runtime-one",
      }),
      descriptor({
        sessionId: "model:thread:call:runtime-two",
        generation: "call",
        commandItemId: "call",
        processId: "runtime-two",
      }),
    ],
    "thread",
  );

  assert.equal(state.tabs.length, 2);
  assert.equal(state.tabs[0].processId, "runtime-one");
  assert.equal(state.tabs[1].processId, "runtime-two");
});

test("read-only model command fallback requests live session refresh while output streams", () => {
  const state = createTerminalPanelState();
  const command = {
    threadId: "thread",
    commandItemId: "call",
    processId: null,
    command: "fly deploy",
    cwd: "/repo",
    status: "running",
  };
  const fallback = focusCommandTerminal(
    state,
    commandFocusDescriptorFromRequest(command),
  );

  assert.equal(fallback.processId, "call");
  assert.equal(fallback.readOnlyOutput, true);
  assert.equal(terminalTabNeedsLiveSessionRefresh(fallback), true);

  fallback.processId = "42";
  appendTerminalOutput(
    fallback,
    Buffer.from("==> Verifying app config\r").toString("base64"),
    1,
  );

  assert.equal(fallback.readOnlyOutput, true);
  assert.equal(terminalTabNeedsLiveSessionRefresh(fallback), true);

  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:42",
        generation: "call",
        commandItemId: "call",
        processId: "42",
        title: "fly deploy",
        cwd: "/repo",
      }),
    ],
    "thread",
  );

  assert.equal(state.tabs[0], fallback);
  assert.equal(fallback.readOnlyOutput, undefined);
  assert.equal(fallback.canResize, true);
  assert.equal(terminalTabNeedsLiveSessionRefresh(fallback), false);
});

test("one completed fallback does not hide another fallback refresh in the same thread", () => {
  const state = createTerminalPanelState();
  const first = focusCommandTerminal(
    state,
    commandFocusDescriptorFromRequest({
      threadId: "thread",
      commandItemId: "call-a",
      processId: null,
      command: "first",
      cwd: "/repo",
      status: "running",
    }),
  );
  const second = focusCommandTerminal(
    state,
    commandFocusDescriptorFromRequest({
      threadId: "thread",
      commandItemId: "call-b",
      processId: null,
      command: "second",
      cwd: "/repo",
      status: "running",
    }),
  );

  markTerminalExited(first, 0);
  assert.equal(terminalTabsNeedLiveSessionRefresh(state.tabs, "thread"), true);

  markTerminalExited(second, 0);
  assert.equal(terminalTabsNeedLiveSessionRefresh(state.tabs, "thread"), false);
});

test("closed read-only fallback detaches later live descriptor with different process id", () => {
  const state = createTerminalPanelState();
  const command = {
    threadId: "thread",
    commandItemId: "call",
    processId: null,
    command: "npm test",
    cwd: "/repo",
    status: "running",
  };
  const fallback = focusCommandTerminal(
    state,
    commandFocusDescriptorFromRequest(command),
  );

  assert.equal(closeTerminalTab(state, fallback.id), true);
  assert.equal(
    state.detachedSessionKeys.has(terminalSessionKey(fallback)),
    true,
  );
  assert.equal(
    state.detachedSessionKeys.has(terminalCommandItemKey(fallback)),
    true,
  );

  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:call:42",
        generation: "call",
        commandItemId: "call",
        processId: "42",
        title: "npm test",
        cwd: "/repo",
      }),
    ],
    "thread",
  );
  assert.equal(state.tabs.length, 0);
});

test("detached tombstones stay through the next listing and are pruned once gone", () => {
  const state = createTerminalPanelState();
  const tab = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:closed",
      generation: "closed",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "closed",
    }),
  );
  const listed = descriptor({
    sessionId: "user:closed",
    generation: "closed",
    origin: "user",
    threadId: null,
    commandItemId: null,
    processId: "closed",
  });

  assert.equal(closeTerminalTab(state, tab.id), true);
  mergeTerminalSessions(state, [listed], null);
  assert.equal(state.tabs.length, 0);
  assert.equal(state.detachedSessionKeys.size, 1);

  mergeTerminalSessions(state, [], null);
  assert.equal(state.detachedSessionKeys.size, 0);
});

test("detached tombstones are bounded", () => {
  const state = createTerminalPanelState();
  for (let index = 0; index < MAX_DETACHED_TERMINAL_SESSIONS + 20; index += 1) {
    const tab = addUserTerminal(
      state,
      descriptor({
        sessionId: `user:closed-${index}`,
        generation: `closed-${index}`,
        origin: "user",
        threadId: null,
        commandItemId: null,
        processId: `closed-${index}`,
      }),
    );
    closeTerminalTab(state, tab.id);
  }

  assert.equal(state.detachedSessionKeys.size, MAX_DETACHED_TERMINAL_SESSIONS);
  assert.equal(
    state.detachedSessionKeys.has(
      terminalSessionKey({
        origin: "user",
        threadId: null,
        processId: "closed-0",
        generation: "closed-0",
      }),
    ),
    false,
  );
});

test("resume tokens follow active user tabs and drop exited or confirmed-gone sessions", () => {
  const state = createTerminalPanelState();
  const active = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:active",
      generation: "active",
      origin: "user",
      threadId: "thread",
      commandItemId: null,
      processId: "active",
    }),
  );
  const exited = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:exited",
      generation: "exited",
      origin: "user",
      threadId: "thread",
      commandItemId: null,
      processId: "exited",
    }),
  );
  const lost = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:lost",
      generation: "lost",
      origin: "user",
      threadId: "thread",
      commandItemId: null,
      processId: "lost",
    }),
  );
  const tokens = new Map([
    [active.processId, "tok-active"],
    [exited.processId, "tok-exited"],
    [lost.processId, "tok-lost"],
    ["closed", "tok-closed"],
  ]);

  markTerminalExited(exited, 0);
  lost.status = "lost";

  assert.deepEqual(activeUserResumeTokens(state.tabs, tokens), [
    "tok-active",
    "tok-lost",
  ]);

  pruneInactiveUserResumeTokens(state.tabs, tokens);
  assert.deepEqual([...tokens.entries()], [
    [active.processId, "tok-active"],
    [lost.processId, "tok-lost"],
  ]);

  pruneLostUserResumeTokens(state.tabs, tokens, [lost]);
  assert.equal(tokens.has(lost.processId), true);
  pruneLostUserResumeTokens(state.tabs, tokens, []);
  assert.deepEqual([...tokens.entries()], [[active.processId, "tok-active"]]);
});

test("electron main filters resume tokens and clears terminal state on close and dispose", () => {
  const source = readFileSync(join(__dirname, "main.cjs"), "utf8");
  assert.match(
    source,
    /userResumeTokens: activeUserResumeTokens\([\s\S]*panel\.state\.tabs[\s\S]*panel\.userTerminalResumeTokens/,
  );
  assert.match(
    source,
    /pruneLostUserResumeTokens\([\s\S]*panel\.state\.tabs[\s\S]*panel\.userTerminalResumeTokens/,
  );

  const closeStart = source.indexOf('ipcMain.handle("codex:terminal:close"');
  const closeEnd = source.indexOf('ipcMain.handle("codex:terminal:write"', closeStart);
  assert.ok(closeStart > 0 && closeEnd > closeStart);
  const closeSource = source.slice(closeStart, closeEnd);
  assert.match(
    closeSource,
    /panel\.userTerminalResumeTokens\.delete\(closingTab\.processId\)/,
  );
  assert.match(
    closeSource,
    /pruneInactiveUserResumeTokens\(panel\.state\.tabs, panel\.userTerminalResumeTokens\)/,
  );

  const disposeStart = source.indexOf("function disposeWindowTerminalPanels(");
  const disposeEnd = source.indexOf("function terminalPanels()", disposeStart);
  assert.ok(disposeStart > 0 && disposeEnd > disposeStart);
  const disposeSource = source.slice(disposeStart, disposeEnd);
  assert.match(disposeSource, /panel\?\.state\?\.detachedSessionKeys\?\.clear\?\.\(\)/);
  assert.match(disposeSource, /panel\?\.userTerminalResumeTokens\?\.clear\?\.\(\)/);
});

test("electron main guards a missing resumeToken before recording it", () => {
  const source = readFileSync(join(__dirname, "main.cjs"), "utf8");
  assert.match(
    source,
    /if \(typeof params\.resumeToken === "string" && params\.resumeToken\) \{\s*panel\.userTerminalResumeTokens\.set\(tab\.processId, params\.resumeToken\);/,
  );
  // The removed no-op helper must not come back: known cloud threads are
  // remembered by the instances list, connect and connection status.
  assert.doesNotMatch(source, /rememberTerminalPanelThread/);
});

test("detached key parsing matches user shells by process id without splitting on colons", () => {
  const userKey = terminalSessionKey({
    origin: "user",
    threadId: null,
    processId: "proc-1",
    generation: "gen-1",
  });
  assert.equal(detachedKeyMatchesUserProcessId(userKey, "proc-1"), true);
  assert.equal(detachedKeyMatchesUserProcessId(userKey, "proc-10"), false);
  assert.equal(detachedKeyMatchesUserProcessId(userKey, "gen-1"), false);
  // Model command keys share the same detached set and must never match.
  const commandKey = terminalCommandItemKey({
    origin: "model",
    threadId: "proc-1",
    commandItemId: "proc-1",
  });
  assert.equal(detachedKeyMatchesUserProcessId(commandKey, "proc-1"), false);
  assert.equal(detachedKeyMatchesUserProcessId(null, "proc-1"), false);
  assert.equal(detachedKeyMatchesUserProcessId(userKey, ""), false);
});

test("live command session can match process id when descriptor lacks command item id", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:missing-id:42",
        commandItemId: null,
        processId: "42",
      }),
    ],
    "thread",
  );
  const command = {
    threadId: "thread",
    commandItemId: "call",
    processId: "42",
  };

  const session = liveCommandSessionForTerminalFocus(state, command);
  assert.equal(session, state.tabs[0]);
  const tab = focusCommandTerminal(
    state,
    commandFocusDescriptorFromLiveSession(command, session),
  );

  assert.equal(tab, state.tabs[0]);
  assert.equal(state.tabs.length, 1);
  assert.equal(state.activeTabId, tab.id);
});

test("live command session does not match without command item or process proof", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:missing-id:42",
        commandItemId: null,
        processId: "42",
      }),
    ],
    "thread",
  );

  assert.equal(
    liveCommandSessionForTerminalFocus(state, {
      threadId: "thread",
      commandItemId: "call",
    }),
    null,
  );
});

test("completed or lost sessions do not bypass stale focus guard", () => {
  const exitedState = createTerminalPanelState();
  mergeTerminalSessions(exitedState, [descriptor()], "thread");
  markTerminalExited(exitedState.tabs[0], 0);

  assert.equal(
    liveCommandSessionForTerminalFocus(exitedState, {
      threadId: "thread",
      commandItemId: "call",
      processId: "42",
    }),
    null,
  );

  const lostState = createTerminalPanelState();
  mergeTerminalSessions(lostState, [descriptor()], "thread");
  mergeTerminalSessions(lostState, [], "thread");

  assert.equal(
    liveCommandSessionForTerminalFocus(lostState, {
      threadId: "thread",
      commandItemId: "call",
      processId: "42",
    }),
    null,
  );
});

test("focusing a running command creates fallback when descriptor id mismatches", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:other:42",
        commandItemId: "other-call",
        processId: "42",
      }),
    ],
    "thread",
  );

  const tab = focusCommandTerminal(
    state,
    descriptor({
      sessionId: "command:thread:call",
      commandItemId: "call",
      processId: "42",
      replayBase64: Buffer.from("fallback").toString("base64"),
      canResize: false,
      canWrite: false,
      canTerminate: false,
    }),
  );

  assert.equal(state.tabs.length, 2);
  assert.equal(tab.readOnlyOutput, true);
  assert.equal(tab.id, "command:thread:call");
  assert.equal(state.activeTabId, tab.id);
  assert.equal(replayBufferForTab(tab).toString(), "fallback");
});

test("focusing a running command reuses PTY descriptor missing command item id", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:missing-id:42",
        commandItemId: null,
        processId: "42",
      }),
    ],
    "thread",
  );
  const existing = state.tabs[0];

  const tab = focusCommandTerminal(
    state,
    descriptor({
      sessionId: "command:thread:call",
      commandItemId: "call",
      processId: "42",
      canResize: false,
      canWrite: false,
      canTerminate: false,
    }),
  );

  assert.equal(tab, existing);
  assert.equal(state.tabs.length, 1);
  assert.equal(state.activeTabId, existing.id);
  assert.equal(existing.readOnlyOutput, undefined);
});

test("focusing a running command skips lost missing-id PTY tab", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:missing-id:42",
        commandItemId: null,
        processId: "42",
      }),
    ],
    "thread",
  );
  mergeTerminalSessions(state, [], "thread");

  const tab = focusCommandTerminal(
    state,
    descriptor({
      sessionId: "command:thread:call",
      commandItemId: "call",
      processId: "42",
      replayBase64: Buffer.from("fallback").toString("base64"),
      canResize: false,
      canWrite: false,
      canTerminate: false,
    }),
  );

  assert.equal(state.tabs.length, 2);
  assert.equal(tab.readOnlyOutput, true);
  assert.equal(tab.id, "command:thread:call");
  assert.equal(state.activeTabId, tab.id);
  assert.equal(replayBufferForTab(tab).toString(), "fallback");
});

test("focusing a running command skips exited missing-id PTY tab", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "model:thread:missing-id:42",
        commandItemId: null,
        processId: "42",
      }),
    ],
    "thread",
  );
  markTerminalExited(state.tabs[0], 0);

  const tab = focusCommandTerminal(
    state,
    descriptor({
      sessionId: "command:thread:call",
      commandItemId: "call",
      processId: "42",
      replayBase64: Buffer.from("fallback").toString("base64"),
      canResize: false,
      canWrite: false,
      canTerminate: false,
    }),
  );

  assert.equal(state.tabs.length, 2);
  assert.equal(tab.readOnlyOutput, true);
  assert.equal(tab.id, "command:thread:call");
  assert.equal(state.activeTabId, tab.id);
  assert.equal(replayBufferForTab(tab).toString(), "fallback");
});


test("markTerminalTabsLostForThread only touches tabs of that thread", () => {
  const state = createTerminalPanelState();
  mergeTerminalSessions(state, [descriptor()], "thread");
  addUserTerminal(
    state,
    descriptor({
      sessionId: "user:cloud",
      generation: "cloud",
      origin: "user",
      threadId: "cloud-1",
      commandItemId: null,
      processId: "cloud",
    }),
  );
  addUserTerminal(
    state,
    descriptor({
      sessionId: "user:local",
      generation: "local",
      origin: "user",
      threadId: null,
      commandItemId: null,
      processId: "local",
    }),
  );

  markTerminalTabsLostForThread(state, "cloud-1");

  assert.equal(
    state.tabs.find((tab) => tab.id === "user:cloud").status,
    "lost",
  );
  assert.equal(
    state.tabs.find((tab) => tab.id === "user:local").status,
    "starting",
  );
  assert.equal(
    state.tabs.find((tab) => tab.origin === "model").status,
    "running",
  );
});

test("a user terminal opened on a thread still matches its server listing", () => {
  // The app-server lists user terminals with threadId: null; a tab created for
  // a cloud thread records that thread id, and must still merge with its own
  // listing entry (and keep its detached key).
  const state = createTerminalPanelState();
  const tab = addUserTerminal(
    state,
    descriptor({
      sessionId: "user:cloud",
      generation: "cloud",
      origin: "user",
      threadId: "cloud-1",
      commandItemId: null,
      processId: "cloud",
    }),
  );
  assert.equal(
    terminalSessionKey(tab),
    terminalSessionKey({
      origin: "user",
      threadId: null,
      processId: "cloud",
      generation: "cloud",
    }),
  );

  mergeTerminalSessions(
    state,
    [
      descriptor({
        sessionId: "user:cloud",
        generation: "runtime-generation",
        origin: "user",
        threadId: null,
        commandItemId: null,
        processId: "cloud",
      }),
    ],
    "cloud-1",
  );

  assert.equal(state.tabs.length, 1);
  assert.equal(state.tabs[0], tab);
  assert.equal(tab.status, "running");
  assert.equal(tab.threadId, "cloud-1", "the tab keeps the thread it was opened on");
});
