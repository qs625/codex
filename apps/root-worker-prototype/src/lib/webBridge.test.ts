import test from "node:test";
import assert from "node:assert/strict";

import { createWebBridge } from "./webBridge";

const BROWSER_WEBSOCKET_TYPE_ERROR =
  "Failed to construct 'WebSocket': Please use the 'new' operator, this DOM object constructor cannot be called as a function.";

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function installFakeWindowLocation(location: { pathname: string; search?: string }) {
  const assigned: string[] = [];
  const fakeWindow = {
    location: {
      pathname: location.pathname,
      search: location.search ?? "",
      assign(url: string) {
        assigned.push(url);
      },
    },
  };
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: fakeWindow,
  });
  return {
    assigned,
    restore() {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    },
  };
}

type Call = { url: string; init?: RequestInit };

class FakeSocket {
  readyState = 0;
  sent: string[] = [];
  onopen: undefined | ((event: any) => void);
  onmessage: undefined | ((event: any) => void);

  constructor(public url: string) {}

  send(data: string) {
    this.sent.push(data);
  }

  close() {
    this.readyState = 3;
  }

  addEventListener(type: string, listener: (event: any) => void) {
    if (type === "open") this.onopen = listener;
    if (type === "message") this.onmessage = listener;
  }
}

/// Browser-like `WebSocket` constructor: it must be invoked with `new`; calling
/// it as a plain function throws the same `TypeError` the DOM constructor does.
function browserLikeWebSocket(sockets: FakeSocket[]) {
  const Ctor = function (url: string) {
    if (!new.target) throw new TypeError(BROWSER_WEBSOCKET_TYPE_ERROR);
    const socket = new FakeSocket(url);
    sockets.push(socket);
    return socket;
  };
  return Ctor as unknown as new (url: string) => FakeSocket;
}

function setup(handler: (call: Call) => Promise<Response> | Response) {
  const calls: Call[] = [];
  const { bridge } = createWebBridge({
    controlBase: "/morpheus/",
    loginUrl: "/morpheus/login",
    fetchImpl: async (url, init) => {
      const call = { url, init };
      calls.push(call);
      return handler(call);
    },
    webSocketFactory: browserLikeWebSocket([]),
  });
  return { bridge: bridge as any, calls };
}

test("listCloudAgentInstances calls the control-plane instances route with the same-origin cookie", async () => {
  const { bridge, calls } = setup(() => jsonResponse({ ok: true, instances: [{ thread_id: "t1" }] }));
  const result = await bridge.listCloudAgentInstances();
  assert.equal(result.ok, true);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, "/morpheus/api/instances");
  assert.equal(calls[0].init?.credentials, "same-origin");
  assert.equal(calls[0].init?.method, "GET");
});

test("listCloudAgentServers calls the control-plane servers route with the same-origin cookie", async () => {
  const { bridge, calls } = setup(() =>
    jsonResponse({ ok: true, servers: [{ serverId: "default", status: "online" }] }),
  );
  const result = await bridge.listCloudAgentServers();
  assert.equal(result.ok, true);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, "/morpheus/api/servers");
  assert.equal(calls[0].init?.credentials, "same-origin");
  assert.equal(calls[0].init?.method, "GET");
});

test("a 401 maps to login_required instead of a generic failure", async () => {
  const { bridge } = setup(() => jsonResponse({ ok: false, code: "unauthorized" }, 401));
  const result = await bridge.listCloudAgentInstances();
  assert.equal(result.ok, false);
  assert.equal(result.code, "login_required");
  assert.equal(result.status, 401);
});

test("spawnCloudAgentInstance posts the camelCase body and projects threadId/status", async () => {
  const { bridge, calls } = setup(() => jsonResponse({ ok: true, threadId: "spawn-1", status: "pending" }, 202));
  const result = await bridge.spawnCloudAgentInstance({
    name: " agent ",
    description: " desc ",
    botSetupId: "bot-1",
    builtinModel: "model-a",
    reasoningEffort: "high",
    contextWindow: 128000,
  });
  assert.deepEqual(result, { ok: true, structured: { threadId: "spawn-1", status: "pending" } });
  assert.equal(calls[0].url, "/morpheus/api/instances");
  assert.equal(calls[0].init?.method, "POST");
  assert.deepEqual(JSON.parse(String(calls[0].init?.body)), {
    name: "agent",
    description: "desc",
    botSetupId: "bot-1",
    newBot: true,
    builtinModel: "model-a",
    reasoningEffort: "high",
    contextWindow: 128000,
  });
});

