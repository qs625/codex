const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const { createRootAgentPathGate } = require("../rootAgentPathGate.cjs");
const { InterAgentStore } = require("../interAgentStore.cjs");
const { applyAcpThreadRunConfig } = require("./acpRunConfig.cjs");

const mainSource = readFileSync(join(__dirname, "..", "main.cjs"), "utf8");

function handlerSource(channel) {
  const marker = `ipcMain.handle("${channel}"`;
  const start = mainSource.indexOf(marker);
  assert.ok(start >= 0, `main.cjs must register ${channel}`);
  const end = mainSource.indexOf("\n});", start);
  assert.ok(end > start);
  return mainSource.slice(start, end + "\n});".length);
}

function loadHandler(channel, sandbox) {
  let handler = null;
  const ipcMain = {
    handle(name, fn) {
      if (name === channel) handler = fn;
    },
  };
  vm.runInNewContext(handlerSource(channel), { ipcMain, ...sandbox });
  assert.equal(typeof handler, "function", `${channel} must register a handler`);
  return handler;
}

function plain(value) {
  return JSON.parse(JSON.stringify(value));
}

test("codex:listThreadProviders merges native and ACP providers without duplicates", async () => {
  const requested = [];
  const handler = loadHandler("codex:listThreadProviders", {
    defaultWorkspace: "/workspace",
    ensureDefaultWorkspace: async () => {},
    appServerClient: {
      async request(method, params) {
        requested.push({ method, params });
        return { data: [{ id: "native", displayName: "Native" }] };
      },
    },
    acpProviderCatalog: {
      list: () => [
        { id: "native", displayName: "Duplicate" },
        { id: "codex-acp", displayName: "Codex ACP" },
        { id: "claude-agent-acp", displayName: "Claude ACP" },
      ],
    },
  });

  const result = await handler({}, "/project");
  assert.deepEqual(plain(result), {
    data: [
      { id: "native", displayName: "Native" },
      { id: "codex-acp", displayName: "Codex ACP" },
      { id: "claude-agent-acp", displayName: "Claude ACP" },
    ],
  });
  assert.deepEqual(plain(requested), [
    { method: "threadProvider/list", params: { cwd: "/project" } },
  ]);
});

test("codex:listThreadProviders still returns ACP providers when app-server is unavailable", async () => {
  const handler = loadHandler("codex:listThreadProviders", {
    defaultWorkspace: "/workspace",
    ensureDefaultWorkspace: async () => {},
    appServerClient: {
      async request() {
        const error = new Error("app-server is not running");
        error.code = "app_server_not_running";
        throw error;
      },
    },
    acpProviderCatalog: {
      list: () => [
        { id: "codex-acp", displayName: "Codex ACP", available: true },
        { id: "claude-acp", displayName: "Claude ACP", available: false },
      ],
    },
    console: { warn: () => {} },
  });

  const result = await handler({}, "/project");
  assert.deepEqual(plain(result), {
    data: [
      { id: "codex-acp", displayName: "Codex ACP", available: true },
      { id: "claude-acp", displayName: "Claude ACP", available: false },
    ],
  });
});

