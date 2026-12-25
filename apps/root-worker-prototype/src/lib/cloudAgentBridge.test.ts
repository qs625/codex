import test from "node:test";
import assert from "node:assert/strict";

import { createCloudAgentBridgeApi } from "./cloudAgentBridge";

test("deleteInstance maps a successful bridge delete to {threadId}", async () => {
  const calls: string[] = [];
  const api = createCloudAgentBridgeApi({
    deleteCloudAgentInstance: async (threadId) => {
      calls.push(threadId);
      return {
        ok: true,
        structured: { ok: true, threadId },
      };
    },
  });
  const result = await api.deleteInstance("thread/1");
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.deepEqual(result.data, { threadId: "thread/1" });
  }
  assert.deepEqual(calls, ["thread/1"]);
});

test("deleteInstance treats an idempotent missing row as success", async () => {
  const api = createCloudAgentBridgeApi({
    deleteCloudAgentInstance: async (threadId) => ({
      ok: true,
      structured: { ok: true, threadId },
    }),
  });
  const result = await api.deleteInstance("thread-gone");
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.equal(result.data.threadId, "thread-gone");
  }
});

test("deleteInstance keeps typed control-service failures (401 / 404)", async () => {
  const unauthorized = await createCloudAgentBridgeApi({
    deleteCloudAgentInstance: async () => ({
      ok: false,
      code: "login_required",
      message: "Sign in again",
    }),
  }).deleteInstance("thread-1");
  assert.equal(unauthorized.ok, false);
  if (!unauthorized.ok) {
    assert.equal(unauthorized.code, "login_required");
  }

  const notFound = await createCloudAgentBridgeApi({
    deleteCloudAgentInstance: async () => ({
      ok: false,
      code: "not_found",
      message: "not found",
      status: 404,
    }),
  }).deleteInstance("thread-1");
  assert.equal(notFound.ok, false);
  if (!notFound.ok) {
    assert.equal(notFound.code, "not_found");
    assert.equal(notFound.status, 404);
  }
});

test("failure status is preserved even when the control service omits a code", async () => {
  const result = await createCloudAgentBridgeApi({
    deleteCloudAgentInstance: async () => ({
      ok: false,
      status: 404,
    }),
  }).deleteInstance("thread-1");
  assert.equal(result.ok, false);
  if (!result.ok) {
    assert.equal(result.code, "unknown");
    assert.equal(result.status, 404);
  }
});

test("deleteInstance degrades to a typed failure when the bridge is missing", async () => {
  const result = await createCloudAgentBridgeApi({}).deleteInstance("thread-1");
  assert.equal(result.ok, false);
  if (!result.ok) {
    assert.equal(result.code, "invalid_response");
  }
});

test("resumeInstance maps a successful bridge resume to {threadId, status}", async () => {
  const calls: string[] = [];
  const api = createCloudAgentBridgeApi({
    resumeCloudAgentInstance: async (threadId) => {
      calls.push(threadId);
      return {
        ok: true,
        structured: { ok: true, threadId, status: "running" },
      };
    },
  });
  const result = await api.resumeInstance("thread/1");
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.deepEqual(result.data, {
      threadId: "thread/1",
      status: "running",
    });
  }
  assert.deepEqual(calls, ["thread/1"]);
});

test("resumeInstance preserves an already-running instance status", async () => {
  const api = createCloudAgentBridgeApi({
    resumeCloudAgentInstance: async (threadId) => ({
      ok: true,
      structured: { ok: true, threadId, status: "running" },
    }),
  });
  const result = await api.resumeInstance("thread-1");
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.equal(result.data.status, "running");
    assert.equal(result.data.threadId, "thread-1");
  }
});

test("resumeInstance keeps typed control-service failures (401 / 404)", async () => {
  const unauthorized = await createCloudAgentBridgeApi({
    resumeCloudAgentInstance: async () => ({
      ok: false,
      code: "login_required",
      message: "Sign in again",
    }),
  }).resumeInstance("thread-1");
  assert.equal(unauthorized.ok, false);
  if (!unauthorized.ok) {
    assert.equal(unauthorized.code, "login_required");
  }

  const notFound = await createCloudAgentBridgeApi({
    resumeCloudAgentInstance: async () => ({
      ok: false,
      code: "not_found",
      message: "not found",
    }),
  }).resumeInstance("thread-1");
  assert.equal(notFound.ok, false);
  if (!notFound.ok) {
    assert.equal(notFound.code, "not_found");
  }
});

