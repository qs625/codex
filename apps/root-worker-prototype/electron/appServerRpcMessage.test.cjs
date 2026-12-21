const { test } = require("node:test");
const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");

const { handleRpcMessage, rpcError } = require("./appServerRpcMessage.cjs");

function fakeClient() {
  const client = new EventEmitter();
  client.pending = new Map();
  return client;
}

test("ignores non-object messages", () => {
  const client = fakeClient();
  for (const value of [null, undefined, "text", 42]) {
    assert.doesNotThrow(() => handleRpcMessage(client, value, "app-server"));
  }
});

test("emits server requests with id, method and params", () => {
  const client = fakeClient();
  const requests = [];
  client.on("request", (request) => requests.push(request));
  handleRpcMessage(
    client,
    { id: "approval-1", method: "item/commandExecution/requestApproval", params: { threadId: "t1" } },
    "app-server",
  );
  assert.deepEqual(requests, [
    {
      id: "approval-1",
      method: "item/commandExecution/requestApproval",
      params: { threadId: "t1" },
    },
  ]);
});

test("resolves the pending request for a result and ignores unknown ids", () => {
  const client = fakeClient();
  let resolved;
  client.pending.set(7, { resolve: (value) => (resolved = value), reject: () => {} });
  handleRpcMessage(client, { id: 7, result: { ok: true } }, "app-server");
  assert.deepEqual(resolved, { ok: true });
  assert.equal(client.pending.has(7), false);
  assert.doesNotThrow(() => handleRpcMessage(client, { id: 8, result: null }, "app-server"));
});

test("rejects with the transport-specific error prefix and typed rpc facts", async () => {
  for (const prefix of ["app-server", "remote app-server"]) {
    const client = fakeClient();
    const pending = new Promise((resolve, reject) => client.pending.set(7, { resolve, reject }));
    handleRpcMessage(
      client,
      { id: 7, error: { code: -32600, message: "Invalid request" } },
      prefix,
    );
    await assert.rejects(pending, (error) => {
      assert.equal(error.message, `${prefix} request failed (-32600): Invalid request`);
      assert.equal(error.rpcCode, -32600);
      assert.equal(error.rpcMessage, "Invalid request");
      return true;
    });
    assert.equal(client.pending.has(7), false);
  }
});

test("keeps only recognized config write error codes and never forwards raw data", async () => {
  for (const code of ["configVersionConflict", "unrecognized-secret-code"]) {
    const client = fakeClient();
    const pending = new Promise((resolve, reject) => client.pending.set(7, { resolve, reject }));
    handleRpcMessage(
      client,
      {
        id: 7,
        error: {
          code: -32600,
          message: "Safe failure",
          data: { config_write_error_code: code, private_diagnostic: "must-not-be-forwarded" },
        },
      },
      "app-server",
    );
    await assert.rejects(pending, (error) => {
      assert.equal(error.configWriteErrorCode, code === "configVersionConflict" ? code : undefined);
      assert.equal(error.rpcData, undefined);
      assert.equal(error.data, undefined);
      assert.ok(!JSON.stringify(error).includes("must-not-be-forwarded"));
      return true;
    });
  }
});

test("defaults unknown error code and message when the payload omits them", () => {
  const error = rpcError({}, "remote app-server");
  assert.equal(error.message, "remote app-server request failed (unknown): unknown error");
});

test("emits notifications for server-initiated methods", () => {
  const client = fakeClient();
  const notifications = [];
  client.on("notification", (notification) => notifications.push(notification));
  handleRpcMessage(client, { method: "turn/started", params: { turnId: "t" } }, "app-server");
  assert.deepEqual(notifications, [{ method: "turn/started", params: { turnId: "t" } }]);
});
