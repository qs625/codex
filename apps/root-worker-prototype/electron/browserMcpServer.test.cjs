const { test } = require("node:test");
const assert = require("node:assert/strict");
const { createBrowserMcpServer } = require("./browserMcpServer.cjs");
const { createBrowserMcpTools, supportedUrl, pressKey } = require("./browserMcpTools.cjs");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

test("HTTP lifecycle, JSON-RPC handshake, validation, cancellation and restart", async () => {
  const server = createBrowserMcpServer({
    tools: [{ name: "browser", inputSchema: { type: "object" } }],
    callTool: async (_name, _args, { signal }) => new Promise((_, reject) => {
      signal.addEventListener("abort", () => reject(Object.assign(new Error("cancelled"), { code: "cancelled" })), { once: true });
    }),
    timeoutMs: 100,
  });
  let endpoint = await server.start();
  const post = (body) => fetch(endpoint, {
    method: "POST", headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
    body: JSON.stringify({ jsonrpc: "2.0", ...body }),
  });
  try {
    assert.match(endpoint, /^http:\/\/127\.0\.0\.1:\d+\/mcp$/);
    const initialized = await (await post({ id: 1, method: "initialize", params: { protocolVersion: "2025-06-18" } })).json();
    assert.equal(initialized.result.protocolVersion, "2025-06-18");
    assert.equal((await post({ method: "notifications/initialized" })).status, 202);
    assert.equal((await (await post({ id: 2, method: "tools/list" })).json()).result.tools[0].name, "browser");
    assert.equal((await (await post({ id: 3, method: "tools/call", params: { name: "browser", arguments: {} } })).json()).result.structuredContent.error.code, "thread_required");
    const waiting = post({ id: 4, method: "tools/call", params: { name: "browser", _meta: { threadId: "A" } } });
    await post({ method: "notifications/cancelled", params: { requestId: 4, _meta: { threadId: "A" } } });
    assert.equal((await (await waiting).json()).result.isError, true);
    assert.equal((await fetch(endpoint)).status, 405);
    await server.stop();
    await assert.rejects(fetch(endpoint));
    endpoint = await server.start();
    assert.equal((await post({ id: 5, method: "ping" })).status, 200);
  } finally { await server.stop(); }
});

test("tool contract rejects caller identity/invalid URLs before touching any tab", async () => {
  const api = createBrowserMcpTools({ entries() { throw new Error("must not touch tabs"); } });
  const context = { threadId: "A", signal: new AbortController().signal };
  for (const args of [
    { action: "open", url: "javascript:alert(1)" },
    { action: "open", url: "https://user:pass@example.com" },
    { action: "open", url: "https://example.com", threadId: "B" },
  ]) await assert.rejects(api.callTool("browser", args, context), /Only HTTP|Invalid threadId/);
  assert.equal(supportedUrl("http://localhost:123/"), "http://localhost:123/");
});

test("same-thread manually created tabs are neither listed nor reused nor actionable", async () => {
  const manual = { id: "manual", state: { threadId: "A" } };
  const api = createBrowserMcpTools({
    entries: () => [{ tab: manual }],
    open: async () => { throw Object.assign(new Error("new MCP tab requested"), { code: "new_tab" }); },
  });
  const context = { threadId: "A", signal: new AbortController().signal };
  assert.deepEqual(await api.callTool("browser", { action: "list" }, context), { tabs: [] });
  await assert.rejects(api.callTool("browser", { action: "navigate", tabId: "manual", url: "https://example.com" }, context),
    { code: "tab_not_found" });
  await assert.rejects(api.callTool("browser", { action: "open", url: "https://example.com" }, context),
    { code: "new_tab" });
});

test("actual main navigation signature handles ordinary UI calls and abort after bootstrap", async () => {
  const source = readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("async function loadBrowserPanelTabUrl(");
  const end = source.indexOf("  const navigationSequence =", start);
  const prefix = source.slice(start, end);
  let bootstraps = 0;
  const navigate = vm.runInNewContext(`(${prefix} return true; })`, {
    normalizeBrowserTarget: (url) => ({ ok: true, url }),
    localHtmlDocumentRegistry: { tokenForUrl: () => null },
    DEFAULT_BROWSER_SURFACE_ID: require("./browserPanelSurface.cjs").DEFAULT_BROWSER_SURFACE_ID,
    ensureBrowserPanelTabInitialNavigationBootstrap: async () => { bootstraps++; },
  });
  assert.equal(await navigate({}, {}, "https://example.com"), true);
  const controller = new AbortController();
  controller.abort();
  await assert.rejects(navigate({}, {}, "https://example.com", { requireVisiblePanel: false, signal: controller.signal }), { name: "AbortError" });
  assert.equal(bootstraps, 1);
});

