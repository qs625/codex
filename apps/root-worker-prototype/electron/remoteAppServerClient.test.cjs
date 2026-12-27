const assert = require("node:assert/strict");
const test = require("node:test");

const { RemoteAppServerClient } = require("./remoteAppServerClient.cjs");
const { CLIENT_INFO } = require("./remoteAppServerClient.cjs").__test;
const {
  rejectUpgrade,
  startFakeWebSocketServer,
} = require("./remoteAppServer.fixture.cjs");

function waitFor(predicate, { timeoutMs = 2_000 } = {}) {
  return new Promise((resolve, reject) => {
    const started = Date.now();
    const tick = () => {
      let value;
      try {
        value = predicate();
      } catch {
        value = null;
      }
      if (value) {
        resolve(value);
        return;
      }
      if (Date.now() - started > timeoutMs) {
        reject(new Error("timed out waiting for condition"));
        return;
      }
      setTimeout(tick, 5);
    };
    tick();
  });
}

/// A server that answers `initialize` and echoes every other request as a
/// successful result carrying the method name.
function echoServer({ onRequest } = {}) {
  return startFakeWebSocketServer({
    onConnection(connection) {
      connection.onMessage((message) => {
        if (typeof message.method === "string" && message.id !== undefined) {
          if (message.method === "initialize") {
            connection.sendJson({
              id: message.id,
              result: { userAgent: "fake-app-server/1.0" },
            });
            return;
          }
          if (onRequest) {
            const handled = onRequest(connection, message);
            if (handled) {
              return;
            }
          }
          connection.sendJson({
            id: message.id,
            result: { method: message.method, params: message.params ?? null },
          });
        }
      });
    },
  });
}

test("remote client initializes over WebSocket with the bearer ticket and routes responses", async (t) => {
  const fake = echoServer();
  const port = await fake.listen();
  t.after(() => fake.close());
  const client = new RemoteAppServerClient({
    threadId: "cloud-1",
    wsUrl: `ws://127.0.0.1:${port}/?jwt_token=user-jwt`,
    authToken: "short-lived-ticket",
    autoStart: false,
  });
  await client.start();
  await client.ready();
  assert.equal(client.status.connected, true);
  assert.equal(client.status.remote, true);
  assert.equal(client.status.threadId, "cloud-1");

  const connection = fake.connections[0];
  assert.equal(connection.request.headers.authorization, "Bearer short-lived-ticket");
  assert.match(connection.request.url, /jwt_token=user-jwt/);

  const initialize = connection.messages.find((message) => message.method === "initialize");
  assert.ok(initialize, "client sends initialize");
  assert.deepEqual(initialize.params, {
    clientInfo: CLIENT_INFO,
    capabilities: { experimentalApi: true },
  });
  const initialized = await waitFor(() =>
    connection.messages.find((message) => message.method === "initialized"),
  );
  assert.ok(initialized, "client sends initialized after the initialize response");
  assert.equal(initialized.id, undefined);

  const read = await client.request("thread/read", { threadId: "cloud-1", includeTurns: true });
  assert.deepEqual(read, {
    method: "thread/read",
    params: { threadId: "cloud-1", includeTurns: true },
  });
  const sent = connection.messages.filter((message) => message.method === "thread/read");
  assert.equal(sent.length, 1);
  assert.equal(typeof sent[0].id, "number");
});

test("remote client surfaces notifications and server requests and answers them", async (t) => {
  let connection;
  const fake = echoServer({
    onRequest(conn, message) {
      if (message.method === "thread/read") {
        conn.sendJson({ id: message.id, result: { thread: { id: "cloud-1" } } });
        return true;
      }
      return false;
    },
  });
  const port = await fake.listen();
  t.after(() => fake.close());
  const client = new RemoteAppServerClient({
    threadId: "cloud-1",
    wsUrl: `ws://127.0.0.1:${port}`,
    authToken: "ticket",
    autoStart: false,
  });
  const notifications = [];
  const requests = [];
  client.on("notification", (notification) => notifications.push(notification));
  client.on("request", (request) => requests.push(request));
  await client.start();
  await client.ready();
  connection = fake.connections[0];

  connection.sendJson({
    method: "turn/started",
    params: { threadId: "cloud-1", turn: { id: "turn-1", status: "inProgress" } },
  });
  connection.sendJson({
    id: 77,
    method: "item/commandExecution/requestApproval",
    params: { threadId: "cloud-1", turnId: "turn-1", itemId: "item-1" },
  });
  await waitFor(() => notifications.length === 1 && requests.length === 1);
  assert.equal(notifications[0].method, "turn/started");
  assert.deepEqual(requests[0], {
    id: 77,
    method: "item/commandExecution/requestApproval",
    params: { threadId: "cloud-1", turnId: "turn-1", itemId: "item-1" },
  });

  await client.respondToServerRequest(77, { decision: "accept" });
  await waitFor(() =>
    connection.messages.some((message) => message.id === 77 && message.result),
  );
  assert.deepEqual(
    connection.messages.find((message) => message.id === 77 && message.result),
    { id: 77, result: { decision: "accept" } },
  );

  await client.rejectServerRequest(78, "nope", -32000);
  await waitFor(() =>
    connection.messages.some((message) => message.id === 78 && message.error),
  );
  assert.deepEqual(
    connection.messages.find((message) => message.id === 78 && message.error),
    { id: 78, error: { code: -32000, message: "nope" } },
  );
});

