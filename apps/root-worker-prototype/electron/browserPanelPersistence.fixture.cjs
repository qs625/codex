"use strict";

// Two separate real Electron launches, shared isolated profile and real Core
// metadata. Executes production main restore/snapshot/quit seams, not a copy.
const { app, BaseWindow, WebContentsView, protocol, net, session } = require("electron");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const assert = require("node:assert/strict");
const { randomUUID } = require("node:crypto");
const { pathToFileURL } = require("node:url");
const { spawn } = require("node:child_process");
const readline = require("node:readline");
const { createApplicationWindow } = require("./applicationWindow.cjs");
const { createBrowserPanelTabLifecycle, closeBrowserPanelTabLifecycle } = require("./browserPanelTabs.cjs");
const { createBrowserPanelPersistence, restoreBrowserPanelTabs } = require("./browserPanelPersistence.cjs");
const { createLocalHtmlDocumentRegistry, resolveLocalHtmlDocument, persistedProjectRoot } = require("./localHtmlDocument.cjs");
const { createBrowserMcpLocalFiles } = require("./browserMcpLocalFiles.cjs");
const { createBrowserMcpTools } = require("./browserMcpTools.cjs");
const { browserPanelWebPreferences, browserSessionPartition } = require("./browserPanelConfig.cjs");
const { buildThreadListParams } = require("./threadConfig.cjs");
const output = process.env.R328_OUTPUT;
const phase = Number(process.env.R328_PHASE);
assert(output && [1, 2].includes(phase));
app.setPath("userData", path.join(output, "profile"));
protocol.registerSchemesAsPrivileged([{ scheme: "morpheus-file-preview",
  privileges: { standard: true, secure: true, supportFetchAPI: true } }]);
