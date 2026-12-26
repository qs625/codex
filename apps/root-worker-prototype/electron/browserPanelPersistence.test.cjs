"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const vm = require("node:vm");
const { pathToFileURL } = require("node:url");
const { createBrowserPanelPersistence, restoreBrowserPanelTabs } = require("./browserPanelPersistence.cjs");

function fixture(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "browser-navigation-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return path.join(dir, "browser-navigation.json");
}
const tab = (target, threadId = null, mcp = false) => ({ target, threadId, mcp });

function mainContext(values) {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const context = vm.createContext({ console, AbortController, URL, path, pathToFileURL, nodeFs: fs, setTimeout, clearTimeout, fatalPayloadExitRequested: false,
    computerUseQuitReady: false, quittingAfterAppServerStop: false, directChildrenStop: null,
    appServerResumeInFlight: null, runtimeRestartInFlight: false,
    remoteThreadRegistry: { closeAll() {} }, computerUseHttpProxy: null,
    remoteDebuggingProxy: null,
    computerUseHttpSupervisor: { stop: async () => ({ stopped: true }) },
    appServerClient: { status: { connected: true }, privateEnvironment: {}, restart: async () => ({ ok: true }) },
    // The quit path closes the task and schedule stores; the sandbox must
    // provide stubs so `projectTaskStore?.close()` / `scheduleStore?.close()`
    // resolve instead of throwing a ReferenceError.
    projectTaskStore: { close() {} },
    scheduleStore: { close() {} },
    // will-quit disposes the supervisor only after child cleanup succeeds.
    appServerSupervisor: { dispose() {} },
    // will-quit also stops restart-recovery scheduling; null is the
    // never-started coordinator.
    autoResumeCoordinator: null,
    // validateBrowserRestoreThread records listed thread identities via this
    // helper. Its real body only updates task-scope maps that are irrelevant
    // here, so a no-op keeps the sandbox focused on restore validation.
    rememberThreadIdentities() {},
    errorMessage: require("./errorMessage.cjs").errorMessage,
    ...require("./threadConfig.cjs"), ...values });
  for (const name of [
    "restoreBrowserStartupWindows", "validateBrowserRestoreThread", "restoreBrowserWindowTabs",
    "browserPanelNavigationSnapshot", "captureBrowserWindowNavigation", "freezeBrowserNavigationForQuit",
    "resumeBrowserNavigationAfterQuitFailure",
    "cancelBrowserQuitAfterBeforeUnload",
    "stopRootWorkerDirectChildren", "stopRootWorkerDirectChildrenOnce",
  ]) {
    const start = source.search(new RegExp(`^(?:async )?function ${name}\\(`, "m"));
    assert.ok(start >= 0, name);
    const tail = source.slice(start + 1).search(/\n(?:async )?function /);
    vm.runInContext(source.slice(start, tail < 0 ? undefined : start + 1 + tail), context);
  }
  return context;
}

test("quit freezes snapshots before native destroyed callbacks; explicit close removes only its window", t => {
  const filePath = fixture(t);
  const store = createBrowserPanelPersistence({ filePath });
  const first = {}, second = {};
  store.register(first);
  store.register(second);
  store.update(first, { tabs: [tab("https://one.test/", "a", true), tab("file:///tmp/a.html", "b")], activeIndex: 1 });
  store.update(second, { tabs: [tab("https://two.test/")], activeIndex: 0 });
  // A cancelled beforeunload never calls closed, so its state remains.
  store.flush();
  assert.equal(JSON.parse(fs.readFileSync(filePath)).windows.length, 2);
  store.closed(second);
  store.freezeForQuit();
  store.closed(first);
  store.update(first, { tabs: [], activeIndex: null });
  const saved = JSON.parse(fs.readFileSync(filePath));
  assert.equal(saved.windows.length, 1);
  assert.equal(saved.windows[0].activeIndex, 1);
  assert.deepEqual(saved.windows[0].tabs.map(t => t.threadId), ["a", "b"]);
  const restarted = createBrowserPanelPersistence({ filePath });
  const [snapshot] = restarted.takeStartupWindows();
  assert.deepEqual(restarted.takeStartupWindows(), []);
  restarted.register({}, snapshot);
  restarted.freezeForQuit();
  assert.deepEqual(JSON.parse(fs.readFileSync(filePath)), saved);
});

