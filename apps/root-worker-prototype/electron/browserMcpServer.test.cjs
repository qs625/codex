const { test } = require("node:test");
const assert = require("node:assert/strict");
const { createBrowserMcpServer } = require("./browserMcpServer.cjs");
const { createBrowserMcpTools, pageOperation, supportedUrl, pressKey } = require("./browserMcpTools.cjs");
const { createMcpThreadTokenStore } = require("./mcpThreadTokens.cjs");
const { ProjectTaskStore } = require("./projectTaskStore.cjs");
const { InterAgentStore } = require("./interAgentStore.cjs");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { EventEmitter } = require("node:events");

function withTestTimeout(promise, message, ms = 5_000) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(message)), ms);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

// Builds the real MCP adapter with a real in-memory task store, so the tests
// exercise the same wiring main.cjs uses (store + thread cwd + broadcast).
function makeProjectTaskTools(overrides = {}) {
  let counter = 0;
  const store = new ProjectTaskStore({
    filePath: ":memory:",
    generateId: () => `task-${++counter}`,
  });
  const broadcasts = [];
  const tools = createBrowserMcpTools({
    entries: () => [],
    projectTaskStore: () => store,
    threadCwd: (threadId) => (threadId === "A" ? "/proj" : null),
    broadcastProjectTasksChanged: (projectPath, version) =>
      broadcasts.push([projectPath, version]),
    ...overrides,
  });
  return { tools, store, broadcasts };
}

function startTaskServer(tools) {
  const server = createBrowserMcpServer(tools);
  return {
    server,
    post: async (endpoint, body) => (await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({ jsonrpc: "2.0", ...body }),
    })).json(),
  };
}

test("main-only restored ownership keeps UI tabs unowned and rejects cross-thread access", async () => {
  const contents = new EventEmitter();
  Object.assign(contents, { isDestroyed: () => false, getURL: () => "https://fixture/",
    getTitle: () => "fixture", isLoading: () => false });
  const entry = { tab: { id: "fresh-uuid", state: { threadId: "A" }, view: { webContents: contents } } };
  const tools = createBrowserMcpTools({ entries: () => [entry] });
  const owner = threadId => ({ threadId, signal: new AbortController().signal });
  assert.equal(tools.isOwned(entry.tab), false);
  assert.deepEqual(await tools.callTool("browser", { action: "list" }, owner("A")), { tabs: [] });
  assert.throws(() => tools.restoreOwnership(entry.tab, "B"), { code: "tab_closed" });
  tools.restoreOwnership(entry.tab, "A");
  tools.restoreOwnership(entry.tab, "A");
  assert.equal(contents.listenerCount("destroyed"), 1);
  assert.equal((await tools.callTool("browser", { action: "list" }, owner("A"))).tabs.length, 1);
  await assert.rejects(tools.callTool("browser", { action: "snapshot", tabId: "fresh-uuid" }, owner("B")), { code: "tab_not_found" });
  contents.emit("destroyed");
  assert.equal(tools.isOwned(entry.tab), false);
});

test("UI closure before open resumes never grants ownership or installs a stale listener", async () => {
  for (const mode of ["destroyed", "removed", "missing_contents", "wrong_thread"]) {
    const contents = new EventEmitter();
    let executed = 0;
    Object.assign(contents, {
      isDestroyed: () => mode === "destroyed",
      executeJavaScriptInIsolatedWorld: async () => { executed++; },
    });
    const entry = { tab: {
      id: "closed", state: { threadId: mode === "wrong_thread" ? "B" : "A" },
      view: { webContents: mode === "missing_contents" ? undefined : contents },
    } };
    const tools = createBrowserMcpTools({
      entries: () => mode === "removed" ? [] : [entry], open: async () => entry,
    });
    const owner = { threadId: "A", signal: new AbortController().signal };
    await assert.rejects(tools.callTool("browser", { action: "open", url: "https://fixture/" }, owner), { code: "tab_closed" });
    assert.equal(contents.listenerCount("destroyed"), 0);
    assert.equal(executed, 0);
    assert.deepEqual(await tools.callTool("browser", { action: "list" }, owner), { tabs: [] });
  }
});

test("fill invalidates the old refs without a second snapshot read", async () => {
  class Input { set value(value) { this.current = value; } }
  const el = new Input();
  Object.assign(el, {
    tagName: "INPUT", type: "text", isConnected: true, focus() {}, dispatchEvent() {}, scrollIntoView() {},
    getBoundingClientRect: () => ({ x: 0, y: 0, width: 10, height: 10 }),
  });
  const context = vm.createContext({
    window: { scrollX: 0, scrollY: 0 },
    location: { href: "https://fixture/" }, document: { elementFromPoint: () => el },
    getComputedStyle: () => ({ visibility: "visible", display: "block" }),
    HTMLInputElement: Input, Event: class {}, el,
    __morpheusBrowserSnapshot: { id: "s1", url: "https://fixture/", refs: new Map([["e1", el]]) },
  });
  const perform = vm.runInContext(`(${pageOperation.toString()})`, context);
  assert.equal(perform("browser_type", { snapshotId: "s1", ref: "e1", text: "changed" }).performed, true);
  assert.equal(el.current, "changed");
  assert.equal(context.__morpheusBrowserSnapshot, undefined);
  assert.equal(perform("browser_click", { snapshotId: "s1", ref: "e1" }).error.code, "stale_reference");
  Object.assign(el, { getAttribute: () => null, innerText: "x".repeat(300), children: [] });
  context.document.body = { ...el, tagName: "BODY", children: [el], innerText: "x".repeat(300) };
  context.document.activeElement = el;
  context.document.querySelectorAll = () => [];
  for (const [attributes, native, expected] of [
    [{ "aria-checked": "mixed", "aria-expanded": "true", "aria-selected": "false" }, {}, { checked: "mixed", expanded: true, selected: false }],
    [{ "aria-checked": "false", "aria-expanded": "false", "aria-selected": "true" }, {}, { checked: false, expanded: false, selected: true }],
    [{ "aria-checked": "true" }, {}, { checked: true }],
    [{}, { type: "checkbox", checked: false, indeterminate: false }, { checked: false }],
    [{}, { type: "checkbox", checked: true, indeterminate: true }, { checked: "mixed" }],
  ]) {
    Object.assign(el, native, { getAttribute: key => attributes[key] ?? null });
    const entry = perform("browser_snapshot", { snapshotId: "states", maxChars: 2000 }).elements[0];
    for (const [key, value] of Object.entries(expected)) assert.equal(entry[key], value);
  }
  el.getAttribute = () => null;
  const bounded = perform("browser_snapshot", { snapshotId: "bounded", maxChars: 100 });
  assert.equal(bounded.elements.length, 0);
  assert.equal(bounded.focusedRef, null);
  assert.equal(context.__morpheusBrowserSnapshot.refs.size, 0);
  assert.equal(perform("browser_click", { snapshotId: "bounded", ref: "e1" }).error.code, "stale_reference");

  const contents = new EventEmitter();
  let calls = 0;
  Object.assign(contents, {
    getURL: () => "https://fixture/", getTitle: () => "fixture",
    isLoading: () => false, isLoadingMainFrame: () => false, isDestroyed: () => false,
    executeJavaScriptInIsolatedWorld: async () => (++calls === 1 ? { snapshotId: "s1", elements: [] } : { performed: true }),
  });
  const entry = { tab: { id: "t1", state: { threadId: "A" }, view: { webContents: contents } } };
  const tools = createBrowserMcpTools({ entries: () => [entry], open: async () => entry });
  const owner = { threadId: "A", signal: new AbortController().signal };
  await tools.callTool("browser", { action: "open", url: "https://fixture/" }, owner);
  const result = await tools.callTool("browser", { action: "fill", tabId: "t1", snapshotId: "s1", ref: "e1", text: "changed" }, owner);
  assert.equal(calls, 2);
  assert.equal(result.observation, "snapshot_required");
  assert.equal(result.snapshotId, undefined);
  assert.equal(contents.listenerCount("destroyed"), 1);
  contents.emit("destroyed");
  assert.equal(contents.listenerCount("destroyed"), 0);
  await assert.rejects(tools.callTool("browser", { action: "snapshot", tabId: "t1" }, owner), { code: "tab_not_found" });
});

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
    // Instructions must tell the agent that `reply` is the only reply channel.
    assert.match(initialized.result.instructions, /`reply` tool is the only channel/);
    assert.match(initialized.result.instructions, /not shown as a reply/);
    assert.equal((await post({ method: "notifications/initialized" })).status, 202);
    // tools/list echoes whatever the adapter published, untouched.
    const listed = (await (await post({ id: 2, method: "tools/list" })).json()).result.tools;
    assert.deepEqual(listed.map((tool) => tool.name), ["browser"]);
    assert.equal((await (await post({ id: 3, method: "tools/call", params: { name: "browser", arguments: {} } })).json()).result.structuredContent.error.code, "thread_required");
    const waiting = post({ id: 4, method: "tools/call", params: { name: "browser", _meta: { threadId: "A" } } });
    await post({ method: "notifications/cancelled", params: { requestId: 4, _meta: { threadId: "A" } } });
    assert.equal((await (await waiting).json()).result.isError, true);
    // A GET without SSE headers is rejected (not the old blanket 405).
    assert.equal((await fetch(endpoint)).status, 406);
    // A GET with an unknown session cannot bind an SSE stream.
    assert.equal(
      (await fetch(endpoint, {
        headers: { Accept: "text/event-stream", "Mcp-Session-Id": "unknown" },
      })).status,
      404,
    );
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
  ]) await assert.rejects(api.callTool("browser", args, context),
    { code: args.threadId ? "invalid_arguments" : "invalid_url" });
  assert.equal(supportedUrl("http://localhost:123/"), "http://localhost:123/");
});

