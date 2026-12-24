import test from "node:test";
import assert from "node:assert/strict";

import {
  createCloudThreadConnectionController,
  type CloudThreadBridge,
  type CloudThreadConnectionSnapshot,
} from "./cloudThreadConnectionController";

function fakeBridge(overrides: Partial<CloudThreadBridge> = {}) {
  const calls: string[] = [];
  const bridge: CloudThreadBridge = {
    cloudStatus: async () => {
      calls.push("cloudStatus");
      return { threadIds: [], connections: [] };
    },
    connectCloudThread: async (threadId) => {
      calls.push(`connect:${threadId}`);
      return { ok: true, threadId, connected: true };
    },
    disconnectCloudThread: async (threadId) => {
      calls.push(`disconnect:${threadId}`);
      return { ok: true, threadId, disconnected: true };
    },
    ...overrides,
  };
  return { bridge, calls };
}

function controllerWith(bridge: CloudThreadBridge, now = () => 1234) {
  const snapshots: CloudThreadConnectionSnapshot[] = [];
  const controller = createCloudThreadConnectionController({
    bridge,
    now,
    onChange: (snapshot) => snapshots.push(snapshot),
  });
  return { controller, snapshots };
}

test("connect moves unconnected -> connecting -> connected and records thread id", async () => {
  const { bridge, calls } = fakeBridge();
  const { controller, snapshots } = controllerWith(bridge);
  const outcome = await controller.connect("cloud-1");
  assert.equal(outcome.ok, true);
  assert.deepEqual(calls, ["connect:cloud-1"]);
  assert.equal(controller.connectionFor("cloud-1").status, "connected");
  assert.equal(controller.connectionFor("cloud-1").connectedAt, 1234);
  assert.deepEqual(controller.getSnapshot().threadIds, ["cloud-1"]);
  assert.equal(snapshots[0].connections["cloud-1"].status, "connecting");
  assert.equal(snapshots.at(-1)?.connections["cloud-1"].status, "connected");
});

test("a connect failure keeps a typed reason and allows a retry", async () => {
  const { bridge } = fakeBridge({
    connectCloudThread: async () => ({ ok: false, code: "unreachable", message: "network down" }),
  });
  const { controller } = controllerWith(bridge);
  const outcome = await controller.connect("cloud-1");
  assert.equal(outcome.ok, false);
  assert.equal(outcome.code, "unreachable");
  const state = controller.connectionFor("cloud-1");
  assert.equal(state.status, "failed");
  assert.equal(state.reason, "unreachable");
  // Retry is allowed: a second connect runs again.
  const retry = await controller.connect("cloud-1");
  assert.equal(retry.ok, false);
  assert.equal(state.status, "failed");
});

test("a connect already in flight is not started twice", async () => {
  let resolveConnect: (value: { ok: boolean; code?: string }) => void = () => {};
  const pending = new Promise<{ ok: boolean; code?: string }>((resolve) => {
    resolveConnect = resolve;
  });
  const calls: string[] = [];
  const { bridge } = fakeBridge({
    connectCloudThread: async (threadId) => {
      calls.push(threadId);
      return pending;
    },
  });
  const { controller } = controllerWith(bridge);
  const first = controller.connect("cloud-1");
  const second = controller.connect("cloud-1");
  resolveConnect({ ok: true });
  const [a, b] = await Promise.all([first, second]);
  assert.equal(a.ok, true);
  assert.equal(b.ok, true);
  assert.deepEqual(calls, ["cloud-1"]);
});

test("a connection lost event disconnects without clearing state or auto-reconnecting", async () => {
  const { bridge, calls } = fakeBridge();
  const { controller } = controllerWith(bridge);
  await controller.connect("cloud-1");
  controller.handleConnectionEvent({
    threadId: "cloud-1",
    connected: false,
    reason: "connection closed",
  });
  const state = controller.connectionFor("cloud-1");
  assert.equal(state.status, "disconnected");
  assert.equal(state.reason, "connection closed");
  assert.deepEqual(controller.getSnapshot().threadIds, []);
  // No automatic reconnect: no extra connect call happened.
  assert.deepEqual(calls, ["connect:cloud-1"]);

  // User-initiated retry reconnects.
  const retry = await controller.connect("cloud-1");
  assert.equal(retry.ok, true);
  assert.equal(controller.connectionFor("cloud-1").status, "connected");
  assert.deepEqual(calls, ["connect:cloud-1", "connect:cloud-1"]);
});

test("logout disconnects every known cloud thread and clears connection state", async () => {
  const { bridge, calls } = fakeBridge({
    cloudStatus: async () => ({
      threadIds: ["cloud-1", "cloud-2"],
      connections: [{ threadId: "cloud-1", connected: true }],
    }),
  });
  const { controller } = controllerWith(bridge);
  await controller.refreshStatus();
  await controller.connect("cloud-2");
  calls.length = 0;
  await controller.disconnectAll();
  assert.deepEqual(controller.getSnapshot(), { connections: {}, threadIds: [] });
  assert.ok(calls.includes("disconnect:cloud-1"));
  assert.ok(calls.includes("disconnect:cloud-2"));
});

