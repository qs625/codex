// Isolated real Electron pages for the Rust MCP client's wire regression.
// Never attaches to an installed app or user session.
const { app, BaseWindow, WebContentsView, protocol, net } = require("electron");
const http = require("node:http");
const readline = require("node:readline");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const vm = require("node:vm");
const { createApplicationWindow } = require("./applicationWindow.cjs");
const { closeBrowserPanelTabLifecycle, createBrowserPanelTabLifecycle } = require("./browserPanelTabs.cjs");
const { createBrowserMcpTools } = require("./browserMcpTools.cjs");
const { createBrowserMcpServer } = require("./browserMcpServer.cjs");
const { createLocalHtmlDocumentRegistry } = require("./localHtmlDocument.cjs");
const { createBrowserMcpLocalFiles } = require("./browserMcpLocalFiles.cjs");
const { pathToFileURL } = require("node:url");
protocol.registerSchemesAsPrivileged([{ scheme: "morpheus-file-preview", privileges: {
  standard: true, secure: true, supportFetchAPI: true,
} }]);

let server;
let pages;
const tabs = [];
const panel = { tabs, activeTabId: null, visible: false };
Object.assign(panel, { attachedTabIdBySurfaceId: new Map(), visibleSurfaceIds: new Set(),
  boundsBySurfaceId: new Map(), bounds: { x: 0, y: 0, width: 800, height: 600 } });