test("browser schema validation accepts bounded integers and rejects wrong types or overlong strings", async () => {
  const calls = [];
  const contents = new EventEmitter();
  Object.assign(contents, {
    getURL: () => "https://fixture/", getTitle: () => "fixture",
    isLoading: () => false, isLoadingMainFrame: () => false, isDestroyed: () => false,
    executeJavaScriptInIsolatedWorld: async (_world, [{ code }]) => {
      calls.push(code);
      return { snapshotId: "s1", elements: [] };
    },
  });
  const entry = { tab: { id: "t1", state: { threadId: "A" }, view: { webContents: contents } } };
  const tools = createBrowserMcpTools({ entries: () => [entry], open: async () => entry });
  tools.restoreOwnership(entry.tab, "A");
  const context = { threadId: "A", signal: new AbortController().signal };
  await tools.callTool("browser", { action: "snapshot", tabId: "t1", maxChars: 1000, depth: 1 }, context);
  assert.match(calls[0], /"maxChars":1000/);
  for (const extra of [
    { maxChars: "1000" },
    { maxChars: 99 },
    { maxChars: 20001 },
    { maxChars: 1000.5 },
    { depth: 0 },
    { depth: 9 },
    { depth: "2" },
    { query: "x".repeat(4097) },
  ]) {
    await assert.rejects(
      tools.callTool("browser", { action: "snapshot", tabId: "t1", ...extra }, context),
      { code: "invalid_arguments" },
      JSON.stringify(extra),
    );
  }
  await tools.callTool("browser", { action: "scroll", tabId: "t1", direction: "down", pixels: 1 }, context);
  for (const pixels of [0, 2001, 1.5, "10"]) {
    await assert.rejects(
      tools.callTool("browser", { action: "scroll", tabId: "t1", direction: "down", pixels }, context),
      { code: "invalid_arguments" },
      `pixels=${JSON.stringify(pixels)}`,
    );
  }
  await tools.callTool("browser", { action: "fill", tabId: "t1", snapshotId: "s1", ref: "e1", text: "x".repeat(16384) }, context);
  await assert.rejects(
    tools.callTool("browser", { action: "fill", tabId: "t1", snapshotId: "s1", ref: "e1", text: "x".repeat(16385) }, context),
    { code: "invalid_arguments" },
  );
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
      once() {},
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

test("tools/list publishes browser, manage_project_tasks, inter-agent, publish_artifact, reply, schedule, runtime restart, and model tools", async () => {
  const { tools, store } = makeProjectTaskTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const listed = (await post(endpoint, { id: 1, method: "tools/list" })).result.tools;
    assert.deepEqual(listed.map((tool) => tool.name), [
      "browser",
      "manage_project_tasks",
      "spawn_agent",
      "followup_task",
      "list_agents",
      "read_agent",
      "close_agent",
      "publish_artifact",
      "reply",
      "schedule_subscribe",
      "schedule_unsubscribe",
      "schedule_list",
      "request_runtime_restart",
      "request_user_input",
    ]);
    const task = listed.find((tool) => tool.name === "manage_project_tasks");
    assert.equal(task.inputSchema.type, "object");
    assert.ok(task.inputSchema.properties.action.enum.includes("list"));
    const reply = listed.find((tool) => tool.name === "reply");
    assert.match(reply.description, /channel that delivers an answer for an inbound client input/);
    assert.match(reply.description, /lark_reply_message/);
    assert.match(reply.description, /not shown as a reply/);
    const userInput = listed.find((tool) => tool.name === "request_user_input");
    assert.equal(userInput.annotations.readOnlyHint, true);
    assert.deepEqual(userInput.inputSchema.required, ["questions"]);
  } finally {
    await server.stop();
    store.close();
  }
});

test("cloud threads hide the client-owned schedule and task tools; local threads keep them", async () => {
  const cloudThreads = new Set(["cloud-1"]);
  const { tools, store } = makeProjectTaskTools({
    isCloudThread: (threadId) => cloudThreads.has(threadId),
  });
  assert.deepEqual(
    tools.cloudOwnedToolNames,
    new Set(["manage_project_tasks", "schedule_subscribe", "schedule_unsubscribe", "schedule_list"]),
  );
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  const cloudOwned = ["manage_project_tasks", "schedule_subscribe", "schedule_unsubscribe", "schedule_list"];
  try {
    // tools/list names the thread through _meta.threadId when present.
    const cloudList = (await post(endpoint, {
      id: 1, method: "tools/list", params: { _meta: { threadId: "cloud-1" } },
    })).result.tools.map((tool) => tool.name);
    for (const name of cloudOwned) {
      assert.equal(cloudList.includes(name), false, `cloud thread must not see ${name}: ${cloudList}`);
    }
    assert.ok(cloudList.includes("browser"));
    assert.ok(cloudList.includes("reply"));
    assert.ok(cloudList.includes("spawn_agent"));

    const localList = (await post(endpoint, {
      id: 2, method: "tools/list", params: { _meta: { threadId: "local-1" } },
    })).result.tools.map((tool) => tool.name);
    for (const name of cloudOwned) {
      assert.ok(localList.includes(name), `local thread must keep ${name}: ${localList}`);
    }

    // A session-bound client (no per-request _meta) resolves the thread from
    // the Mcp-Session-Id header returned by initialize.
    const initRes = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 3, method: "initialize",
        params: { protocolVersion: "2025-06-18", _meta: { threadId: "cloud-1" } },
      }),
    });
    const init = await initRes.json();
    assert.equal(init.result.instructions.includes("manage_project_tasks"), false);
    assert.equal(init.result.instructions.includes("schedule_subscribe"), false);
    assert.match(init.result.instructions, /`reply` tool is the only channel/);
    const sessionId = initRes.headers.get("mcp-session-id");
    assert.ok(sessionId);
    const sessionList = (await (await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream", "Mcp-Session-Id": sessionId },
      body: JSON.stringify({ jsonrpc: "2.0", id: 4, method: "tools/list" }),
    })).json()).result.tools.map((tool) => tool.name);
    assert.equal(sessionList.includes("manage_project_tasks"), false);
    assert.equal(sessionList.includes("schedule_list"), false);

    // A local session keeps the full list and the local instructions.
    const localInitRes = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 5, method: "initialize",
        params: { protocolVersion: "2025-06-18", _meta: { threadId: "local-1" } },
      }),
    });
    const localInit = await localInitRes.json();
    assert.match(localInit.result.instructions, /manage_project_tasks/);
    assert.match(localInit.result.instructions, /schedule_subscribe/);
    const localSessionId = localInitRes.headers.get("mcp-session-id");
    const localSessionList = (await (await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream", "Mcp-Session-Id": localSessionId },
      body: JSON.stringify({ jsonrpc: "2.0", id: 6, method: "tools/list" }),
    })).json()).result.tools.map((tool) => tool.name);
    assert.ok(localSessionList.includes("manage_project_tasks"));
    assert.ok(localSessionList.includes("schedule_list"));

    // A stale client calling a cloud-owned tool on a cloud thread is refused
    // without touching the local store.
    for (const name of cloudOwned) {
      const reply = await post(endpoint, {
        id: 7, method: "tools/call",
        params: { name, arguments: {}, _meta: { threadId: "cloud-1" } },
      });
      assert.equal(reply.result.isError, true, `${name}: ${JSON.stringify(reply)}`);
      assert.equal(reply.result.structuredContent.error.code, "unknown_tool");
    }
    assert.equal(store.getSnapshot("/proj").tasks.length, 0);
  } finally {
    await server.stop();
    store.close();
  }
});

