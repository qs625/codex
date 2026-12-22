const { test } = require("node:test");
const assert = require("node:assert/strict");

const {
  notify,
  rejectPendingRequests,
  rejectServerRequest,
  request,
  resetReadyPromise,
  respondToServerRequest,
  sendRequest,
} = require("./appServerClientShared.cjs");

function makeClient(overrides = {}) {
  const written = [];
  const client = {
    pending: new Map(),
    nextRequestId: 1,
    written,
    write(message) {
      written.push(message);
    },
    async ready() {},
    sendRequest(method, params) {
      written.push({ method, params });
      return "sent";
    },
    ...overrides,
  };
  return client;
}

test("resetReadyPromise resolves and rejects through readyResolve/readyReject", async () => {
  const client = makeClient();
  resetReadyPromise(client);
  client.readyResolve("ok");
  assert.equal(await client.readyPromise, "ok");

  resetReadyPromise(client);
  const rejection = new Error("failed");
  client.readyReject(rejection);
  await assert.rejects(client.readyPromise, rejection);
});

test("resetReadyPromise only suppresses unhandled rejections when asked", async () => {
  const client = makeClient();
  resetReadyPromise(client, { suppressUnhandled: true });
  client.readyReject(new Error("late connection failure"));
  // The internal .catch must keep this rejection handled.
  await new Promise((resolve) => setImmediate(resolve));
});

test("rejectPendingRequests rejects every pending request and clears the map", async () => {
  const client = makeClient();
  const first = new Promise((resolve, reject) => {
    client.pending.set(1, { resolve, reject });
  });
  const second = new Promise((resolve, reject) => {
    client.pending.set(2, { resolve, reject });
  });
  rejectPendingRequests(client, new Error("stopped"));
  await assert.rejects(first, /stopped/);
  await assert.rejects(second, /stopped/);
  assert.equal(client.pending.size, 0);
});

test("request skips ready() for initialize and forwards sendRequest", async () => {
  let readyCalls = 0;
  const client = makeClient({
    async ready() {
      readyCalls += 1;
    },
  });
  assert.equal(await request(client, "initialize", { a: 1 }), "sent");
  assert.equal(readyCalls, 0);
  assert.equal(await request(client, "thread/read", { a: 2 }), "sent");
  assert.equal(readyCalls, 1);
  assert.deepEqual(client.written.at(-1), {
    method: "thread/read",
    params: { a: 2 },
  });
});

test("notify skips ready() for initialized and writes the message", async () => {
  let readyCalls = 0;
  const client = makeClient({
    async ready() {
      readyCalls += 1;
    },
  });
  await notify(client, "initialized", {});
  assert.equal(readyCalls, 0);
  await notify(client, "thread/started", { id: "t1" });
  assert.equal(readyCalls, 1);
  assert.deepEqual(client.written, [
    { method: "initialized", params: {} },
    { method: "thread/started", params: { id: "t1" } },
  ]);
});

test("respondToServerRequest and rejectServerRequest wait for ready then write", async () => {
  let readyCalls = 0;
  const client = makeClient({
    async ready() {
      readyCalls += 1;
    },
  });
  await respondToServerRequest(client, 7, { ok: true });
  await rejectServerRequest(client, 8, "unsupported", -32000);
  await rejectServerRequest(client, 9, "unsupported");
  assert.equal(readyCalls, 3);
  assert.deepEqual(client.written, [
    { id: 7, result: { ok: true } },
    { id: 8, error: { code: -32000, message: "unsupported" } },
    { id: 9, error: { code: -32601, message: "unsupported" } },
  ]);
});

test("sendRequest assigns ids and resolves from pending", async () => {
  const client = makeClient();
  const promise = sendRequest(client, "thread/read", { threadId: "t1" });
  assert.equal(client.nextRequestId, 2);
  assert.deepEqual(client.written, [
    { id: 1, method: "thread/read", params: { threadId: "t1" } },
  ]);
  // The RPC message handler owns removing the pending entry on resolve.
  const pending = client.pending.get(1);
  client.pending.delete(1);
  pending.resolve({ ok: true });
  assert.deepEqual(await promise, { ok: true });
  assert.equal(client.pending.has(1), false);
});

test("sendRequest keeps pending on write error unless removePendingOnWriteError", async () => {
  const client = makeClient({
    write() {
      throw new Error("not connected");
    },
  });
  await assert.rejects(sendRequest(client, "ping", {}), /not connected/);
  assert.equal(client.pending.has(1), true);

  const remote = makeClient({
    write() {
      throw new Error("not connected");
    },
  });
  await assert.rejects(
    sendRequest(remote, "ping", {}, { removePendingOnWriteError: true }),
    /not connected/,
  );
  assert.equal(remote.pending.has(1), false);
});

test("sendRequest invokes onThreadReadSent only for thread/read and swallows hook errors", async () => {
  let hookCalls = 0;
  const client = makeClient({
    onThreadReadSent() {
      hookCalls += 1;
      throw new Error("diagnostics failed");
    },
  });
  void sendRequest(client, "thread/read", {});
  assert.equal(hookCalls, 1);
  void sendRequest(client, "thread/list", {});
  assert.equal(hookCalls, 1);
});
