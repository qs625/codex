const assert = require("node:assert/strict");
const test = require("node:test");

const {
  buildRemoteNotificationEnvelope,
  buildRemoteServerRequestEnvelope,
  remoteNotificationThreadId,
} = require("./remoteRouting.cjs");

test("remote notifications carry their thread id from the payload", () => {
  const envelope = buildRemoteNotificationEnvelope("cloud-1", {
    method: "turn/started",
    params: { threadId: "cloud-1", turn: { id: "turn-1" } },
  });
  assert.equal(envelope.threadId, "cloud-1");
  assert.equal(envelope.remote, true);
  assert.equal(envelope.method, "turn/started");
  assert.deepEqual(envelope.params, { threadId: "cloud-1", turn: { id: "turn-1" } });
});

test("thread/started takes its id from the thread object", () => {
  const envelope = buildRemoteNotificationEnvelope("cloud-connection", {
    method: "thread/started",
    params: { thread: { id: "cloud-9" } },
  });
  assert.equal(envelope.threadId, "cloud-9");
  assert.equal(remoteNotificationThreadId({ method: "thread/started", params: { thread: { id: "x" } } }), "x");
});

test("connection-level remote notifications fall back to the connection's thread id", () => {
  const envelope = buildRemoteNotificationEnvelope("cloud-2", {
    method: "connection/status",
    params: { state: "ready" },
  });
  assert.equal(envelope.threadId, "cloud-2");
  assert.equal(envelope.remote, true);
});

test("a payload thread id wins over the connection thread id", () => {
  const envelope = buildRemoteNotificationEnvelope("cloud-1", {
    method: "thread/status/changed",
    params: { threadId: "cloud-child" },
  });
  assert.equal(envelope.threadId, "cloud-child");
});

test("remote server requests carry the scoped id and the thread id", () => {
  const envelope = buildRemoteServerRequestEnvelope("cloud-1", {
    id: "remote:cloud-1:7",
    method: "item/commandExecution/requestApproval",
    params: { threadId: "cloud-1" },
  });
  assert.deepEqual(envelope, {
    id: "remote:cloud-1:7",
    method: "item/commandExecution/requestApproval",
    params: { threadId: "cloud-1" },
    threadId: "cloud-1",
    remote: true,
  });
});