test("ACP scope wins over cloud scope and keeps ACP-visible tools callable", async () => {
  const { tools, store } = makeProjectTaskTools({
    isCloudThread: () => true,
    isAcpThread: () => true,
  });
  const scope = tools.toolScopeFor("acp-1", { kind: "acp" });
  assert.equal(scope.kind, "acp");
  assert.ok(scope.visibleTools.some((tool) => tool.name === "manage_project_tasks"));
  assert.equal(scope.rejectionFor("schedule_list"), "This tool is not available for ACP threads.");
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const list = await post(endpoint, {
      id: 1, method: "tools/list", params: { _meta: { threadId: "acp-1" } },
    });
    const names = list.result.tools.map((tool) => tool.name);
    assert.ok(names.includes("manage_project_tasks"));
    assert.equal(names.includes("schedule_list"), false);
    const call = await post(endpoint, {
      id: 2, method: "tools/call",
      params: { name: "manage_project_tasks", arguments: { action: "list", cwd: "/proj" }, _meta: { threadId: "acp-1" } },
    });
    assert.equal(call.result.isError, false);
    const hidden = await post(endpoint, {
      id: 3, method: "tools/call",
      params: { name: "schedule_list", arguments: {}, _meta: { threadId: "acp-1" } },
    });
    assert.equal(hidden.result.structuredContent.error.code, "unknown_tool");
    assert.equal(hidden.result.structuredContent.error.message, "This tool is not available for ACP threads.");
  } finally {
    await server.stop();
    store.close();
  }
});

test("instructions follow the explicit thread scope even when the visible list has the full length", async () => {
  const cloudTools = [{ name: "browser", inputSchema: { type: "object" } }];
  const server = createBrowserMcpServer({
    tools: cloudTools,
    toolScopeFor: () => ({
      kind: "cloud",
      visibleTools: cloudTools,
      rejectionFor: () => null,
    }),
  });
  const endpoint = await server.start();
  try {
    const init = await (await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "initialize",
        params: { protocolVersion: "2025-06-18", _meta: { threadId: "cloud-1" } },
      }),
    })).json();
    assert.doesNotMatch(init.result.instructions, /manage_project_tasks/);
    assert.match(init.result.instructions, /`reply` tool is the only channel/);
  } finally {
    await server.stop();
  }
});

test("MCP create lands a task and broadcasts once", async () => {
  const { tools, store, broadcasts } = makeProjectTaskTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, {
      id: 1, method: "tools/call",
      params: {
        name: "manage_project_tasks",
        arguments: { action: "create", title: "Ship it", idempotencyKey: "k1" },
        _meta: { threadId: "A" },
      },
    });
    assert.equal(reply.result.isError, false);
    assert.equal(reply.result.structuredContent.ok, true);
    assert.equal(reply.result.structuredContent.task.title, "Ship it");
    assert.equal(store.getSnapshot("/proj").tasks.length, 1);
    assert.deepEqual(broadcasts, [["/proj", 1]]);
  } finally {
    await server.stop();
    store.close();
  }
});

test("MCP spawn_agent allocates a client-owned agent path and starts a thread", async () => {
  const store = new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
  const started = [];
  const sent = [];
  const threads = [];
  const tools = createBrowserMcpTools({
    entries: () => [],
    interAgentStore: () => store,
    threadAgentPath: (threadId) => (threadId === "A" ? "/self" : null),
    listThreadsForAgents: async () => threads,
    startAgentThread: async (payload) => {
      started.push(payload);
      const thread = { id: "child-1", lifecycleStatus: { type: "active", activeFlags: [] } };
      threads.push(thread);
      return { thread };
    },
    sendAgentInput: async (threadId, input) => { sent.push({ threadId, input }); },
    archiveAgentThread: async () => {},
  });
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, {
      id: 1, method: "tools/call",
      params: {
        name: "spawn_agent",
        arguments: { task_name: "owner_dev", message: "do the work" },
        _meta: { threadId: "A" },
      },
    });
    assert.equal(reply.result.isError, false);
    assert.equal(reply.result.structuredContent.agentPath, "/self/owner_dev");
    assert.equal(reply.result.structuredContent.threadId, "child-1");
    // Agent identity is client-owned: thread/start no longer carries it.
    assert.equal(started[0].agentPath, undefined);
    assert.deepEqual(sent, [{ threadId: "child-1", input: { type: "inter_agent", author: "/self", recipient: "/self/owner_dev", operation: "spawn_agent", content: "do the work" } }]);
    assert.equal(store.getByPath("/self/owner_dev").threadId, "child-1");
  } finally {
    await server.stop();
    store.close();
  }
});

test("MCP followup_task and spawn_agent share the sendAgentInput seam", async () => {
  const store = new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
  const sent = [];
  const threads = [];
  const tools = createBrowserMcpTools({
    entries: () => [],
    interAgentStore: () => store,
    threadAgentPath: (threadId) => (threadId === "A" ? "/self" : null),
    listThreadsForAgents: async () => threads,
    startAgentThread: async () => {
      const thread = { id: "child-1", lifecycleStatus: { type: "active", activeFlags: [] } };
      threads.push(thread);
      return { thread };
    },
    sendAgentInput: async (threadId, input) => { sent.push({ threadId, input }); },
    archiveAgentThread: async () => {},
  });
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    await post(endpoint, {
      id: 1, method: "tools/call",
      params: {
        name: "spawn_agent",
        arguments: { task_name: "owner_dev", message: "do the work" },
        _meta: { threadId: "A" },
      },
    });
    const followup = await post(endpoint, {
      id: 2, method: "tools/call",
      params: {
        name: "followup_task",
        arguments: {
          target: "/self/owner_dev",
          content: [{ type: "text", text: "status?" }],
        },
        _meta: { threadId: "A" },
      },
    });
    assert.equal(followup.result.isError, false);
    assert.deepEqual(sent, [
      { threadId: "child-1", input: { type: "inter_agent", author: "/self", recipient: "/self/owner_dev", operation: "spawn_agent", content: "do the work" } },
      { threadId: "child-1", input: { type: "inter_agent", author: "/self", recipient: "/self/owner_dev", operation: "followup_task", content: "status?" } },
    ]);
  } finally {
    await server.stop();
    store.close();
  }
});

test("MCP list returns the snapshot and does not broadcast", async () => {
  const { tools, store, broadcasts } = makeProjectTaskTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    await post(endpoint, {
      id: 1, method: "tools/call",
      params: {
        name: "manage_project_tasks",
        arguments: { action: "create", title: "One", idempotencyKey: "k1" },
        _meta: { threadId: "A" },
      },
    });
    broadcasts.length = 0;
    const listed = await post(endpoint, {
      id: 2, method: "tools/call",
      params: { name: "manage_project_tasks", arguments: { action: "list" }, _meta: { threadId: "A" } },
    });
    assert.equal(listed.result.isError, false);
    assert.equal(listed.result.structuredContent.projectPath, "/proj");
    assert.deepEqual(listed.result.structuredContent.tasks.map((task) => task.title), ["One"]);
    assert.deepEqual(broadcasts, []);
  } finally {
    await server.stop();
    store.close();
  }
});

