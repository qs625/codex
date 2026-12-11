const { test } = require("node:test");
const assert = require("node:assert/strict");

const { InterAgentStore } = require("./interAgentStore.cjs");

function makeStore() {
  return new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
}

test("allocatePath reserves a child path under the parent", () => {
  const store = makeStore();
  const allocation = store.allocatePath({ parentPath: "/self", taskName: "owner_dev" });
  assert.equal(allocation.ok, true);
  assert.equal(allocation.agentPath, "/self/owner_dev");
  assert.equal(store.getByPath("/self/owner_dev").threadId, "");
  store.dispose();
});

test("registerIdentity inserts an idempotent root and never overwrites", () => {
  const store = makeStore();
  const first = store.registerIdentity({ agentPath: "/project", threadId: "t1", parentThreadId: null });
  assert.equal(first.ok, true);
  assert.equal(store.getByThreadId("t1").agentPath, "/project");

  // Re-registering the same thread with a different path must not overwrite.
  store.registerIdentity({ agentPath: "/other", threadId: "t1" });
  assert.equal(store.getByThreadId("t1").agentPath, "/project");
  // Registering the same path with a different thread must not overwrite.
  store.registerIdentity({ agentPath: "/project", threadId: "t2" });
  assert.equal(store.getByPath("/project").threadId, "t1");
  assert.equal(store.getByThreadId("t2"), null);
  store.dispose();
});

test("registerIdentity rejects invalid input with typed errors", () => {
  const store = makeStore();
  assert.equal(store.registerIdentity({ agentPath: "relative", threadId: "t1" }).error.code, "invalid_agent_path");
  assert.equal(store.registerIdentity({ agentPath: "/ok", threadId: "" }).error.code, "invalid_thread");
  store.dispose();
});

test("depthOf walks the client parent chain", () => {
  const store = makeStore();
  store.registerIdentity({ agentPath: "/project", threadId: "root", parentThreadId: null });
  store.registerIdentity({ agentPath: "/project/a", threadId: "a", parentThreadId: "root" });
  store.registerIdentity({ agentPath: "/project/a/b", threadId: "b", parentThreadId: "a" });
  assert.equal(store.depthOf("/project"), 0);
  assert.equal(store.depthOf("/project/a"), 1);
  assert.equal(store.depthOf("/project/a/b"), 2);
  assert.equal(store.depthOf("/missing"), 0);
  store.dispose();
});

test("closeByThreadId is idempotent and hides the record from list", () => {
  const store = makeStore();
  store.registerIdentity({ agentPath: "/project/worker", threadId: "t1", parentThreadId: null });
  assert.equal(store.list().length, 1);

  const first = store.closeByThreadId("t1");
  assert.equal(first.ok, true);
  assert.equal(first.closed, true);
  assert.notEqual(store.getByThreadId("t1").closedAt, null);
  assert.equal(store.list().length, 0);

  // Repeat close (e.g. archive then close_agent) is a no-op, not an error.
  const second = store.closeByThreadId("t1");
  assert.equal(second.ok, true);
  assert.equal(second.closed, false);

  // Unknown thread id is a no-op, not an error.
  assert.equal(store.closeByThreadId("missing").ok, true);
  assert.equal(store.closeByThreadId("").ok, true);
  store.dispose();
});