test("spawnCloudAgentInstance reports a missing threadId as invalid_response", async () => {
  const { bridge } = setup(() => jsonResponse({ ok: true }));
  const result = await bridge.spawnCloudAgentInstance({ name: "a", description: "" });
  assert.equal(result.ok, false);
  assert.equal(result.code, "invalid_response");
});

test("delete and resume encode the thread id and keep the control-plane status", async () => {
  const { bridge, calls } = setup((call) => {
    if (call.init?.method === "DELETE") return jsonResponse({ ok: true, threadId: "t/1" });
    return jsonResponse({ ok: true, threadId: "t/1", status: "pending" });
  });
  const deleted = await bridge.deleteCloudAgentInstance("t/1");
  assert.deepEqual(deleted, { ok: true, structured: { ok: true, threadId: "t/1" } });
  assert.equal(calls[0].url, "/morpheus/api/instances/t%2F1");

  const resumed = await bridge.resumeCloudAgentInstance("t/1");
  assert.deepEqual(resumed, { ok: true, structured: { ok: true, threadId: "t/1", status: "pending" } });
  assert.equal(calls[1].url, "/morpheus/api/instances/t%2F1/resume");
  assert.equal(calls[1].init?.method, "POST");
});

test("bot setup start validates the returned setupId and url", async () => {
  const { bridge, calls } = setup(() => jsonResponse({ ok: true, setupId: "s1", url: "https://open.feishu.cn/x" }));
  const started = await bridge.startCloudAgentBotSetup("bot name");
  assert.deepEqual(started, {
    ok: true,
    structured: { setupId: "s1", url: "https://open.feishu.cn/x" },
  });
  assert.equal(calls[0].url, "/morpheus/api/bots/new");
  assert.deepEqual(JSON.parse(String(calls[0].init?.body)), { name: "bot name" });

  const { bridge: badBridge } = setup(() => jsonResponse({ ok: true }));
  const bad = await badBridge.startCloudAgentBotSetup("x");
  assert.equal(bad.ok, false);
  assert.equal(bad.code, "invalid_response");
});

test("cloudStatus derives login state from api/me and lists local WS connections", async () => {
  const { bridge, calls } = setup(() => jsonResponse({ ok: true, username: "qushuo.625" }));
  const status = await bridge.cloudStatus();
  assert.deepEqual(status, {
    loggedIn: true,
    username: "qushuo.625",
    threadIds: [],
    connections: [],
  });
  assert.equal(calls[0].url, "/morpheus/api/me");

  const { bridge: signedOut } = setup(() => jsonResponse({ ok: false }, 401));
  const out = await signedOut.cloudStatus();
  assert.equal(out.loggedIn, false);
});

test("local-only capabilities degrade to empty or typed-unavailable results", async () => {
  const { bridge } = setup(() => jsonResponse({}));
  assert.deepEqual(await bridge.bootstrap(), {
    workspace: "",
    threads: [],
    materializedSelfThreadId: null,
    selfProjectThreadId: null,
    appServer: { connected: true, pid: null },
  });
  assert.deepEqual(await bridge.listThreadProviders(), { data: [] });
  assert.deepEqual(await bridge.listSkills(), { skills: [], errors: [] });
  assert.equal((await bridge.readLocalFile("/x")).code, "unavailable_in_web");
  assert.equal((await bridge.readLocalImage("/x")).code, "unavailable_in_web");
  assert.equal((await bridge.readMarkdownImage({ target: "/x", cwd: "/" })).ok, false);
  assert.equal((await bridge.writeWorkspaceConfig({})).ok, false);
  assert.equal((await bridge.readGitSnapshot("/x")).available, false);
  assert.equal((await bridge.lspStatus("/x")).enabled, false);
  assert.deepEqual(await bridge.selectLocalFile(), { path: null });
});