test("the browser operation timeout does not cut off inter-agent tools", async () => {
  const store = new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
  const started = [];
  const sent = [];
  const threads = [];
  const tools = createBrowserMcpTools({
    entries: () => [],
    interAgentStore: () => store,
    threadAgentPath: (threadId) => (threadId === "A" ? "/self" : null),
    listThreadsForAgents: async () => threads,
    startAgentThread: async (payload) => {
      started.push(payload);
      // A slow app-server RPC that takes longer than the browser timeout.
      await new Promise((resolve) => setTimeout(resolve, 150));
      const thread = { id: "child-1", lifecycleStatus: { type: "active", activeFlags: [] } };
      threads.push(thread);
      return { thread };
    },
    sendAgentInput: async (threadId, input) => { sent.push({ threadId, input }); },
    archiveAgentThread: async () => {},
  });
  // timeoutMs is far shorter than the spawn_agent side effect it must not cut off.
  const server = createBrowserMcpServer({ ...tools, timeoutMs: 50 });
  const endpoint = await server.start();
  try {
    const reply = await (await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "tools/call",
        params: {
          name: "spawn_agent",
          arguments: { task_name: "owner_dev", message: "do the work" },
          _meta: { threadId: "A" },
        },
      }),
    })).json();
    assert.equal(reply.result.isError, false);
    assert.equal(reply.result.structuredContent.agentPath, "/self/owner_dev");
    assert.equal(started.length, 1);
    assert.equal(sent.length, 1);
    assert.equal(store.getByPath("/self/owner_dev").threadId, "child-1");
  } finally {
    await server.stop();
    store.close();
  }
});

test("browser page operations still time out at the configured budget", async () => {
  const server = createBrowserMcpServer({
    tools: [{ name: "browser", inputSchema: { type: "object" } }],
    callTool: async (_name, _args, { signal }) => new Promise((_, reject) => {
      signal.addEventListener("abort", () => reject(Object.assign(new Error("cancelled"), { code: "cancelled" })), { once: true });
    }),
    timeoutMs: 50,
  });
  const endpoint = await server.start();
  try {
    const reply = await (await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "tools/call",
        params: { name: "browser", arguments: { action: "snapshot" }, _meta: { threadId: "A" } },
      }),
    })).json();
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "timeout");
    assert.match(reply.result.structuredContent.error.message, /Page effects may already have occurred/);
  } finally {
    await server.stop();
  }
});

test("task tool errors stay typed MCP results and never break the connection", async () => {
  const { tools, store } = makeProjectTaskTools({
    projectTaskStore: () => {
      throw new Error("disk on fire");
    },
  });
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, {
      id: 1, method: "tools/call",
      params: { name: "manage_project_tasks", arguments: { action: "list" }, _meta: { threadId: "A" } },
    });
    // A successful JSON-RPC envelope carrying a typed tool error, not a
    // JSON-RPC error.
    assert.equal(reply.error, undefined);
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "storeUnavailable");
    // The listener is still alive after the error.
    assert.equal((await post(endpoint, { id: 2, method: "ping" })).result !== undefined, true);
  } finally {
    await server.stop();
    store.close();
  }
});

test("task tool without thread identity returns a typed error and writes nowhere", async () => {
  const { tools, store, broadcasts } = makeProjectTaskTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, {
      id: 1, method: "tools/call",
      params: { name: "manage_project_tasks", arguments: { action: "create", title: "X", idempotencyKey: "k" } },
    });
    // No thread metadata at all: the server rejects before dispatch.
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "thread_required");

    // Thread present but with no known cwd: typed missingCwd, no write.
    const noCwd = await post(endpoint, {
      id: 2, method: "tools/call",
      params: {
        name: "manage_project_tasks",
        arguments: { action: "create", title: "X", idempotencyKey: "k" },
        _meta: { threadId: "unknown-thread" },
      },
    });
    assert.equal(noCwd.result.isError, true);
    assert.equal(noCwd.result.structuredContent.error.code, "missingCwd");
    assert.equal(store.getSnapshot("/proj").tasks.length, 0);
    assert.deepEqual(broadcasts, []);
  } finally {
    await server.stop();
    store.close();
  }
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

test("actual main adapter uses owned, selected, then any existing host without UI activation", async () => {
  const { createBrowserPanelTabLifecycle } = require("./browserPanelTabs.cjs");
  const source = readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("const browserMcpAdapter = {");
  const end = source.indexOf("const browserMcpServer =", start);
  const windows = [{ id: 1, isDestroyed: () => false }, { id: 2, isDestroyed: () => false }];
  const panels = new Map();
  const selection = new Map([[1, "B"], [2, "A"]]);
  let created = null;
  const adapter = vm.runInNewContext(`${source.slice(start, end)} browserMcpTools`, {
    fatalPayloadExitRequested: false,
    createBrowserMcpTools: (value) => value,
    browserPanelsByWindowId: panels,
    windows,
    rendererThreadContextByWindowId: selection,
    browserPanelForWindow: (window) => ({ window, tabs: [], activeTabId: null }),
    createBrowserPanelTab: async (panel, options) => {
      created = { panel, options };
      const activeBefore = panel.activeTabId;
      const tab = await createBrowserPanelTabLifecycle(panel, options, {
        allocateTab: () => ({ id: "owned", state: { threadId: options.threadId } }),
        bindTab() {}, disposeTab() {},
        selectTab() { assert.fail("Background creation must not select, attach, or focus"); },
      });
      assert.equal(panel.activeTabId, activeBefore);
      return tab;
    },
    navigateBrowserMcpTab: async () => {},
    // The adapter now also exposes the project-task seams; the sandbox only
    // needs them to exist because the slice references them by name.
    getProjectTaskStore: () => null,
    threadCwdById: new Map(),
    // Referenced by the production slice when it resolves `/self` app-ui
    // visibility; an empty map keeps every thread non-self here.
    threadAgentPathById: new Map(),
    broadcastProjectTasksChanged: () => {},
    // Client MCP `request_user_input` broker seam; the Browser slice only
    // needs it present so the production adapter stays constructible.
    userInputBroker: { request: async () => ({}) },
  });
  await adapter.open("https://example.com", "A", new AbortController().signal);
  assert.equal(created.panel.window.id, 2);
  assert.equal(created.options.activate, false);
  assert.equal(created.options.threadId, "A");
  await adapter.open("https://example.com", "non-selected", new AbortController().signal);
  assert.equal(created.panel.window.id, 1);
  assert.equal(created.options.threadId, "non-selected");
  assert.equal(created.options.activate, false);
  panels.set(2, { window: windows[1], activeTabId: "ui-tab", tabs: [{ state: { threadId: "non-selected" } }] });
  await adapter.open("https://example.com", "non-selected", new AbortController().signal);
  assert.equal(created.panel.window.id, 2);
  assert.deepEqual([...selection], [[1, "B"], [2, "A"]]);
  panels.clear();
  windows.forEach(window => { window.isDestroyed = () => true; });
  await assert.rejects(adapter.open("https://example.com", "A", new AbortController().signal), { code: "window_unavailable" });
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

test("initialize without a thread id does not advertise a session", async () => {
  const server = createBrowserMcpServer({ tools: [], callTool: async () => ({}) });
  const endpoint = await server.start();
  try {
    const res = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18" } }),
    });
    assert.equal(res.status, 200);
    // No bound thread => no session header, so rmcp will not open a GET SSE
    // stream that would 404 and log a spurious error.
    assert.equal(res.headers.get("mcp-session-id"), null);
  } finally {
    await server.stop();
  }
});