test("corrupt whole file is retained and does not prevent future atomic writes", t => {
  const filePath = fixture(t);
  fs.writeFileSync(filePath, "not json");
  const errors = [];
  const store = createBrowserPanelPersistence({ filePath, onError: code => errors.push(code) });
  assert.deepEqual(store.takeStartupWindows(), []);
  assert.equal(fs.readFileSync(filePath, "utf8"), "not json");
  const window = {};
  store.register(window);
  store.update(window, { tabs: [tab("https://good.test/")], activeIndex: 0 });
  store.freezeForQuit();
  assert.equal(JSON.parse(fs.readFileSync(filePath)).version, 1);
  const backup = fs.readdirSync(path.dirname(filePath)).find(name => name.endsWith(".invalid"));
  assert.equal(fs.readFileSync(path.join(path.dirname(filePath), backup), "utf8"), "not json");
  assert.deepEqual(errors, ["browser_state_unreadable"]);
});

test("only navigation metadata is persisted; opaque targets become per-tab errors", t => {
  const filePath = fixture(t);
  const store = createBrowserPanelPersistence({ filePath });
  const window = {};
  store.register(window);
  store.update(window, { tabs: [
    { ...tab("https://good.test/", "real", true), token: "secret", webContentsId: 9, snapshotRef: "old" },
    tab("morpheus-file-preview://document/old-token/review.html"),
  ], activeIndex: 1 });
  store.freezeForQuit();
  const raw = fs.readFileSync(filePath, "utf8");
  for (const forbidden of ["secret", "old-token", "webContentsId", "snapshotRef"]) assert.ok(!raw.includes(forbidden));
  assert.equal(JSON.parse(raw).windows[0].tabs[1].target, null);
});

test("restore isolates invalid, missing and temporarily unavailable threads without granting ownership", async () => {
  const snapshot = { tabs: [
    tab("https://good.test/", "good", true),
    tab("file:///missing.html", "missing", true),
    tab("https://waiting.test/", "offline", true),
    tab("https://ui.test/"),
    { target: null, threadId: null, mcp: false },
  ], activeIndex: 3 };
  const navigated = [], granted = [];
  let selected;
  const restored = await restoreBrowserPanelTabs(snapshot, {
    createTab: async record => ({ state: { threadId: record.threadId } }),
    validateThread: async id => {
      if (id !== "good") throw Object.assign(new Error(id), { code: id === "missing" ? "restore_thread_unavailable" : "restore_backend_unavailable" });
    },
    navigate: async (tab, target) => navigated.push(target),
    grantMcp: (tab, id) => granted.push(id),
    select: tab => { selected = tab; },
    isCancelled: () => false,
  });
  assert.equal(selected, restored[3]);
  assert.deepEqual(granted, ["good"]);
  assert.deepEqual(navigated.sort(), ["https://good.test/", "https://ui.test/"]);
  assert.match(restored[1].state.error, /^restore_thread_unavailable:/);
  assert.match(restored[2].state.error, /^restore_backend_unavailable:/);
  assert.match(restored[4].state.error, /^restore_target_invalid:/);
});

test("startup cancellation does not continue navigation or grant credentials", async () => {
  let cancelled = false, navigations = 0, grants = 0;
  await restoreBrowserPanelTabs({ tabs: [tab("https://good.test/", "good", true)], activeIndex: 0 }, {
    createTab: async () => ({ state: {} }),
    validateThread: async () => { cancelled = true; },
    navigate: async () => { navigations++; },
    grantMcp: () => { grants++; },
    select() {},
    isCancelled: () => cancelled,
  });
  assert.equal(navigations, 0);
  assert.equal(grants, 0);
});

test("native creation failure does not stop other saved slots or shift active selection", async () => {
  const snapshot = { tabs: ["one", "two", "three"].map(name => tab(`https://${name}.test/`)), activeIndex: 2 };
  const navigated = [], failed = [];
  let selected;
  const tabs = await restoreBrowserPanelTabs(snapshot, {
    createTab: async record => {
      if (record.target.includes("two")) throw new Error("native creation failed");
      return { state: {}, target: record.target };
    },
    validateThread() {},
    navigate: async (_tab, target) => navigated.push(target),
    grantMcp() {},
    select: tab => { selected = tab; },
    isCancelled: () => false,
    onCreateError: record => failed.push(record.target),
  });
  assert.equal(tabs[1], null);
  assert.equal(selected, tabs[2]);
  assert.deepEqual(navigated, ["https://one.test/", "https://three.test/"]);
  assert.deepEqual(failed, ["https://two.test/"]);
});