test("codex:createThread routes ACP providers to the ACP service and keeps native behavior", async () => {
  const acpCalls = [];
  const nativeCalls = [];
  const runtime = new Map();
  const identities = [];
  const store = new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
  const handler = loadHandler("codex:createThread", {
    app: { getPath: () => "/user-data" },
    fs: { mkdir: async () => {} },
    ensureDefaultWorkspace: async () => {},
    buildChatCompatCwd: () => "/chat-cwd",
    resolveInitialThreadName: (payload) => payload?.name ?? null,
    acpProviderCatalog: { has: (id) => id === "codex-acp" },
    acpThreadService: {
      async createThread(payload) {
        acpCalls.push(payload);
        return {
          thread: {
            id: "acp-1",
            name: payload.name,
            cwd: payload.cwd,
            model: "gpt-5",
            modelProvider: "codex-acp",
          },
        };
      },
    },
    rememberThreadRuntime: (id, value) => runtime.set(id, value),
    registerThreadIdentity: (store, thread, options) =>
      identities.push({ store, thread, options }),
    rememberThreadIdentity: (thread) => identities.push({ thread }),
    getInterAgentStore: () => store,
    rootAgentPathGate: createRootAgentPathGate({
      getStore: () => store,
      liveAgentPaths: () => [],
    }),
    applyAcpThreadRunConfig,
    normalizeThread: (thread, value) => ({ ...thread, runtime: value }),
    buildCreateThreadStartParams: (payload) => ({ ...payload }),
    appServerClient: {
      async request(method, params) {
        nativeCalls.push({ method, params });
        return {
          thread: { id: "native-1", cwd: params.cwd },
          model: "native-model",
        };
      },
    },
  });

  const acpResult = await handler({}, {
    threadProvider: "codex-acp",
    threadMode: "project",
    cwd: "/project",
    name: "ACP thread",
  });
  assert.equal(acpCalls.length, 1);
  assert.deepEqual(plain(acpCalls[0]), {
    threadProvider: "codex-acp",
    threadMode: "project",
    cwd: "/project",
    name: "ACP thread",
  });
  assert.equal(nativeCalls.length, 0, "ACP creation must not hit the native app-server");
  assert.equal(acpResult.thread.id, "acp-1");
  // The ACP thread's cwd must reach main's threadCwd map (rememberThreadIdentity
  // calls rememberThreadCwd) or `manage_project_tasks` would have no defaultCwd.
  assert.deepEqual(
    plain(identities.filter((entry) => entry.thread).map((entry) => ({
      id: entry.thread.id,
      cwd: entry.thread.cwd,
    }))),
    [{ id: "acp-1", cwd: "/project" }],
    "ACP create threads are remembered with their cwd",
  );
  assert.deepEqual(plain(runtime.get("acp-1")), {
    model: "gpt-5",
    modelProvider: "codex-acp",
    reasoningEffort: null,
    serviceTier: null,
  });

  const chatResult = await handler({}, {
    threadProvider: "codex-acp",
    threadMode: "chat",
    cwd: "/ignored",
  });
  assert.equal(acpCalls[1].cwd, "/chat-cwd", "chat mode uses the compat cwd");
  assert.equal(chatResult.thread.cwd, "/chat-cwd");

  const nativeResult = await handler({}, {
    threadProvider: "native",
    threadMode: "project",
    cwd: "/native-project",
    name: "Native thread",
  });
  assert.equal(nativeCalls[0].method, "thread/start");
  assert.equal(nativeCalls[1].method, "thread/name/set");
  assert.equal(nativeResult.thread.id, "native-1");
  assert.equal(acpCalls.length, 2, "native providers keep the existing path");
  assert.equal(
    identities.some(
      (entry) => entry.thread?.id === "native-1" && entry.thread?.cwd === "/native-project",
    ),
    true,
    "native create threads are remembered with their cwd too",
  );
  // Both created roots claimed their client-owned path before returning.
  assert.equal(store.getByThreadId("acp-1")?.agentPath, "/project");
  assert.equal(store.getByThreadId("native-1")?.agentPath, "/native_project");
  store.dispose();
});

