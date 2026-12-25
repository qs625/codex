import test from "node:test";
import assert from "node:assert/strict";

import { normalizeRow } from "../cloudAgent";
import type {
  CloudAgentIpcBridge,
  CloudAgentRow,
  CloudProvider,
  CloudServer,
  CloudThreadBridge,
  CloudThreadConnectionEvent,
  CloudThreadRpc,
} from "./contracts";
import type { WebBridgeCloudContractConformance } from "../webBridge";
import type { WebCloudThreadClient } from "../webCloudThreadClient";

// Compile-time conformance: the browser bridge and the Electron preload
// surface must both satisfy the shared cloud contracts. These aliases are
// `true` while that holds; `tsc --noEmit` fails otherwise.
const webBridgeConformance: WebBridgeCloudContractConformance = true;
type PreloadCloudContractConformance = Window["codexDesktop"] extends CloudAgentIpcBridge &
  CloudThreadBridge
  ? true
  : never;
const preloadConformance: PreloadCloudContractConformance = true;
type WebThreadRpcConformance = WebCloudThreadClient extends CloudThreadRpc ? true : never;
const webThreadRpcConformance: WebThreadRpcConformance = true;

test("cloud contracts: existing bridges still satisfy the shared contract", () => {
  assert.equal(webBridgeConformance, true);
  assert.equal(preloadConformance, true);
  assert.equal(webThreadRpcConformance, true);
});

test("cloud row normalization keeps server ownership when the center reports it", () => {
  const snake = normalizeRow({
    thread_id: "thread-1",
    status: "running",
    server_id: " server-a ",
    server_label: "Server A",
  });
  assert.equal(snake.serverId, "server-a");
  assert.equal(snake.serverLabel, "Server A");

  const camel = normalizeRow({
    threadId: "thread-2",
    status: "running",
    serverId: "server-b",
    serverLabel: "Server B",
  });
  assert.equal(camel.serverId, "server-b");
  assert.equal(camel.serverLabel, "Server B");

  // Blank values degrade to absent, never an empty string.
  const blank = normalizeRow({
    thread_id: "thread-3",
    status: "running",
    server_id: "   ",
    serverLabel: "",
  });
  assert.equal("serverId" in blank, false);
  assert.equal("serverLabel" in blank, false);
});

test("cloud row normalization stays byte-identical for single-server rows", () => {
  const row = normalizeRow({
    thread_id: "thread-1",
    status: "running",
    name: "客服助手",
    path: "/qs_bot",
  });
  assert.deepEqual(row, {
    threadId: "thread-1",
    spawnId: undefined,
    parentThreadId: null,
    path: "/qs_bot",
    parentPath: null,
    name: "客服助手",
    status: "running",
    statusLabel: "running",
    errorMessage: "",
  });
});

test("cloud provider contract is implementable without Node or Electron types", () => {
  const servers: CloudServer[] = [
    { serverId: "default", endpoint: "https://center.example", status: "online" },
  ];
  const events: CloudThreadConnectionEvent[] = [];
  const rows: CloudAgentRow[] = [];

  const provider: CloudProvider = {
    auth: {
      status: async () => ({ loggedIn: false, username: null }),
      login: async () => ({ ok: true, username: null }),
      logout: async () => ({ ok: true }),
    },
    catalog: {
      listServers: async () => servers,
      listInstances: async () => rows,
      getInstance: async (threadId) => ({
        threadId,
        status: "unknown",
        errorMessage: "",
      }),
      createInstance: async () => ({ threadId: "thread-new" }),
      deleteInstance: async (threadId) => ({ threadId }),
      resumeInstance: async (threadId) => ({ threadId, status: "pending" }),
      stopInstance: async (threadId) => ({ threadId, status: "stopped" }),
      botSetupStart: async () => ({ setupId: "setup-1", url: "https://bot.example" }),
      botSetupPoll: async () => ({ state: "pending", appId: "", warnings: [], message: "" }),
      listBuiltinModels: async () => [],
    },
    connections: {
      connect: async () => ({ ok: true }),
      disconnect: async () => {},
      status: async () => ({ threadIds: [], connections: [] }),
      onEvent: (cb) => {
        const event: CloudThreadConnectionEvent = { threadId: "thread-1", connected: true };
        events.push(event);
        cb(event);
        return () => {};
      },
    },
    threads: {
      request: async () => ({}),
      respondToServerRequest: async () => ({}),
      rejectServerRequest: async () => ({}),
    },
    projectTasks: {
      snapshot: async () => ({ ok: true, version: 0, projectPath: "/p", tasks: [] }),
      create: async () => ({ ok: false, error: { code: "unavailable", message: "stub" } }),
      subscribeChanged: () => () => {},
    },
    schedules: {
      subscribe: async () => ({ subscription_id: "sub-1" }),
      list: async () => ({ schedules: [] }),
      unsubscribe: async (subscriptionId) => ({ unsubscribed: true, subscriptionId }),
    },
  };

  // `terminal` is optional: providers without a terminal implementation are
  // valid and callers default to the thread RPC transport.
  assert.equal(provider.terminal, undefined);
  const off = provider.connections.onEvent(() => {});
  off();
  assert.equal(events.length, 1);
});