test("atomic rename failure keeps old file and dirty state for a later flush", t => {
  const filePath = fixture(t);
  const store = createBrowserPanelPersistence({ filePath });
  const window = {};
  store.register(window);
  store.update(window, { tabs: [tab("https://old.test/")], activeIndex: 0 });
  store.flush();
  const original = fs.readFileSync(filePath, "utf8");
  const rename = fs.renameSync;
  try {
    fs.renameSync = () => { throw new Error("rename failed"); };
    store.update(window, { tabs: [tab("https://new.test/")], activeIndex: 0 });
    store.flush();
    assert.equal(fs.readFileSync(filePath, "utf8"), original);
  } finally { fs.renameSync = rename; }
  store.flush();
  assert.equal(JSON.parse(fs.readFileSync(filePath)).windows[0].tabs[0].target, "https://new.test/");
  store.freezeForQuit();
});

test("debounce writes the latest ordered snapshot", async t => {
  const filePath = fixture(t);
  const store = createBrowserPanelPersistence({ filePath, debounceMs: 5 });
  const window = {};
  store.register(window);
  store.update(window, { tabs: [tab("https://one.test/")], activeIndex: 0 });
  store.update(window, { tabs: [tab("https://two.test/"), tab("https://one.test/")], activeIndex: 1 });
  await new Promise(resolve => setTimeout(resolve, 30));
  const saved = JSON.parse(fs.readFileSync(filePath));
  assert.deepEqual(saved.windows[0].tabs.map(t => t.target), ["https://two.test/", "https://one.test/"]);
  assert.equal(saved.windows[0].activeIndex, 1);
  store.freezeForQuit();
});

test("actual main validates Core metadata without loading turns, distinguishing archive, missing and temporary failure", async () => {
  const requests = [];
  const context = mainContext({
    browserRestoreThreadsPromise: null,
    appServerClient: { request: async (method, args) => {
      requests.push({ method, args });
      return { data: args.archived
        ? [{ id: "archived" }]
        : [{ id: "cold", modelProvider: "historic-provider", source: "subAgent", lifecycleStatus: { type: "notLoaded" } },
          { id: "closed", lifecycleStatus: { type: "closed" } }],
      };
    } },
  });
  await context.validateBrowserRestoreThread("cold");
  await assert.rejects(context.validateBrowserRestoreThread("closed"), { code: "restore_thread_closed" });
  await assert.rejects(context.validateBrowserRestoreThread("archived"), { code: "restore_thread_archived" });
  await assert.rejects(context.validateBrowserRestoreThread("missing"), { code: "restore_thread_missing" });
  assert.equal(requests.length, 2);
  assert.ok(requests.every(({ method, args }) => method === "thread/list" && args.useStateDbOnly && !args.includeTurns));
  assert.ok(requests.every(({ args }) => args.modelProviders.length === 0 && args.sourceKinds.includes("subAgentThreadSpawn") &&
    args.sourceKinds.includes("exec") && args.sourceKinds.includes("unknown")));
  const unavailable = mainContext({
    browserRestoreThreadsPromise: null,
    appServerClient: { request: async () => { throw new Error("offline"); } },
  });
  await assert.rejects(unavailable.validateBrowserRestoreThread("cold"), { code: "restore_backend_unavailable" });
});

test("a failed thread/list cache is cleared so a later browser restore can retry", async () => {
  let attempts = 0;
  const context = mainContext({
    browserRestoreThreadsPromise: null,
    appServerClient: { request: async (method, args) => {
      attempts += 1;
      if (attempts === 1) throw new Error("offline");
      return { data: args.archived ? [] : [{ id: "cold" }] };
    } },
  });
  await assert.rejects(context.validateBrowserRestoreThread("cold"), {
    code: "restore_backend_unavailable",
  });
  assert.equal(context.browserRestoreThreadsPromise, null);
  await context.validateBrowserRestoreThread("cold");
  assert.equal(attempts, 3);
  assert.notEqual(context.browserRestoreThreadsPromise, null);
});