test("codex:createThread applies model/effort overrides to a new ACP root thread", async () => {
  const store = new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
  const runConfigCalls = [];
  const runtimes = [];
  const handler = loadHandler("codex:createThread", {
    app: { getPath: () => "/user-data" },
    fs: { mkdir: async () => {} },
    ensureDefaultWorkspace: async () => {},
    buildChatCompatCwd: () => "/chat-cwd",
    resolveInitialThreadName: (payload) => payload?.name ?? null,
    acpProviderCatalog: { has: (id) => id === "codex-acp" },
    acpThreadService: {
      async createThread(payload) {
        return {
          thread: {
            id: "acp-override",
            name: payload.name,
            cwd: payload.cwd,
            model: "fake-model-a",
            modelProvider: "codex-acp",
            reasoningEffort: "low",
          },
        };
      },
      async setRunConfig(payload) {
        runConfigCalls.push(payload);
        return {
          runConfig: {
            model: payload.runConfig.model || "fake-model-a",
            modelProvider: payload.runConfig.modelProvider,
            reasoningEffort: payload.runConfig.reasoningEffort,
            serviceTier: payload.runConfig.serviceTier,
          },
        };
      },
    },
    rememberThreadRuntime: (id, value) => runtimes.push({ id, value }),
    registerThreadIdentity: () => {},
    rememberThreadIdentity: () => {},
    getInterAgentStore: () => store,
    rootAgentPathGate: createRootAgentPathGate({
      getStore: () => store,
      liveAgentPaths: () => [],
    }),
    applyAcpThreadRunConfig,
    normalizeThread: (thread, value) => ({ ...thread, runtime: value }),
    buildCreateThreadStartParams: (payload) => ({ ...payload }),
    appServerClient: { async request() { throw new Error("must not hit native app-server"); } },
  });

  const result = await handler({}, {
    threadProvider: "codex-acp",
    threadMode: "project",
    cwd: "/override-project",
    name: "ACP override",
    model: "fake-model-b",
    reasoningEffort: "high",
    serviceTier: "priority",
  });
  assert.equal(runConfigCalls.length, 1);
  assert.equal(runConfigCalls[0].threadId, "acp-override");
  assert.deepEqual(plain(runConfigCalls[0].runConfig), {
    model: "fake-model-b",
    modelProvider: "codex-acp",
    reasoningEffort: "high",
    serviceTier: "priority",
  });
  assert.equal(result.thread.model, "fake-model-b");
  assert.equal(result.thread.reasoningEffort, "high");
  assert.equal(result.thread.serviceTier, "priority");
  assert.deepEqual(plain(runtimes), [{
    id: "acp-override",
    value: {
      model: "fake-model-b",
      modelProvider: "codex-acp",
      reasoningEffort: "high",
      serviceTier: "priority",
    },
  }]);

  // The new-thread form sends empty strings when model selection is disabled
  // for an ACP provider; those must not trigger a runConfig update.
  runConfigCalls.length = 0;
  const plainDraft = await handler({}, {
    threadProvider: "codex-acp",
    threadMode: "project",
    cwd: "/override-project-2",
    name: "ACP plain",
    model: "",
    modelProvider: "",
    reasoningEffort: "",
    serviceTier: "",
  });
  assert.equal(runConfigCalls.length, 0);
  assert.equal(plainDraft.thread.model, "fake-model-a");
  store.dispose();
});

