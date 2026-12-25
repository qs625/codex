import test from "node:test";
import assert from "node:assert/strict";

import {
  createWebCloudThreadClient,
  type WebCloudThreadEvent,
  type WebSocketConstructor,
  type WebSocketLike,
} from "./webCloudThreadClient";

const BROWSER_WEBSOCKET_TYPE_ERROR =
  "Failed to construct 'WebSocket': Please use the 'new' operator, this DOM object constructor cannot be called as a function.";

class FakeSocket implements WebSocketLike {
  readyState = 0;
  sent: string[] = [];
  listeners = new Map<string, Array<(event: any) => void>>();
  closed: { code?: number; reason?: string } | null = null;

  constructor(public url: string) {}

  send(data: string) {
    this.sent.push(data);
  }

  close(code?: number, reason?: string) {
    this.closed = { code, reason };
    this.readyState = 3;
    this.emit("close", { code, reason });
  }

  addEventListener(type: string, listener: (event: any) => void) {
    const list = this.listeners.get(type) ?? [];
    list.push(listener);
    this.listeners.set(type, list);
  }

  emit(type: string, event: any) {
    for (const listener of this.listeners.get(type) ?? []) listener(event);
  }

  open() {
    this.readyState = 1;
    this.emit("open", {});
  }

  receive(message: unknown) {
    this.emit("message", { data: JSON.stringify(message) });
  }
}

/// Browser-like `WebSocket` constructor: it must be invoked with `new`; calling
/// it as a plain function throws the same `TypeError` the DOM constructor does.
function browserLikeWebSocket(sockets: FakeSocket[]): WebSocketConstructor {
  const Ctor = function (url: string) {
    if (!new.target) throw new TypeError(BROWSER_WEBSOCKET_TYPE_ERROR);
    const socket = new FakeSocket(url);
    sockets.push(socket);
    return socket;
  };
  return Ctor as unknown as WebSocketConstructor;
}

function setup() {
  const sockets: FakeSocket[] = [];
  const events: WebCloudThreadEvent[] = [];
  const statuses: Array<{ threadId: string; connected: boolean; reason?: string | null }> = [];
  const client = createWebCloudThreadClient({
    wsUrlFor: (threadId) => `ws://example.test/api/instances/${threadId}/ws`,
    webSocketFactory: browserLikeWebSocket(sockets),
    onEvent: (event) => events.push(event),
    onConnectionStatus: (status) => statuses.push(status),
    connectTimeoutMs: 100,
    initializeTimeoutMs: 100,
  });
  return { client, sockets, events, statuses };
}

async function handshake(socket: FakeSocket) {
  socket.open();
  const initialize = JSON.parse(socket.sent[0]);
  assert.equal(initialize.method, "initialize");
  assert.equal(initialize.params.capabilities.experimentalApi, true);
  socket.receive({ id: initialize.id, result: { ok: true } });
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(JSON.parse(socket.sent[1]).method, "initialized");
}

test("connect performs the initialize/initialized handshake and reuses an open connection", async () => {
  const { client, sockets, statuses } = setup();
  const pending = client.connect("thread-1");
  assert.equal(sockets.length, 1);
  assert.equal(sockets[0].url, "ws://example.test/api/instances/thread-1/ws");
  await handshake(sockets[0]);
  const result = await pending;
  assert.deepEqual(result, { ok: true, threadId: "thread-1", connected: true });

  const reused = await client.connect("thread-1");
  assert.equal(reused.reused, true);
  assert.equal(sockets.length, 1);
  assert.ok(statuses.some((s) => s.connected && s.threadId === "thread-1"));
});

test("request/response round trip matches ids and maps JSON-RPC errors", async () => {
  const { client, sockets } = setup();
  const connecting = client.connect("thread-1");
  await handshake(sockets[0]);
  await connecting;

  const readPromise = client.request("thread-1", "thread/read", { threadId: "thread-1", includeTurns: true });
  const sent = JSON.parse(sockets[0].sent[sockets[0].sent.length - 1]);
  assert.equal(sent.method, "thread/read");
  sockets[0].receive({ id: sent.id, result: { thread: { id: "thread-1" } } });
  assert.deepEqual(await readPromise, { thread: { id: "thread-1" } });

  const failing = client.request("thread-1", "thread/read", {});
  const failingSent = JSON.parse(sockets[0].sent[sockets[0].sent.length - 1]);
  sockets[0].receive({ id: failingSent.id, error: { code: -32600, message: "bad" } });
  await assert.rejects(failing, /remote app-server request failed \(-32600\): bad/);
});

test("notifications are enveloped with the thread id and remote flag", async () => {
  const { client, sockets, events } = setup();
  const connecting = client.connect("thread-9");
  await handshake(sockets[0]);
  await connecting;

  sockets[0].receive({ method: "turn/started", params: { threadId: "thread-9", turn: { id: "t1" } } });
  const envelope = events.find((event) => event.type === "notification");
  assert.ok(envelope && envelope.type === "notification");
  assert.equal(envelope.threadId, "thread-9");
  assert.equal(envelope.remote, true);
  assert.equal(envelope.notification.method, "turn/started");
});