test("readThread normalizes the cloud thread payload and sendMessage builds thread/input", async () => {
  const sockets: FakeSocket[] = [];
  const { bridge } = createWebBridge({
    controlBase: "/",
    fetchImpl: async () => jsonResponse({ ok: true }),
    webSocketFactory: browserLikeWebSocket(sockets),
  });

  const connecting = (bridge as any).connectCloudThread("thread-1");
  const fakeSocket = sockets[0];
  assert.equal(fakeSocket.url, "/api/instances/thread-1/ws");
  fakeSocket.readyState = 1;
  fakeSocket.onopen?.({});
  const initialize = JSON.parse(fakeSocket.sent[0]);
  fakeSocket.onmessage?.({ data: JSON.stringify({ id: initialize.id, result: {} }) });
  await connecting;
  assert.equal(JSON.parse(fakeSocket.sent[1]).method, "initialized");

  const readPromise = (bridge as any).readThread("thread-1", true);
  const readSent = JSON.parse(fakeSocket.sent[fakeSocket.sent.length - 1]);
  assert.equal(readSent.method, "thread/read");
  fakeSocket.onmessage?.({ data: JSON.stringify({ id: readSent.id, result: { thread: { id: "thread-1", turns: [] } } }) });
  const read = await readPromise;
  assert.equal(read.thread.id, "thread-1");
  assert.deepEqual(read.thread.turns, []);

  const sendPromise = (bridge as any).sendMessage({ threadId: "thread-1", text: "hi" });
  const sendSent = JSON.parse(fakeSocket.sent[fakeSocket.sent.length - 1]);
  assert.equal(sendSent.method, "thread/input");
  assert.deepEqual(sendSent.params.input, [{ type: "text", text: "hi", text_elements: [] }]);
  fakeSocket.onmessage?.({ data: JSON.stringify({ id: sendSent.id, result: { turn: null } }) });
  await sendPromise;
});

test("loginUrl carries ?next=<pathname+search> when the web client is open at /app", async () => {
  const fakeWindow = installFakeWindowLocation({
    pathname: "/morpheus/app/threads/1",
    search: "?x=1",
  });
  try {
    const { bridge, loginUrl } = createWebBridge({
      controlBase: "/morpheus/",
      fetchImpl: async () => jsonResponse({ ok: true }),
      webSocketFactory: browserLikeWebSocket([]),
    });
    assert.equal(
      loginUrl,
      "/morpheus/login?next=%2Fmorpheus%2Fapp%2Fthreads%2F1%3Fx%3D1",
    );
    const outcome = await bridge.cloudLogin();
    assert.equal(outcome.ok, true);
    assert.deepEqual(fakeWindow.assigned, [loginUrl]);
  } finally {
    fakeWindow.restore();
  }
});

test("loginUrl stays bare off the web client route or when next would be unsafe", async () => {
  const fakeWindow = installFakeWindowLocation({ pathname: "/morpheus/", search: "" });
  try {
    const { loginUrl } = createWebBridge({
      controlBase: "/morpheus/",
      fetchImpl: async () => jsonResponse({ ok: true }),
      webSocketFactory: browserLikeWebSocket([]),
    });
    assert.equal(loginUrl, "/morpheus/login");
  } finally {
    fakeWindow.restore();
  }

  const unsafeWindow = installFakeWindowLocation({
    pathname: "/morpheus/app/",
    search: "?q=a b",
  });
  try {
    const { loginUrl } = createWebBridge({
      controlBase: "/morpheus/",
      fetchImpl: async () => jsonResponse({ ok: true }),
      webSocketFactory: browserLikeWebSocket([]),
    });
    assert.equal(loginUrl, "/morpheus/login");
  } finally {
    unsafeWindow.restore();
  }
});

