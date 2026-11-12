// Isolated real Electron pages for the Rust MCP client's wire regression.
// Never attaches to an installed app or user session.
const { app, BrowserWindow } = require("electron");
const http = require("node:http");
const readline = require("node:readline");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { closeBrowserPanelTabLifecycle } = require("./browserPanelTabs.cjs");
const { createBrowserMcpTools } = require("./browserMcpTools.cjs");
const { createBrowserMcpServer } = require("./browserMcpServer.cjs");

let server;
let pages;
const tabs = [];
const panel = { tabs, activeTabId: null, visible: false };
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
        tab.window.destroy();
        await destroyed;
      }
    },
  });
  return { destroyed: contents.isDestroyed(), evaluateListeners: debuggerApi.listenerCount("message"),
    nativeDestroyedListeners: tab.baselineDestroyedListeners.size,
    ownershipListeners: contents.rawListeners("destroyed").filter(listener => !tab.baselineDestroyedListeners.has(listener)).length };
}
let nextId = 0;
async function settledLoad(window, url) {
  await window.loadURL(url);
  if (window.webContents.isLoadingMainFrame()) {
    await new Promise((resolve) => window.webContents.once("did-stop-loading", resolve));
  }
}
app.whenReady().then(async () => {
  pages = http.createServer((req, res) => {
    if (req.url === "/slow") return;
    res.writeHead(200, { "Content-Type": "text/html" });
    res.end('<!doctype html><title>MCP fixture</title><style>body{min-height:4000px}.covered{position:relative;display:inline-block}.cover{position:absolute;inset:0;background:red}</style><h1>Browser fixture</h1><form onsubmit="document.querySelector(\'h1\').textContent=\'Enter: \'+document.querySelector(\'input\').value;return false"><input aria-label="Name"><button type="button" onclick="document.querySelector(\'h1\').textContent=document.querySelector(\'input\').value">Apply</button></form><button disabled>Disabled</button><span class="covered"><button>Covered</button><span class="cover"></span></span>');
  });
  await new Promise((resolve) => pages.listen(0, "127.0.0.1", resolve));
  const manual = new BrowserWindow({ show: false, webPreferences: { sandbox: true } });
  await settledLoad(manual, `http://127.0.0.1:${pages.address().port}/`);
  tabs.push({ id: "ui-tab", state: { threadId: "thread-A", error: null },
    view: { webContents: manual.webContents }, window: manual });
  const tools = createBrowserMcpTools({
    entries: () => tabs.map((tab) => ({ tab })),
    open: async (url, threadId, signal) => {
      const window = new BrowserWindow({ show: false, webPreferences: { contextIsolation: true, sandbox: true } });
      // Fixtures use webContents directly; production resolves the existing
      // panel/tab lifecycle and renderer thread-window context instead.
      // Capture Electron's own listeners before MCP adds its ownership cleanup.
      const baselineDestroyedListeners = new Set(window.webContents.rawListeners("destroyed"));
      const tab = { id: `tab-${++nextId}`, state: { threadId, error: null }, view: { webContents: window.webContents }, window, baselineDestroyedListeners };
      tabs.push(tab);
      try {
        if (new URL(url).pathname === "/slow") console.log(JSON.stringify({ started: "slow" }));
        const stop = () => { window.webContents.stop(); console.log(JSON.stringify({ aborted: "open" })); };
        signal.addEventListener("abort", stop, { once: true });
        try { await settledLoad(window, url); } finally { signal.removeEventListener("abort", stop); }
        signal.throwIfAborted();
        return { tab };
      } catch (error) {
        tabs.splice(tabs.indexOf(tab), 1);
        window.destroy();
        throw error;
      }
    },
    navigate: async ({ tab }, url, signal) => {
      const stop = () => tab.view.webContents.stop();
      signal.addEventListener("abort", stop, { once: true });
      try { await settledLoad(tab.window, url); } finally { signal.removeEventListener("abort", stop); }
      signal.throwIfAborted();
    },
    close: async ({ tab }) => {
      await closeTab(tab);
    },
  });
  server = createBrowserMcpServer({ ...tools, timeoutMs: 1000 });
  const endpoint = await server.start();
  console.log(JSON.stringify({ endpoint, pageUrl: `http://127.0.0.1:${pages.address().port}/` }));
  const input = readline.createInterface({ input: process.stdin });
  input.on("line", async (line) => {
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
      if (action === "debug") tab.window.webContents.debugger.attach("1.3");
      else tab.window.webContents.debugger.detach();
      console.log(JSON.stringify({ debug: action }));
    }
  });
  input.on("close", async () => {
    await server.stop();
    for (const tab of tabs) tab.window.destroy();
    pages.closeAllConnections();
    await new Promise((resolve) => pages.close(resolve));
    app.quit();
  });
}).catch((error) => { console.error(error); app.exit(1); });