test("resumeInstance degrades to a typed failure when the bridge is missing", async () => {
  const result = await createCloudAgentBridgeApi({}).resumeInstance("thread-1");
  assert.equal(result.ok, false);
  if (!result.ok) {
    assert.equal(result.code, "invalid_response");
  }
});

test("spawnInstance returns the created thread id and ignores other fields", async () => {
  const api = createCloudAgentBridgeApi({
    spawnCloudAgentInstance: async () => ({
      ok: true,
      structured: { threadId: "spawn-1", status: "pending" },
    }),
  });
  const result = await api.spawnInstance({ name: "客服助手", description: "" });
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.deepEqual(result.data, { threadId: "spawn-1" });
  }
});

test("spawnInstance accepts a snake_case thread id", async () => {
  const api = createCloudAgentBridgeApi({
    spawnCloudAgentInstance: async () => ({
      ok: true,
      structured: { thread_id: "thread-1" },
    }),
  });
  const result = await api.spawnInstance({ name: "客服助手", description: "" });
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.deepEqual(result.data, { threadId: "thread-1" });
  }
});

test("listBuiltinModels normalizes the passthrough proxy catalog and drops empty ids", async () => {
  const api = createCloudAgentBridgeApi({
    listCloudAgentBuiltinModels: async () => ({
      ok: true,
      structured: {
        object: "list",
        data: [
          {
            id: "trae-pro",
            display_name: "TRAE Pro",
            context_window: 128000,
            max_context_window: 256000,
          },
          { id: "trae-lite", displayName: "", contextWindow: null, maxContextWindow: null },
          { id: "   ", displayName: "broken" },
        ],
      },
    }),
  });
  const result = await api.listBuiltinModels();
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.deepEqual(result.data, [
      {
        id: "trae-pro",
        displayName: "TRAE Pro",
        contextWindow: 128000,
        maxContextWindow: 256000,
      },
      {
        id: "trae-lite",
        displayName: "trae-lite",
        contextWindow: null,
        maxContextWindow: null,
      },
    ]);
  }
});

test("listBuiltinModels keeps typed failures and degrades when the bridge is missing", async () => {
  const unauthorized = await createCloudAgentBridgeApi({
    listCloudAgentBuiltinModels: async () => ({
      ok: false,
      code: "login_required",
      message: "Sign in again",
    }),
  }).listBuiltinModels();
  assert.equal(unauthorized.ok, false);
  if (!unauthorized.ok) {
    assert.equal(unauthorized.code, "login_required");
  }

  const missing = await createCloudAgentBridgeApi({}).listBuiltinModels();
  assert.equal(missing.ok, false);
  if (!missing.ok) {
    assert.equal(missing.code, "unreachable");
  }
});

test("listBuiltinModels accepts models[], bare arrays and malformed payloads without inventing rows", async () => {
  const withBridge = (structured: unknown) =>
    createCloudAgentBridgeApi({
      listCloudAgentBuiltinModels: async () => ({ ok: true, structured }),
    }).listBuiltinModels();

  const modelsEnvelope = await withBridge({
    models: [
      { id: " m-1 ", displayName: "  Model 1  ", contextWindow: 0, maxContextWindow: 1024 },
    ],
  });
  assert.equal(modelsEnvelope.ok, true);
  if (modelsEnvelope.ok) {
    assert.deepEqual(modelsEnvelope.data, [
      { id: "m-1", displayName: "Model 1", contextWindow: 0, maxContextWindow: 1024 },
    ]);
  }

  const bareArray = await withBridge([
    { id: "a", contextWindow: Number.NaN },
    { id: "b", context_window: "128000" },
    { id: "c", display_name: "   " },
    null,
    "not-an-object",
  ]);
  assert.equal(bareArray.ok, true);
  if (bareArray.ok) {
    assert.deepEqual(bareArray.data, [
      { id: "a", displayName: "a", contextWindow: null, maxContextWindow: null },
      { id: "b", displayName: "b", contextWindow: null, maxContextWindow: null },
      { id: "c", displayName: "c", contextWindow: null, maxContextWindow: null },
    ]);
  }

  for (const payload of [{}, { data: "nope" }, { models: 1 }]) {
    const result = await withBridge(payload);
    assert.equal(result.ok, true);
    if (result.ok) {
      assert.deepEqual(result.data, []);
    }
  }

  for (const payload of [null, undefined]) {
    const result = await withBridge(payload);
    assert.equal(result.ok, false);
    if (!result.ok) {
      assert.equal(result.code, "invalid_response");
    }
  }
});