test("readWorkspaceConfig sends config/workspace/read over the cloud thread socket", async () => {
  const sockets: FakeSocket[] = [];
  const { bridge } = createWebBridge({
    controlBase: "/",
    fetchImpl: async () => jsonResponse({ ok: true }),
    webSocketFactory: browserLikeWebSocket(sockets),
  });
  const connecting = (bridge as any).connectCloudThread("thread-1");
  const socket = sockets[0];
  socket.readyState = 1;
  socket.onopen?.({});
  const initialize = JSON.parse(socket.sent[0]);
  socket.onmessage?.({ data: JSON.stringify({ id: initialize.id, result: {} }) });
  await connecting;

  const payload = { threadId: "thread-1", scope: "user" };
  const reading = (bridge as any).readWorkspaceConfig(payload);
  const sent = JSON.parse(socket.sent[socket.sent.length - 1]);
  assert.equal(sent.method, "config/workspace/read");
  assert.deepEqual(sent.params, payload);
  const snapshot = {
    context: { threadId: "thread-1", cwd: "/work", filesystem: "local", unavailableReason: null },
    target: { path: "/work/.codex/config.toml", version: "v1", exists: true },
    values: { model_provider: "openai" },
    effectiveValues: { model_provider: "openai" },
    inheritedValues: {},
    origins: {},
    providers: [],
    modelOptions: [],
    compactPreview: null,
    compactError: null,
    instructions: { sources: [], roots: [], unavailableReason: null, omissions: [] },
    skills: { sources: [], roots: [], unavailableReason: null, omissions: [] },
  };
  socket.onmessage?.({ data: JSON.stringify({ id: sent.id, result: snapshot }) });
  assert.deepEqual(await reading, snapshot);
});

test("writeWorkspaceConfig maps config write error codes and unsupported sandboxes", async () => {
  const sockets: FakeSocket[] = [];
  const { bridge } = createWebBridge({
    controlBase: "/",
    fetchImpl: async () => jsonResponse({ ok: true }),
    webSocketFactory: browserLikeWebSocket(sockets),
  });
  const connecting = (bridge as any).connectCloudThread("thread-1");
  const socket = sockets[0];
  socket.readyState = 1;
  socket.onopen?.({});
  const initialize = JSON.parse(socket.sent[0]);
  socket.onmessage?.({ data: JSON.stringify({ id: initialize.id, result: {} }) });
  await connecting;

  const params = { scope: "user", context: { threadId: "thread-1" }, target: {}, fields: {}, providers: [], models: [], catalogModels: [] };
  const writing = (bridge as any).writeWorkspaceConfig(params);
  const sent = JSON.parse(socket.sent[socket.sent.length - 1]);
  assert.equal(sent.method, "config/workspace/write");
  assert.deepEqual(sent.params, params);
  socket.onmessage?.({ data: JSON.stringify({ id: sent.id, result: { filePath: "/work/.codex/config.toml" } }) });
  assert.deepEqual(await writing, { ok: true, response: { filePath: "/work/.codex/config.toml" } });

  const conflict = (bridge as any).writeWorkspaceConfig(params);
  const conflictSent = JSON.parse(socket.sent[socket.sent.length - 1]);
  socket.onmessage?.({
    data: JSON.stringify({
      id: conflictSent.id,
      error: {
        code: -32602,
        message: "Configuration or its thread context changed.",
        data: { config_write_error_code: "configVersionConflict" },
      },
    }),
  });
  const conflictResult = await conflict;
  assert.equal(conflictResult.ok, false);
  assert.equal(conflictResult.error.code, "configVersionConflict");
  assert.match(conflictResult.error.message, /changed/);

  const unsupported = (bridge as any).readWorkspaceConfig({ threadId: "thread-1", scope: "user" });
  const unsupportedSent = JSON.parse(socket.sent[socket.sent.length - 1]);
  socket.onmessage?.({ data: JSON.stringify({ id: unsupportedSent.id, error: { code: -32601, message: "Method not found" } }) });
  await assert.rejects(unsupported, /does not support workspace configuration/);
});

test("workspace config without a selected cloud thread fails loudly instead of reading local config", async () => {
  const { bridge } = setup(() => jsonResponse({}));
  await assert.rejects(bridge.readWorkspaceConfig({ scope: "user" }), /Select a cloud agent/);
  const result = await bridge.writeWorkspaceConfig({ scope: "user" });
  assert.equal(result.ok, false);
});