test("server requests are wrapped with remote:<threadId>:<id> and respond maps back", async () => {
  const { client, sockets, events } = setup();
  const connecting = client.connect("thread-2");
  await handshake(sockets[0]);
  await connecting;

  sockets[0].receive({
    id: 7,
    method: "item/commandExecution/requestApproval",
    params: { threadId: "thread-2" },
  });
  const request = events.find((event) => event.type === "request");
  assert.ok(request && request.type === "request");
  assert.equal(request.request.id, "remote:thread-2:7");
  assert.equal(request.threadId, "thread-2");
  assert.equal(request.remote, true);

  const responded = await client.respondToServerRequest("remote:thread-2:7", { decision: "accept" });
  assert.equal(responded, true);
  const reply = JSON.parse(sockets[0].sent[sockets[0].sent.length - 1]);
  assert.deepEqual(reply, { id: 7, result: { decision: "accept" } });

  // A stale id must not be answered twice.
  assert.equal(await client.respondToServerRequest("remote:thread-2:7", {}), false);
});

test("serverRequest/resolved rewrites the original request id to the wrapped id", async () => {
  const { client, sockets, events } = setup();
  const connecting = client.connect("thread-3");
  await handshake(sockets[0]);
  await connecting;

  sockets[0].receive({ id: 11, method: "mcpServer/elicitation/request", params: { threadId: "thread-3" } });
  sockets[0].receive({ method: "serverRequest/resolved", params: { threadId: "thread-3", requestId: 11 } });
  const resolved = events.find(
    (event) => event.type === "notification" && event.notification.method === "serverRequest/resolved",
  );
  assert.ok(resolved && resolved.type === "notification");
  assert.equal((resolved.notification.params as any).requestId, "remote:thread-3:11");
});

test("a close event rejects pending requests and reports a disconnected status", async () => {
  const { client, sockets, statuses } = setup();
  const connecting = client.connect("thread-4");
  await handshake(sockets[0]);
  await connecting;

  const pending = client.request("thread-4", "thread/read", {});
  sockets[0].close(4401, "unauthorized");
  await assert.rejects(pending, /unauthorized/);
  assert.ok(statuses.some((s) => s.threadId === "thread-4" && s.connected === false));
  assert.deepEqual(client.status().threadIds, []);
});

test("request reconnects a thread that has no open connection", async () => {
  const { client, sockets } = setup();
  const pending = client.request("thread-6", "thread/read", { threadId: "thread-6" });
  assert.equal(sockets.length, 1);
  await handshake(sockets[0]);
  await new Promise((resolve) => setTimeout(resolve, 0));
  const sent = JSON.parse(sockets[0].sent[sockets[0].sent.length - 1]);
  assert.equal(sent.method, "thread/read");
  sockets[0].receive({ id: sent.id, result: { thread: { id: "thread-6" } } });
  assert.deepEqual(await pending, { thread: { id: "thread-6" } });
});

test("disconnect closes the socket and clears the registry", async () => {
  const { client, sockets } = setup();
  const connecting = client.connect("thread-5");
  await handshake(sockets[0]);
  await connecting;
  const result = await client.disconnect("thread-5");
  assert.deepEqual(result, { ok: true, threadId: "thread-5", disconnected: true });
  assert.equal(sockets[0].closed?.code, 1000);
  assert.deepEqual(client.status().threadIds, []);
});

test("a request on a connection that closes before send rejects instead of hanging", async () => {
  const { client, sockets } = setup();
  const connecting = client.connect("thread-7");
  await handshake(sockets[0]);
  await connecting;
  sockets[0].readyState = 3;
  await assert.rejects(client.request("thread-7", "thread/read", {}), /connection is closed/);
});

test("browser-like fake rejects plain calls without new", () => {
  const sockets: FakeSocket[] = [];
  const Ctor = browserLikeWebSocket(sockets) as unknown as (url: string) => unknown;
  assert.throws(() => Ctor("ws://example.test/api/instances/thread-1/ws"), TypeError);
  assert.equal(sockets.length, 0);
});

test("default factory constructs the global WebSocket with new", async () => {
  const sockets: FakeSocket[] = [];
  const previous = Object.getOwnPropertyDescriptor(globalThis, "WebSocket");
  Object.defineProperty(globalThis, "WebSocket", {
    configurable: true,
    writable: true,
    value: browserLikeWebSocket(sockets),
  });
  try {
    const events: WebCloudThreadEvent[] = [];
    const client = createWebCloudThreadClient({
      wsUrlFor: (threadId) => `ws://example.test/api/instances/${threadId}/ws`,
      onEvent: (event) => events.push(event),
      connectTimeoutMs: 100,
      initializeTimeoutMs: 100,
    });
    const pending = client.connect("thread-global");
    assert.equal(sockets.length, 1);
    assert.equal(sockets[0].url, "ws://example.test/api/instances/thread-global/ws");
    await handshake(sockets[0]);
    const result = await pending;
    assert.deepEqual(result, { ok: true, threadId: "thread-global", connected: true });
  } finally {
    if (previous) Object.defineProperty(globalThis, "WebSocket", previous);
    else Reflect.deleteProperty(globalThis, "WebSocket");
  }
});
