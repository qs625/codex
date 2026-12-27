const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const { createTerminalPanelBuckets } = require("./terminalPanelBuckets.cjs");
const {
  addUserTerminal,
  closeTerminalTab,
  createTerminalPanelState,
  selectTerminalTab,
  terminalPanelSnapshot,
  terminalSessionKey,
} = require("./terminalPanel.cjs");

function bucketsFixture() {
  const created = [];
  const buckets = createTerminalPanelBuckets({
    createPanel: (threadId) => {
      const panel = {
        threadId,
        state: createTerminalPanelState(),
        error: null,
        disposed: 0,
        fallbackRefreshScheduler: { dispose() { this.disposed += 1; } },
      };
      panel.fallbackRefreshScheduler.disposed = 0;
      created.push(panel);
      return panel;
    },
  });
  return { buckets, created };
}

function createUserTab(panel, processId) {
  return addUserTerminal(panel.state, {
    sessionId: `user:${processId}`,
    generation: processId,
    origin: "user",
    threadId: panel.threadId,
    commandItemId: null,
    processId,
    title: "",
    cwd: "/repo",
    canResize: true,
    canWrite: true,
    canTerminate: true,
  });
}

test("two threads keep independent terminal tabs and snapshots", () => {
  const { buckets } = bucketsFixture();
  const a = buckets.get("thread-a");
  const b = buckets.get("thread-b");

  createUserTab(a, "a1");
  createUserTab(b, "b1");

  assert.deepEqual(
    terminalPanelSnapshot(a.state).tabs.map((tab) => tab.processId),
    ["a1"],
  );
  assert.deepEqual(
    terminalPanelSnapshot(b.state).tabs.map((tab) => tab.processId),
    ["b1"],
  );
  assert.notEqual(a, b);
  // The same thread always resolves to the same bucket.
  assert.equal(buckets.get("thread-a"), a);
});

test("closing a tab only affects its own thread bucket", () => {
  const { buckets } = bucketsFixture();
  const a = buckets.get("thread-a");
  const b = buckets.get("thread-b");
  const aTab = createUserTab(a, "a1");
  const bTab = createUserTab(b, "b1");

  const owner = buckets.forTab("thread-a", aTab.id);
  assert.equal(owner, a);
  assert.equal(closeTerminalTab(owner.state, aTab.id), true);

  assert.deepEqual(terminalPanelSnapshot(a.state).tabs, []);
  assert.deepEqual(
    terminalPanelSnapshot(b.state).tabs.map((tab) => tab.id),
    [bTab.id],
  );
});

test("a tab id from another thread is not found in this thread's bucket", () => {
  const { buckets } = bucketsFixture();
  const a = buckets.get("thread-a");
  const b = buckets.get("thread-b");
  const aTab = createUserTab(a, "a1");
  createUserTab(b, "b1");

  assert.equal(selectTerminalTab(b.state, aTab.id), false);
  assert.equal(closeTerminalTab(b.state, aTab.id), false);
  assert.equal(buckets.forTab("thread-b", aTab.id), b);
});

test("no-thread terminals live in the none bucket separate from any thread", () => {
  const { buckets } = bucketsFixture();
  const none = buckets.get(null);
  const a = buckets.get("thread-a");

  assert.notEqual(none, a);
  assert.equal(none.threadId, null);
  assert.equal(a.threadId, "thread-a");
  createUserTab(none, "local1");
  assert.equal(terminalPanelSnapshot(a.state).tabs.length, 0);
});

test("a caller without a thread id resolves the bucket that owns the tab", () => {
  const { buckets } = bucketsFixture();
  const a = buckets.get("thread-a");
  const aTab = createUserTab(a, "a1");

  assert.equal(buckets.forTab(undefined, aTab.id), a);
  assert.equal(buckets.forTab(null, aTab.id), a);
  // An empty thread id means "unknown": resolve the bucket that owns the tab.
  assert.equal(buckets.forTab("", aTab.id), a);
  assert.equal(buckets.forTab(undefined, "missing-tab"), buckets.get(null));
});

