const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { EventEmitter } = require("node:events");
const vm = require("node:vm");

const { runMainEntry: runEntry, createMainFatalGuard } = require("./mainEntryGuard.cjs");
const runMainEntry = options => runEntry({ events: new EventEmitter(), ...options });

test("Electron Main entry syntax failure writes evidence and exits 1", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "main-entry-"));
  const invalidEntry = path.join(root, "invalid.cjs");
  fs.writeFileSync(invalidEntry, "const duplicate = 1; const duplicate = 2;\n");
  const evidence = [];
  const exits = [];
  try {
    await runMainEntry({
      loadMain: () => require(invalidEntry),
      writeFailureEvidence: async (failure) => evidence.push(failure),
      logError: () => {},
      exit: (code) => exits.push(code),
    });

    assert.equal(evidence.length, 1);
    assert.match(evidence[0].reason, /already been declared/);
    assert.deepEqual(exits, [1]);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("Electron Main entry initialization failure exits once even if evidence fails", async () => {
  const exits = [];
  const logs = [];
  await runMainEntry({
    loadMain() {
      throw new Error("initialization failed");
    },
    writeFailureEvidence: async () => {
      throw new Error("evidence unavailable");
    },
    logError: (...args) => logs.push(args),
    exit: (code) => exits.push(code),
  });

  assert.deepEqual(exits, [1]);
  assert.equal(logs.length, 1);
});

test("runtime fatal hooks latch before logging, reuse cleanup and preserve bounded original stack", async () => {
  const events = new EventEmitter(), exits = [], evidence = [];
  let stops = 0, logs = 0;
  const guard = createMainFatalGuard({
    events, exit: code => exits.push(code),
    logError() { logs++; throw new Error("logger broken"); },
    writeFailureEvidence: async value => { evidence.push(value); },
  });
  guard.setShutdown(() => { stops++; events.emit("uncaughtException", Error("recursive")); });
  const error = new Error("original-runtime-stack");
  error.stack += "x".repeat(20000);
  events.emit("uncaughtException", error);
  events.emit("unhandledRejection", Error("concurrent"));
  await guard.fail(Error("again"));
  assert.deepEqual(exits, [1]); assert.equal(stops, 1); assert.equal(logs, 1);
  assert.equal(evidence.length, 1);
  assert.match(evidence[0].reason, /^uncaughtException\nError: original-runtime-stack/);
  assert(evidence[0].reason.length < 16500);
  guard.dispose();
});

test("async fatal exits even when evidence and shutdown reject", async () => {
  const events = new EventEmitter(), exits = [];
  const guard = createMainFatalGuard({
    events, exit: code => exits.push(code), logError() { throw Error("logging"); },
    writeFailureEvidence() { throw Error("disk"); },
  });
  guard.setShutdown(() => Promise.reject(Error("stop")));
  events.emit("unhandledRejection", Error("async-fatal"));
  await guard.fail(Error("duplicate"));
  assert.deepEqual(exits, [1]);
  guard.dispose();
});

test("hard deadline exits once despite hung cleanup and evidence", async () => {
  const exits = [];
  const guard = createMainFatalGuard({
    events: new EventEmitter(), deadlineMs: 10,
    exit: code => exits.push(code), logError() {},
    writeFailureEvidence: () => new Promise(() => {}),
  });
  guard.setShutdown(() => new Promise(() => {}));
  void guard.fail(Error("hung"));
  await new Promise(resolve => setTimeout(resolve, 30));
  assert.deepEqual(exits, [1]);
  guard.dispose();
});

test("normal quit does not call fatal evidence, shutdown or exit", () => {
  const events = new EventEmitter();
  const unexpected = () => assert.fail("normal quit entered fatal handling");
  const guard = createMainFatalGuard({ events, exit: unexpected, writeFailureEvidence: unexpected });
  guard.setShutdown(unexpected);
  events.emit("quit");
  guard.dispose();
});

test("real main shutdown seam coalesces concurrent attempts and retries a failed normal quit", async () => {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("let directChildrenStop = null;");
  const end = source.indexOf("async function exitPayloadAfterOwnedChildrenStopped", start);
  assert(start >= 0 && end > start);
  let attempts = 0, helperStops = 0, browserStops = 0, freezes = 0;
  let release;
  const context = vm.createContext({
    fatalPayloadExitRequested: false,
    setTimeout,
    clearTimeout,
    freezeBrowserNavigationForQuit() { freezes++; },
    appServerClient: { status: { connected: true }, stop() {
      attempts++;
      if (attempts === 1) return Promise.reject(Error("first normal stop fails"));
      return new Promise(resolve => { release = () => resolve({ ok: true }); });
    } },
    computerUseHttpSupervisor: { async stop() { helperStops++; return { stopped: true }; } },
    computerUseHttpProxy: { async stop() { helperStops++; return { stopped: true }; } },
    remoteThreadRegistry: { async closeAll() {} },
    browserMcpServer: { async stop() { browserStops++; } },
  });
  vm.runInContext(source.slice(start, end), context);
  await assert.rejects(context.stopRootWorkerDirectChildren("normal quit"), /first normal stop fails/);
  const normal = context.stopRootWorkerDirectChildren("retry normal quit");
  context.fatalPayloadExitRequested = true;
  const fatal = context.stopRootWorkerDirectChildren("concurrent fatal");
  assert.equal(normal, fatal);
  // The helper/proxy stops run before the app-server stop, so the retry
  // reaches the second app-server attempt after those awaits settle.
  await new Promise(resolve => setImmediate(resolve));
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(attempts, 2);
  release(); await fatal;
  await context.stopRootWorkerDirectChildren("already stopped update exit");
  // The helper is proven stopped before the app-server is stopped; a failed
  // app-server stop is retried, which runs the idempotent proxy/helper stops
  // again before the second app-server attempt.
  assert.equal(attempts, 2); assert.equal(helperStops, 4); assert.equal(browserStops, 1);
  assert.equal(freezes, 4);
});

test("real main runtime-restart seam clears its supervision suppression after a failed shutdown or blocked exit", async () => {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("  gracefulShutdownAppServer: async (reason) => {");
  const end = source.indexOf("\n};", start);
  assert(start >= 0 && end > start);
  let shutdownImpl = async () => ({ ok: true });
  let exitImpl = async () => { throw new Error("exit blocked"); };
  const context = vm.createContext({
    runtimeRestartInFlight: false,
    appServerClient: { gracefulShutdown: (...args) => shutdownImpl(...args) },
    exitPayloadAfterOwnedChildrenStopped: (...args) => exitImpl(...args),
    resumeBrowserNavigationAfterQuitFailure() {},
  });
  vm.runInContext(`const runtimeRestartAdapter = ({${source.slice(start, end)}});`, context);
  const adapter = vm.runInContext("runtimeRestartAdapter", context);

  // Unacknowledged shutdown: the latch stays set while the caller is about to
  // exit (a failing shutdown is followed by appExit, and an app-server exit in
  // that window must not be treated as a crash worth restarting).
  shutdownImpl = async () => ({ ok: false, reason: "unacknowledged" });
  assert.deepEqual(await adapter.gracefulShutdownAppServer("x"), { ok: false, reason: "unacknowledged" });
  assert.equal(context.runtimeRestartInFlight, true);

  // Thrown shutdown (for example the 30s timeout) also keeps the latch: the
  // tool exits on shutdown-threw as well.
  shutdownImpl = async () => { throw new Error("timeout"); };
  await assert.rejects(adapter.gracefulShutdownAppServer("x"), /timeout/);
  assert.equal(context.runtimeRestartInFlight, true);

  // Successful shutdown keeps suppression latched until the process exits.
  shutdownImpl = async () => ({ ok: true });
  assert.deepEqual(await adapter.gracefulShutdownAppServer("x"), { ok: true });
  assert.equal(context.runtimeRestartInFlight, true);

  // If exit is blocked (helper stop failed) the app stays up; clear the latch.
  await assert.rejects(adapter.appExit(1), /exit blocked/);
  assert.equal(context.runtimeRestartInFlight, false);
});

test("real main direct-child shutdown deadline resolves when a step hangs", async () => {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("let directChildrenStop = null;");
  const end = source.indexOf("async function exitPayloadAfterOwnedChildrenStopped", start);
  assert(start >= 0 && end > start);
  let appServerStops = 0;
  const context = vm.createContext({
    fatalPayloadExitRequested: false,
    setTimeout,
    clearTimeout,
    freezeBrowserNavigationForQuit() {},
    computerUseHttpProxy: { stop: () => new Promise(() => {}) },
    computerUseHttpSupervisor: { stop: async () => ({ stopped: true }) },
    appServerClient: {
      status: { connected: true },
      async stop() {
        appServerStops += 1;
        return { ok: true };
      },
    },
    remoteThreadRegistry: { async closeAll() {} },
    browserMcpServer: { async stop() {} },
  });
  vm.runInContext(source.slice(start, end), context);
  vm.runInContext("directChildrenStopDeadlineMs = 20", context);
  const result = await context.stopRootWorkerDirectChildren("hung proxy stop");
  assert.equal(result.timedOut, true);
  assert.equal(result.computerUse.stopped, false);
  // The deadline fires before the hung proxy stop resolves, so the app-server
  // stop (which depends on the helper being proven stopped) never runs.
  assert.equal(appServerStops, 0);
});

test("real main exit and relaunch paths close client-owned stores before app.exit", async () => {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const exitStart = source.indexOf("async function exitPayloadAfterOwnedChildrenStopped");
  const exitEnd = source.indexOf("\nconst appServerClient", exitStart);
  assert(exitStart >= 0 && exitEnd > exitStart);
  const exitSource = source.slice(exitStart, exitEnd);
  assert.match(exitSource, /closeProjectTaskStoreForQuit\(\);\s*modelCacheWatcher\.close\(\);\s*app\.exit\(code\)/);

  const relaunchStart = source.indexOf("const appRelaunch = createAppRelaunchAdapter({");
  const relaunchEnd = source.indexOf("\n// Host supervision", relaunchStart);
  assert(relaunchStart >= 0 && relaunchEnd > relaunchStart);
  const relaunchSource = source.slice(relaunchStart, relaunchEnd);
  assert.match(relaunchSource, /closeProjectTaskStoreForQuit\(\)/);
  assert.match(relaunchSource, /modelCacheWatcher\.close\(\)/);
});

test("main remote unauthorized exits refresh cloud auth and normalize the connection reason", async () => {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("const remoteThreadRegistry = createRemoteThreadRegistry({");
  const end = source.indexOf("\nlet acpThreadService", start);
  assert(start >= 0 && end > start);
  const notifications = [];
  const terminalChanges = [];
  let refreshes = 0;
  const exits = [];
  const context = vm.createContext({
    cloudProvider: { connectTicket: async () => ({ ok: true }) },
    RemoteAppServerClient: class {},
    routeRemoteNotification() {},
    routeRemoteServerRequest() {},
    threadTransport: { rememberRemoteThread() {} },
    createRemoteThreadRegistry(options) {
      return {
        onExit: options.onExit,
        onStatus: options.onStatus,
      };
    },
    broadcast(channel, payload) {
      notifications.push({ channel, payload });
    },
    handleRemoteTerminalConnectionChange(threadId, connected) {
      terminalChanges.push({ threadId, connected });
    },
    refreshCloudSessionAfterUnauthorized: async () => {
      refreshes += 1;
    },
  });
  vm.runInContext(source.slice(start, end), context);
  exits.push(
    ["cloud-1", { code: 4401, reason: "connection closed" }],
    ["cloud-2", { code: 1008, reason: "policy" }],
    ["cloud-3", { code: 1000, reason: "unauthorized" }],
  );
  for (const [threadId, facts] of exits) {
    context.remoteThreadRegistry.onExit(threadId, facts);
  }
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(refreshes, 3);
  assert.deepEqual(
    notifications.map((entry) => entry.payload.params.reason),
    ["unauthorized", "unauthorized", "unauthorized"],
  );
  assert.deepEqual(terminalChanges, [
    { threadId: "cloud-1", connected: false },
    { threadId: "cloud-2", connected: false },
    { threadId: "cloud-3", connected: false },
  ]);
  context.remoteThreadRegistry.onExit("cloud-4", {
    code: 1000,
    reason: "connection closed",
  });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(refreshes, 3);
  assert.equal(notifications.at(-1).payload.params.reason, "connection closed");
});

test("main unauthorized remote exits force a cloud refresh and broadcast the result", async () => {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("async function refreshCloudSessionAfterUnauthorized()");
  const end = source.indexOf("\nconst acpProviderCatalog", start);
  assert(start >= 0 && end > start);
  let refreshes = 0;
  let broadcasts = 0;
  let scheduled = 0;
  let loggedIn = true;
  const context = vm.createContext({
    cloudUnauthorizedRefreshPromise: null,
    cloudAuth: {
      async refresh() {
        refreshes += 1;
        return { ok: loggedIn };
      },
      session: () => ({ ok: loggedIn }),
    },
    cloudAuthSnapshot: () => ({ loggedIn, username: loggedIn ? "alice" : null }),
    broadcastCloudAuthChanged() {
      broadcasts += 1;
    },
    scheduleCloudSessionRefresh() {
      scheduled += 1;
    },
  });
  vm.runInContext(source.slice(start, end), context);
  const first = context.refreshCloudSessionAfterUnauthorized();
  const second = context.refreshCloudSessionAfterUnauthorized();
  assert.equal(first, second);
  await Promise.all([first, second]);
  assert.equal(refreshes, 1);
  assert.equal(broadcasts, 1);
  assert.equal(scheduled, 1);
  loggedIn = false;
  await context.refreshCloudSessionAfterUnauthorized();
  assert.equal(refreshes, 2);
  assert.equal(broadcasts, 2);
  assert.equal(scheduled, 1);
});

test("main cloud logout closes remote sockets after a successful logout", async () => {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf('registerIpcHandler("codex:cloudLogout"');
  const end = source.indexOf('  registerIpcHandler("codex:cloudStatus"', start);
  assert(start >= 0 && end > start);
  let closeReason = null;
  let broadcastCount = 0;
  let result = { ok: true };
  const handlers = {};
  const context = vm.createContext({
    cloudAuth: { logout: async () => result },
    cloudRefreshTimer: null,
    remoteThreadRegistry: {
      async closeAll(reason) {
        closeReason = reason;
        return { ok: true };
      },
    },
    broadcastCloudAuthChanged() {
      broadcastCount += 1;
    },
    registerIpcHandler(channel, handler) {
      handlers[channel] = handler;
    },
  });
  vm.runInContext(source.slice(start, end), context);
  assert.deepEqual(await handlers["codex:cloudLogout"](), { ok: true });
  assert.equal(closeReason, "cloud logout");
  assert.equal(broadcastCount, 1);
  result = { ok: false, code: "logout_failed" };
  closeReason = null;
  assert.deepEqual(await handlers["codex:cloudLogout"](), result);
  assert.equal(closeReason, null);
});

test("main cloud delete disconnects the remote socket only after a successful delete", async () => {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("// Cloud agent console:");
  const end = source.indexOf("\n// Cloud transport:", start);
  assert(start >= 0 && end > start);
  const deleted = [];
  const disconnected = [];
  let deleteResult = { ok: true, structured: { ok: true, threadId: "cloud-1" } };
  let disconnectFailure = null;
  const handlers = {};
  const context = vm.createContext({
    cloudProvider: {
      agentApi: {
        deleteInstance: async (threadId) => {
          deleted.push(threadId);
          return deleteResult;
        },
        listInstances: async () => ({ ok: true, structured: { instances: [] } }),
        listServers: async () => ({ ok: true }),
        listBuiltinModels: async () => ({ ok: true }),
        spawnInstance: async () => ({ ok: true }),
        getInstance: async () => ({ ok: true }),
        startBotSetup: async () => ({ ok: true }),
        pollBotSetup: async () => ({ ok: true }),
        resumeInstance: async () => ({ ok: true }),
        projectTasksSnapshot: async () => ({ ok: true }),
        projectTasksCreate: async () => ({ ok: true }),
      },
    },
    remoteThreadRegistry: {
      async disconnect(threadId) {
        disconnected.push(threadId);
        if (disconnectFailure) {
          throw disconnectFailure;
        }
        return { ok: true, threadId, disconnected: true };
      },
    },
    threadTransport: { rememberRemoteThread() {} },
    broadcastCloudAuthChanged() {},
    wrapCloudAgentIpc(handler) {
      return handler;
    },
    registerIpcHandler(channel, handler) {
      handlers[channel] = handler;
    },
  });
  vm.runInContext(source.slice(start, end), context);
  assert.deepEqual(await handlers["codex:cloudAgent:delete"]("cloud-1"), deleteResult);
  assert.deepEqual(deleted, ["cloud-1"]);
  assert.deepEqual(disconnected, ["cloud-1"]);

  deleteResult = { ok: false, code: "not_found" };
  assert.deepEqual(await handlers["codex:cloudAgent:delete"]("cloud-2"), deleteResult);
  assert.deepEqual(disconnected, ["cloud-1"]);

  deleteResult = { ok: true, structured: { ok: true, threadId: "cloud-3" } };
  disconnectFailure = new Error("socket already closed");
  assert.deepEqual(await handlers["codex:cloudAgent:delete"]("cloud-3"), deleteResult);
  assert.deepEqual(disconnected, ["cloud-1", "cloud-3"]);
});

test("real main IPC admission stops at fatal latch without changing normal requests", () => {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("const ipcMain = {");
  const end = source.indexOf("\nconst {", start);
  assert(start >= 0 && end > start);
  let invoke, event, calls = 0;
  const context = vm.createContext({
    fatalPayloadExitRequested: false,
    electronIpcMain: {
      handle(_channel, callback) { invoke = callback; },
      on(_channel, callback) { event = callback; },
    },
    work() { calls++; return 17; },
  });
  vm.runInContext(source.slice(start, end) + '\nipcMain.handle("test", work); ipcMain.on("event", work);', context);
  assert.equal(invoke(), 17); event(); assert.equal(calls, 2);
  context.fatalPayloadExitRequested = true;
  assert.throws(() => invoke(), /terminating/); event();
  assert.equal(calls, 2);
});

test("Electron Main entry loads the normal Main module exactly once", async () => {
  let loads = 0;
  const exits = [];
  await runMainEntry({
    loadMain: () => {
      loads += 1;
    },
    exit: (code) => exits.push(code),
  });

  assert.equal(loads, 1);
  assert.deepEqual(exits, []);
});

test("Root Worker build runs the Electron entry syntax gate before Vite", () => {
  const packageJson = JSON.parse(
    fs.readFileSync(path.join(__dirname, "../package.json"), "utf8"),
  );

  assert.equal(packageJson.main, "electron/mainEntry.cjs");
  assert.match(
    packageJson.scripts["check:electron-entry"],
    /node --check electron\/mainEntry\.cjs[\s\S]*node --check electron\/mainEntryGuard\.cjs[\s\S]*node --check electron\/main\.cjs[\s\S]*node --check electron\/preload\.cjs/,
  );
  assert.match(
    packageJson.scripts.build,
    /^pnpm run check:electron-entry && vite build$/,
  );
});
