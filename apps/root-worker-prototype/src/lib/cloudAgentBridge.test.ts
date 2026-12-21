import test from "node:test";
import assert from "node:assert/strict";

import { createCloudAgentBridgeApi } from "./cloudAgentBridge";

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
