const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const { createThreadTransportRouter } = require("./threadTransport.cjs");

function fakeClients() {
  const calls = [];
  function client(kind) {
    return {
      kind,
      async request(method, params) {
        calls.push({ kind, method, params });
        return { kind, method };
      },
      async respondToServerRequest(id, result) {
        calls.push({ kind, method: "respond", id, result });
      },
      async rejectServerRequest(id, message, code) {
        calls.push({ kind, method: "reject", id, message, code });
      },
    };
  }
  const localClient = client("local");
  const remote = client("remote");
  const registry = {
    clientFor(threadId) {
      return threadId === "cloud-1" ? remote : null;
    },
    resolveServerRequestId(requestId) {
      if (requestId === "remote:cloud-1:7") {
        return { threadId: "cloud-1", requestId: 7 };
      }
      return null;
    },
  };
  return { calls, localClient, remote, registry };
}

test("threads without a remote connection keep the local stdio client", async () => {
  const { calls, localClient, registry } = fakeClients();
  const router = createThreadTransportRouter({ localClient, registry });
  assert.equal(router.isRemoteThread("local-1"), false);
  assert.equal(router.isRemoteThread(null), false);
  assert.equal(router.isRemoteThread(undefined), false);
  await router.request("local-1", "thread/read", { threadId: "local-1" });
  assert.deepEqual(calls, [
    { kind: "local", method: "thread/read", params: { threadId: "local-1" } },
  ]);
});

test("registered cloud threads route every request to their remote client", async () => {
  const { calls, registry } = fakeClients();
  const router = createThreadTransportRouter({
    localClient: fakeClients().localClient,
    registry,
  });
  assert.equal(router.isRemoteThread("cloud-1"), true);
  for (const [method, params] of [
    ["thread/read", { threadId: "cloud-1", includeTurns: true }],
    ["thread/input", { threadId: "cloud-1", input: [] }],
    ["turn/interrupt", { threadId: "cloud-1", turnId: "turn-1" }],
    ["thread/runConfig/set", { threadId: "cloud-1" }],
  ]) {
    await router.request("cloud-1", method, params);
  }
  assert.deepEqual(
    calls.map((call) => [call.kind, call.method]),
    [
      ["remote", "thread/read"],
      ["remote", "thread/input"],
      ["remote", "turn/interrupt"],
      ["remote", "thread/runConfig/set"],
    ],
  );
});

test("server request responses go back to the connection that issued them", async () => {
  const { calls, localClient, registry } = fakeClients();
  const router = createThreadTransportRouter({ localClient, registry });

  await router.respondToServerRequest("remote:cloud-1:7", { decision: "accept" });
  await router.rejectServerRequest("remote:cloud-1:7", "nope", -32000);
  await router.respondToServerRequest(42, { decision: "decline" });
  await router.rejectServerRequest(43, "unsupported");
  assert.deepEqual(calls, [
    { kind: "remote", method: "respond", id: 7, result: { decision: "accept" } },
    { kind: "remote", method: "reject", id: 7, message: "nope", code: -32000 },
    { kind: "local", method: "respond", id: 42, result: { decision: "decline" } },
    { kind: "local", method: "reject", id: 43, message: "unsupported", code: undefined },
  ]);
});

test("answering a server request whose connection is gone fails instead of hitting the local client", async () => {
  const { calls, localClient, registry } = fakeClients();
  const router = createThreadTransportRouter({
    localClient,
    registry: {
      ...registry,
      clientFor: () => null,
      resolveServerRequestId: (id) =>
        id === "remote:cloud-1:7" ? { threadId: "cloud-1", requestId: 7 } : null,
    },
  });
  await assert.rejects(
    router.respondToServerRequest("remote:cloud-1:7", {}),
    /no longer open/,
  );
  assert.deepEqual(calls, []);
});

test("answering a remote server request that is no longer pending fails instead of hitting the local client", async () => {
  const { calls, localClient, registry } = fakeClients();
  const router = createThreadTransportRouter({
    localClient,
    registry: {
      ...registry,
      resolveServerRequestId: () => null,
    },
  });
  await assert.rejects(
    router.respondToServerRequest("remote:cloud-1:7", {}),
    /no longer pending/,
  );
  await assert.rejects(
    router.rejectServerRequest("remote:cloud-1:7", "nope"),
    /no longer pending/,
  );
  assert.deepEqual(calls, []);
});

test("rememberRemoteThread marks a thread known even after its connection drops", async () => {
  const { calls, localClient, registry } = fakeClients();
  const router = createThreadTransportRouter({
    localClient,
    registry,
  });
  assert.equal(router.isRemoteThread("cloud-1"), true);
  assert.equal(router.isKnownRemoteThread("cloud-1"), false);
  assert.equal(router.isKnownRemoteThread("local-1"), false);

  // A thread seen as remote stays known once the connection is gone, while
  // isRemoteThread keeps its "connected right now" semantics.
  router.rememberRemoteThread("cloud-1");
  assert.equal(router.isKnownRemoteThread("cloud-1"), true);
  assert.equal(router.isRemoteThread("cloud-1"), true);

  const disconnected = createThreadTransportRouter({
    localClient,
    registry: { ...registry, clientFor: () => null },
  });
  disconnected.rememberRemoteThread("cloud-2");
  assert.equal(disconnected.isKnownRemoteThread("cloud-2"), true);
  assert.equal(disconnected.isRemoteThread("cloud-2"), false);
  // A known cloud thread whose socket is closed fails loudly instead of
  // falling back to the local stdio app-server.
  await assert.rejects(
    disconnected.request("cloud-2", "thread/read", { threadId: "cloud-2" }),
    (error) => error.code === "remote_not_connected" && error.threadId === "cloud-2",
  );
  assert.deepEqual(calls, []);
  // Local threads and unknown ids still use the local client.
  await disconnected.request("local-1", "thread/read", { threadId: "local-1" });
  assert.deepEqual(calls, [
    { kind: "local", method: "thread/read", params: { threadId: "local-1" } },
  ]);
});