test("actual main converts local preview capability to source metadata and does not promote UI ownership", t => {
  const filePath = fixture(t);
  const root = path.dirname(filePath);
  fs.mkdirSync(path.join(root, "design"));
  fs.writeFileSync(path.join(root, "design/review.html"), "<h1>Test</h1>");
  const live = { id: "new", state: { threadId: "real" }, view: { webContents: {
    getURL: () => "morpheus-file-preview://document/opaque/design/review.html?q=1#image",
  } } };
  const panel = { tabs: [live], activeTabId: "new" };
  const context = mainContext({
    localHtmlDocumentRegistry: {
      tokenForUrl: () => "opaque",
      documentForToken: () => ({ canonicalRoot: fs.realpathSync(root) }),
    },
    browserMcpTools: { isOwned: () => false },
  });
  const snapshot = context.browserPanelNavigationSnapshot(panel);
  assert.equal(snapshot.tabs[0].target, pathToFileURL(fs.realpathSync(path.join(root, "design/review.html"))).href + "?q=1#image");
  assert.equal(snapshot.tabs[0].threadId, "real");
  assert.equal(snapshot.tabs[0].mcp, false);
  assert.ok(!JSON.stringify(snapshot).includes("opaque"));
  // A failed preview navigation must not become a fresh file capability to a
  // path outside the old token's root on the next launch.
  fs.symlinkSync(path.dirname(root), path.join(root, "escape"));
  live.view.webContents.getURL = () => "morpheus-file-preview://document/opaque/escape";
  assert.equal(context.browserPanelNavigationSnapshot(panel).tabs[0].target, null);
});

test("actual main startup is once-only, preserves window order and skips no extra empty windows", async () => {
  const snapshots = [{ tabs: [tab("https://one.test/")], activeIndex: 0 },
    { tabs: [tab("https://two.test/")], activeIndex: 0 }];
  const created = [];
  const context = mainContext({
    browserStartupRestorePromise: null, quittingAfterAppServerStop: false,
    browserNavigationPersistence: { takeStartupWindows: () => snapshots },
    createWindow: async options => { const window = { order: created.length }; created.push(options); return window; },
  });
  const [first, duplicate] = await Promise.all([context.restoreBrowserStartupWindows(), context.restoreBrowserStartupWindows()]);
  assert.equal(first, duplicate);
  assert.equal(created.length, 2);
  assert.equal(created[0].background, false);
  assert.equal(created[1].background, true);
});

test("empty Browser windows are not resurrected", t => {
  const filePath = fixture(t);
  fs.writeFileSync(filePath, JSON.stringify({ version: 1, windows: [{ tabs: [], activeIndex: null }] }));
  const store = createBrowserPanelPersistence({ filePath });
  assert.deepEqual(store.takeStartupWindows(), []);
  store.freezeForQuit();
});

test("actual main restore sets owner selection without attaching/focus and leaves early user selection intact", async () => {
  const panel = { tabs: [], activeTabId: null, window: { isDestroyed: () => false } };
  const grants = [], navigated = [];
  const context = mainContext({
    restoreBrowserPanelTabs, quittingAfterAppServerStop: false,
    browserPanelForWindow: () => panel,
    createBrowserPanelTab: async (_panel, options) => {
      const tab = { id: String(panel.tabs.length), state: { threadId: options.threadId }, view: {
        webContents: { isDestroyed: () => false },
      } };
      panel.tabs.push(tab);
      if (panel.tabs.length === 1) panel.activeTabId = "early-user-choice";
      return tab;
    },
    navigateBrowserMcpTab: async (entry, target) => navigated.push(target),
    browserMcpTools: { restoreOwnership: (tab, id) => grants.push(id) },
    sendBrowserPanelState() {},
  });
  context.validateBrowserRestoreThread = async () => {};
  await context.restoreBrowserWindowTabs(panel.window, {
    tabs: [tab("https://good.test/", "real", true), tab("https://ui.test/", "real", false)], activeIndex: 1,
  });
  assert.equal(panel.activeTabId, "early-user-choice");
  assert.deepEqual(grants, ["real"]);
  assert.equal(navigated.length, 2);
  assert.ok(panel.tabs.every(tab => tab.browserRestorePending === false && tab.browserRestoreRecord === null));
});

test("actual main failed-quit resume marks only pending restore and leaves settled tabs usable", () => {
  const successful = { browserRestorePending: false, browserRestoreRecord: null, state: { error: null },
    browserRestoreAbort: new AbortController() };
  const pending = { browserRestorePending: true, browserRestoreRecord: { target: "https://pending.test/" },
    state: { loading: true, error: null }, browserRestoreAbort: new AbortController() };
  const window = { isDestroyed: () => false };
  const panel = { window, tabs: [successful, pending] };
  let frozen = false, resumed = false;
  const context = mainContext({
    windows: new Set([window]), browserPanelsByWindowId: new Map([[1, panel]]),
    browserNavigationPersistence: { freezeForQuit: () => { frozen = true; }, resumeAfterQuitFailure: () => { resumed = true; } },
  });
  context.captureBrowserWindowNavigation = () => {};
  context.freezeBrowserNavigationForQuit();
  assert(frozen);
  assert.equal(successful.browserRestoreAbort.signal.aborted, false);
  assert.equal(pending.browserRestoreAbort.signal.aborted, true);
  context.resumeBrowserNavigationAfterQuitFailure();
  assert(resumed);
  assert.equal(successful.state.error, null);
  assert.match(pending.state.error, /^restore_cancelled:/);
});