test("refreshStatus merges main-process connections and thread ids", async () => {
  const { bridge } = fakeBridge({
    cloudStatus: async () => ({
      threadIds: ["cloud-1"],
      connections: [{ threadId: "cloud-1", connected: true }],
    }),
  });
  const { controller } = controllerWith(bridge);
  await controller.refreshStatus();
  assert.equal(controller.connectionFor("cloud-1").status, "connected");
  assert.deepEqual(controller.getSnapshot().threadIds, ["cloud-1"]);
});

test("disconnect clears a single thread without touching others", async () => {
  const { bridge, calls } = fakeBridge();
  const { controller } = controllerWith(bridge);
  await controller.connect("cloud-1");
  await controller.connect("cloud-2");
  calls.length = 0;
  await controller.disconnect("cloud-1");
  assert.deepEqual(calls, ["disconnect:cloud-1"]);
  assert.equal(controller.getSnapshot().connections["cloud-1"], undefined);
  assert.equal(controller.connectionFor("cloud-2").status, "connected");
  assert.deepEqual(controller.getSnapshot().threadIds, ["cloud-2"]);
});

test("missing bridge methods fail typed instead of throwing", async () => {
  const { controller } = controllerWith({});
  const outcome = await controller.connect("cloud-1");
  assert.equal(outcome.ok, false);
  assert.equal(outcome.code, "unreachable");
  assert.equal(controller.connectionFor("cloud-1").status, "failed");
  assert.equal((await controller.connect("  ")).code, "invalid_thread_id");
  await controller.disconnectAll();
  await controller.refreshStatus();
  await controller.disconnect("cloud-1");
});

test("a connect that resolves after logout is dropped instead of resurrecting the thread", async () => {
  let resolveConnect: (value: { ok: boolean; threadId: string; connected: boolean }) => void =
    () => {};
  const pending = new Promise<{ ok: boolean; threadId: string; connected: boolean }>(
    (resolve) => {
      resolveConnect = resolve;
    },
  );
  const { bridge } = fakeBridge({
    connectCloudThread: async () => pending,
  });
  const { controller } = controllerWith(bridge);

  const connectPromise = controller.connect("cloud-1");
  // While the connect is in flight, the user logs out.
  await controller.disconnectAll();
  resolveConnect({ ok: true, threadId: "cloud-1", connected: true });

  const outcome = await connectPromise;
  assert.equal(outcome.ok, false);
  assert.equal(outcome.code, "stale");
  assert.deepEqual(controller.getSnapshot(), { connections: {}, threadIds: [] });
  // After logout the map is empty, so the thread reads as the initial state.
  assert.equal(controller.connectionFor("cloud-1").status, "unconnected");
});

test("a connect failure that lands after logout does not repopulate connection state", async () => {
  let resolveConnect: (value: { ok: boolean; code: string }) => void = () => {};
  const pending = new Promise<{ ok: boolean; code: string }>((resolve) => {
    resolveConnect = resolve;
  });
  const { bridge } = fakeBridge({ connectCloudThread: async () => pending });
  const { controller } = controllerWith(bridge);

  const connectPromise = controller.connect("cloud-1");
  await controller.disconnectAll();
  resolveConnect({ ok: false, code: "connect_failed" });

  const outcome = await connectPromise;
  assert.equal(outcome.code, "stale");
  assert.deepEqual(controller.getSnapshot(), { connections: {}, threadIds: [] });
});

test("a disconnect that resolves after logout leaves the cleared state alone", async () => {
  let resolveDisconnect: (value: { ok: boolean; threadId: string; disconnected: boolean }) => void =
    () => {};
  const pending = new Promise<{ ok: boolean; threadId: string; disconnected: boolean }>(
    (resolve) => {
      resolveDisconnect = resolve;
    },
  );
  // Only the explicit disconnect call hangs; the logout sweep must not wait on
  // the same pending promise or the test would deadlock.
  let firstCloud1Disconnect = true;
  const { bridge } = fakeBridge({
    disconnectCloudThread: async (threadId) => {
      if (threadId === "cloud-1" && firstCloud1Disconnect) {
        firstCloud1Disconnect = false;
        return pending;
      }
      return { ok: true, threadId, disconnected: true };
    },
  });
  const { controller } = controllerWith(bridge);
  await controller.connect("cloud-1");
  await controller.connect("cloud-2");

  const disconnectPromise = controller.disconnect("cloud-1");
  await controller.disconnectAll();
  resolveDisconnect({ ok: true, threadId: "cloud-1", disconnected: true });
  await disconnectPromise;

  assert.deepEqual(controller.getSnapshot(), { connections: {}, threadIds: [] });
});