test("remote client rejects pending requests and emits exit/status when the socket closes", async (t) => {
  const fake = echoServer({
    onRequest() {
      return true; // never answer, so the request stays pending
    },
  });
  const port = await fake.listen();
  t.after(() => fake.close());
  const client = new RemoteAppServerClient({
    threadId: "cloud-2",
    wsUrl: `ws://127.0.0.1:${port}`,
    authToken: "ticket",
    autoStart: false,
  });
  const exits = [];
  const statuses = [];
  client.on("exit", (facts) => exits.push(facts));
  client.on("status", (status) => statuses.push(status));
  await client.start();
  await client.ready();

  const pending = client.request("thread/input", { threadId: "cloud-2" });
  await waitFor(() =>
    fake.connections[0].messages.some((message) => message.method === "thread/input"),
  );
  fake.connections[0].close(1000, "server closing");
  await assert.rejects(pending, (error) => {
    assert.equal(error.connectionCode, "connection_closed");
    return true;
  });
  await waitFor(() => exits.length === 1);
  assert.equal(exits[0].expected, false);
  assert.equal(exits[0].remote, true);
  assert.equal(exits[0].threadId, "cloud-2");
  assert.equal(client.status.connected, false);
  assert.ok(statuses.some((status) => status.connected === false));
});

test("remote client fails typed when the upgrade is rejected", async (t) => {
  const fake = startFakeWebSocketServer({
    onReject(_request, socket) {
      return rejectUpgrade(socket, 401, "Unauthorized");
    },
  });
  const port = await fake.listen();
  t.after(() => fake.close());
  const client = new RemoteAppServerClient({
    threadId: "cloud-3",
    wsUrl: `ws://127.0.0.1:${port}`,
    authToken: "expired",
    autoStart: false,
  });
  const exits = [];
  client.on("exit", (facts) => exits.push(facts));
  await client.start();
  await assert.rejects(client.ready(), (error) => {
    assert.ok(["connection_closed", "unauthorized", "connect_failed"].includes(error.connectionCode));
    return true;
  });
  await waitFor(() => exits.length === 1);
  assert.equal(client.status.connected, false);
});

test("remote client stop closes the socket without an unexpected exit", async (t) => {
  const fake = echoServer();
  const port = await fake.listen();
  t.after(() => fake.close());
  const client = new RemoteAppServerClient({
    threadId: "cloud-4",
    wsUrl: `ws://127.0.0.1:${port}`,
    authToken: "ticket",
    autoStart: false,
  });
  await client.start();
  await client.ready();
  await client.stop("done");
  assert.equal(client.status.connected, false);
  await assert.rejects(client.request("thread/read", { threadId: "cloud-4" }));
});

test("remote client surfaces JSON-RPC errors with the same shape as the local client", async (t) => {
  const fake = echoServer({
    onRequest(conn, message) {
      if (message.method === "thread/read") {
        conn.sendJson({
          id: message.id,
          error: { code: -32602, message: "unknown thread" },
        });
        return true;
      }
      return false;
    },
  });
  const port = await fake.listen();
  t.after(() => fake.close());
  const client = new RemoteAppServerClient({
    threadId: "cloud-5",
    wsUrl: `ws://127.0.0.1:${port}`,
    authToken: "ticket",
    autoStart: false,
  });
  await client.start();
  await client.ready();
  await assert.rejects(client.request("thread/read", { threadId: "cloud-5" }), (error) => {
    assert.equal(error.rpcCode, -32602);
    assert.equal(error.rpcMessage, "unknown thread");
    assert.match(error.message, /remote app-server request failed/);
    return true;
  });
});

test("remote client rejects ready once and closes the socket on initialize timeout", async (t) => {
  const fake = startFakeWebSocketServer({
    onConnection(connection) {
      connection.onMessage((message) => {
        // Never answer `initialize`, so the client times out.
        if (message.method === "initialize") {
          return;
        }
        if (typeof message.method === "string" && message.id !== undefined) {
          connection.sendJson({ id: message.id, result: {} });
        }
      });
    },
  });
  const port = await fake.listen();
  t.after(() => fake.close());
  const client = new RemoteAppServerClient({
    threadId: "cloud-6",
    wsUrl: `ws://127.0.0.1:${port}`,
    authToken: "ticket",
    autoStart: false,
    initializeTimeoutMs: 40,
  });
  await client.start();
  await assert.rejects(client.ready(), (error) => {
    assert.equal(error.connectionCode, "initialize_timeout");
    return true;
  });
  assert.equal(client.initialized, false);
  await waitFor(() => !client.status.connected);
});