test("codex:createThread rejects a second root for the same cwd and tears down the backend thread", async () => {
  const store = new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
  store.claimRootIdentity({ agentPath: "/source_workspace", threadId: "existing-root" });
  const acpCalls = [];
  const archived = [];
  const deleted = [];
  const nativeCalls = [];
  const gate = createRootAgentPathGate({
    getStore: () => store,
    liveAgentPaths: () => [],
  });
  const handler = loadHandler("codex:createThread", {
    app: { getPath: () => "/user-data" },
    fs: { mkdir: async () => {} },
    ensureDefaultWorkspace: async () => {},
    buildChatCompatCwd: () => "/chat-cwd",
    resolveInitialThreadName: (payload) => payload?.name ?? null,
    acpProviderCatalog: { has: (id) => id === "codex-acp" },
    acpThreadService: {
      async createThread(payload) {
        acpCalls.push(payload);
        return {
          thread: {
            id: "acp-new",
            name: payload.name,
            cwd: payload.cwd,
            model: "gpt-5",
            modelProvider: "codex-acp",
          },
        };
      },
      async archiveThread(threadId) {
        archived.push(threadId);
      },
    },
    rememberThreadRuntime: () => {},
    registerThreadIdentity: () => {},
    rememberThreadIdentity: () => {},
    getInterAgentStore: () => store,
    rootAgentPathGate: gate,
    applyAcpThreadRunConfig,
    normalizeThread: (thread) => thread,
    buildCreateThreadStartParams: (payload) => ({ ...payload }),
    appServerClient: {
      async request(method, params) {
        nativeCalls.push({ method, params });
        return { thread: { id: "native-new", cwd: params.cwd }, model: "native-model" };
      },
    },
  });

  // Pre-check rejects the ACP create before any backend session exists.
  await assert.rejects(
    handler({}, {
      threadProvider: "codex-acp",
      threadMode: "project",
      cwd: "/Users/x/source_workspace",
      name: "Claude ACP",
    }),
    (error) => {
      assert.equal(error.code, "agent_path_conflict");
      assert.equal(error.agentPath, "/source_workspace");
      return true;
    },
  );
  assert.deepEqual(acpCalls, [], "conflict must not create an ACP session");
  assert.deepEqual(archived, []);

  // Same for the native path: no thread/start is issued.
  await assert.rejects(
    handler({}, {
      threadProvider: "native",
      threadMode: "project",
      cwd: "/Users/x/source_workspace",
      name: "Codex thread",
    }),
    (error) => error.code === "agent_path_conflict",
  );
  assert.deepEqual(nativeCalls, [], "conflict must not start a native thread");
  assert.equal(store.getByPath("/source_workspace").threadId, "existing-root");

  // A different cwd still creates normally and claims its own path.
  const created = await handler({}, {
    threadProvider: "native",
    threadMode: "project",
    cwd: "/Users/x/other_project",
    name: "Other",
  });
  assert.equal(created.thread.id, "native-new");
  assert.equal(store.getByThreadId("native-new").agentPath, "/other_project");
  store.dispose();
});

test("codex:createThread rolls back the backend thread when the claim races into a conflict", async () => {
  const store = new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
  const acpArchived = [];
  const nativeRequests = [];
  // Simulate a racing create: the path is free during the pre-check, then the
  // SQLite row is taken before our claim lands.
  const gate = createRootAgentPathGate({
    getStore: () => store,
    liveAgentPaths: () => [],
  });
  let racer = 0;
  const racingGate = {
    ...gate,
    checkConflict: (path, options) => {
      const conflict = gate.checkConflict(path, options);
      if (!conflict && path) {
        racer += 1;
        store.claimRootIdentity({ agentPath: path, threadId: `racing-root-${racer}` });
      }
      return conflict;
    },
  };
  const handler = loadHandler("codex:createThread", {
    app: { getPath: () => "/user-data" },
    fs: { mkdir: async () => {} },
    ensureDefaultWorkspace: async () => {},
    buildChatCompatCwd: () => "/chat-cwd",
    resolveInitialThreadName: (payload) => payload?.name ?? null,
    acpProviderCatalog: { has: (id) => id === "codex-acp" },
    acpThreadService: {
      async createThread(payload) {
        return {
          thread: { id: "acp-race", name: payload.name, cwd: payload.cwd, model: "gpt-5", modelProvider: "codex-acp" },
        };
      },
      async archiveThread(threadId) {
        acpArchived.push(threadId);
      },
    },
    rememberThreadRuntime: () => {},
    registerThreadIdentity: () => {},
    rememberThreadIdentity: () => {},
    getInterAgentStore: () => store,
    rootAgentPathGate: racingGate,
    applyAcpThreadRunConfig,
    normalizeThread: (thread) => thread,
    buildCreateThreadStartParams: (payload) => ({ ...payload }),
    appServerClient: {
      async request(method, params) {
        nativeRequests.push({ method, params });
        if (method === "agent/delete") return {};
        return { thread: { id: "native-race", cwd: params.cwd }, model: "native-model" };
      },
    },
  });

  await assert.rejects(
    handler({}, {
      threadProvider: "codex-acp",
      threadMode: "project",
      cwd: "/Users/x/race_project",
    }),
    (error) => error.code === "agent_path_conflict",
  );
  assert.deepEqual(acpArchived, ["acp-race"], "ACP session must be torn down on a claim conflict");

  await assert.rejects(
    handler({}, {
      threadProvider: "native",
      threadMode: "project",
      cwd: "/Users/x/race_native",
    }),
    (error) => error.code === "agent_path_conflict",
  );
  assert.equal(
    nativeRequests.some(
      (entry) => entry.method === "agent/delete" && entry.params.threadId === "native-race",
    ),
    true,
    "native thread must be deleted on a claim conflict",
  );
  assert.equal(store.getByThreadId("native-race"), null);
  assert.equal(store.getByThreadId("acp-race"), null);
  store.dispose();
});