test("readWorkspaceResource discovers then reads the bounded base64 file over the socket", async () => {
  const sockets: FakeSocket[] = [];
  const { bridge } = createWebBridge({
    controlBase: "/",
    fetchImpl: async () => jsonResponse({ ok: true }),
    webSocketFactory: browserLikeWebSocket(sockets),
  });
  const connecting = (bridge as any).connectCloudThread("thread-1");
  const socket = sockets[0];
  socket.readyState = 1;
  socket.onopen?.({});
  const initialize = JSON.parse(socket.sent[0]);
  socket.onmessage?.({ data: JSON.stringify({ id: initialize.id, result: {} }) });
  await connecting;

  const context = { threadId: "thread-1", cwd: "/work", cwdIdentity: "1:2", filesystem: "local", unavailableReason: null };
  const snapshot = {
    context,
    skills: { sources: [{ path: "/work/skills/one/SKILL.md" }], unavailableReason: null },
    instructions: { sources: [], unavailableReason: null },
  };
  const previewing = (bridge as any).readWorkspaceResource({
    request: { threadId: "thread-1", scope: "thread" },
    context,
    section: "skills",
    path: "/work/skills/one/SKILL.md",
  });
  const first = JSON.parse(socket.sent[socket.sent.length - 1]);
  assert.equal(first.method, "config/workspace/read");
  socket.onmessage?.({ data: JSON.stringify({ id: first.id, result: snapshot }) });
  await new Promise((resolve) => setTimeout(resolve, 0));

  const readSent = JSON.parse(socket.sent[socket.sent.length - 1]);
  assert.equal(readSent.method, "fs/readFile");
  assert.deepEqual(readSent.params, { path: "/work/skills/one/SKILL.md" });
  const base64 = Buffer.from("# Skill").toString("base64");
  socket.onmessage?.({ data: JSON.stringify({ id: readSent.id, result: { dataBase64: base64 } }) });
  await new Promise((resolve) => setTimeout(resolve, 0));

  const after = JSON.parse(socket.sent[socket.sent.length - 1]);
  assert.equal(after.method, "config/workspace/read");
  socket.onmessage?.({ data: JSON.stringify({ id: after.id, result: snapshot }) });
  const result = await previewing;
  assert.deepEqual(result, { path: "/work/skills/one/SKILL.md", content: "# Skill" });
});

test("web snapshot/create route cloud threads to /api/instances/{id}/project-tasks", async () => {
  const wireTask = {
    id: "t1",
    title: "Ship",
    description: "details",
    status: "todo",
    needsDecision: false,
    decisionPrompt: null,
    creatorThreadId: "thread/1",
    creatorAgentPath: "/qs_bot",
    createdAt: 10,
    updatedAt: 20,
    progress: [{ seq: 1, text: "started", author: "agent", at: 15 }],
  };
  const { bridge, calls } = setup((call) => {
    if (call.init?.method === "POST") {
      return jsonResponse({ ok: true, version: 2, task: wireTask }, 201);
    }
    return jsonResponse({
      ok: true,
      version: 1,
      projectPath: "/qs_bot",
      tasks: [wireTask],
    });
  });

  const snapshot = await bridge.snapshot({ cwd: "/qs_bot", threadId: "thread/1" });
  assert.deepEqual(snapshot, {
    ok: true,
    version: 1,
    projectPath: "/qs_bot",
    tasks: [wireTask],
  });
  const direct = await bridge.projectTasksSnapshot("thread/1");
  assert.equal(direct.ok, true);
  assert.equal(direct.structured.projectPath, "/qs_bot");
  assert.equal(calls[0].url, "/morpheus/api/instances/thread%2F1/project-tasks");
  assert.equal(calls[0].init?.method, "GET");
  assert.equal(calls[0].init?.credentials, "same-origin");

  const created = await bridge.create({
    cwd: "/qs_bot",
    threadId: "thread/1",
    title: "Ship",
    description: "details",
    idempotencyKey: "k1",
  });
  assert.deepEqual(created, { ok: true, version: 2, task: wireTask });
  assert.equal(calls[2].url, "/morpheus/api/instances/thread%2F1/project-tasks");
  assert.equal(calls[2].init?.method, "POST");
  assert.deepEqual(JSON.parse(String(calls[2].init?.body)), {
    title: "Ship",
    description: "details",
    idempotencyKey: "k1",
  });

  const directCreate = await bridge.projectTasksCreate("thread/1", {
    title: "Ship",
    description: "details",
    idempotencyKey: "k2",
  });
  assert.equal(directCreate.ok, true);
  assert.equal(calls[3].url, "/morpheus/api/instances/thread%2F1/project-tasks");
});