test("actual main failed-quit resume restarts an app-server already stopped by the blocked quit", async () => {
  let restarts = 0, releaseRestart, proxyStarts = 0;
  const context = mainContext({
    windows: new Set(), browserPanelsByWindowId: new Map(),
    browserNavigationPersistence: { freezeForQuit() {}, resumeAfterQuitFailure() {} },
    computerUseHttpProxy: { start: async () => { proxyStarts++; return { url: "http://127.0.0.1:4444/mcp", token: "t" }; } },
    appServerClient: {
      status: { connected: false },
      privateEnvironment: {},
      restart(reason) {
        restarts++;
        return new Promise((resolve) => { releaseRestart = () => resolve({ ok: true, reason }); });
      },
    },
    browserMcpServer: {
      start: async () => "http://127.0.0.1:5555/mcp",
      getAdminEnvironment: () => ({
        MORPHEUS_BROWSER_MCP_INTERNAL_URL: "http://127.0.0.1:5555/internal/mcp-thread-token",
        MORPHEUS_BROWSER_MCP_ADMIN_TOKEN: "c".repeat(64),
      }),
    },
  });
  context.resumeBrowserNavigationAfterQuitFailure();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(restarts, 1);
  assert.equal(context.appServerClient.privateEnvironment.MORPHEUS_BROWSER_MCP_URL, "http://127.0.0.1:5555/mcp");
  assert.equal(context.appServerClient.privateEnvironment.MORPHEUS_BROWSER_MCP_INTERNAL_URL, "http://127.0.0.1:5555/internal/mcp-thread-token");
  assert.equal(context.appServerClient.privateEnvironment.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN, "c".repeat(64));
  assert.equal(proxyStarts, 1);
  assert.equal(context.appServerClient.privateEnvironment.MORPHEUS_COMPUTER_USE_HTTP_URL, "http://127.0.0.1:4444/mcp");
  releaseRestart();
  await new Promise((resolve) => setImmediate(resolve));

  // A duplicate failed-quit notification while the restart is still in
  // flight must not race a second restart.
  context.appServerClient.status.connected = false;
  let releaseSecond;
  context.appServerClient.restart = (reason) => { restarts++; return new Promise((resolve) => { releaseSecond = () => resolve({ ok: true, reason }); }); };
  context.resumeBrowserNavigationAfterQuitFailure();
  await new Promise((resolve) => setImmediate(resolve));
  context.resumeBrowserNavigationAfterQuitFailure();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(restarts, 2);
  releaseSecond();
  await new Promise((resolve) => setImmediate(resolve));

  // A still-connected app-server (helper failed before the app-server stop)
  // must not be restarted.
  context.appServerClient.status.connected = true;
  context.resumeBrowserNavigationAfterQuitFailure();
  assert.equal(restarts, 2);

  // Fatal exits never reopen the app-server.
  context.appServerClient.status.connected = false;
  context.fatalPayloadExitRequested = true;
  context.resumeBrowserNavigationAfterQuitFailure();
  assert.equal(restarts, 2);
});

test("actual beforeunload cancellation resets existing normal quit readiness but never resumes fatal work", () => {
  let resumed = 0;
  const context = mainContext({ computerUseQuitReady: true });
  context.resumeBrowserNavigationAfterQuitFailure = () => { resumed++; context.computerUseQuitReady = false; };
  context.cancelBrowserQuitAfterBeforeUnload();
  assert.equal(resumed, 1);
  assert.equal(context.computerUseQuitReady, false);
  context.computerUseQuitReady = true;
  context.fatalPayloadExitRequested = true;
  context.cancelBrowserQuitAfterBeforeUnload();
  assert.equal(resumed, 1);
});