test("codex:bootstrap merges cached ACP threads with normalization and identity registration", async () => {
  const normalized = [];
  const identities = [];
  const handler = loadHandler("codex:bootstrap", {
    defaultWorkspace: "/workspace",
    getBootstrapRuntimeRecovery: () => ({
      loadMetadata: async () => ({
        threads: [{ id: "native-1" }, { id: "native-2" }],
        materializedSelfThreadId: null,
        selfProjectThreadId: "native-1",
      }),
    }),
    acpThreadService: {
      listCachedThreads: () => [
        { id: "native-1", threadProviderKind: "acp" },
        { id: "acp-1", threadProviderKind: "acp" },
      ],
    },
    normalizeThread: (thread) => {
      normalized.push(thread.id);
      return { ...thread, normalized: true };
    },
    registerThreadIdentity: (store, thread, options) =>
      identities.push({ store, threadId: thread.id, options }),
    rememberThreadIdentity: (thread) => identities.push({ remembered: thread.id }),
    getInterAgentStore: () => "store",
    clientVersion: "1.2.3",
    appServerClient: { status: { connected: true } },
  });

  const result = await handler({});
  assert.deepEqual(normalized, ["acp-1"], "only non-native ACP threads are normalized");
  assert.deepEqual(
    plain(result.threads.map((thread) => thread.id)),
    ["native-1", "native-2", "acp-1"],
  );
  assert.equal(result.threads[2].normalized, true);
  assert.equal(result.clientVersion, "1.2.3");
  assert.deepEqual(plain(identities), [
    { store: "store", threadId: "acp-1", options: { deriveRoot: true } },
    { remembered: "acp-1" },
  ]);
});

test("codex:archiveThread revokes the token once: ACP service owns it, main owns native", async () => {
  for (const [threadId, acpThread, expectedRevoked] of [
    ["acp-1", true, []],
    ["native-1", false, ["native-1"]],
  ]) {
    const requests = [];
    const revoked = [];
    const handler = loadHandler("codex:archiveThread", {
      threadTransport: {
        isAcpThread: (id) => id === "acp-1",
        request: async (id, method, params) => {
          requests.push({ id, method, params });
          return { ok: true };
        },
      },
      threadRuntimeById: new Map(),
      purgeSchedulesForThread: () => {},
      browserMcpServer: { revokeThreadToken: (id) => revoked.push(id) },
      archiveThreadIdentityCleanup: () => {},
      getInterAgentStore: () => "store",
      threadAgentPathById: new Map(),
    });
    await handler({}, threadId);
    assert.equal(requests.length, 1);
    assert.equal(requests[0].method, "thread/archive");
    assert.deepEqual(revoked, expectedRevoked, `threadId=${threadId}`);
    assert.equal(acpThread, threadId.startsWith("acp-"));
  }
});

test("codex:deleteAgent leaves ACP token revoke to the service and keeps native revoke", async () => {
  const revoked = [];
  const handler = loadHandler("codex:deleteAgent", {
    threadTransport: {
      isAcpThread: (id) => id === "acp-1",
      isRemoteThread: () => false,
      request: async () => ({ deletedThreadIds: ["acp-1", "native-child"] }),
    },
    threadRuntimeById: new Map(),
    purgeSchedulesForThread: () => {},
    browserMcpServer: { revokeThreadToken: (id) => revoked.push(id) },
    remoteThreadRegistry: { disconnect: () => {} },
    deleteAgentIdentityCleanup: () => {},
    getInterAgentStore: () => "store",
    threadAgentPathById: new Map(),
  });
  await handler({}, "acp-1");
  // The ACP service revokes its own thread inside agent/delete; main must not
  // duplicate it, but must still revoke every non-ACP deleted thread.
  assert.deepEqual(revoked, ["native-child"]);
});