test("web snapshot without a thread id keeps the empty local board shape", async () => {
  const { bridge, calls } = setup(() => jsonResponse({ ok: true }));
  const snapshot = await bridge.snapshot({ cwd: "/p" });
  assert.deepEqual(snapshot, { ok: true, version: 0, projectPath: "/p", tasks: [] });
  assert.equal(calls.length, 0);

  const created = await bridge.create({ cwd: "/p", title: "t", description: "", idempotencyKey: "k" });
  assert.equal(created.ok, false);
  assert.equal(created.code, "unavailable_in_web");
});

test("web cloud project tasks map HTTP failures to typed errors", async () => {
  const { bridge } = setup(() =>
    jsonResponse({ ok: false, code: "project_unavailable", message: "no project board" }, 404),
  );
  const snapshot = await bridge.snapshot({ cwd: "/qs_bot", threadId: "thread-1" });
  assert.deepEqual(snapshot, {
    ok: false,
    error: { code: "project_unavailable", message: "no project board" },
  });
});

// ---------------------------------------------------------------- terminal
// The web terminal reuses the shared terminal state machine over the cloud
// thread WebSocket: no local app-server, no silent fallback.

async function connectedBridge() {
  const sockets: FakeSocket[] = [];
  const { bridge } = createWebBridge({
    controlBase: "/",
    fetchImpl: async () => jsonResponse({ ok: true }),
    webSocketFactory: browserLikeWebSocket(sockets),
  });
  const connecting = (bridge as any).connectCloudThread("thread-1");
  const socket = sockets[0];
  socket.readyState = 1;
  socket.onopen?.({});
  const initialize = JSON.parse(socket.sent[0]);
  socket.onmessage?.({ data: JSON.stringify({ id: initialize.id, result: {} }) });
  await connecting;
  // Opening the connection refreshes that thread's terminal sessions (mirrors
  // Electron main's handleRemoteTerminalConnectionChange); answer it so later
  // terminal calls are not queued behind an unanswered refresh.
  await new Promise((resolve) => setTimeout(resolve, 0));
  for (const raw of socket.sent) {
    const message = JSON.parse(raw);
    if (message.method === "terminal/session/list" && message.id != null) {
      socket.onmessage?.({ data: JSON.stringify({ id: message.id, result: { data: [] } }) });
    }
  }
  await new Promise((resolve) => setTimeout(resolve, 0));
  return { bridge: bridge as any, socket };
}

function lastSent(socket: FakeSocket) {
  return JSON.parse(socket.sent[socket.sent.length - 1]);
}