test("dispose tears down every thread bucket scheduler", () => {
  const { buckets, created } = bucketsFixture();
  buckets.get("thread-a");
  buckets.get("thread-b");
  buckets.get(null);
  buckets.recordUserShellOwner("shell-a", "thread-a");
  const a = buckets.get("thread-a");
  a.userTerminalResumeTokens = new Map([["shell-a", "tok"]]);
  addUserTerminal(a.state, {
    sessionId: "user:shell-a",
    generation: "shell-a",
    origin: "user",
    threadId: "thread-a",
    commandItemId: null,
    processId: "shell-a",
    title: "",
    cwd: "/repo",
    canResize: true,
    canWrite: true,
    canTerminate: true,
  });
  closeTerminalTab(a.state, "user:shell-a");

  buckets.dispose();

  assert.equal(created.length, 3);
  assert.deepEqual(
    created.map((panel) => panel.fallbackRefreshScheduler.disposed),
    [1, 1, 1],
  );
  assert.deepEqual(buckets.values(), []);
  assert.equal(a.state.detachedSessionKeys.size, 0);
  assert.equal(a.userTerminalResumeTokens.size, 0);

  const fresh = buckets.get("thread-b");
  const shell = {
    origin: "user",
    threadId: null,
    processId: "shell-a",
    generation: "shell-a",
    sessionId: "user:shell-a",
  };
  assert.deepEqual(buckets.sessionsFor(fresh, [shell]), [shell]);
});

test("a window reuses its terminal buckets across create and write RPCs", () => {
  const source = readFileSync(join(__dirname, "main.cjs"), "utf8");
  const bucketsStart = source.indexOf("function disposeWindowTerminalPanels(");
  const bucketsEnd = source.indexOf("function terminalPanelState(", bucketsStart);
  const requireStart = source.indexOf("function requireTerminalTab(");
  // The shared control-target helpers now live in terminalShellShared.cjs, so
  // the slice ends at the next function main.cjs still defines locally.
  const requireEnd = source.indexOf("function terminalTabBelongsToPanel(", requireStart);
  assert.ok(bucketsStart >= 0 && bucketsEnd > bucketsStart);
  assert.ok(requireStart >= 0 && requireEnd > requireStart);

  const window = { id: 42, isDestroyed: () => false };
  const context = vm.createContext({
    terminalPanelsByWindowId: new Map(),
    windows: new Set([window]),
    applicationWindowForEvent: (candidateWindows, event) =>
      candidateWindows.has(event.sender) ? event.sender : null,
    createTerminalPanelBuckets,
    terminalSessionKey,
    createTerminalPanelState,
    commandOutputCache: new Map(),
    createTerminalRefreshScheduler: () => ({
      request() {},
      cancel() {},
      dispose() {},
    }),
    refreshTerminalPanelSessions: async () => true,
    window,
    event: { sender: window },
  });
  vm.runInContext(
    `${source.slice(bucketsStart, bucketsEnd)}\n${source.slice(requireStart, requireEnd)}`,
    context,
    { filename: join(__dirname, "main.cjs") },
  );

  const createPanel = vm.runInContext(
    "terminalPanelForThread(terminalPanelForEvent(event), 'thread-a')",
    context,
  );
  const tab = addUserTerminal(createPanel.state, {
    sessionId: "user:tab-1",
    generation: "tab-1",
    origin: "user",
    threadId: "thread-a",
    commandItemId: null,
    processId: "tab-1",
    title: "",
    cwd: "/repo",
    canResize: true,
    canWrite: true,
    canTerminate: true,
  });
  context.tabId = tab.id;

  const writePanel = vm.runInContext(
    "terminalPanelForTab(terminalPanelForEvent(event), 'thread-a', tabId)",
    context,
  );
  context.writePanel = writePanel;
  assert.equal(writePanel, createPanel);
  assert.equal(
    vm.runInContext("requireTerminalTab(writePanel, tabId)", context),
    tab,
  );

  const otherThreadPanel = vm.runInContext(
    "terminalPanelForTab(terminalPanelForEvent(event), 'thread-b', tabId)",
    context,
  );
  context.otherThreadPanel = otherThreadPanel;
  assert.notEqual(otherThreadPanel, createPanel);
  assert.throws(
    () =>
      vm.runInContext(
        "requireTerminalTab(otherThreadPanel, tabId)",
        context,
      ),
    /Terminal tab not found/,
  );
});