function loadBrowserMcpAdapter(sandbox) {
  const start = mainSource.indexOf("const browserMcpAdapter = {");
  const end = mainSource.indexOf("const browserMcpServer =", start);
  assert.ok(start >= 0 && end > start, "main.cjs must define browserMcpAdapter");
  return vm.runInNewContext(`${mainSource.slice(start, end)} browserMcpAdapter`, {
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
    threadRuntimeById: new Map(),
    broadcastProjectTasksChanged: () => {},
    userInputBroker: { request: async () => ({}) },
    appServerClient: { request: async () => ({ thread: { id: "child-1" } }) },
    agentRpcTimeoutOptions: () => ({}),
    listAllThreads: async () => [],
    normalizeThread: (thread) => thread,
    rememberThreadIdentities: () => {},
    rememberThreadCwd: () => {},
    rememberThreadRuntime: () => {},
    rememberThreadIdentity: () => {},
    pendingAgentSpawnThreadIds: new Set(),
    buildThreadInputRequest: ({ threadId, input }) => ({ method: "thread/input", params: { threadId, input: [input] } }),
    buildCreateThreadStartParams: (payload) => ({ ...payload }),
    buildChatCompatCwd: () => "/tmp/chat",
    normalizePathValue: (value) => value,
    app: { getPath: () => "/tmp/userData" },
    getInterAgentStore: () => null,
    getScheduleStore: () => null,
    broadcast: () => {},
    threadAgentPath: () => null,
    threadTransport: { isAcpThread: () => false },
    acpProviderCatalog: { has: () => false, get: () => null },
    acpThreadService: null,
    applyAcpThreadRunConfig,
    ...sandbox,
  });
}

test("browserMcpAdapter.startAgentThread creates an ACP child when threadProvider names an ACP provider", async () => {
  const created = [];
  const runConfigs = [];
  const runtimes = [];
  const identities = [];
  const adapter = loadBrowserMcpAdapter({
    acpProviderCatalog: { has: (id) => id === "codex-acp", get: () => null },
    acpThreadService: {
      async createThread(payload) {
        created.push(payload);
        return { thread: { id: "acp-child", model: "o3", modelProvider: "codex-acp" } };
      },
      async setRunConfig(payload) {
        runConfigs.push(payload);
        return { runConfig: {
          model: payload.runConfig.model,
          reasoningEffort: payload.runConfig.reasoningEffort,
          serviceTier: payload.runConfig.serviceTier,
        } };
      },
    },
    rememberThreadRuntime: (id, runtime) => runtimes.push({ id, runtime }),
    rememberThreadIdentity: (thread) => identities.push(thread.id),
    pendingAgentSpawnThreadIds: new Set(),
  });
  const started = await adapter.startAgentThread({
    cwd: "/repo",
    threadMode: "project",
    threadProvider: "codex-acp",
    model: "o3",
    reasoningEffort: "high",
    serviceTier: "priority",
  });
  assert.equal(started.thread.id, "acp-child");
  assert.equal(created[0].threadProvider, "codex-acp");
  assert.equal(created[0].cwd, "/repo");
  assert.equal(runConfigs.length, 1);
  assert.equal(runConfigs[0].threadId, "acp-child");
  assert.equal(runConfigs[0].runConfig.model, "o3");
  assert.equal(runConfigs[0].runConfig.modelProvider, "codex-acp");
  assert.deepEqual(plain(runtimes), [{ id: "acp-child", runtime: { model: "o3", modelProvider: "codex-acp", reasoningEffort: "high", serviceTier: "priority" } }]);
  assert.deepEqual(identities, ["acp-child"]);
});