test("actual normal quit keeps exit zero after child cleanup, cancellation and retry", async () => {
  const { EventEmitter } = require("node:events");
  for (const mode of ["normal", "cancel", "stop-failure", "development"]) {
    const app = new EventEmitter();
    app.isPackaged = mode !== "development";
    let stops = 0, helperStops = 0, closes = 0;
    const supervisorDisposals = [];
    let failStop = mode === "stop-failure", cancelClose = mode === "cancel";
    const exits = [];
    const context = mainContext({
      app, bootstrapRuntimeRecovery: null,
      appServerSupervisor: { dispose() { supervisorDisposals.push(stops); } },
      windows: new Set(), browserPanelsByWindowId: new Map(),
      browserNavigationPersistence: { freezeForQuit() {}, resumeAfterQuitFailure() {} },
      appServerClient: { status: { connected: true }, stop: async () => {
        stops++;
        return { ok: !failStop, reason: "fixture stop failure" };
      } },
      computerUseHttpSupervisor: { stop: async () => { helperStops++; return { stopped: true }; } },
      computerUseHttpProxy: {
        stop: async () => ({ stopped: true }),
        start: async () => ({ url: "http://127.0.0.1:4444/mcp" }),
      },
      browserMcpServer: { stop: async () => {} },
      console: { error() {} },
    });
    const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
    const start = source.indexOf("let computerUseQuitReady = false;");
    const end = source.indexOf("\nfunction browserPanelForEvent", start);
    vm.runInContext(source.slice(start, end), context);
    app.quit = () => {
      let prevented = false;
      app.emit("before-quit", { preventDefault() { prevented = true; } });
      if (prevented) return;
      closes++;
      if (cancelClose) {
        context.cancelBrowserQuitAfterBeforeUnload();
        return;
      }
      app.emit("will-quit", { preventDefault() { prevented = true; } });
      if (!prevented) exits.push(0);
    };
    app.quit();
    app.quit();
    await vm.runInContext("computerUseQuitInFlight", context);
    assert.equal(stops, 1, "duplicate quit shares the owned child cleanup");
    if (mode === "cancel" || mode === "stop-failure") {
      assert.deepEqual(exits, []);
      assert.equal(vm.runInContext("computerUseQuitReady", context), false);
      failStop = false;
      cancelClose = false;
      app.quit();
      await vm.runInContext("computerUseQuitInFlight", context);
      assert.equal(stops, 2);
    }
    assert.deepEqual(exits, [0]);
    // Cancelled and app-server-stop-failed quits retry the idempotent helper
    // stop before the second app-server stop attempt.
    assert.equal(helperStops, mode === "cancel" || mode === "stop-failure" ? 2 : 1);
    assert.equal(closes, mode === "cancel" ? 2 : 1);
    // Disposal happens only once Electron commits to quitting, never on a
    // cancelled or failed quit that leaves the app running.
    assert.deepEqual(supervisorDisposals, [stops]);
  }
});

test("a failed quit resumes snapshot updates and explicit close before the next quit", t => {
  const filePath = fixture(t);
  const store = createBrowserPanelPersistence({ filePath });
  const window = {}, closedDuringQuit = {};
  store.register(window); store.register(closedDuringQuit);
  store.update(window, { tabs: [tab("https://before.test/")], activeIndex: 0 });
  store.update(closedDuringQuit, { tabs: [tab("https://closed.test/")], activeIndex: 0 });
  store.freezeForQuit();
  store.closed(closedDuringQuit);
  store.resumeAfterQuitFailure(new Set([window]));
  store.update(window, { tabs: [tab("https://after.test/")], activeIndex: 0 });
  store.freezeForQuit();
  assert.deepEqual(JSON.parse(fs.readFileSync(filePath)).windows.map(w => w.tabs[0].target), ["https://after.test/"]);
  store.resumeAfterQuitFailure(new Set([window]));
  store.closed(window);
  assert.equal(JSON.parse(fs.readFileSync(filePath)).windows.length, 0);
});

