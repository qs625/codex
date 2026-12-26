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
