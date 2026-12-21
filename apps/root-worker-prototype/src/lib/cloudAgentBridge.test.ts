import test from "node:test";
import assert from "node:assert/strict";

import { createCloudAgentBridgeApi, normalizeBuiltinModelList } from "./cloudAgentBridge";

test("deleteInstance maps a successful bridge delete to {threadId, deleted}", async () => {
  const calls: string[] = [];
  const api = createCloudAgentBridgeApi({
    deleteCloudAgentInstance: async (threadId) => {
      calls.push(threadId);
      return {
        ok: true,
        structured: { ok: true, threadId, deleted: true },
        content: [],
      };
    },
  });
  const result = await api.deleteInstance("thread/1");
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.deepEqual(result.data, { threadId: "thread/1", deleted: true });
  }
  assert.deepEqual(calls, ["thread/1"]);
});

test("deleteInstance treats an idempotent missing row as success with deleted:false", async () => {
  const api = createCloudAgentBridgeApi({
    deleteCloudAgentInstance: async (threadId) => ({
      ok: true,
      structured: { ok: true, threadId, deleted: false },
    }),
  });
  const result = await api.deleteInstance("thread-gone");
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.equal(result.data.deleted, false);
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
    }),
  }).deleteInstance("thread-1");
  assert.equal(notFound.ok, false);
  if (!notFound.ok) {
    assert.equal(notFound.code, "not_found");
  }
});

test("deleteInstance degrades to a typed failure when the bridge is missing", async () => {
  const result = await createCloudAgentBridgeApi({}).deleteInstance("thread-1");
  assert.equal(result.ok, false);
  if (!result.ok) {
    assert.equal(result.code, "invalid_response");
  }
});

test("resumeInstance maps a successful bridge resume to {threadId, status, resumed}", async () => {
  const calls: string[] = [];
  const api = createCloudAgentBridgeApi({
    resumeCloudAgentInstance: async (threadId) => {
      calls.push(threadId);
      return {
        ok: true,
        structured: { ok: true, threadId, status: "running", resumed: true },
        content: [],
      };
    },
  });
  const result = await api.resumeInstance("thread/1");
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.deepEqual(result.data, {
      threadId: "thread/1",
      status: "running",
      resumed: true,
    });
  }
  assert.deepEqual(calls, ["thread/1"]);
});

test("resumeInstance keeps resumed:false for an already-running instance", async () => {
  const api = createCloudAgentBridgeApi({
    resumeCloudAgentInstance: async (threadId) => ({
      ok: true,
      structured: { ok: true, threadId, status: "running", resumed: false },
    }),
  });
  const result = await api.resumeInstance("thread-1");
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.equal(result.data.resumed, false);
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

test("spawnInstance keeps the pending status returned for an async spawn", async () => {
  const api = createCloudAgentBridgeApi({
    spawnCloudAgentInstance: async () => ({
      ok: true,
      structured: { threadId: "spawn-1", status: "pending" },
    }),
  });
  const result = await api.spawnInstance({ name: "客服助手", description: "" });
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.deepEqual(result.data, { threadId: "spawn-1", status: "pending" });
  }
});

test("spawnInstance omits status when a legacy bridge returns only threadId", async () => {
  const api = createCloudAgentBridgeApi({
    spawnCloudAgentInstance: async () => ({
      ok: true,
      structured: { threadId: "thread-1" },
    }),
  });
  const result = await api.spawnInstance({ name: "客服助手", description: "" });
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.deepEqual(result.data, { threadId: "thread-1" });
  }
});

test("normalizeBuiltinModelList accepts data[] and models[] envelopes and both field casings", () => {
  assert.deepEqual(
    normalizeBuiltinModelList({
      object: "list",
      data: [
        {
          id: "trae-pro",
          display_name: "TRAE Pro",
          context_window: 128000,
          max_context_window: 256000,
        },
        {
          id: "trae-air",
          displayName: "TRAE Air",
          contextWindow: 64000,
          maxContextWindow: 128000,
        },
        { id: "trae-lite" },
        { id: "  ", display_name: "Broken" },
        null,
        "not-an-object",
      ],
    }),
    [
      {
        id: "trae-pro",
        displayName: "TRAE Pro",
        contextWindow: 128000,
        maxContextWindow: 256000,
      },
      {
        id: "trae-air",
        displayName: "TRAE Air",
        contextWindow: 64000,
        maxContextWindow: 128000,
      },
      {
        id: "trae-lite",
        displayName: "trae-lite",
        contextWindow: null,
        maxContextWindow: null,
      },
    ],
  );

  // { models: [...] } is accepted too (pre-bridge envelope).
  assert.deepEqual(
    normalizeBuiltinModelList({
      models: [{ id: " m-1 ", displayName: "  Model 1  ", contextWindow: 0, maxContextWindow: 1024 }],
    }),
    [
      {
        id: "m-1",
        displayName: "Model 1",
        contextWindow: 0,
        maxContextWindow: 1024,
      },
    ],
  );
});

test("normalizeBuiltinModelList handles bare arrays, missing numbers, and empty/malformed payloads", () => {
  assert.deepEqual(
    normalizeBuiltinModelList([
      { id: "a", contextWindow: Number.NaN },
      { id: "b", context_window: "128000" },
      { id: "c", display_name: "   " },
    ]),
    [
      { id: "a", displayName: "a", contextWindow: null, maxContextWindow: null },
      { id: "b", displayName: "b", contextWindow: null, maxContextWindow: null },
      { id: "c", displayName: "c", contextWindow: null, maxContextWindow: null },
    ],
  );
  assert.deepEqual(normalizeBuiltinModelList(null), []);
  assert.deepEqual(normalizeBuiltinModelList(undefined), []);
  assert.deepEqual(normalizeBuiltinModelList({}), []);
  assert.deepEqual(normalizeBuiltinModelList({ data: "nope" }), []);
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
          error: "",
        },
      };
    },
  });
  const result = await api.getInstance("spawn-1");
  assert.deepEqual(calls, ["spawn-1"]);
  assert.equal(result.ok, true);
  if (result.ok) {
    assert.equal(result.data.threadId, "thread-real");
    assert.equal(result.data.spawnId, "spawn-1");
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