test("actual relaunch adapter failure hooks resume navigation persistence for cleanup and relaunch errors", async t => {
  const { createAppRelaunchAdapter } = require("./appLifecycle.cjs");
  for (const failure of ["cleanup", "relaunch"]) {
    const filePath = fixture(t);
    const store = createBrowserPanelPersistence({ filePath });
    const window = {};
    store.register(window);
    store.update(window, { tabs: [tab("https://before.test/")], activeIndex: 0 });
    const adapter = createAppRelaunchAdapter({
      beforeExit: async () => { store.freezeForQuit(); if (failure === "cleanup") throw new Error("cleanup failed"); },
      onFailure: () => store.resumeAfterQuitFailure(new Set([window])),
      app: { relaunch() { if (failure === "relaunch") throw new Error("relaunch failed"); }, exit() { assert.fail("Must not exit"); } },
      logger: { error() {} },
    });
    assert.equal((await adapter.requestRelaunch()).relaunching, false);
    store.update(window, { tabs: [tab("https://after.test/")], activeIndex: 0 });
    store.flush();
    assert.equal(JSON.parse(fs.readFileSync(filePath)).windows[0].tabs[0].target, "https://after.test/");
    store.closed(window);
    assert.equal(JSON.parse(fs.readFileSync(filePath)).windows.length, 0);
    store.freezeForQuit();
  }
  const original = require("./appLifecycle.cjs").createAppRelaunchAdapter({
    app: { relaunch() {}, exit() {} },
    beforeExit: async () => { throw Object.assign(new Error("original cleanup failure"), { code: "original" }); },
    onFailure: () => { throw new Error("secondary callback failure"); },
    logger: { error() {} },
  });
  assert.equal((await original.requestRelaunch()).reason, "original cleanup failure");
});

test("merged main coalesces real child stops, rearms normal recovery, and preserves fatal latch", async t => {
  const { spawn } = require("node:child_process");
  const { once } = require("node:events");
  const { createAppRelaunchAdapter } = require("./appLifecycle.cjs");
  const children = [];
  let current, stops = 0, helperFails = true, frozen = false, helperStopCalls = 0;
  t.after(async () => {
    for (const child of children) {
      // These interval-only children never spawn descendants. Once reaped,
      // their old numeric process-group identity must not be signalled.
      if (child.exitCode !== null || child.signalCode !== null) continue;
      let timer;
      const pending = child.exitCode === null && child.signalCode === null ? once(child, "exit") : null;
      try {
        process.kill(-child.pid, "SIGKILL");
        if (pending) await Promise.race([pending, new Promise((_, reject) => {
          timer = setTimeout(() => reject(new Error("owned child cleanup deadline")), 1500);
        })]);
      } catch (error) { if (error.code !== "ESRCH") throw error; }
      finally { clearTimeout(timer); }
    }
  });
  async function newChild() {
    const child = spawn(process.execPath, ["-e", "setInterval(()=>{},1000)"], { detached: true, stdio: "ignore" });
    children.push(child);
    await once(child, "spawn");
    process.kill(child.pid, 0);
    current = child;
    return child;
  }
  const context = mainContext({
    windows: new Set(), browserPanelsByWindowId: new Map(),
    browserNavigationPersistence: {
      freezeForQuit: () => { frozen = true; },
      resumeAfterQuitFailure: () => { frozen = false; },
    },
    appServerClient: {
      status: { connected: true },
      stop: async () => {
        stops++;
        const child = current;
        if (child.exitCode === null && child.signalCode === null) {
          let timer;
          const exited = once(child, "exit");
          child.kill("SIGTERM");
          try {
            await Promise.race([exited, new Promise((_, reject) => {
              timer = setTimeout(() => reject(new Error("owned child exit deadline")), 1500);
            })]);
          } finally { clearTimeout(timer); }
        }
        return { ok: true };
      },
    },
    computerUseHttpSupervisor: { stop: async () => { helperStopCalls++; return { stopped: !helperFails }; } },
    computerUseHttpProxy: { stop: async () => ({ stopped: true }) },
    browserMcpServer: { stop: async () => {} },
  });
  await newChild();
  const first = context.stopRootWorkerDirectChildren("normal quit");
  assert.equal(first, context.stopRootWorkerDirectChildren("concurrent normal quit"));
  await assert.rejects(first, { code: "computer-use-helper-exit-unproven" });
  context.resumeBrowserNavigationAfterQuitFailure();
  assert.equal(frozen, false);
  assert.equal(context.directChildrenStop, null);
  // A helper shutdown failure must leave the app-server connected for retry.
  assert.equal(stops, 0);
  assert.equal(helperStopCalls, 1);
  helperFails = false;
  await newChild();
  const relaunch = createAppRelaunchAdapter({
    app: { relaunch() { throw new Error("isolated relaunch throw"); }, exit() { assert.fail("Must remain alive"); } },
    beforeExit: reason => context.stopRootWorkerDirectChildren(reason),
    onFailure: () => context.resumeBrowserNavigationAfterQuitFailure(),
  });
  assert.equal((await relaunch.requestRelaunch()).relaunching, false);
  assert.equal(frozen, false);
  assert.equal(context.directChildrenStop, null);
  const third = await newChild();
  const finalStop = context.stopRootWorkerDirectChildren("later normal quit");
  assert.notEqual(finalStop, first);
  assert.equal(finalStop, context.stopRootWorkerDirectChildren("concurrent later quit"));
  await finalStop;
  assert.notEqual(third.signalCode, null);
  // First helper failure (0 app-server stops) + relaunch cleanup (1) + final
  // cleanup (1): the app-server is only stopped once the helper is proven
  // stopped, and a later cleanup reuses the coalesced successful attempt.
  assert.equal(stops, 2);
  assert.equal(helperStopCalls, 3);
  context.fatalPayloadExitRequested = true;
  context.quittingAfterAppServerStop = true;
  context.resumeBrowserNavigationAfterQuitFailure();
  assert.equal(frozen, true);
  assert.equal(context.directChildrenStop, finalStop);
  assert.equal(context.stopRootWorkerDirectChildren("fatal duplicate"), finalStop);
  assert.equal(stops, 2);
});

