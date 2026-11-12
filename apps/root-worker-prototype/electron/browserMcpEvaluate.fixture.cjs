// Isolated HTTP + Electron regression. No remote-debugging switch or connection.
const { app, BrowserWindow, WebContentsView } = require("electron");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const http = require("node:http");
const readline = require("node:readline");
const { createBrowserMcpTools } = require("./browserMcpTools.cjs");
const { createBrowserMcpServer } = require("./browserMcpServer.cjs");
const { closeBrowserPanelTabLifecycle } = require("./browserPanelTabs.cjs");
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "browser-evaluate-fixture-"));
console.error(`Electron evaluate fixture scratch: ${JSON.stringify(scratch)}`);
console.error(JSON.stringify({ fixtureStage: "script-start", pid: process.pid }));
app.on("will-finish-launching", () => console.error(JSON.stringify({ fixtureStage: "will-finish-launching" })));
app.on("ready", () => console.error(JSON.stringify({ fixtureStage: "ready-event" })));
console.error(JSON.stringify({ fixtureStage: "before-user-data-path" }));
app.setPath("userData", scratch);
console.error(JSON.stringify({ fixtureStage: "after-user-data-path" }));
// Exercise same-site renderer sharing where Chromium permits it.
app.commandLine.appendSwitch("process-per-site");
console.error(JSON.stringify({ fixtureStage: "after-process-per-site" }));
app.on("window-all-closed", () => {});
let host, pages, server;
const tabs = [];
const panel = { tabs, activeTabId: null, visible: false };
let closedEvidence;
async function closeTab(tab) {
  const contents = tab.view.webContents;
  const debuggerApi = contents.debugger;
  await closeBrowserPanelTabLifecycle(panel, tab.id, {
    detachAttachedView() {}, attachActiveView() {},
    disposeTab: async () => {
      if (!contents.isDestroyed()) {
        const destroyed = new Promise(resolve => contents.once("destroyed", resolve));
        contents.close({ waitForBeforeUnload: false });
        await destroyed;
      }
    },
  });
  closedEvidence = { contents, debuggerApi };
  return { destroyed: contents.isDestroyed() };
}
let nextId = 0;
const deadline = setTimeout(() => { console.error("Evaluate fixture deadline"); app.exit(1); }, 45000);
process.on("exit", () => { clearTimeout(deadline); fs.rmSync(scratch, { recursive: true, force: true }); });
async function load(contents, url, signal) {
  const abort = () => { if (!contents.isDestroyed()) contents.stop(); };
  signal?.throwIfAborted();
  signal?.addEventListener("abort", abort, { once: true });
  try {
    await contents.loadURL(url);
    if (contents.isLoadingMainFrame()) await new Promise(resolve => contents.once("did-stop-loading", resolve));
    signal?.throwIfAborted();
  } finally { signal?.removeEventListener("abort", abort); }
}
console.error(JSON.stringify({ fixtureStage: "before-when-ready" }));
const ready = app.whenReady();
console.error(JSON.stringify({ fixtureStage: "after-when-ready-call" }));
ready.then(async () => {
  console.error(JSON.stringify({ fixtureStage: "app-ready" }));
  pages = http.createServer((_req, res) => {
    res.writeHead(200, { "Content-Type": "text/html" });
    res.end("<!doctype html><title>Evaluate fixture</title><h1>Original</h1>");
  });
  await new Promise(resolve => pages.listen(0, "127.0.0.1", resolve));
  const url = `http://127.0.0.1:${pages.address().port}/`;
  host = new BrowserWindow({ show: false, webPreferences: { sandbox: true, contextIsolation: true, nodeIntegration: false } });
  console.error(JSON.stringify({ fixtureStage: "host-created" }));
  await host.loadURL("data:text/html,<title>App renderer fixture</title><h1>Do not touch</h1>");
  console.error(JSON.stringify({ fixtureStage: "host-loaded" }));
  tabs.push({ id: "app-renderer", state: { threadId: "thread-A" }, view: { webContents: host.webContents } });
  const tools = createBrowserMcpTools({
    entries: () => tabs.map(tab => ({ tab })),
    evaluateTimeoutMs: 300,
    open: async (pageUrl, threadId, signal) => {
      const view = new WebContentsView({ webPreferences: {
        contextIsolation: true, nodeIntegration: false, sandbox: true,
        preload: path.join(__dirname, "browserPagePreload.bundle.cjs"),
      } });
      const tab = { id: `owned-${++nextId}`, state: { threadId }, view };
      const contents = view.webContents;
      contents.debugger.on("detach", (_event, reason) => {
        console.error(JSON.stringify({ fixtureStage: "debugger-detach", tabId: tab.id, reason,
          destroyed: contents.isDestroyed() }));
      });
      tabs.push(tab);
      view.webContents.on("console-message", details => {
        if (["R317_CANCEL_READY", "R317_NAV_READY", "R317_CLOSE_READY"].includes(details.message)) {
          console.log(JSON.stringify({ barrier: details.message }));
        }
      });
      try { await load(view.webContents, pageUrl, signal); return { tab }; }
      catch (failure) {
        tabs.splice(tabs.indexOf(tab), 1);
        view.webContents.close({ waitForBeforeUnload: false });
        throw failure;
      }
    },
    navigate: async ({ tab }, pageUrl, signal) => load(tab.view.webContents, pageUrl, signal),
    close: async ({ tab }) => {
      await closeTab(tab);
    },
  });
  server = createBrowserMcpServer({ ...tools, timeoutMs: 2000 });
  console.log(JSON.stringify({ endpoint: await server.start(), pageUrl: url }));
  const input = readline.createInterface({ input: process.stdin });
  input.on("line", async line => {
    const [action, id] = line.split(" ");
    const tab = tabs.find(item => item.id === id);
    if (action === "cleanup") {
      const { contents, debuggerApi } = closedEvidence;
      console.log(JSON.stringify({ cleanup: {
        destroyed: contents.isDestroyed(), evaluateListeners: debuggerApi.listenerCount("message"),
        ownershipListeners: contents.listenerCount("destroyed"),
      } }));
      closedEvidence = null;
    }
    if (action === "debug" || action === "undebug") {
      if (action === "debug") tab.view.webContents.debugger.attach("1.3");
      else tab.view.webContents.debugger.detach();
      console.log(JSON.stringify({ debugger: action, attached: tab.view.webContents.debugger.isAttached() }));
    }
    if (action === "navigate") {
      await load(tab.view.webContents, `${url}?changed`);
      console.log(JSON.stringify({ navigated: id }));
    }
    if (action === "close") {
      const cleanup = await closeTab(tab);
      console.log(JSON.stringify({ closed: id, cleanup }));
    }
    if (action === "geometry") {
      console.log(JSON.stringify({ tabs: tabs.map(item => ({
        id: item.id, rendererPid: item.view.webContents.getOSProcessId(),
        debuggerAttached: item.view.webContents.debugger.isAttached(),
      })), appTitle: host.getTitle(), remoteDebugging: app.commandLine.hasSwitch("remote-debugging-port") }));
    }
  });
  input.on("close", async () => {
    await server.stop();
    const contents = tabs.map(tab => tab.view.webContents);
    await Promise.all(contents.map(item => new Promise(resolve => {
      if (item.isDestroyed()) return resolve();
      item.once("destroyed", resolve);
      item.close({ waitForBeforeUnload: false });
    })));
    if (!host.isDestroyed()) host.destroy();
    pages.closeAllConnections();
    await new Promise(resolve => pages.close(resolve));
    console.log(JSON.stringify({ shutdown: true, contentsDestroyed: contents.every(item => item.isDestroyed()) }));
    clearTimeout(deadline);
    app.quit();
  });
}).catch(failure => { console.error(failure.message); app.exit(1); });
console.error(JSON.stringify({ fixtureStage: "script-end" }));