let composition;
const windows = new Set();
const rendererThreadContextByWindowId = new Map();
let focusEvents = 0;
function hostState() {
  return {
    selectedThread: rendererThreadContextByWindowId.get(panel.window.id),
    activeTabId: panel.activeTabId, surfaces: [...panel.visibleSurfaceIds],
    attachedTabs: [...panel.attachedTabIdBySurfaceId],
    rootFocused: composition.rootContents.isFocused(),
    windowFocused: panel.window.isFocused(), visible: panel.window.isVisible(), focusEvents,
  };
}
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "browser-evaluate-fixture-"));
app.setPath("userData", scratch);
console.error(`Electron evaluate fixture scratch: ${JSON.stringify(scratch)}`);
process.on("exit", () => fs.rmSync(scratch, { recursive: true, force: true }));
app.on("window-all-closed", () => {});
async function closeTab(tab) {
  const contents = tab.view.webContents;
  const debuggerApi = contents.debugger;
  await closeBrowserPanelTabLifecycle(panel, tab.id, {
    detachAttachedView() {}, attachActiveView() {},
    disposeTab: async () => {
      if (!contents.isDestroyed()) {
        const destroyed = new Promise(resolve => contents.once("destroyed", resolve));
        panel.window.contentView.removeChildView(tab.view);
        contents.close({ waitForBeforeUnload: false });
        await destroyed;
      }
    },
  });
  composition.syncBrowserViews();
  return { destroyed: contents.isDestroyed(), evaluateListeners: debuggerApi.listenerCount("message"),
    nativeDestroyedListeners: tab.baselineDestroyedListeners.size,
    ownershipListeners: contents.rawListeners("destroyed").filter(listener => !tab.baselineDestroyedListeners.has(listener)).length };
}
let nextId = 0;
const registry = createLocalHtmlDocumentRegistry({ protocolName: "morpheus-file-preview" });
const localFiles = createBrowserMcpLocalFiles({
  registry,
  navigate: async ({ tab }, url, signal) => {
    const contents = tab.view.webContents;
    const stop = () => { if (!contents.isDestroyed()) contents.stop(); };
    signal.addEventListener("abort", stop, { once: true });
    try { await settledLoad(contents, url); signal.throwIfAborted(); }
    finally { signal.removeEventListener("abort", stop); }
  },
});
async function settledLoad(contents, url) {
  await contents.loadURL(url);
  if (contents.isLoadingMainFrame()) {
    await new Promise((resolve) => contents.once("did-stop-loading", resolve));
  }
}
app.whenReady().then(async () => {
  protocol.handle("morpheus-file-preview", async request => {
    try {
      const target = await registry.targetForUrl(request.url);
      return target ? net.fetch(target.url) : new Response("Not found", { status: 404 });
    } catch { return new Response("Not found", { status: 404 }); }
  });
  const localRoot = path.join(scratch, "本地 空#%");
  await fs.promises.mkdir(localRoot);
  const localPath = path.join(localRoot, "设计 #%.html");
  await fs.promises.writeFile(path.join(localRoot, "style.css"), "h1{color:rgb(12,34,56)}");
  await fs.promises.writeFile(path.join(localRoot, "image.svg"), '<svg xmlns="http://www.w3.org/2000/svg" width="3" height="2"/>');
  await fs.promises.writeFile(localPath, '<!doctype html><meta charset="utf-8"><title>Local HTML</title><link rel="stylesheet" href="style.css"><h1>本地 Preview</h1><img src="image.svg">');
  const secondPath = path.join(localRoot, "second.htm");
  await fs.promises.writeFile(secondPath, "<title>Second HTML</title><h1>Second</h1>");
  const unsupportedPath = path.join(localRoot, "notes.pdf");
  await fs.promises.writeFile(unsupportedPath, "not HTML");
  pages = http.createServer((req, res) => {
    if (req.url === "/slow") return;
    res.writeHead(200, { "Content-Type": "text/html" });
    res.end('<!doctype html><title>MCP fixture</title><style>body{min-height:4000px}.covered{position:relative;display:inline-block}.cover{position:absolute;inset:0;background:red}</style><h1>Browser fixture</h1><form onsubmit="document.querySelector(\'h1\').textContent=\'Enter: \'+document.querySelector(\'input\').value;return false"><input aria-label="Name"><button type="button" onclick="document.querySelector(\'h1\').textContent=document.querySelector(\'input\').value">Apply</button></form><button disabled>Disabled</button><span class="covered"><button>Covered</button><span class="cover"></span></span>');
  });
  await new Promise((resolve) => pages.listen(0, "127.0.0.1", resolve));
  composition = createApplicationWindow({
    BaseWindow, WebContentsView, getPanel: () => panel,
    options: { show: false, width: 800, height: 600, backgroundColor: "#0c1117" },
    webPreferences: { sandbox: true, contextIsolation: true, nodeIntegration: false },
  });
  panel.window = composition.window;
  windows.add(panel.window);
  rendererThreadContextByWindowId.set(panel.window.id, "telebot-selected");
  panel.window.on("focus", () => { focusEvents++; });
  await composition.rootContents.loadURL(
    "data:text/html,<title>Host UI</title><h1>telebot-selected</h1>" +
    "<nav aria-label='Projects'><button>Project Alpha</button></nav>",
  );
  const manual = new WebContentsView({ webPreferences: { sandbox: true } });
  composition.observeFocus(manual.webContents);
  await settledLoad(manual.webContents, `http://127.0.0.1:${pages.address().port}/`);
  tabs.push({ id: "ui-tab", state: { threadId: "thread-A", error: null },
    view: manual });
  panel.activeTabId = "ui-tab";
  composition.syncBrowserViews();
  // Model an existing displayed client host without activating its window.
  // Establish native display readiness before recording the UI baseline.
  panel.window.showInactive();
  await composition.rootContents.executeJavaScript(
    "new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))",
  );
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("const browserMcpAdapter = {");
  const end = source.indexOf("const browserMcpTools = createBrowserMcpTools(", start);
  // Execute the production adapter, with real native composition and its
  // existing registries. No fixture implementation of host fallback.
  const tools = vm.runInNewContext(`${source.slice(start, end)} browserMcpTools`, {
    fatalPayloadExitRequested: false,
    browserPanelForTab: () => panel,
    captureBrowserWindowNavigation() {},
    createBrowserMcpTools, windows, rendererThreadContextByWindowId,
    rootContentsForWindow: (window) => (window === panel.window ? composition.rootContents : null),
    browserPanelsByWindowId: new Map([[panel.window.id, panel]]),
    browserPanelForWindow: window => { if (window !== panel.window) throw new Error("Unexpected host"); return panel; },
    createBrowserPanelTab: async (hostPanel, { activate, threadId }) => {
      if (activate !== false || hostPanel !== panel) throw new Error("MCP must create a background tab in the existing host");
      const view = new WebContentsView({ webPreferences: { contextIsolation: true, sandbox: true, nodeIntegration: false } });
      const baselineDestroyedListeners = new Set(view.webContents.rawListeners("destroyed"));
      const tab = { id: `tab-${++nextId}`, state: { threadId, error: null }, view, baselineDestroyedListeners };
      composition.observeFocus(view.webContents);
      view.webContents.setWindowOpenHandler(({ url }) => ({
        action: localFiles.popupAllowed(tab, url) ? "allow" : "deny",
      }));
      await createBrowserPanelTabLifecycle(panel, { activate }, {
        allocateTab: () => tab, bindTab() {}, disposeTab() {},
        selectTab() { throw new Error("Background creation must not select or attach"); },
      });
      composition.syncBrowserViews();
      return tab;
    },
    navigateBrowserMcpTab: async (entry, url, signal) => {
      if (new URL(url).pathname === "/slow") console.log(JSON.stringify({ started: "slow" }));
      const stop = () => console.log(JSON.stringify({ aborted: "open" }));
      signal.addEventListener("abort", stop, { once: true });
      try { await localFiles.navigate(entry, url, signal); }
      finally { signal.removeEventListener("abort", stop); }
    },
    closeBrowserPanelTab: async (_panel, tabId) => { const tab = tabs.find(item => item.id === tabId); if (tab) await closeTab(tab); },
    sendBrowserPanelState() {},
    // The production adapter also exposes the project-task seams. The fixture
    // only drives the Browser surface, so these are inert stand-ins that keep
    // the slice constructible without a real store or thread map.
    getProjectTaskStore: () => null,
    threadCwdById: new Map(),
    broadcastProjectTasksChanged: () => {},
    // Client MCP `request_user_input` broker seam; the Browser slice only
    // needs it present so the production adapter stays constructible.
    userInputBroker: { request: async () => ({}) },
    // Inter-agent tools are client-owned too. The fixture has no thread
    // lifecycle, so keep these seams inert but present.
    interAgentStore: () => null,
    listThreadsForAgents: async () => [],
    startAgentThread: async () => { throw new Error("fixture: startAgentThread unavailable"); },
    sendAgentInput: async () => { throw new Error("fixture: sendAgentInput unavailable"); },
    archiveAgentThread: async () => { throw new Error("fixture: archiveAgentThread unavailable"); },
    // Exercise the production `/self` app-ui seam against the real root
    // renderer. thread-A/thread-B are not `/self` threads, so they must never
    // see it; the dedicated self thread does.
    appUiWebContents: () => composition.rootContents,
    threadAgentPathById: new Map([["self-thread", "/self/owner_dev"]]),
  });
  server = createBrowserMcpServer({ ...tools, timeoutMs: 1000 });
  const endpoint = await server.start();
  console.log(JSON.stringify({ endpoint, pageUrl: `http://127.0.0.1:${pages.address().port}/`,
    localPath, localUrl: pathToFileURL(localPath).href, secondPath, unsupportedPath, localRoot, host: hostState(),
    selfThread: "self-thread" }));
  const input = readline.createInterface({ input: process.stdin });
  input.on("line", async (line) => {
    if (line === "host") console.log(JSON.stringify({ host: hostState() }));
    if (line.startsWith("token ")) {
      console.log(JSON.stringify({ active: registry.tokenForUrl(line.slice(6)) !== null }));
    }
    if (line === "restart") {
      await server.stop();
      console.log(JSON.stringify({ endpoint: await server.start() }));
    }
    if (line.startsWith("close ")) {
      const tab = tabs.find((item) => item.id === line.slice(6));
      const cleanup = tab ? await closeTab(tab) : null;
      console.log(JSON.stringify({ closed: line.slice(6), cleanup }));
    }
    if (line.startsWith("debug ") || line.startsWith("undebug ")) {
      const [action, id] = line.split(" ");
      const tab = tabs.find((item) => item.id === id);
      if (action === "debug") tab.view.webContents.debugger.attach("1.3");
      else tab.view.webContents.debugger.detach();
      console.log(JSON.stringify({ debug: action }));
    }
  });
  input.on("close", async () => {
    await server.stop();
    for (const tab of tabs) if (!tab.view.webContents.isDestroyed()) tab.view.webContents.close({ waitForBeforeUnload: false });
    if (!panel.window.isDestroyed()) panel.window.destroy();
    pages.closeAllConnections();
    await new Promise((resolve) => pages.close(resolve));
    app.quit();
  });
}).catch((error) => { console.error(error); app.exit(1); });