test("rememberRemoteThread ignores empty and non-string ids", () => {
  const { registry } = fakeClients();
  const router = createThreadTransportRouter({
    localClient: fakeClients().localClient,
    registry,
  });
  router.rememberRemoteThread("");
  router.rememberRemoteThread("   ");
  router.rememberRemoteThread(null);
  router.rememberRemoteThread(undefined);
  router.rememberRemoteThread(42);
  assert.equal(router.isKnownRemoteThread(""), false);
  assert.equal(router.isKnownRemoteThread("   "), false);
  assert.equal(router.isKnownRemoteThread(null), false);
  assert.equal(router.isKnownRemoteThread(42), false);
});

test("ACP threads route every request to the ACP service and never to the local client", async () => {
  const { calls, localClient, registry } = fakeClients();
  const acpCalls = [];
  const acpService = {
    isAcpThread: (threadId) => threadId === "acp-1",
    async request(method, params) {
      acpCalls.push({ method, params });
      return { acp: true };
    },
    async respondServerRequest(requestId, result) {
      acpCalls.push({ method: "respond", requestId, result });
    },
    async rejectServerRequest(requestId, message) {
      acpCalls.push({ method: "reject", requestId, message });
    },
  };
  const router = createThreadTransportRouter({
    localClient,
    registry,
    acpService: () => acpService,
  });
  assert.equal(router.isAcpThread("acp-1"), true);
  assert.equal(router.isAcpThread("local-1"), false);
  assert.equal(router.isAcpThread(null), false);

  const response = await router.request("acp-1", "thread/read", {
    threadId: "acp-1",
  });
  assert.deepEqual(response, { acp: true });
  await router.respondToServerRequest("acp:acp-1:1", { decision: "accept" });
  await router.rejectServerRequest("acp:acp-1:2", "no");
  assert.deepEqual(acpCalls, [
    { method: "thread/read", params: { threadId: "acp-1" } },
    { method: "respond", requestId: "acp:acp-1:1", result: { decision: "accept" } },
    { method: "reject", requestId: "acp:acp-1:2", message: "no" },
  ]);
  assert.equal(
    calls.some((call) => call.kind === "local" || call.kind === "remote"),
    false,
  );
});

test("ACP service resolution is lazy and tolerates a null service", async () => {
  const { calls, localClient, registry } = fakeClients();
  let service = null;
  const router = createThreadTransportRouter({
    localClient,
    registry,
    acpService: () => service,
  });
  assert.equal(router.isAcpThread("acp-1"), false);
  await router.request("local-1", "thread/read", { threadId: "local-1" });
  assert.equal(calls.length, 1);

  service = {
    isAcpThread: (threadId) => threadId === "acp-1",
    async request() {
      return { from: "acp" };
    },
  };
  assert.equal(router.isAcpThread("acp-1"), true);
  assert.deepEqual(await router.request("acp-1", "thread/read", {}), {
    from: "acp",
  });
});

test("ACP routing wins over known-cloud rejection when a thread id is both", async () => {
  const { calls, localClient, registry } = fakeClients();
  const router = createThreadTransportRouter({
    localClient,
    registry,
    acpService: () => ({
      isAcpThread: (threadId) => threadId === "acp-1",
      request: async () => ({ from: "acp" }),
    }),
  });
  router.rememberRemoteThread("acp-1");
  assert.deepEqual(await router.request("acp-1", "thread/read", {}), {
    from: "acp",
  });
  assert.deepEqual(calls, []);
});

test("main.cjs routes thread RPCs through the thread transport and keeps local defaults", () => {
  const main = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  // Thread-scoped RPCs must go through the router, not directly to the local
  // stdio client, so a cloud thread never reaches the wrong app-server.
  for (const method of [
    "thread/read",
    "turn/interrupt",
    "thread/runConfig/set",
    "thread/unsubscribe",
    "thread/archive",
    "thread/goal/get",
    "thread/goal/set",
    "thread/goal/clear",
  ]) {
    assert.match(
      main,
      new RegExp(`threadTransport\\.request\\([^\\n]*"${method.replace(/\//g, "\\/")}"`),
      `${method} must route by thread`,
    );
  }
  // `thread/input` travels through the same router via the request's method.
  const startTurn = main.slice(
    main.indexOf("async function startThreadTurn("),
    main.indexOf("async function startThreadTurn(") + 600,
  );
  assert.match(startTurn, /threadTransport\.request\(/);
  assert.match(main, /createRemoteThreadRegistry\(\{/);
  assert.match(main, /createThreadTransportRouter\(\{/);
  assert.match(main, /remoteThreadRegistry\.closeAll\(/);
  // Cloud IPC bridges exist in main and preload.
  for (const channel of [
    "codex:cloudLogin",
    "codex:cloudLogout",
    "codex:cloudStatus",
    "codex:connectCloudThread",
    "codex:disconnectCloudThread",
  ]) {
    assert.ok(main.includes(`"${channel}"`), `${channel} must be registered in main`);
  }
  const preload = fs.readFileSync(path.join(__dirname, "preload.cjs"), "utf8");
  assert.match(preload, /cloudLogin cloudLogout cloudStatus/);
  assert.match(preload, /connectCloudThread disconnectCloudThread/);
});