test("browserMcpAdapter.startAgentThread keeps native thread/start and remembers the child runtime", async () => {
  const requests = [];
  const runtimes = [];
  const adapter = loadBrowserMcpAdapter({
    appServerClient: {
      async request(method, params) {
        requests.push({ method, params });
        return {
          thread: { id: "native-child", cwd: "/repo" },
          model: "gpt-5",
          modelProvider: "openai",
          reasoningEffort: "high",
        };
      },
    },
    rememberThreadRuntime: (id, runtime) => runtimes.push({ id, runtime }),
  });
  await adapter.startAgentThread({ cwd: "/repo", threadMode: "project", model: "gpt-5", modelProvider: "openai", reasoningEffort: "high" });
  assert.equal(requests.length, 1);
  assert.equal(requests[0].method, "thread/start");
  assert.equal(requests[0].params.model, "gpt-5");
  assert.equal(requests[0].params.modelProvider, "openai");
  assert.deepEqual(plain(runtimes), [{ id: "native-child", runtime: { model: "gpt-5", modelProvider: "openai", reasoningEffort: "high", serviceTier: null } }]);
});

test("browserMcpAdapter.threadRuntime reports the caller provider (native vs ACP) for spawn inheritance", () => {
  const runtime = { model: "o3", modelProvider: "codex-acp", reasoningEffort: "high", serviceTier: null };
  const runtimeById = new Map([["acp-1", runtime], ["native-1", { ...runtime, modelProvider: "openai" }]]);
  const adapter = loadBrowserMcpAdapter({
    threadRuntimeById: runtimeById,
    threadTransport: { isAcpThread: (id) => id === "acp-1" },
    acpThreadService: { providerForThread: () => ({ id: "codex-acp" }) },
  });
  assert.deepEqual(plain(adapter.threadRuntime("acp-1")), {
    providerId: "codex-acp",
    model: "o3",
    modelProvider: "codex-acp",
    reasoningEffort: "high",
    serviceTier: null,
  });
  assert.deepEqual(plain(adapter.threadRuntime("native-1")), {
    providerId: "native",
    model: "o3",
    modelProvider: "openai",
    reasoningEffort: "high",
    serviceTier: null,
  });
  assert.equal(adapter.threadRuntime("unknown"), null);
});

test("browserMcpAdapter routes ACP child input/archive through the ACP service and resolves providers from the catalog", async () => {
  const acpRequests = [];
  const nativeRequests = [];
  const descriptor = { id: "codex-acp", kind: "acp", available: true };
  const adapter = loadBrowserMcpAdapter({
    threadTransport: { isAcpThread: (id) => id === "acp-child" },
    acpThreadService: {
      request: async (method, params) => {
        acpRequests.push({ method, params });
        return { ok: true };
      },
    },
    appServerClient: {
      request: async (method, params) => {
        nativeRequests.push({ method, params });
        return { ok: true };
      },
    },
    acpProviderCatalog: { has: (id) => id === "codex-acp", get: (id) => (id === "codex-acp" ? descriptor : null) },
  });
  await adapter.sendAgentInput("acp-child", { type: "text", text: "hi" });
  await adapter.archiveAgentThread("acp-child");
  await adapter.sendAgentInput("native-child", { type: "text", text: "hi" });
  await adapter.archiveAgentThread("native-child");
  assert.deepEqual(acpRequests.map((entry) => entry.method), ["thread/input", "thread/archive"]);
  assert.deepEqual(nativeRequests.map((entry) => entry.method), ["thread/input", "thread/archive"]);
  assert.equal(adapter.resolveAgentProvider("codex-acp"), descriptor);
  assert.equal(adapter.resolveAgentProvider("nope"), null);
});

test("browserMcpAdapter.listThreadsForAgents merges cached ACP threads for list_agents", async () => {
  const adapter = loadBrowserMcpAdapter({
    listAllThreads: async () => [{ id: "native-1" }],
    acpThreadService: {
      listCachedThreads: () => [
        { id: "acp-1", threadProviderId: "codex-acp", threadProviderKind: "acp", model: "o3" },
      ],
    },
  });
  const threads = await adapter.listThreadsForAgents();
  assert.deepEqual(plain(threads.map((thread) => thread.id)), ["native-1", "acp-1"]);
});