app.on("window-all-closed", () => trace("window-all-closed"));
const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
const windows = new Set(), panels = new Map(), compositions = new Map();
const selectedThreads = new Map(), contents = [];
const registry = createLocalHtmlDocumentRegistry({ protocolName: "morpheus-file-preview" });
const store = createBrowserPanelPersistence({ filePath: path.join(app.getPath("userData"), "browser-navigation.json") });
const facts = { phase, native: process.versions.electron, restored: [], focusEvents: 0 };
function trace(event) { (facts.events ??= []).push(event); writeFacts(); }
let core, context, localFiles, quitting = false, requestId = 0;
const requests = new Map();
function rpc(method, params) {
  const id = ++requestId;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => { requests.delete(id); reject(new Error(`Core ${method} deadline`)); }, method === "initialize" ? 25000 : 10000);
    requests.set(id, { resolve: value => { clearTimeout(timer); resolve(value); }, reject: error => { clearTimeout(timer); reject(error); } });
    core.stdin.write(JSON.stringify({ id, method, params }) + "\n");
  });
}
async function startCore() {
  const coreHome = path.join(output, "core");
  const coreEnv = { ...process.env, MORPHEUS_HOME: coreHome, CODEX_HOME: coreHome, MORPHEUS_COMPUTER_USE_DISABLED: "1" };
  for (const key of ["MORPHEUS_BROWSER_MCP_URL", "MORPHEUS_COMPUTER_USE_HTTP_URL",
    "MORPHEUS_COMPUTER_USE_HTTP_BEARER_TOKEN", "CODEX_CONNECTORS_TOKEN"]) delete coreEnv[key];
  core = spawn(process.env.R328_APP_SERVER, ["--listen", "stdio://"], {
    cwd: coreHome, env: coreEnv, stdio: ["pipe", "pipe", "pipe"],
  });
  core.stderr.pipe(fs.createWriteStream(path.join(output, `core-${phase}.log`)));
  readline.createInterface({ input: core.stdout }).on("line", line => {
    const message = JSON.parse(line);
    const pending = requests.get(message.id);
    if (!pending) return;
    requests.delete(message.id);
    if (message.error) pending.reject(Object.assign(new Error(message.error.message), { code: message.error.code }));
    else pending.resolve(message.result);
  });
  await rpc("initialize", { clientInfo: { name: "r328_native_fixture", version: "1" }, capabilities: { experimentalApi: true } });
  core.stdin.write(JSON.stringify({ method: "initialized" }) + "\n");
}
async function stopCore() {
  trace("core-stop-start");
  if (!core || core.exitCode !== null) return;
  core.stdin.end();
  await new Promise(resolve => {
    const timeout = setTimeout(() => { core.kill("SIGTERM"); resolve(); }, 3000);
    core.once("exit", () => { clearTimeout(timeout); resolve(); });
  });
  trace("core-stop-finished");
}
function mainFunction(name) {
  const start = source.search(new RegExp(`^(?:async )?function ${name}\\(`, "m"));
  assert(start >= 0, name);
  const next = source.slice(start + 1).search(/\n(?:async )?function /);
  vm.runInContext(source.slice(start, next < 0 ? undefined : start + 1 + next), context);
}
function panelForWindow(window) { return panels.get(window.id); }
async function createTab(panel, { activate = false, threadId = null } = {}) {
  return createBrowserPanelTabLifecycle(panel, { activate }, {
    allocateTab: () => {
      const view = new WebContentsView({ webPreferences: browserPanelWebPreferences({
        preloadPath: path.join(__dirname, "browserPagePreload.bundle.cjs"),
      }) });
      contents.push(view.webContents);
      return { id: `browser-tab-${randomUUID()}`, view, state: { threadId, loading: false, error: null } };
    },
    bindTab: (_panel, tab) => { compositions.get(panel.window).observeFocus(tab.view.webContents); compositions.get(panel.window).syncBrowserViews(); },
    disposeTab: dispose,
    selectTab: (_panel, id) => { panel.activeTabId = id; },
  });
}
async function dispose(panel, tab) {
  tab.browserRestoreAbort?.abort();
  panel.window.contentView.removeChildView(tab.view);
  if (!tab.view.webContents.isDestroyed()) tab.view.webContents.destroy();
}
async function closeTab(panel, id) {
  await closeBrowserPanelTabLifecycle(panel, id, { detachAttachedView() {}, attachActiveView() {}, disposeTab: dispose });
  context.captureBrowserWindowNavigation(panel);
}
async function load(entry, url, signal) {
  signal.throwIfAborted();
  entry.tab.pendingNavigationTarget = url;
  entry.tab.state.loading = true;
  context.captureBrowserWindowNavigation(entry.panel);
  const stop = () => { if (!entry.tab.view.webContents.isDestroyed()) entry.tab.view.webContents.stop(); };
  signal.addEventListener("abort", stop, { once: true });
  try {
    await entry.tab.view.webContents.loadURL(url);
    signal.throwIfAborted();
    await entry.tab.view.webContents.executeJavaScript(
      "new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))",
    );
    signal.throwIfAborted();
    entry.tab.state.error = null;
  } finally {
    signal.removeEventListener("abort", stop);
    entry.tab.pendingNavigationTarget = null;
    entry.tab.state.loading = false;
    context.captureBrowserWindowNavigation(entry.panel);
  }
}
async function createWindow({ browserSnapshot = null } = {}) {
  const panel = { tabs: [], activeTabId: null, destroying: false,
    visibleSurfaceIds: new Set(), attachedTabIdBySurfaceId: new Map(), boundsBySurfaceId: new Map(),
    bounds: { x: 0, y: 0, width: 800, height: 600 } };
  const composition = createApplicationWindow({ BaseWindow, WebContentsView, getPanel: () => panel,
    options: { show: false, width: 800, height: 600, backgroundColor: "#202f40" },
    webPreferences: { contextIsolation: true, sandbox: true } });
  panel.window = composition.window;
  windows.add(panel.window); panels.set(panel.window.id, panel); compositions.set(panel.window, composition);
  selectedThreads.set(panel.window.id, "unchanged-user-selection");
  store.register(panel.window, browserSnapshot);
  panel.restoreFocusEvents = 0;
  panel.window.on("focus", () => { facts.focusEvents++; panel.restoreFocusEvents++; });
  panel.window.on("closed", () => {
    trace("native-window-closed");
    store.closed(panel.window);
    panel.destroying = true;
    for (const tab of panel.tabs) if (!tab.view.webContents.isDestroyed()) tab.view.webContents.destroy();
    panels.delete(panel.window.id); windows.delete(panel.window);
  });
  panel.window.on("close", () => trace("native-window-close"));
  composition.rootContents.on("will-prevent-unload", () => trace("root-will-prevent-unload"));
  composition.rootContents.on("will-prevent-unload", () => context.cancelBrowserQuitAfterBeforeUnload());
  composition.rootContents.on("destroyed", () => trace("root-destroyed"));
  await composition.rootContents.loadURL("data:text/html,<h1>Unchanged root surface</h1>");
  panel.window.showInactive();
  await composition.rootContents.executeJavaScript(
    "new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))",
  );
  if (browserSnapshot) {
    const focusBefore = panel.restoreFocusEvents;
    panel.restored = context.restoreBrowserWindowTabs(panel.window, browserSnapshot).then(() => {
      assert.equal(panel.restoreFocusEvents, focusBefore);
    });
  }
  return panel.window;
}
function call(threadId, input) { return context.browserMcpTools.callTool("browser", input, { threadId, signal: new AbortController().signal }); }
function writeFacts() { fs.writeFileSync(path.join(output, `phase-${phase}.json`), JSON.stringify(facts, null, 2)); }
app.whenReady().then(async () => {
  await startCore();
  const preview = async request => {
    const target = await registry.targetForUrl(request.url);
    return target ? net.fetch(target.url) : new Response("", { status: 404 });
  };
  protocol.handle("morpheus-file-preview", preview);
  session.fromPartition(browserSessionPartition).protocol.handle("morpheus-file-preview", preview);
  context = vm.createContext({ console, AbortController, URL, path, pathToFileURL, randomUUID, nodeFs: fs, process,
    browserStartupRestorePromise: null, browserRestoreThreadsPromise: null, quittingAfterAppServerStop: false,
    directChildrenStop: null,
    fatalPayloadExitRequested: false,
    browserNavigationPersistence: store, restoreBrowserPanelTabs, buildThreadListParams,
    app, bootstrapRuntimeRecovery: null,
    appServerClient: { request: rpc, status: { connected: false } },
    computerUseHttpSupervisor: { stop: async () => {
      trace("helper-stop");
      if (context.failNextStop) { context.failNextStop = false; return { stopped: false, reason: "isolated fixture stop failure" }; }
      return { stopped: true };
    } },
    computerUseHttpProxy: {
      stop: async () => ({ stopped: true }),
      start: async () => ({ url: "http://127.0.0.1:4444/mcp" }),
    },
    browserMcpServer: { stop: async () => {} },
    browserPanelsByWindowId: panels, windows,
    rendererThreadContextByWindowId: selectedThreads, localHtmlDocumentRegistry: registry,
    createBrowserMcpTools, browserPanelForWindow: panelForWindow,
    browserPanelForTab: tab => [...panels.values()].find(panel => panel.tabs.includes(tab)),
    createBrowserPanelTab: createTab, closeBrowserPanelTab: closeTab, createWindow,
    sendBrowserPanelState: panel => context.captureBrowserWindowNavigation(panel),
    navigateBrowserMcpTab: (entry, url, signal) => localFiles.navigate(entry, url, signal),
    // The production adapter also exposes the project-task seams. This fixture
    // only drives Browser/persistence behavior, so these are inert stand-ins
    // that keep the main.cjs slice constructible without a real store or map.
    getProjectTaskStore: () => null,
    threadCwdById: new Map(),
    // The production adapter slice reads this map when deciding `/self` app-ui
    // visibility; an empty map keeps every fixture thread non-self.
    threadAgentPathById: new Map(),
    broadcastProjectTasksChanged: () => {},
  });
  for (const name of ["restoreBrowserStartupWindows", "validateBrowserRestoreThread", "restoreBrowserWindowTabs",
    "browserPanelNavigationSnapshot", "captureBrowserWindowNavigation", "freezeBrowserNavigationForQuit",
    "resumeBrowserNavigationAfterQuitFailure", "cancelBrowserQuitAfterBeforeUnload",
    "stopRootWorkerDirectChildren", "stopRootWorkerDirectChildrenOnce"]) mainFunction(name);
  const allClosedStart = source.indexOf('app.on("window-all-closed", () => {');
  const quitStart = source.indexOf("let computerUseQuitReady = false;");
  const quitEnd = source.indexOf("\nfunction browserPanelForEvent", quitStart);
  vm.runInContext(source.slice(allClosedStart, quitEnd), context);
  const start = source.indexOf("const browserMcpTools = createBrowserMcpTools(");
  const end = source.indexOf("const browserMcpServer =", start);
  vm.runInContext(`${source.slice(start, end)} globalThis.browserMcpTools = browserMcpTools;`, context);
  localFiles = createBrowserMcpLocalFiles({ registry, navigate: load, localHtmlContext: async threadId => {
    const page = await rpc("thread/list", buildThreadListParams());
    return persistedProjectRoot(page.data, threadId);
  } });
  const project = path.join(output, "project");
  const localPath = path.join(project, "local.html"), missingPath = path.join(project, "later-missing.html");
  let ids;
  if (phase === 1) {
    fs.mkdirSync(project, { recursive: true });
    const html = "<title>Local restored</title><h1>Local page</h1><input aria-label='Name'><button onclick=\"document.querySelector('h1').textContent='clicked'\">Apply</button>";
    fs.writeFileSync(localPath, html); fs.writeFileSync(missingPath, html);
    ids = {};
    for (const name of ["A", "B", "archived"]) {
      const response = await rpc("thread/start", { cwd: project, agentPath: `/r328_${name.toLowerCase()}`, persistExtendedHistory: true, ephemeral: false });
      ids[name] = response.thread.id;
    }
    fs.writeFileSync(path.join(output, "thread-ids.json"), JSON.stringify(ids));
    const first = await createWindow();
    const panel = panelForWindow(first);
    await call(ids.A, { action: "open", url: process.env.R328_HTTP_URL });
    await call(ids.B, { action: "open", url: pathToFileURL(localPath).href });
    const ui = await createTab(panel, { threadId: ids.A });
    await localFiles.navigate({ panel, tab: ui }, process.env.R328_HTTP_URL, new AbortController().signal);
    const missing = await createTab(panel, { threadId: ids.B });
    await localFiles.navigate({ panel, tab: missing }, pathToFileURL(missingPath).href, new AbortController().signal);
    const archived = await createTab(panel, { threadId: ids.archived });
    await localFiles.navigate({ panel, tab: archived }, process.env.R328_HTTP_URL, new AbortController().signal);
    await rpc("thread/archive", { threadId: ids.archived });
    const deleted = await createTab(panel, { threadId: ids.A });
    await localFiles.navigate({ panel, tab: deleted }, process.env.R328_HTTP_URL + "closed", new AbortController().signal);
    await closeTab(panel, deleted.id);
    panel.activeTabId = panel.tabs[1].id;
    context.captureBrowserWindowNavigation(panel);
    const old = await call(ids.A, { action: "snapshot", tabId: panel.tabs[0].id });
    facts.oldSnapshot = { tabId: panel.tabs[0].id, snapshotId: old.snapshotId, ref: old.elements[0]?.ref };
    facts.oldLocalUrl = panel.tabs[1].view.webContents.getURL();
    facts.tabIds = panel.tabs.map(tab => tab.id);
    const closedWindow = await createWindow();
    closedWindow.close();
    await new Promise(resolve => setTimeout(resolve, 100));
    assert(closedWindow.isDestroyed());
    const root = compositions.get(first).rootContents;
    await root.executeJavaScript("window.onbeforeunload=()=>false;undefined");
    first.close();
    await new Promise(resolve => setTimeout(resolve, 100));
    assert(!first.isDestroyed());
    facts.beforeunloadCancelled = true;
    app.quit();
    await new Promise(resolve => setTimeout(resolve, 150));
    assert(!first.isDestroyed());
    assert.equal(vm.runInContext("computerUseQuitReady", context), false);
    facts.quitBeforeunloadResumed = true;
    await root.executeJavaScript("window.onbeforeunload=null;undefined");
    const second = await createWindow();
    const secondPanel = panelForWindow(second);
    const extra = await createTab(secondPanel, { threadId: ids.A });
    await localFiles.navigate({ panel: secondPanel, tab: extra }, process.env.R328_HTTP_URL, new AbortController().signal);
    secondPanel.activeTabId = extra.id;
    context.captureBrowserWindowNavigation(secondPanel);
    fs.unlinkSync(missingPath);
  } else {
    ids = JSON.parse(fs.readFileSync(path.join(output, "thread-ids.json")));
    const coreMetadata = await rpc("thread/list", buildThreadListParams());
    const historical = coreMetadata.data.find(thread => thread.id === ids.B);
    assert(historical);
    assert.equal(historical.modelProvider, "historical-fixture-provider");
    facts.historicalProviderAndSubagent = { provider: historical.modelProvider, source: historical.source };
    const first = await context.restoreBrowserStartupWindows();
    await context.restoreBrowserStartupWindows();
    assert.equal(windows.size, 2);
    await Promise.all([...panels.values()].map(panel => panel.restored));
    const panel = panelForWindow(first);
    assert.equal(panel.tabs.length, 5);
    assert.deepEqual(panel.tabs.map(tab => tab.state.threadId), [ids.A, ids.B, ids.A, ids.B, ids.archived]);
    assert.equal(panel.activeTabId, panel.tabs[1].id);
    assert.match(panel.tabs[3].state.error, /^local_file_not_found:/);
    assert.match(panel.tabs[4].state.error, /^restore_thread_archived:/);
    const old = JSON.parse(fs.readFileSync(path.join(output, "phase-1.json")));
    assert(panel.tabs.every(tab => !old.tabIds.includes(tab.id)));
    assert.notEqual(panel.tabs[1].view.webContents.getURL(), old.oldLocalUrl);
    assert.equal((await call(ids.A, { action: "list" })).tabs.length, 1);
    await assert.rejects(call(ids.B, { action: "snapshot", tabId: panel.tabs[0].id }), { code: "tab_not_found" });
    await assert.rejects(call(ids.A, { action: "snapshot", tabId: old.oldSnapshot.tabId }), { code: "tab_not_found" });
    await assert.rejects(call(ids.A, { action: "click", tabId: panel.tabs[0].id,
      snapshotId: old.oldSnapshot.snapshotId, ref: old.oldSnapshot.ref }), { code: "stale_reference" });
    const snapshot = await call(ids.B, { action: "snapshot", tabId: panel.tabs[1].id });
    const button = snapshot.elements.find(el => el.name === "Apply" || el.text === "Apply" || el.role === "button");
    assert(button);
    await call(ids.B, { action: "click", tabId: panel.tabs[1].id, snapshotId: snapshot.snapshotId, ref: button.ref });
    const image = await call(ids.B, { action: "screenshot", tabId: panel.tabs[1].id });
    assert.equal(image.screenshot.mimeType, "image/png");
    fs.writeFileSync(path.join(output, "restored.png"), Buffer.from(image.screenshot.data, "base64"));
    facts.restored = panel.tabs.map(tab => ({ id: tab.id, threadId: tab.state.threadId, error: tab.state.error }));
    facts.newLocalCapability = true;
    assert([...panels.values()].every(panel => !panel.visibleSurfaceIds.size && !panel.attachedTabIdBySurfaceId.size));
    assert([...selectedThreads.values()].every(id => id === "unchanged-user-selection"));
    facts.noSurfaceOrThreadChange = true;
    facts.restoreFocusStable = true;
    const settled = panel.tabs.slice();
    // Start one genuine pending navigation through the production restore
    // seam, then exercise the actual main before-quit listener with one
    // isolated child-stop rejection. No installed client is involved.
    const pendingRestore = context.restoreBrowserWindowTabs(first, {
      tabs: [{ target: process.env.R328_HTTP_URL + "slow", threadId: ids.A, mcp: true }], activeIndex: null,
    });
    for (let attempt = 0; attempt < 200 && !panel.tabs.at(-1)?.state.loading; attempt++) {
      await new Promise(resolve => setTimeout(resolve, 10));
    }
    const pendingTab = panel.tabs.at(-1);
    assert(pendingTab.state.loading);
    context.failNextStop = true;
    app.quit();
    for (let attempt = 0; attempt < 200 && !pendingTab.state.error; attempt++) {
      await new Promise(resolve => setTimeout(resolve, 10));
    }
    await pendingRestore;
    assert(!first.isDestroyed());
    assert.match(pendingTab.state.error, /^restore_cancelled:/);
    for (const tab of settled.slice(0, 3)) assert.equal(tab.state.error, null);
    await localFiles.navigate({ panel, tab: settled[0] }, process.env.R328_HTTP_URL + "after-failed-quit", new AbortController().signal);
    await closeTab(panel, pendingTab.id);
    await closeTab(panel, settled[2].id);
    panel.activeTabId = settled[1].id;
    context.captureBrowserWindowNavigation(panel);
    store.flush();
    const afterFailure = JSON.parse(fs.readFileSync(path.join(app.getPath("userData"), "browser-navigation.json")));
    assert.equal(afterFailure.windows[0].tabs.length, 4);
    assert(afterFailure.windows[0].tabs[0].target.endsWith("/after-failed-quit"));
    facts.failedQuit = { successfulTabsUnchanged: true, pendingCancelled: true, resumedNavigationAndClose: true };
  }
  facts.windowCount = windows.size;
  facts.quitSnapshotWindows = 2;
  writeFacts();
  context.freezeBrowserNavigationForQuit();
  trace("quit-snapshot-frozen");
  await stopCore();
  quitting = true;
  trace("app-quit-request");
  app.quit();
}).catch(async error => {
  facts.failure = error.stack;
  writeFacts();
  await stopCore();
  for (const wc of contents) if (!wc.isDestroyed()) wc.destroy();
  app.exit(1);
});
app.on("will-quit", () => {
  trace("app-will-quit");
  const saved = JSON.parse(fs.readFileSync(path.join(app.getPath("userData"), "browser-navigation.json")));
  assert.equal(saved.windows.length, 2);
  facts.quitPreserved = true;
  facts.allContentsDestroyed = contents.every(wc => wc.isDestroyed());
  writeFacts();
});
app.on("before-quit", () => trace("app-before-quit"));