test("main.cjs routes every terminal RPC through a per-thread bucket", () => {
  const source = readFileSync(join(__dirname, "main.cjs"), "utf8");
  const getState = source.indexOf('ipcMain.handle("codex:terminal:getState"');
  const getStateEnd = source.indexOf('ipcMain.handle("codex:terminal:create"', getState);
  const getStateSource = source.slice(getState, getStateEnd);
  assert.match(getStateSource, /terminalPanelForThread\([\s\S]*threadId \?\? null/);
  assert.match(getStateSource, /refreshTerminalPanelSessions\(panel, panel\.threadId\)/);

  const create = source.indexOf('ipcMain.handle("codex:terminal:create"');
  const createEnd = source.indexOf('ipcMain.handle("codex:terminal:select"', create);
  const createSource = source.slice(create, createEnd);
  assert.match(createSource, /terminalPanelForThread\([\s\S]*payload\.threadId \?\? null/);
  assert.match(createSource, /threadId: panel\.threadId \?\? null/);
  assert.match(createSource, /recordUserShellOwner\?\.\(processId, panel\.threadId\)/);

  for (const [channel, nextChannel] of [
    ["codex:terminal:select", "codex:terminal:focusCommand"],
    ["codex:terminal:close", "codex:terminal:write"],
    ["codex:terminal:write", "codex:terminal:resize"],
  ]) {
    const start = source.indexOf(`ipcMain.handle("${channel}"`);
    const end = source.indexOf(`ipcMain.handle("${nextChannel}"`, start);
    assert.ok(start > 0 && end > start, channel);
    const handlerSource = source.slice(start, end);
    assert.match(handlerSource, /terminalPanelForTab\([\s\S]*(payload\.)?threadId/,
      `${channel} must resolve its bucket from the thread id`);
  }

  // State events carry the bucket's thread so the renderer can ignore other
  // threads' snapshots and deltas.
  const sendState = source.indexOf("function sendTerminalPanelState(");
  const sendDelta = source.indexOf("function sendTerminalPanelDelta(", sendState);
  assert.ok(sendState > 0 && sendDelta > sendState);
  assert.match(source.slice(sendState, sendDelta), /threadId: panel\.threadId \?\? null/);
  const sendDeltaEnd = source.indexOf("async function refreshTerminalPanelSessions(", sendDelta);
  assert.match(source.slice(sendDelta, sendDeltaEnd), /threadId: panel\.threadId \?\? null/);

  // Notifications iterate every thread bucket, not a single window panel.
  const route = source.indexOf("function routeTerminalNotification(");
  const routeEnd = source.indexOf("function applyTerminalNotification(", route);
  assert.match(source.slice(route, routeEnd), /for \(const panel of terminalPanels\(\)\)/);
});


test("user sessions listed for one thread are not duplicated into another bucket", () => {
  const { buckets } = bucketsFixture();
  buckets.sessionKey = undefined;
  // Rebuild with the production session key so user shells are matched by
  // process identity across buckets.
  const keyed = createTerminalPanelBuckets({
    sessionKey: (value) =>
      [value.origin, value.origin === "user" ? "" : (value.threadId ?? ""), value.processId, value.generation].join(":"),
    createPanel: (threadId) => ({
      threadId,
      state: createTerminalPanelState(),
      error: null,
    }),
  });
  const a = keyed.get("thread-a");
  const b = keyed.get("thread-b");
  const userSession = {
    origin: "user",
    threadId: null,
    processId: "p1",
    generation: "g1",
    sessionId: "user:p1",
  };
  const modelSession = {
    origin: "model",
    threadId: "thread-a",
    processId: "c1",
    generation: "c1",
    sessionId: "model:thread-a:c1:c1",
  };

  assert.deepEqual(keyed.sessionsFor(a, [userSession, modelSession]), [userSession, modelSession]);
  createUserTab(a, "p1");
  assert.deepEqual(keyed.sessionsFor(b, [userSession]), []);
  assert.deepEqual(keyed.sessionsFor(a, [userSession]), [userSession]);
});

test("a user shell stays in the thread that created it even when both panels list it", () => {
  const { buckets, created } = bucketsFixture();
  const a = buckets.get("thread-a");
  const b = buckets.get("thread-b");
  const none = buckets.get(null);
  const shell = {
    origin: "user",
    threadId: null,
    processId: "p-shell",
    generation: "g1",
    sessionId: "user:p-shell",
  };

  // The thread that creates the shell records its ownership before any
  // listing can attribute it to another thread.
  buckets.recordUserShellOwner("p-shell", "thread-a");
  assert.deepEqual(buckets.sessionsFor(a, [shell]), [shell]);
  assert.deepEqual(buckets.sessionsFor(b, [shell]), []);
  assert.deepEqual(buckets.sessionsFor(none, [shell]), []);
  assert.equal(created.length, 3);

  // An empty owner id is ignored and never becomes a "none" owner.
  buckets.recordUserShellOwner("", "thread-a");
  buckets.recordUserShellOwner(null, "thread-a");
  assert.deepEqual(buckets.sessionsFor(b, [shell]), []);
});

test("a user shell owner remains until its listing confirms the shell is gone", () => {
  const { buckets } = bucketsFixture();
  const a = buckets.get("thread-a");
  const b = buckets.get("thread-b");
  const shell = {
    origin: "user",
    threadId: null,
    processId: "p-closed",
    generation: "g1",
    sessionId: "user:p-closed",
  };
  buckets.recordUserShellOwner("p-closed", "thread-a");
  assert.deepEqual(buckets.sessionsFor(b, [shell]), []);
  assert.deepEqual(buckets.sessionsFor(a, [shell]), [shell]);

  assert.deepEqual(buckets.sessionsFor(a, []), []);
  assert.deepEqual(buckets.sessionsFor(b, [shell]), [shell]);
});

test("sessionsFor prunes owners whose shells are no longer listed", () => {
  const { buckets } = bucketsFixture();
  const a = buckets.get("thread-a");
  const b = buckets.get("thread-b");
  const shell = {
    origin: "user",
    threadId: null,
    processId: "p-gone",
    generation: "g1",
    sessionId: "user:p-gone",
  };
  buckets.recordUserShellOwner("p-gone", "thread-a");
  assert.deepEqual(buckets.sessionsFor(b, [shell]), []);

  assert.deepEqual(buckets.sessionsFor(a, []), []);
  assert.deepEqual(buckets.sessionsFor(b, [shell]), [shell]);
});

test("a detached model-command key never hides a user shell that shares its process id", () => {
  const { buckets } = bucketsFixture();
  const a = buckets.get("thread-a");
  const b = buckets.get("thread-b");
  // Thread A detached a model command whose commandItemId equals a user shell
  // process id. `model-command:<threadId>:<commandItemId>` shares the detached
  // set with `user::<processId>:<generation>`; a naive split(":")[2] would read
  // the command item id as a process id and wrongly treat the shell as owned by
  // thread A.
  a.state.detachedSessionKeys.add(
    ["model-command", "thread-a", "shell-shared"].join(":"),
  );
  const shell = {
    origin: "user",
    threadId: null,
    processId: "shell-shared",
    generation: "g1",
    sessionId: "user:shell-shared",
  };

  assert.deepEqual(buckets.sessionsFor(b, [shell]), [shell]);

  // A detached user key still belongs to the thread that closed it.
  const c = buckets.get("thread-c");
  c.state.detachedSessionKeys.add(
    terminalSessionKey({
      origin: "user",
      threadId: null,
      processId: "shell-closed",
      generation: "g1",
    }),
  );
  const closedShell = {
    origin: "user",
    threadId: null,
    processId: "shell-closed",
    generation: "g2",
    sessionId: "user:shell-closed",
  };
  assert.deepEqual(buckets.sessionsFor(b, [closedShell]), []);
});