test("cancellation while the page focuses never dispatches a later Enter", async () => {
  let release;
  let entered;
  let keyEvents = 0;
  let delay = false;
  const focusing = new Promise((resolve) => { entered = resolve; });
  const pending = new Promise((resolve) => { release = resolve; });
  const tab = {
    id: "tab", state: { threadId: "A", error: null },
    view: { webContents: {
      getURL: () => "https://example.com/", getTitle: () => "fixture",
      isDestroyed: () => false, isLoading: () => false, isLoadingMainFrame: () => false,
      executeJavaScriptInIsolatedWorld: async () => {
        if (delay) { entered(); await pending; return { performed: true }; }
        return { snapshotId: "snapshot", elements: [] };
      },
      sendInputEvent: () => { keyEvents++; },
      debugger: {
        isAttached: () => false, attach: () => {}, detach: () => {},
        on: () => {}, off: () => {},
        sendCommand: async () => { keyEvents++; },
      },
    } },
  };
  let entries = [];
  const api = createBrowserMcpTools({
    entries: () => entries,
    open: async () => { entries = [{ tab }]; return { tab }; },
  });
  const controller = new AbortController();
  const context = { threadId: "A", signal: controller.signal };
  await api.callTool("browser", { action: "open", url: "https://example.com/" }, context);
  delay = true;
  const operation = api.callTool("browser", {
    action: "press", tabId: "tab", snapshotId: "snapshot", ref: "e1", key: "Enter",
  }, context);
  await focusing;
  controller.abort();
  release();
  await assert.rejects(operation, { code: "cancelled" });
  assert.equal(keyEvents, 0);
});

test("HTTP rejects browser-origin and non-JSON POSTs before any tool side effects", async () => {
  let calls = 0;
  const server = createBrowserMcpServer({ tools: [], callTool: async () => { calls++; return {}; } });
  const endpoint = await server.start();
  const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call",
    params: { name: "browser", _meta: { threadId: "A" } } });
  try {
    for (const headers of [
      { "Content-Type": "application/json", Origin: "https://example.com" },
      { "Content-Type": "text/plain" },
    ]) {
      const response = await fetch(endpoint, { method: "POST", headers, body });
      assert.ok([403, 415].includes(response.status));
    }
    assert.equal(calls, 0);
  } finally { await server.stop(); }
});

test("actual main adapter resolves the thread window without foreground fallback or activation", async () => {
  const source = readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("const browserMcpTools = createBrowserMcpTools(");
  const end = source.indexOf("const browserMcpServer =", start);
  const windows = [{ id: 1, isDestroyed: () => false }, { id: 2, isDestroyed: () => false }];
  let created = null;
  const adapter = vm.runInNewContext(`${source.slice(start, end)} browserMcpTools`, {
    createBrowserMcpTools: (value) => value,
    browserPanelsByWindowId: new Map(),
    BrowserWindow: { getAllWindows: () => windows },
    rendererThreadContextByWindowId: new Map([[1, "B"], [2, "A"]]),
    browserPanelForWindow: (window) => ({ window }),
    createBrowserPanelTab: async (panel, options) => { created = { panel, options }; return { id: "owned" }; },
    navigateBrowserMcpTab: async () => {},
  });
  await adapter.open("https://example.com", "A", new AbortController().signal);
  assert.equal(created.panel.window.id, 2);
  assert.equal(created.options.activate, false);
  assert.equal(created.options.threadId, "A");
  await assert.rejects(adapter.open("https://example.com", "missing", new AbortController().signal), { code: "thread_window_unavailable" });
});

test("key dispatch releases and detaches after cancellation or a rejected keyDown; never borrows sessions", async () => {
  for (const rejectDown of [false, true]) {
    const calls = [];
    let attached = false;
    const controller = new AbortController();
    const original = new Error("keyDown response lost");
    const webContents = { isDestroyed: () => false, debugger: {
      on() {}, off() {},
      isAttached: () => attached,
      attach() { attached = true; calls.push("attach"); },
      detach() { attached = false; calls.push("detach"); },
      async sendCommand(_method, params) {
        calls.push(params.type);
        if (params.type === "keyDown") {
          controller.abort();
          if (rejectDown) throw original;
        }
      },
    } };
    const check = () => controller.signal.throwIfAborted();
    if (rejectDown) await assert.rejects(pressKey(webContents, "Enter", check), (error) => error === original);
    else await pressKey(webContents, "Enter", check);
    assert.deepEqual(calls, ["attach", "keyDown", "keyUp", "detach"]);
  }
  let commands = 0;
  await assert.rejects(pressKey({
    isDestroyed: () => false, debugger: { isAttached: () => true, sendCommand() { commands++; } },
  }, "Enter", () => {}), { code: "debugger_busy" });
  assert.equal(commands, 0);
});
