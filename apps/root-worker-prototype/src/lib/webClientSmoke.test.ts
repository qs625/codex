import test from "node:test";
import assert from "node:assert/strict";

// Web client "no local state" smoke test: the browser bridge + cloud agent
// adapter + connection controller together, without any Electron main process
// or local workspace. Covers the happy path and the three failure shapes the
// web client must surface: 401 (login required), a dropped socket, and an
// expired/stopped instance.

import { createWebBridge } from "./webBridge";
import { createCloudAgentBridgeApi } from "./cloudAgentBridge";
import { createCloudThreadConnectionController } from "./cloudThreadConnectionController";
import { resolveCloudThreadRowState } from "./cloudThreadConnection";
import type { CloudAgentRow } from "./cloudAgent";
import { subscribeCloudAuthStatus } from "./useCloudAuthStatus";

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

type Call = { url: string; init?: RequestInit };

const BROWSER_WEBSOCKET_TYPE_ERROR =
  "Failed to construct 'WebSocket': Please use the 'new' operator, this DOM object constructor cannot be called as a function.";

class FakeSocket {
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
function browserLikeWebSocket(sockets: FakeSocket[]) {
  const Ctor = function (url: string) {
    if (!new.target) throw new TypeError(BROWSER_WEBSOCKET_TYPE_ERROR);
    const socket = new FakeSocket(url);
    sockets.push(socket);
    return socket;
  };
  return Ctor as unknown as new (url: string) => FakeSocket;
}

function installFakeWindow(codexDesktop?: unknown) {
  const listeners = new Map<string, Set<(event: any) => void>>();
  const fakeWindow: any = {
    location: { protocol: "https:", host: "console.example", pathname: "/morpheus/app/", assign() {} },
    codexDesktop,
    addEventListener(type: string, listener: (event: any) => void) {
      const set = listeners.get(type) ?? new Set();
      set.add(listener);
      listeners.set(type, set);
    },
    removeEventListener(type: string, listener: (event: any) => void) {
      listeners.get(type)?.delete(listener);
    },
    dispatchEvent(event: { type: string }) {
      for (const listener of listeners.get(event.type) ?? []) listener(event);
      return true;
    },
    setTimeout,
    clearTimeout,
  };
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", { configurable: true, value: fakeWindow });
  return {
    fakeWindow,
    restore() {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    },
  };
}

function setup(handler: (call: Call) => Promise<Response> | Response) {
  const calls: Call[] = [];
  const sockets: FakeSocket[] = [];
  const events: any[] = [];
  const { bridge, threadClient } = createWebBridge({
    controlBase: "/morpheus/",
    loginUrl: "/morpheus/login",
    fetchImpl: async (url, init) => {
      const call = { url, init };
      calls.push(call);
      return handler(call);
    },
    webSocketFactory: browserLikeWebSocket(sockets),
  });
  bridge.subscribe((payload: any) => events.push(payload));
  return { bridge: bridge as any, threadClient, calls, sockets, events };
}

async function handshake(socket: FakeSocket) {
  socket.open();
  const initialize = JSON.parse(socket.sent[0]);
  assert.equal(initialize.method, "initialize");
  socket.receive({ id: initialize.id, result: { ok: true } });
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(JSON.parse(socket.sent[1]).method, "initialized");
}

test("web happy path: cloudStatus -> instances -> connect -> readThread -> sendMessage with no local state", async () => {
  const window = installFakeWindow();
  const { bridge, calls, sockets } = setup((call) => {
    if (call.url === "/morpheus/api/me") {
      return jsonResponse({ ok: true, username: "web-user" });
    }
    if (call.url === "/morpheus/api/instances") {
      return jsonResponse({
        ok: true,
        instances: [{ thread_id: "thread-1", name: "Cloud", status: "running" }],
      });
    }
    return jsonResponse({ ok: true });
  });
  try {
    // No local state: the bootstrap stub reports an empty workspace and no
    // local threads, and every local-only capability degrades cleanly.
    const bootstrap = await bridge.bootstrap();
    assert.equal(bootstrap.workspace, "");
    assert.deepEqual(bootstrap.threads, []);
    assert.deepEqual(await bridge.listSkills(), { skills: [], errors: [] });

    // The cloud auth + list path is the only source of state.
    const status = await bridge.cloudStatus();
    assert.equal(status.loggedIn, true);
    assert.equal(status.username, "web-user");

    const api = createCloudAgentBridgeApi(bridge as any);
    const listed = await api.listInstances();
    assert.equal(listed.ok, true);
    if (listed.ok) {
      assert.deepEqual(listed.data.map((row) => row.threadId), ["thread-1"]);
      assert.equal(listed.data[0]?.status, "running");
    }

    // Connect through the connection controller (the App's path).
    const controller = createCloudThreadConnectionController({ bridge: bridge as any });
    const connecting = controller.connect("thread-1");
    assert.equal(sockets[0]?.url, "wss://console.example/morpheus/api/instances/thread-1/ws");
    await handshake(sockets[0]);
    const outcome = await connecting;
    assert.deepEqual(outcome, { ok: true });
    assert.equal(controller.connectionFor("thread-1").status, "connected");

    // Read + send go over the same socket as JSON-RPC.
    const readPromise = bridge.readThread("thread-1", true);
    const readSent = JSON.parse(sockets[0].sent[sockets[0].sent.length - 1]);
    assert.equal(readSent.method, "thread/read");
    sockets[0].receive({
      id: readSent.id,
      result: { thread: { id: "thread-1", turns: [] } },
    });
    const read = await readPromise;
    assert.equal(read.thread.id, "thread-1");

    const sendPromise = bridge.sendMessage({ threadId: "thread-1", text: "hello" });
    const sendSent = JSON.parse(sockets[0].sent[sockets[0].sent.length - 1]);
    assert.equal(sendSent.method, "thread/input");
    assert.equal(sendSent.params.threadId, "thread-1");
    assert.deepEqual(sendSent.params.input, [
      { type: "text", text: "hello", text_elements: [] },
    ]);
    sockets[0].receive({ id: sendSent.id, result: { turn: null } });
    await sendPromise;

    // The list route was read with the same-origin session cookie.
    const instancesCall = calls.find((call) => call.url === "/morpheus/api/instances");
    assert.equal(instancesCall?.init?.credentials, "same-origin");
  } finally {
    window.restore();
  }
});

test("web 401 on an API call flips the auth store to signed out and reports login_required", async () => {
  let meStatus = 200;
  let meCalls = 0;
  const { bridge } = setup((call) => {
    if (call.url === "/morpheus/api/me") {
      meCalls += 1;
      return meStatus === 200
        ? jsonResponse({ ok: true, username: "web-user" })
        : jsonResponse({ ok: false, code: "unauthorized" }, 401);
    }
    return jsonResponse({ ok: false, code: "unauthorized" }, 401);
  });
  const window = installFakeWindow(bridge);
  const states: string[] = [];
  const unsubscribe = subscribeCloudAuthStatus(() => states.push("changed"));
  try {
    // The subscriber's initial refresh (one /api/me read) starts signed in.
    await new Promise((resolve) => setTimeout(resolve, 0));
    const signedIn = await bridge.cloudStatus();
    assert.equal(signedIn.loggedIn, true);
    meStatus = 401;
    const before = meCalls;

    const failed = await bridge.listCloudAgentInstances();
    assert.equal(failed.ok, false);
    assert.equal(failed.code, "login_required");
    assert.equal(failed.status, 401);
    await new Promise((resolve) => setTimeout(resolve, 0));

    // The bridge broadcast triggers exactly one /api/me re-read; that read
    // must not broadcast again (an expired session would otherwise loop).
    assert.equal(meCalls, before + 1);
    const after = await bridge.cloudStatus();
    assert.equal(after.loggedIn, false);
    assert.equal(after.username, null);
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(meCalls, before + 2);
    assert.ok(states.length > 0);
  } finally {
    unsubscribe();
    window.restore();
  }
});

test("web socket close reports disconnected with a typed reason and rejects the pending request", async () => {
  const window = installFakeWindow();
  const { bridge, sockets, events } = setup(() => jsonResponse({ ok: true }));
  try {
    const connecting = bridge.connectCloudThread("thread-2");
    await handshake(sockets[0]);
    await connecting;

    const pending = bridge.readThread("thread-2", true);
    sockets[0].close(1006, "connection closed");
    await assert.rejects(pending, /connection closed/);

    const changes = events.filter(
      (event) =>
        event.type === "notification" &&
        event.notification?.method === "cloud/threadConnection/changed",
    );
    const changed = changes.find((event) => event.notification.params.connected === false);
    assert.ok(changed, "a disconnected status notification must be emitted");
    assert.equal(changed.notification.params.threadId, "thread-2");
    assert.equal(changed.notification.params.connected, false);
    assert.equal(changed.notification.params.reason, "connection closed");

    // A request after the close reconnects instead of hanging.
    const reconnect = bridge.readThread("thread-2", true);
    assert.equal(sockets.length, 2);
    await handshake(sockets[1]);
    const sent = JSON.parse(sockets[1].sent[sockets[1].sent.length - 1]);
    sockets[1].receive({ id: sent.id, result: { thread: { id: "thread-2", turns: [] } } });
    const read = await reconnect;
    assert.equal(read.thread.id, "thread-2");
  } finally {
    window.restore();
  }
});

test("web unauthorized socket close (expired session) maps to unauthorized and refreshes auth", async () => {
  const window = installFakeWindow();
  let meStatus = 200;
  const { bridge, sockets, events } = setup((call) => {
    if (call.url === "/morpheus/api/me") {
      return meStatus === 200
        ? jsonResponse({ ok: true, username: "web-user" })
        : jsonResponse({ ok: false, code: "unauthorized" }, 401);
    }
    return jsonResponse({ ok: true });
  });
  try {
    const connecting = bridge.connectCloudThread("thread-3");
    sockets[0].open();
    const initialize = JSON.parse(sockets[0].sent[0]);
    meStatus = 401;
    sockets[0].close(4401, "unauthorized");
    const outcome = await connecting;
    assert.equal(outcome.ok, false);
    assert.equal(outcome.code, "unauthorized");
    await new Promise((resolve) => setTimeout(resolve, 0));
    const status = await bridge.cloudStatus();
    assert.equal(status.loggedIn, false);
    const changed = events.find(
      (event) =>
        event.type === "notification" &&
        event.notification?.method === "cloud/threadConnection/changed",
    );
    assert.equal(changed?.notification.params.reason, "unauthorized");
    void initialize;
  } finally {
    window.restore();
  }
});

test("web stopped/expired instance is read-only: connect is not attempted and the composer is blocked", async () => {
  const window = installFakeWindow();
  const { bridge, sockets } = setup(() => jsonResponse({ ok: true }));
  try {
    const row: CloudAgentRow = {
      threadId: "thread-4",
      name: "Stopped",
      status: "stopped",
      statusLabel: "stopped",
      errorMessage: "",
    };
    const state = resolveCloudThreadRowState({
      row,
      connection: undefined,
      loggedIn: true,
    });
    assert.equal(state.readOnly, true);
    assert.equal(state.canSend, false);
    assert.equal(state.canRetry, false);
    assert.equal(sockets.length, 0);

    // No thread selected: the web client has no local catalog to fall back to,
    // so it reports an empty list instead of a local app-server error.
    assert.deepEqual(await bridge.listModels(null), { data: [] });
    // A cloud thread whose socket was closed (expired instance) rejects its
    // catalog request instead of borrowing the local app-server's models.
    const connecting = bridge.connectCloudThread("thread-4");
    await handshake(sockets[0]);
    await connecting;
    sockets[0].readyState = 3;
    await assert.rejects(bridge.listModels("thread-4"), /connection is closed/);
  } finally {
    window.restore();
  }
});
