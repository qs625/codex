const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const test = require("node:test");

const {
  REMOTE_REQUEST_PREFIX,
  createRemoteThreadRegistry,
} = require("./remoteThreadRegistry.cjs");

function fakeClientFactory({ failStart = false } = {}) {
  const clients = [];
  function createClient(options) {
    const client = new EventEmitter();
    client.options = options;
    client.initialized = false;
    client.stopped = false;
    client.requests = [];
    client.status = { connected: false, threadId: options.threadId };
    client.start = async () => {
      if (failStart) {
        const error = new Error("connect refused");
        error.connectionCode = "connect_failed";
        throw error;
      }
      client.status = { connected: true, threadId: options.threadId };
      client.initialized = true;
    };
    client.ready = async () => {};
    client.stop = async () => {
      client.stopped = true;
      client.status = { connected: false, threadId: options.threadId };
      return { ok: true };
    };
    client.rejectServerRequest = async (id, message) => {
      client.requests.push({ kind: "reject", id, message });
    };
    client.respondToServerRequest = async (id, result) => {
      client.requests.push({ kind: "respond", id, result });
    };
    client.request = async (method, params) => ({ method, params });
    clients.push(client);
    return client;
  }
  return { clients, createClient };
}

test("connect registers a remote client per thread and reuses a live connection", async () => {
  const { clients, createClient } = fakeClientFactory();
  const tickets = [];
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => {
      tickets.push(threadId);
      return {
        ok: true,
        threadId,
        wsUrl: "wss://sandbox/?jwt_token=jwt",
        ticket: "ticket-1",
        expiresAt: "2026-12-18T00:05:00Z",
        identity: "user",
      };
    },
  });
  const first = await registry.connect("cloud-1");
  assert.equal(first.ok, true);
  assert.equal(first.reused, undefined);
  assert.equal(first.identity, "user");
  assert.equal(tickets.length, 1);
  assert.equal(clients.length, 1);
  assert.equal(clients[0].options.wsUrl, "wss://sandbox/?jwt_token=jwt");
  assert.equal(clients[0].options.authToken, "ticket-1");
  assert.equal(clients[0].options.threadId, "cloud-1");
  assert.equal(registry.clientFor("cloud-1"), clients[0]);

  const second = await registry.connect("cloud-1");
  assert.equal(second.ok, true);
  assert.equal(second.reused, true);
  assert.equal(tickets.length, 1, "a live connection does not re-fetch a ticket");
  assert.equal(clients.length, 1);
});

test("connect replaces a dead connection and closes the old one", async () => {
  const { clients, createClient } = fakeClientFactory();
  let ticket = 0;
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => ({
      ok: true,
      threadId,
      wsUrl: `wss://sandbox/?jwt_token=jwt`,
      ticket: `ticket-${++ticket}`,
      expiresAt: null,
      identity: "user",
    }),
  });
  await registry.connect("cloud-1");
  clients[0].status = { connected: false, threadId: "cloud-1" };
  const replaced = await registry.connect("cloud-1");
  assert.equal(replaced.ok, true);
  assert.equal(clients.length, 2);
  assert.equal(clients[0].stopped, true, "the stale connection is closed");
  assert.equal(clients[1].stopped, false);
  assert.equal(clients[1].options.authToken, "ticket-2");
  assert.equal(registry.clientFor("cloud-1"), clients[1]);
});

test("connect returns the control service typed error and registers nothing", async () => {
  const { clients, createClient } = fakeClientFactory();
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async () => ({
      ok: false,
      code: "login_required",
      message: "Sign in first.",
    }),
  });
  const result = await registry.connect("cloud-1");
  assert.deepEqual(result, {
    ok: false,
    code: "login_required",
    message: "Sign in first.",
  });
  assert.equal(clients.length, 0);
  assert.equal(registry.status().threadIds.includes("cloud-1"), false);
});