test("admin endpoint issues ACP thread tokens and thread tokens cannot access admin", async () => {
  const tokenStore = createMcpThreadTokenStore();
  const { tools, store } = makeProjectTaskTools();
  const server = createBrowserMcpServer(tools, { tokenStore });
  const endpoint = await server.start();
  const admin = server.getAdminEnvironment();
  assert.ok(admin);
  const adminUrl = admin.MORPHEUS_BROWSER_MCP_INTERNAL_URL;
  const adminToken = admin.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN;
  assert.match(adminUrl, /^http:\/\/127\.0\.0\.1:\d+\/internal\/mcp-thread-token$/);
  try {
    const denied = await fetch(adminUrl, {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: "Bearer wrong" },
      body: JSON.stringify({ threadId: "acp-thread", kind: "acp" }),
    });
    assert.equal(denied.status, 401);
    assert.equal((await denied.json()).error.code, "unauthorized");

    const issuedRes = await fetch(adminUrl, {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: `Bearer ${adminToken}` },
      body: JSON.stringify({ threadId: "acp-thread", kind: "acp" }),
    });
    assert.equal(issuedRes.status, 200);
    const issued = await issuedRes.json();
    assert.equal(issued.threadId, "acp-thread");
    assert.equal(issued.kind, "acp");
    assert.match(issued.token, /^[0-9a-f]{64}$/);

    // A thread bearer token is not an admin credential.
    const threadAsAdmin = await fetch(adminUrl, {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: `Bearer ${issued.token}` },
      body: JSON.stringify({ threadId: "other", kind: "native" }),
    });
    assert.equal(threadAsAdmin.status, 401);

    // Origin-bearing requests never reach admin handling.
    const originDenied = await fetch(adminUrl, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Origin: "https://example.com",
        Authorization: `Bearer ${adminToken}`,
      },
      body: JSON.stringify({ threadId: "acp-thread", kind: "acp" }),
    });
    assert.equal(originDenied.status, 403);
  } finally {
    await server.stop();
    store.close();
  }
});

test("ACP bearer token identifies the thread, binds a session, and scopes tools", async () => {
  const tokenStore = createMcpThreadTokenStore();
  const { tools, store } = makeProjectTaskTools();
  const server = createBrowserMcpServer(tools, { tokenStore });
  const endpoint = await server.start();
  const admin = server.getAdminEnvironment();
  try {
    const issued = await (await fetch(admin.MORPHEUS_BROWSER_MCP_INTERNAL_URL, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${admin.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN}`,
      },
      body: JSON.stringify({ threadId: "acp-1", kind: "acp" }),
    })).json();
    const headers = {
      "Content-Type": "application/json",
      Accept: "application/json, text/event-stream",
      Authorization: `Bearer ${issued.token}`,
    };
    const initRes = await fetch(endpoint, {
      method: "POST",
      headers,
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "initialize",
        params: { protocolVersion: "2025-06-18" },
      }),
    });
    assert.equal(initRes.status, 200);
    const init = await initRes.json();
    assert.match(init.result.instructions, /ordinary assistant text is the reply channel for ACP threads/);
    assert.doesNotMatch(init.result.instructions, /schedule_subscribe/);
    assert.doesNotMatch(init.result.instructions, /`reply` tool is the only channel/);
    const sessionId = initRes.headers.get("mcp-session-id");
    assert.ok(sessionId);

    const sessionHeaders = { ...headers, "Mcp-Session-Id": sessionId };
    const listed = await (await fetch(endpoint, {
      method: "POST",
      headers: sessionHeaders,
      body: JSON.stringify({ jsonrpc: "2.0", id: 2, method: "tools/list" }),
    })).json();
    assert.deepEqual(listed.result.tools.map((tool) => tool.name), [
      "browser",
      "manage_project_tasks",
      "spawn_agent",
      "followup_task",
      "list_agents",
      "read_agent",
      "close_agent",
      "publish_artifact",
      "reply",
      "request_user_input",
    ]);

    // tools/call needs no `_meta.threadId`: the bearer token supplies it.
    const called = await (await fetch(endpoint, {
      method: "POST",
      headers: sessionHeaders,
      body: JSON.stringify({
        jsonrpc: "2.0", id: 3, method: "tools/call",
        params: { name: "manage_project_tasks", arguments: { action: "list", cwd: "/proj" } },
      }),
    })).json();
    assert.equal(called.result.isError, false);
    assert.equal(called.result.structuredContent.ok, true);

    // Hidden tools are refused even if an ACP client guesses their names.
    const hidden = await (await fetch(endpoint, {
      method: "POST",
      headers: sessionHeaders,
      body: JSON.stringify({
        jsonrpc: "2.0", id: 4, method: "tools/call",
        params: { name: "schedule_list", arguments: {} },
      }),
    })).json();
    assert.equal(hidden.result.isError, true);
    assert.equal(hidden.result.structuredContent.error.code, "unknown_tool");
  } finally {
    await server.stop();
    store.close();
  }
});

test("bearer token mismatch and invalid tokens fail closed; revocation closes sessions", async () => {
  const tokenStore = createMcpThreadTokenStore();
  const { tools, store } = makeProjectTaskTools();
  const server = createBrowserMcpServer(tools, { tokenStore });
  const endpoint = await server.start();
  const admin = server.getAdminEnvironment();
  try {
    const issue = async (threadId, kind = "acp") => (await (await fetch(
      admin.MORPHEUS_BROWSER_MCP_INTERNAL_URL,
      {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Authorization: `Bearer ${admin.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN}`,
        },
        body: JSON.stringify({ threadId, kind }),
      },
    )).json());
    // `thread_mismatch` is a native-thread rule: an ACP bearer token is the
    // sole authority and ignores `_meta.threadId` (see the ACP test below).
    const issued = await issue("thread-A", "native");
    const baseHeaders = {
      "Content-Type": "application/json",
      Accept: "application/json, text/event-stream",
    };

    const mismatch = await fetch(endpoint, {
      method: "POST",
      headers: { ...baseHeaders, Authorization: `Bearer ${issued.token}` },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "tools/call",
        params: { name: "manage_project_tasks", arguments: {}, _meta: { threadId: "thread-B" } },
      }),
    });
    assert.equal(mismatch.status, 403);
    assert.equal((await mismatch.json()).error.data.code, "thread_mismatch");

    const invalid = await fetch(endpoint, {
      method: "POST",
      headers: { ...baseHeaders, Authorization: "Bearer not-a-valid-token" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 2, method: "tools/call",
        params: { name: "manage_project_tasks", arguments: {}, _meta: { threadId: "thread-A" } },
      }),
    });
    assert.equal(invalid.status, 401);
    assert.equal((await invalid.json()).error.data.code, "invalid_token");

    const initRes = await fetch(endpoint, {
      method: "POST",
      headers: { ...baseHeaders, Authorization: `Bearer ${issued.token}` },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 3, method: "initialize",
        params: { protocolVersion: "2025-06-18" },
      }),
    });
    const sessionId = initRes.headers.get("mcp-session-id");
    assert.ok(sessionId);

    const deleted = await fetch(admin.MORPHEUS_BROWSER_MCP_INTERNAL_URL, {
      method: "DELETE",
      headers: {
        Authorization: `Bearer ${admin.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN}`,
        "X-Morpheus-Thread-Id": "thread-A",
      },
    });
    assert.equal(deleted.status, 200);
    assert.equal((await deleted.json()).revoked, true);

    const revoked = await fetch(endpoint, {
      method: "POST",
      headers: { ...baseHeaders, Authorization: `Bearer ${issued.token}` },
      body: JSON.stringify({ jsonrpc: "2.0", id: 4, method: "tools/list" }),
    });
    assert.equal(revoked.status, 401);
    assert.equal(tokenStore.resolve(issued.token), null);
  } finally {
    await server.stop();
    store.close();
  }
});

test("ACP bearer token ignores a foreign _meta.threadId (Codex session id) and calls the token thread", async () => {
  const tokenStore = createMcpThreadTokenStore();
  const seen = [];
  const { tools, store } = makeProjectTaskTools({
    threadCwd: (threadId) => (threadId === "acp-1" ? "/proj" : null),
  });
  const wrappedTools = {
    ...tools,
    callTool: async (name, args, context) => {
      seen.push({ name, args, threadId: context?.threadId, kind: context?.kind });
      return tools.callTool(name, args, context);
    },
  };
  const server = createBrowserMcpServer(wrappedTools, { tokenStore });
  const endpoint = await server.start();
  const admin = server.getAdminEnvironment();
  try {
    const issued = await (await fetch(admin.MORPHEUS_BROWSER_MCP_INTERNAL_URL, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${admin.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN}`,
      },
      body: JSON.stringify({ threadId: "acp-1", kind: "acp" }),
    })).json();
    const headers = {
      "Content-Type": "application/json",
      Accept: "application/json, text/event-stream",
      Authorization: `Bearer ${issued.token}`,
    };
    const initRes = await fetch(endpoint, {
      method: "POST",
      headers,
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "initialize",
        params: { protocolVersion: "2025-06-18" },
      }),
    });
    const sessionId = initRes.headers.get("mcp-session-id");
    assert.ok(sessionId);

    // codex-mcp-client stamps its own Codex session id into _meta.threadId.
    const called = await fetch(endpoint, {
      method: "POST",
      headers: { ...headers, "Mcp-Session-Id": sessionId },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 2, method: "tools/call",
        params: {
          name: "manage_project_tasks",
          arguments: { action: "list", cwd: "/proj" },
          _meta: { threadId: "01a2b4f7-f131-7963-a3bc-1a4c46d76dd7" },
        },
      }),
    });
    assert.equal(called.status, 200);
    const body = await called.json();
    assert.equal(body.error, undefined, "ACP call must not fail with thread_mismatch");
    assert.equal(body.result.isError, false);
    assert.equal(body.result.structuredContent.ok, true);
    assert.equal(seen.length, 1);
    assert.equal(seen[0].threadId, "acp-1");
    assert.equal(seen[0].kind, "acp");
  } finally {
    await server.stop();
    store.close();
  }
});