test("web terminal methods speak the app-server terminal RPCs over the cloud socket", async () => {
  const { bridge, socket } = await connectedBridge();

  const listing = bridge.getTerminalState("thread-1");
  await new Promise((resolve) => setTimeout(resolve, 0));
  const listSent = lastSent(socket);
  assert.equal(listSent.method, "terminal/session/list");
  assert.deepEqual(listSent.params, { threadId: "thread-1", userResumeTokens: [] });
  socket.onmessage?.({
    data: JSON.stringify({ id: listSent.id, result: { data: [] } }),
  });
  const empty = await listing;
  assert.deepEqual(empty.tabs, []);
  assert.equal(empty.error, null);

  const created = await bridge.createTerminal({
    threadId: "thread-1",
    cwd: "/qs_bot",
    size: { rows: 30, cols: 100 },
  });
  assert.equal(created.tabs.length, 1);
  const tab = created.tabs[0];
  assert.equal(tab.status, "starting");
  const execSent = lastSent(socket);
  assert.equal(execSent.method, "command/exec");
  assert.deepEqual(execSent.params.command, ["/bin/bash"]);
  assert.equal(execSent.params.processId, tab.processId);
  assert.equal(execSent.params.tty, true);
  assert.equal(execSent.params.disableTimeout, true);
  assert.equal(execSent.params.disableOutputCap, true);
  assert.equal(execSent.params.cwd, "/qs_bot");
  assert.deepEqual(execSent.params.size, { rows: 30, cols: 100 });

  // command/exec/started carries no threadId in params; the connection
  // envelope attributes it to the thread.
  socket.onmessage?.({
    data: JSON.stringify({
      method: "command/exec/started",
      params: { processId: tab.processId, generation: "gen-2", resumeToken: "tok" },
    }),
  });

  const writePromise = bridge.writeTerminal({
    tabId: tab.id,
    deltaBase64: Buffer.from("ls\n").toString("base64"),
    threadId: "thread-1",
  });
  const writeSent = lastSent(socket);
  assert.equal(writeSent.method, "terminal/session/write");
  assert.equal(writeSent.params.sessionId, tab.sessionId);
  assert.equal(writeSent.params.generation, "gen-2");
  assert.equal(writeSent.params.origin, "user");
  assert.equal(writeSent.params.resumeToken, "tok");
  assert.equal(writeSent.params.deltaBase64, Buffer.from("ls\n").toString("base64"));
  socket.onmessage?.({ data: JSON.stringify({ id: writeSent.id, result: {} }) });
  assert.deepEqual(await writePromise, { ok: true });

  const resizePromise = bridge.resizeTerminal({
    tabId: tab.id,
    size: { rows: 40, cols: 120 },
    threadId: "thread-1",
  });
  const resizeSent = lastSent(socket);
  assert.equal(resizeSent.method, "terminal/session/resize");
  assert.deepEqual(resizeSent.params.size, { rows: 40, cols: 120 });
  socket.onmessage?.({ data: JSON.stringify({ id: resizeSent.id, result: {} }) });
  assert.deepEqual(await resizePromise, { ok: true });

  const preferredPromise = bridge.updateTerminalPreferredSize({
    threadId: "thread-1",
    size: { rows: 40, cols: 120 },
  });
  const preferredSent = lastSent(socket);
  assert.equal(preferredSent.method, "terminal/preferredSize/update");
  assert.deepEqual(preferredSent.params, {
    threadId: "thread-1",
    size: { rows: 40, cols: 120 },
  });
  socket.onmessage?.({ data: JSON.stringify({ id: preferredSent.id, result: {} }) });
  assert.deepEqual(await preferredPromise, { ok: true });

  const selected = await bridge.selectTerminalTab(tab.id, "thread-1");
  assert.equal(selected.activeTabId, tab.id);

  const closed = await bridge.closeTerminalTab(tab.id, "thread-1");
  assert.deepEqual(closed.tabs, []);
});

test("web terminal emits snapshot and delta events to subscribeTerminalState", async () => {
  const { bridge, socket } = await connectedBridge();
  const events: any[] = [];
  const unsubscribe = bridge.subscribeTerminalState((event: any) => events.push(event));
  const created = await bridge.createTerminal({ threadId: "thread-1" });
  const tab = created.tabs[0];
  socket.onmessage?.({
    data: JSON.stringify({
      method: "command/exec/started",
      params: { processId: tab.processId, generation: "gen-2", resumeToken: "tok" },
    }),
  });
  socket.onmessage?.({
    data: JSON.stringify({
      method: "command/exec/outputDelta",
      params: {
        processId: tab.processId,
        generation: "gen-2",
        sequence: 1,
        deltaBase64: Buffer.from("hello").toString("base64"),
      },
    }),
  });
  const delta = events.at(-1);
  assert.equal(delta.type, "delta");
  assert.equal(delta.threadId, "thread-1");
  assert.equal(delta.tabId, tab.id);
  assert.equal(delta.tab.lastSequence, 1);
  unsubscribe();
  socket.onmessage?.({
    data: JSON.stringify({
      method: "command/exec/exited",
      params: { processId: tab.processId, generation: "gen-2", exitCode: 0 },
    }),
  });
  assert.equal(events.at(-1).type, "delta");
});

test("web terminal surfaces a connection error instead of falling back locally", async () => {
  const { bridge, socket } = await connectedBridge();
  socket.readyState = 3;
  const state = await bridge.getTerminalState("thread-1");
  assert.match(state.error, /connection is closed|not open/i);
});