test("a failed handshake removes the entry and stops the client", async () => {
  const { clients, createClient } = fakeClientFactory({ failStart: true });
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => ({
      ok: true,
      threadId,
      wsUrl: "wss://sandbox/?jwt_token=jwt",
      ticket: "ticket",
      expiresAt: null,
      identity: "user",
    }),
  });
  const result = await registry.connect("cloud-1");
  assert.equal(result.ok, false);
  assert.equal(result.code, "connect_failed");
  assert.equal(registry.status().threadIds.includes("cloud-1"), false);
  assert.equal(clients[0].stopped, true);
});

test("remote notifications and server requests are attributed to their thread", async () => {
  const { clients, createClient } = fakeClientFactory();
  const events = [];
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => ({
      ok: true,
      threadId,
      wsUrl: "wss://sandbox/?jwt_token=jwt",
      ticket: "ticket",
      expiresAt: null,
      identity: "user",
    }),
    onNotification: (threadId, notification) =>
      events.push({ kind: "notification", threadId, notification }),
    onRequest: (threadId, request) => events.push({ kind: "request", threadId, request }),
    onExit: (threadId, facts) => events.push({ kind: "exit", threadId, facts }),
  });
  await registry.connect("cloud-1");
  await registry.connect("cloud-2");
  clients[0].emit("notification", { method: "turn/started", params: { threadId: "cloud-1" } });
  clients[1].emit("request", { id: 5, method: "item/commandExecution/requestApproval" });
  assert.equal(events[0].kind, "notification");
  assert.equal(events[0].threadId, "cloud-1");
  assert.equal(events[1].kind, "request");
  assert.equal(events[1].threadId, "cloud-2");
});

test("an exit removes the thread entry and forwards the facts", async () => {
  const { clients, createClient } = fakeClientFactory();
  const exits = [];
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => ({
      ok: true,
      threadId,
      wsUrl: "wss://sandbox/?jwt_token=jwt",
      ticket: "ticket",
      expiresAt: null,
      identity: "user",
    }),
    onExit: (threadId, facts) => exits.push({ threadId, facts }),
  });
  await registry.connect("cloud-1");
  clients[0].emit("exit", { reason: "socket closed" });
  assert.equal(registry.status().threadIds.includes("cloud-1"), false);
  assert.equal(exits.length, 1);
  assert.equal(exits[0].threadId, "cloud-1");
  assert.equal(exits[0].facts.reason, "socket closed");
  // Events from the discarded client are ignored afterwards.
  clients[0].emit("notification", { method: "turn/started" });
});

test("server request ids are scoped per thread and resolve back to the original id", async () => {
  const { clients, createClient } = fakeClientFactory();
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => ({
      ok: true,
      threadId,
      wsUrl: "wss://sandbox/?jwt_token=jwt",
      ticket: "ticket",
      expiresAt: null,
      identity: "user",
    }),
  });
  await registry.connect("cloud-1");
  await registry.connect("cloud-2");
  const scopedA = registry.scopeServerRequest("cloud-1", {
    id: 7,
    method: "item/commandExecution/requestApproval",
    params: { threadId: "cloud-1" },
  });
  const scopedB = registry.scopeServerRequest("cloud-2", {
    id: 7,
    method: "item/commandExecution/requestApproval",
    params: { threadId: "cloud-2" },
  });
  assert.equal(scopedA.id, `${REMOTE_REQUEST_PREFIX}cloud-1:7`);
  assert.equal(scopedB.id, `${REMOTE_REQUEST_PREFIX}cloud-2:7`);
  assert.notEqual(scopedA.id, scopedB.id);

  assert.deepEqual(registry.resolveServerRequestId(scopedB.id), {
    threadId: "cloud-2",
    requestId: 7,
  });
  assert.equal(registry.resolveServerRequestId(scopedB.id), null, "resolves once");
  assert.deepEqual(registry.resolveServerRequestId(scopedA.id), {
    threadId: "cloud-1",
    requestId: 7,
  });
});