test("getInstance forwards the id and normalizes the poll payload", async () => {
  const calls: string[] = [];
  const api = createCloudAgentBridgeApi({
    getCloudAgentInstance: async (threadId) => {
      calls.push(threadId);
      return {
        ok: true,
        structured: {
          ok: true,
          threadId: "thread-real",
          spawnId: "spawn-1",
          status: "running",
        },
      };
    },
  });
  const result = await api.getInstance("spawn-1");
  assert.deepEqual(calls, ["spawn-1"]);
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.equal(result.data.threadId, "thread-real");
    assert.equal(result.data.status, "running");
  }
});

test("getInstance degrades to a typed failure when the bridge is missing and keeps typed errors", async () => {
  const missing = await createCloudAgentBridgeApi({}).getInstance("spawn-1");
  assert.equal(missing.ok, false);
  if (!missing.ok) {
    assert.equal(missing.code, "invalid_response");
  }
  const notFound = await createCloudAgentBridgeApi({
    getCloudAgentInstance: async () => ({
      ok: false,
      code: "not_found",
      message: "Unknown instance",
    }),
  }).getInstance("spawn-1");
  assert.equal(notFound.ok, false);
  if (!notFound.ok) {
    assert.equal(notFound.code, "not_found");
  }
});


test("listServers normalizes the control-plane host directory", async () => {
  const api = createCloudAgentBridgeApi({
    listCloudAgentServers: async () => ({
      ok: true,
      structured: {
        ok: true,
        servers: [
          {
            serverId: "default",
            endpoint: "https://center.example/morpheus",
            region: null,
            capacity: null,
            capabilities: ["sandbox"],
            status: "online",
          },
          {
            server_id: "host-b",
            endpoint: "https://host-b.example",
            region: "cn-east",
            capacity: 4,
            capabilities: ["sandbox", "terminal", 7],
            status: "draining",
          },
          { endpoint: "https://broken.example" },
        ],
      },
    }),
  });
  const result = await api.listServers();
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.deepEqual(result.data, [
      {
        serverId: "default",
        endpoint: "https://center.example/morpheus",
        region: null,
        capacity: null,
        capabilities: ["sandbox"],
        status: "online",
      },
      {
        serverId: "host-b",
        endpoint: "https://host-b.example",
        region: "cn-east",
        capacity: 4,
        capabilities: ["sandbox", "terminal"],
        status: "draining",
      },
    ]);
  }
});

test("listServers degrades to the single-server default host", async () => {
  const missing = await createCloudAgentBridgeApi({}).listServers();
  assert.equal(missing.ok, true);
  if (missing.ok) {
    assert.equal(missing.data.length, 1);
    assert.equal(missing.data[0].serverId, "default");
    assert.equal(missing.data[0].status, "online");
  }

  const failed = await createCloudAgentBridgeApi({
    listCloudAgentServers: async () => ({ ok: false, code: "unreachable", message: "down" }),
  }).listServers();
  assert.equal(failed.ok, true);
  if (failed.ok) {
    assert.deepEqual(failed.data.map((server) => server.serverId), ["default"]);
  }

  const empty = await createCloudAgentBridgeApi({
    listCloudAgentServers: async () => ({ ok: true, structured: { servers: [] } }),
  }).listServers();
  assert.equal(empty.ok, true);
  if (empty.ok) {
    assert.deepEqual(empty.data.map((server) => server.serverId), ["default"]);
  }
});