test("native bearer token still rejects a foreign _meta.threadId with thread_mismatch", async () => {
  const tokenStore = createMcpThreadTokenStore();
  const { tools, store } = makeProjectTaskTools();
  const server = createBrowserMcpServer(tools, { tokenStore });
  const endpoint = await server.start();
  const admin = server.getAdminEnvironment();
  try {
    const issued = await (await fetch(admin.MORPHEUS_BROWSER_MCP_INTERNAL_URL, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${admin.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN}`,
      },
      body: JSON.stringify({ threadId: "native-1", kind: "native" }),
    })).json();
    const mismatch = await fetch(endpoint, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Accept: "application/json, text/event-stream",
        Authorization: `Bearer ${issued.token}`,
      },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "tools/call",
        params: {
          name: "manage_project_tasks",
          arguments: { action: "list" },
          _meta: { threadId: "other-thread" },
        },
      }),
    });
    assert.equal(mismatch.status, 403);
    assert.equal((await mismatch.json()).error.data.code, "thread_mismatch");
  } finally {
    await server.stop();
    store.close();
  }
});

test("initialize binds a thread session and GET SSE delivers mcp-input pushes", async () => {
  let connected = null;
  const server = createBrowserMcpServer({
    tools: [],
    callTool: async () => ({}),
    onSseConnect: (threadId) => { connected = threadId; },
  });
  const endpoint = await server.start();
  try {
    // initialize advertises _meta.threadId and returns an Mcp-Session-Id header.
    const initRes = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "initialize",
        params: { protocolVersion: "2025-06-18", _meta: { threadId: "thread-A" } },
      }),
    });
    const sessionId = initRes.headers.get("mcp-session-id");
    assert.ok(sessionId);
    assert.equal(server.pushMcpInput("thread-A", "evt-before-connect", {}), false);

    // A GET opens the SSE stream for that session; the server sees the thread as
    // reachable and reports the connect.
    const controller = new AbortController();
    const sseRes = await fetch(endpoint, {
      method: "GET",
      headers: { Accept: "text/event-stream", "Mcp-Session-Id": sessionId },
      signal: controller.signal,
    });
    assert.equal(sseRes.status, 200);
    const reader = sseRes.body.getReader();
    const decoder = new TextDecoder();
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.equal(connected, "thread-A");

    // A push to the thread arrives as a mcp-input notification.
    assert.equal(
      server.pushMcpInput(
        "thread-A",
        "evt-1",
        { tool: "schedule_subscribe", text: "hi" },
        "hi",
      ),
      true,
    );
    let buffer = "";
    const deadline = Date.now() + 1000;
    while (Date.now() < deadline) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      if (buffer.includes("mcp-input")) break;
    }
    assert.match(buffer, /notifications\/mcp-input/);
    assert.doesNotMatch(buffer, /io\.codex|io\.morpheus/);
    assert.match(buffer, /"inputId":"evt-1"/);
    assert.match(buffer, /"text":"hi"/);

    // Disconnect tears the session down; the thread is no longer reachable.
    controller.abort();
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.equal(server.pushMcpInput("thread-A", "evt-2", {}), false);
  } finally {
    await server.stop();
  }
});

test("DELETE ends a session so the thread is no longer reachable", async () => {
  const server = createBrowserMcpServer({ tools: [], callTool: async () => ({}) });
  const endpoint = await server.start();
  try {
    const initRes = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "initialize",
        params: { protocolVersion: "2025-06-18", _meta: { threadId: "thread-D" } },
      }),
    });
    const sessionId = initRes.headers.get("mcp-session-id");
    assert.ok(sessionId);
    const controller = new AbortController();
    const sseRes = await fetch(endpoint, {
      method: "GET",
      headers: { Accept: "text/event-stream", "Mcp-Session-Id": sessionId },
      signal: controller.signal,
    });
    assert.equal(sseRes.status, 200);
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.equal(server.pushMcpInput("thread-D", "evt-before-delete", {}), true);

    const del = await fetch(endpoint, {
      method: "DELETE",
      headers: { "Mcp-Session-Id": sessionId },
    });
    assert.equal(del.status, 200);
    // After DELETE the thread must be unreachable and pushes must fail; a stale
    // id must not survive in sessionsByThread.
    assert.equal(server.pushMcpInput("thread-D", "evt", {}), false);
    controller.abort();
  } finally {
    await server.stop();
  }
});

test("abandoned MCP session bindings expire by TTL and are bounded in count", async () => {
  let clock = 1_000;
  const server = createBrowserMcpServer({
    tools: [],
    callTool: async () => ({}),
    now: () => clock,
    sessionTtlMs: 5_000,
    maxSessionBindings: 2,
  });
  const endpoint = await server.start();
  try {
    const init = async () => {
      const res = await fetch(endpoint, {
        method: "POST",
        headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
        body: JSON.stringify({
          jsonrpc: "2.0", id: 1, method: "initialize",
          params: { protocolVersion: "2025-06-18", _meta: { threadId: "thread-T" } },
        }),
      });
      return res.headers.get("mcp-session-id");
    };
    const first = await init();
    const second = await init();
    assert.ok(first && second && first !== second);
    // The cap evicts the oldest inactive binding when a third initializes.
    const third = await init();
    assert.ok(third);
    const getStatus = async (sessionId) => {
      const controller = new AbortController();
      const res = await fetch(endpoint, {
        method: "GET",
        headers: { Accept: "text/event-stream", "Mcp-Session-Id": sessionId },
        signal: controller.signal,
      });
      const status = res.status;
      controller.abort();
      await new Promise((resolve) => setTimeout(resolve, 20));
      return status;
    };
    assert.equal(await getStatus(first), 404);
    assert.equal(await getStatus(second), 200);
    // After the TTL passes with no live SSE stream, the binding is gone.
    clock += 6_000;
    assert.equal(await getStatus(second), 404);
    assert.equal(await getStatus(third), 404);
  } finally {
    await server.stop();
  }
});

test("runtime restart reply is written before the shutdown it schedules can finish", async () => {
  // End-to-end over the real HTTP MCP server: the graceful shutdown models the
  // app-server, which waits for the exec cell that issued this call to settle.
  // The tool must reply first; only then may shutdown complete. If the tool
  // awaited shutdown (the old behavior), this test would hang.
  const order = [];
  let releaseShutdown;
  const shutdownGate = new Promise((resolve) => { releaseShutdown = resolve; });
  const tools = createBrowserMcpTools({
    entries: () => [],
    threadAgentPath: (threadId) => (threadId === "thread-self" ? "/self" : null),
    gracefulShutdownAppServer: async () => {
      order.push("shutdown-begin");
      await shutdownGate;
      order.push("shutdown-end");
      return { ok: true };
    },
    appExit: async () => { order.push("exit"); },
  });
  const { server } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    // A regression to awaiting shutdown would hang this fetch; fail fast.
    const response = await withTestTimeout(fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "tools/call",
        params: {
          name: "request_runtime_restart",
          arguments: { reason: "integration" },
          _meta: { threadId: "thread-self" },
        },
      }),
    }), "runtime restart reply blocked (self-wait deadlock regressed)");
    const reply = await response.json();
    // The reply arrived while shutdown is still gated open.
    assert.equal(reply.result.isError, false);
    assert.equal(reply.result.structuredContent.accepted, true);
    assert.equal(reply.result.structuredContent.shutdown, "scheduled");
    // The reply was delivered even though shutdown has not finished (it may
    // have begun on the deferred tick, but must be blocked on the gate).
    assert.ok(!order.includes("shutdown-end"), `shutdown must still be gated: ${order}`);
    assert.ok(!order.includes("exit"), `payload must not exit yet: ${order}`);
    // Let the deferred tick start shutdown; it blocks on the gate.
    await new Promise((resolve) => setImmediate(resolve));
    assert.ok(order.includes("shutdown-begin"));
    // Releasing the gate models the exec cell settling after it got the reply.
    releaseShutdown();
    await new Promise((resolve) => setImmediate(resolve));
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(order, ["shutdown-begin", "shutdown-end", "exit"]);
  } finally {
    await server.stop();
  }
});

function makeClientToolTools(overrides = {}) {
  const tools = createBrowserMcpTools({
    entries: () => [],
    ...overrides,
  });
  return { tools };
}

test("tools/call publish_artifact returns the normalized artifact as a typed result", async () => {
  const { tools } = makeClientToolTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, {
      id: 1, method: "tools/call",
      params: {
        name: "publish_artifact",
        arguments: {
          title: "Inline chart",
          source: { type: "inline", content: "<svg/>", mimeType: "image/svg+xml" },
        },
        _meta: { threadId: "A" },
      },
    });
    assert.equal(reply.result.isError, false);
    assert.equal(reply.result.structuredContent.ok, true);
    assert.equal(reply.result.structuredContent.artifact.title, "Inline chart");
    assert.equal(reply.result.structuredContent.artifact.mimeType, "image/svg+xml");
    assert.equal(
      reply.result.structuredContent.artifact.source.content,
      "<svg/>",
    );
  } finally {
    await server.stop();
  }
});

test("tools/call publish_artifact reports invalid arguments as a typed tool error", async () => {
  const { tools } = makeClientToolTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, {
      id: 1, method: "tools/call",
      params: { name: "publish_artifact", arguments: { title: "" }, _meta: { threadId: "A" } },
    });
    assert.equal(reply.error, undefined);
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "invalid_arguments");
  } finally {
    await server.stop();
  }
});

test("reply rejects source=lark and points at the lark MCP tool", async () => {
  const { tools } = makeClientToolTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, {
      id: 1, method: "tools/call",
      params: {
        name: "reply",
        arguments: {
          source: "lark",
          message_id: "om_1",
          content: { type: "text", text: "收到" },
        },
        _meta: { threadId: "A" },
      },
    });
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "invalid_arguments");
    assert.match(reply.result.structuredContent.error.message, /lark_reply_message/);
  } finally {
    await server.stop();
  }
});

test("reply with message_id but no source is rejected instead of silently acking", async () => {
  const { tools } = makeClientToolTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, {
      id: 1, method: "tools/call",
      params: {
        name: "reply",
        arguments: { message_id: "om_infer", content: { type: "text", text: "hi" } },
        _meta: { threadId: "A" },
      },
    });
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "invalid_arguments");
    assert.match(reply.result.structuredContent.error.message, /lark_reply_message/);
  } finally {
    await server.stop();
  }
});

test("reply tool schema is client-only", async () => {
  const { tools } = makeClientToolTools();
  const tool = tools.tools.find((entry) => entry.name === "reply");
  assert.ok(tool, "reply tool must be published");
  assert.deepEqual(tool.inputSchema.properties.source.enum, ["client"]);
  assert.equal(
    tool.inputSchema.properties.message_id,
    undefined,
    "reply no longer exposes message_id",
  );
  assert.equal(
    tool.inputSchema.properties.reply_in_thread,
    undefined,
    "reply no longer exposes reply_in_thread",
  );
  assert.equal(
    tool.inputSchema.properties.idempotency_key,
    undefined,
    "reply no longer exposes idempotency_key",
  );
  assert.deepEqual(tool.inputSchema.required, ["content"]);
  const contentTypes = tool.inputSchema.properties.content.anyOf
    .map((branch) => branch.properties.type.enum[0])
    .sort();
  assert.deepEqual(contentTypes, ["artifact", "text"]);
  assert.match(tool.description, /lark_reply_message/);
});

test("reply rejects artifact content for an unknown source without pretending success", async () => {
  const { tools } = makeClientToolTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, {
      id: 1, method: "tools/call",
      params: {
        name: "reply",
        arguments: {
          source: "agent",
          content: { type: "artifact", title: "T", mimeType: "text/html", content: "<p>x</p>" },
        },
        _meta: { threadId: "A" },
      },
    });
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "invalid_arguments");
  } finally {
    await server.stop();
  }
});

test("reply with the default client source never duplicates a bubble but returns artifact content", async () => {
  const { tools } = makeClientToolTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const text = await post(endpoint, {
      id: 1, method: "tools/call",
      params: {
        name: "reply",
        arguments: { content: { type: "text", text: "hi" } },
        _meta: { threadId: "A" },
      },
    });
    assert.equal(text.result.isError, false);
    assert.equal(text.result.structuredContent.ok, true);
    assert.equal(text.result.structuredContent.source, "client");
    assert.equal(text.result.structuredContent.artifact, undefined);

    const artifact = await post(endpoint, {
      id: 2, method: "tools/call",
      params: {
        name: "reply",
        arguments: {
          source: "client",
          content: { type: "artifact", title: "Card", mimeType: "text/markdown", content: "# hi" },
        },
        _meta: { threadId: "A" },
      },
    });
    assert.equal(artifact.result.isError, false);
    assert.equal(artifact.result.structuredContent.artifact.title, "Card");
  } finally {
    await server.stop();
  }
});

test("reply rejects an unknown source with a typed error", async () => {
  const { tools } = makeClientToolTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, {
      id: 1, method: "tools/call",
      params: {
        name: "reply",
        arguments: {
          source: "agent",
          content: { type: "text", text: "hi" },
        },
        _meta: { threadId: "A" },
      },
    });
    assert.equal(reply.error, undefined);
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "invalid_arguments");
  } finally {
    await server.stop();
  }
});

test("reply on client input rejects malformed content types instead of reporting success", async () => {
  const { tools } = makeClientToolTools();
  const { server, post } = startTaskServer(tools);
  const endpoint = await server.start();
  try {
    for (const content of [
      { type: "bogus", text: "x" },
      { text: "x" },
      { type: "text", text: "  " },
    ]) {
      const reply = await post(endpoint, {
        id: JSON.stringify(content), method: "tools/call",
        params: {
          name: "reply",
          arguments: { content },
          _meta: { threadId: "A" },
        },
      });
      assert.equal(reply.result.isError, true, JSON.stringify(content));
      assert.equal(
        reply.result.structuredContent.error.code,
        "invalid_arguments",
        JSON.stringify(content),
      );
    }
  } finally {
    await server.stop();
  }
});

test("every client-owned tools/call is bounded by the total tool timeout", async () => {
  const calls = [];
  const server = createBrowserMcpServer({
    tools: [{ name: "followup_task", inputSchema: { type: "object" } }],
    callTool: async (name, _args, { signal }) => {
      calls.push(name);
      return new Promise((_, reject) => {
        signal.addEventListener("abort", () => reject(Object.assign(new Error("aborted"), { code: "cancelled" })), { once: true });
      });
    },
    timeoutMs: 50,
    toolCallTimeoutMs: 60,
  });
  const endpoint = await server.start();
  try {
    const reply = await (await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "tools/call",
        params: { name: "followup_task", arguments: {}, _meta: { threadId: "A" } },
      }),
    })).json();
    assert.deepEqual(calls, ["followup_task"]);
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "timeout");
    assert.match(reply.result.structuredContent.error.message, /may still complete on the app-server/);
    assert.match(reply.result.structuredContent.error.message, /check its result before retrying/);
  } finally {
    await server.stop();
  }
});

test("request_user_input opts out of the total tool timeout and waits for the answer", async () => {
  let release;
  const answered = new Promise((resolve) => { release = resolve; });
  const server = createBrowserMcpServer({
    tools: [{ name: "request_user_input", inputSchema: { type: "object" } }],
    callTool: async () => {
      const answers = await answered;
      return { mcpResult: { isError: false, content: [{ type: "text", text: JSON.stringify(answers) }], structuredContent: answers } };
    },
    toolCallTimeoutMs: 40,
  });
  const endpoint = await server.start();
  try {
    const pending = fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "tools/call",
        params: { name: "request_user_input", arguments: {}, _meta: { threadId: "A" } },
      }),
    }).then((res) => res.json());
    await new Promise((resolve) => setTimeout(resolve, 120));
    release({ answers: { q: { answers: ["yes"] } } });
    const reply = await pending;
    assert.equal(reply.result.isError, false);
    assert.deepEqual(reply.result.structuredContent, { answers: { q: { answers: ["yes"] } } });
  } finally {
    await server.stop();
  }
});

test("a tools/call slower than the slow threshold logs a WARN with tool, thread and elapsed time", async () => {
  const warnings = [];
  let clock = 1_000;
  const server = createBrowserMcpServer({
    tools: [{ name: "manage_project_tasks", inputSchema: { type: "object" } }],
    callTool: async () => {
      clock += 12_000;
      return { mcpResult: { isError: false, content: [], structuredContent: { ok: true } } };
    },
    now: () => clock,
    toolCallSlowWarnMs: 10_000,
    warn: (...args) => warnings.push(args.join(" ")),
  });
  const endpoint = await server.start();
  try {
    const reply = await (await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "tools/call",
        params: { name: "manage_project_tasks", arguments: { action: "list" }, _meta: { threadId: "thread-A" } },
      }),
    })).json();
    assert.equal(reply.result.isError, false);
    assert.equal(warnings.length, 1);
    assert.match(warnings[0], /slow tools\/call tool=manage_project_tasks threadId=thread-A elapsedMs=12000/);
  } finally {
    await server.stop();
  }
});

test("a fast tools/call does not log a slow WARN", async () => {
  const warnings = [];
  const server = createBrowserMcpServer({
    tools: [{ name: "schedule_list", inputSchema: { type: "object" } }],
    callTool: async () => ({ mcpResult: { isError: false, content: [], structuredContent: {} } }),
    toolCallSlowWarnMs: 10_000,
    warn: (...args) => warnings.push(args.join(" ")),
  });
  const endpoint = await server.start();
  try {
    await (await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "tools/call",
        params: { name: "schedule_list", arguments: {}, _meta: { threadId: "thread-A" } },
      }),
    })).json();
    assert.deepEqual(warnings, []);
  } finally {
    await server.stop();
  }
});

test("the total tool-call timeout leaves the shorter browser operation timeout in place", async () => {
  const server = createBrowserMcpServer({
    tools: [{ name: "browser", inputSchema: { type: "object" } }],
    callTool: async (_name, _args, { signal }) => new Promise((_, reject) => {
      signal.addEventListener("abort", () => reject(Object.assign(new Error("cancelled"), { code: "cancelled" })), { once: true });
    }),
    timeoutMs: 30,
    toolCallTimeoutMs: 5_000,
  });
  const endpoint = await server.start();
  try {
    const started = Date.now();
    const reply = await (await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
      body: JSON.stringify({
        jsonrpc: "2.0", id: 1, method: "tools/call",
        params: { name: "browser", arguments: { action: "snapshot" }, _meta: { threadId: "A" } },
      }),
    })).json();
    assert.ok(Date.now() - started < 1_000, "browser timeout must still win");
    assert.equal(reply.result.structuredContent.error.code, "timeout");
    assert.match(reply.result.structuredContent.error.message, /Browser operation timed out/);
  } finally {
    await server.stop();
  }
});

test("main.cjs bounds the client-owned agent RPCs with a timeout and never auto-retries them", () => {
  const source = readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  assert.match(source, /agentRpcTimeoutOptions\("thread\/list"\)/);
  assert.match(source, /agentRpcTimeoutOptions\("thread\/start"\)/);
  assert.match(source, /agentRpcTimeoutOptions\(request\.method\)/);
  assert.match(source, /agentRpcTimeoutOptions\("thread\/archive"\)/);
  const timeouts = require("./agentRpcTimeouts.cjs");
  assert.ok(timeouts.AGENT_RPC_TIMEOUT_MS >= 30_000 && timeouts.AGENT_RPC_TIMEOUT_MS <= 60_000);
  assert.match(timeouts.agentRpcTimeoutMessage("thread/input"), /may still be processed/);
  assert.match(timeouts.agentRpcTimeoutMessage("thread/input"), /Check the result before retrying/);
});

test("main adapter bounds thread/input, thread/archive, thread/start and thread/list RPCs", async () => {
  const source = readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("const browserMcpAdapter = {");
  const end = source.indexOf("const browserMcpServer =", start);
  const { agentRpcTimeoutOptions } = require("./agentRpcTimeouts.cjs");
  const requests = [];
  const listCalls = [];
  const appServerClient = {
    async request(method, params, options) {
      requests.push({ method, params, options });
      return { thread: { id: "child-1", cwd: "/tmp" } };
    },
  };
  const adapter = vm.runInNewContext(`${source.slice(start, end)} browserMcpTools`, {
    fatalPayloadExitRequested: false,
    createBrowserMcpTools: (value) => value,
    browserPanelsByWindowId: new Map(),
    windows: [],
    rendererThreadContextByWindowId: new Map(),
    browserPanelForWindow: () => ({ window: null, tabs: [], activeTabId: null }),
    createBrowserPanelTab: async () => ({}),
    navigateBrowserMcpTab: async () => {},
    getProjectTaskStore: () => null,
    threadCwdById: new Map(),
    threadAgentPathById: new Map(),
    broadcastProjectTasksChanged: () => {},
    userInputBroker: { request: async () => ({}) },
    appServerClient,
    agentRpcTimeoutOptions,
    listAllThreads: async (_client, _normalize, options) => {
      listCalls.push(options);
      return [{ id: "t1" }];
    },
    normalizeThread: (thread) => thread,
    rememberThreadIdentities: () => {},
    rememberThreadCwd: () => {},
    rememberThreadRuntime: () => {},
    rememberThreadIdentity: () => {},
    pendingAgentSpawnThreadIds: new Set(),
    buildThreadInputRequest: ({ threadId, input }) => ({ method: "thread/input", params: { threadId, input: [input] } }),
    buildCreateThreadStartParams: () => ({ threadMode: "project" }),
    buildChatCompatCwd: () => "/tmp/chat",
    normalizePathValue: (value) => value,
    app: { getPath: () => "/tmp/userData" },
    getInterAgentStore: () => null,
    getScheduleStore: () => null,
    broadcast: () => {},
    threadAgentPath: () => null,
    threadRuntimeById: new Map(),
    threadTransport: { isAcpThread: () => false },
    acpProviderCatalog: { has: () => false, get: () => null },
    acpThreadService: null,
  });
  await adapter.sendAgentInput("thread-1", { type: "text", text: "hi" });
  await adapter.archiveAgentThread("thread-1");
  await adapter.startAgentThread({ cwd: "/repo" });
  await adapter.listThreadsForAgents();
  assert.deepEqual(requests.map((entry) => entry.method), ["thread/input", "thread/archive", "thread/start"]);
  for (const entry of requests) {
    assert.equal(entry.options.timeoutMs, agentRpcTimeoutOptions(entry.method).timeoutMs);
    assert.match(entry.options.timeoutMessage, /may still be processed/);
    assert.match(entry.options.timeoutMessage, /Check the result before retrying/);
  }
  assert.equal(listCalls.length, 1);
  assert.equal(listCalls[0].requestOptions.timeoutMs, agentRpcTimeoutOptions("thread/list").timeoutMs);
  assert.match(listCalls[0].requestOptions.timeoutMessage, /thread\/list timed out/);
});