test("serverRequest/resolved notifications are rewritten to the wrapped id", async () => {
  const { createClient } = fakeClientFactory();
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => ({
      ok: true,
      threadId,
      wsUrl: "wss://sandbox/?jwt_token=jwt",
      ticket: "ticket",
      expiresAt: null,
      identity: "user",
    }),
  });
  await registry.connect("cloud-1");
  registry.scopeServerRequest("cloud-1", { id: 9, method: "m" });
  const rewritten = registry.scopeResolvedNotification("cloud-1", {
    method: "serverRequest/resolved",
    params: { threadId: "cloud-1", requestId: 9 },
  });
  assert.equal(rewritten.params.requestId, `${REMOTE_REQUEST_PREFIX}cloud-1:9`);
  assert.equal(registry.resolveServerRequestId(rewritten.params.requestId), null);
  // Other notifications pass through unchanged.
  const plain = { method: "turn/started", params: { threadId: "cloud-1" } };
  assert.equal(registry.scopeResolvedNotification("cloud-1", plain), plain);
});

test("disconnect and closeAll stop connections and clear their state", async () => {
  const { clients, createClient } = fakeClientFactory();
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => ({
      ok: true,
      threadId,
      wsUrl: "wss://sandbox/?jwt_token=jwt",
      ticket: "ticket",
      expiresAt: null,
      identity: "user",
    }),
  });
  await registry.connect("cloud-1");
  await registry.connect("cloud-2");
  assert.deepEqual(await registry.disconnect("cloud-1"), {
    ok: true,
    threadId: "cloud-1",
    disconnected: true,
  });
  assert.equal(clients[0].stopped, true);
  assert.equal(registry.status().threadIds.includes("cloud-1"), false);
  assert.deepEqual(await registry.disconnect("missing"), {
    ok: true,
    threadId: "missing",
    disconnected: false,
  });
  assert.deepEqual(await registry.closeAll("quit"), { ok: true, closed: 1 });
  assert.equal(clients[1].stopped, true);
  assert.deepEqual(registry.status().threadIds, []);
});

test("status reports only connection facts, never tickets or URLs", async () => {
  const { createClient } = fakeClientFactory();
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => ({
      ok: true,
      threadId,
      wsUrl: "wss://sandbox/?jwt_token=super-secret-jwt",
      ticket: "super-secret-ticket",
      expiresAt: "2026-12-18T00:05:00Z",
      identity: "user",
    }),
  });
  await registry.connect("cloud-1");
  const status = registry.status();
  assert.deepEqual(status.threadIds, ["cloud-1"]);
  assert.equal(status.connections[0].connected, true);
  assert.equal(status.connections[0].identity, "user");
  const serialized = JSON.stringify(status);
  assert.doesNotMatch(serialized, /super-secret/);
});

test("concurrent connects for one thread share a single ticket and connection", async () => {
  const { clients, createClient } = fakeClientFactory();
  let tickets = 0;
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => {
      tickets += 1;
      await gate;
      return {
        ok: true,
        threadId,
        wsUrl: "wss://sandbox/?jwt_token=jwt",
        ticket: "ticket",
        expiresAt: null,
        identity: "user",
      };
    },
  });
  const first = registry.connect("cloud-1");
  const second = registry.connect("cloud-1");
  release();
  const [a, b] = await Promise.all([first, second]);
  assert.equal(a.ok, true);
  assert.equal(b.ok, true);
  assert.equal(tickets, 1);
  assert.equal(clients.length, 1);
});

test("disconnect during an in-flight connect stops the connection once it lands", async () => {
  const { clients, createClient } = fakeClientFactory();
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  const registry = createRemoteThreadRegistry({
    createClient,
    connectTicket: async (threadId) => {
      await gate;
      return {
        ok: true,
        threadId,
        wsUrl: "wss://sandbox/?jwt_token=jwt",
        ticket: "ticket",
        expiresAt: null,
        identity: "user",
      };
    },
  });
  const connecting = registry.connect("cloud-1");
  const disconnecting = registry.disconnect("cloud-1");
  release();
  await connecting;
  await disconnecting;
  assert.equal(clients.length, 1);
  assert.equal(clients[0].stopped, true);
  assert.equal(registry.status().threadIds.includes("cloud-1"), false);
});