test("actual normal-quit rejection after fatal latch cannot reopen restoration or clear the stop attempt", async () => {
  const { EventEmitter } = require("node:events");
  const app = new EventEmitter();
  let rejectStop, resumed = 0, frozen = false;
  app.quit = () => assert.fail("Fatal rejection must not request normal quit");
  const context = mainContext({
    app, bootstrapRuntimeRecovery: null, windows: new Set(), browserPanelsByWindowId: new Map(),
    browserStartupRestorePromise: null,
    browserNavigationPersistence: {
      freezeForQuit: () => { frozen = true; },
      resumeAfterQuitFailure: () => { resumed++; },
      takeStartupWindows: () => [{ tabs: [tab("https://never.test/")], activeIndex: 0 }],
    },
    createWindow: () => assert.fail("Fatal latch must not create a restored window"),
    appServerClient: { status: { connected: true }, stop: () => new Promise((_, reject) => { rejectStop = reject; }) },
    logger: { error() {} },
  });
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("let computerUseQuitReady = false;");
  const end = source.indexOf("\nfunction browserPanelForEvent", start);
  vm.runInContext(source.slice(start, end), context);
  app.emit("before-quit", { preventDefault() {} });
  // The helper/proxy stops are awaited before the app-server stop is reached.
  for (let i = 0; i < 4; i++) await new Promise((resolve) => setImmediate(resolve));
  const attempt = context.directChildrenStop;
  assert(attempt);
  context.fatalPayloadExitRequested = true;
  context.quittingAfterAppServerStop = true;
  assert.equal(context.stopRootWorkerDirectChildren("concurrent fatal"), attempt);
  rejectStop(new Error("isolated concurrent failure"));
  await assert.rejects(attempt, /isolated concurrent failure/);
  await vm.runInContext("computerUseQuitInFlight", context);
  assert.equal(context.quittingAfterAppServerStop, true);
  assert.equal(context.directChildrenStop, attempt);
  assert.equal(resumed, 0);
  assert.equal(frozen, true);
  assert.equal(await context.restoreBrowserStartupWindows(), null);
});

test("renderer fatal latch alone cancels startup and tab restoration before shutdown evidence finishes", async () => {
  const window = { isDestroyed: () => false };
  const panel = { window, tabs: [], activeTabId: null };
  const context = mainContext({
    fatalPayloadExitRequested: true, quittingAfterAppServerStop: false, browserStartupRestorePromise: null,
    browserNavigationPersistence: { takeStartupWindows: () => [{ tabs: [tab("https://never.test/")], activeIndex: 0 }] },
    createWindow: () => assert.fail("Fatal must block window restore"),
    browserPanelForWindow: () => panel, restoreBrowserPanelTabs,
    createBrowserPanelTab: () => assert.fail("Fatal must block tab restore"),
    sendBrowserPanelState() {},
  });
  assert.equal(await context.restoreBrowserStartupWindows(), null);
  await context.restoreBrowserWindowTabs(window, { tabs: [tab("https://never.test/")], activeIndex: 0 });
  assert.equal(panel.tabs.length, 0);
  context.browserStartupRestorePromise = null;
  context.browserNavigationPersistence.takeStartupWindows = () => [];
  context.activateCurrentPayloadWindow = () => assert.fail("Fatal must block empty-profile activation");
  assert.equal(await context.restoreBrowserStartupWindows(), null);
});
