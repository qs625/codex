const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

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
    getInterAgentStore: () => "store",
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
    [
      { id: "acp-1", cwd: "/project" },
      { id: "acp-1", cwd: "/project" },
    ],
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
    cwd: "/project",
    name: "Native thread",
  });
  assert.equal(nativeCalls[0].method, "thread/start");
  assert.equal(nativeCalls[1].method, "thread/name/set");
  assert.equal(nativeResult.thread.id, "native-1");
  assert.equal(acpCalls.length, 2, "native providers keep the existing path");
  assert.equal(
    identities.some(
      (entry) => entry.thread?.id === "native-1" && entry.thread?.cwd === "/project",
    ),
    true,
    "native create threads are remembered with their cwd too",
  );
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
    appServerClient: { status: { connected: true } },
  });

  const result = await handler({});
  assert.deepEqual(normalized, ["acp-1"], "only non-native ACP threads are normalized");
  assert.deepEqual(
    plain(result.threads.map((thread) => thread.id)),
    ["native-1", "native-2", "acp-1"],
  );
  assert.equal(result.threads[2].normalized, true);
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
  });
  await handler({}, "acp-1");
  // The ACP service revokes its own thread inside agent/delete; main must not
  // duplicate it, but must still revoke every non-ACP deleted thread.
  assert.deepEqual(revoked, ["native-child"]);
});
