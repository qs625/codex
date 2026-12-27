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

test("depthOf never undercounts across a broken parent chain", () => {
  const store = makeStore();
  // Only the leaf row exists; the intermediate ancestors are missing. The
  // path still encodes depth 2, so a gap in the table must not lower it (or the
  // spawn depth cap could be bypassed).
  store.registerIdentity({ agentPath: "/project/a/b", threadId: "b", parentThreadId: "a" });
  assert.equal(store.depthOf("/project/a/b"), 2);
  store.dispose();
});

test("attachThread repairs a backfill root mis-registration of the same thread", () => {
  const store = makeStore();
  // spawn_agent reserves the child path, but a concurrent list backfill binds
  // the same thread to a derived root path first (parent null).
  const allocation = store.allocatePath({ parentPath: "/self", taskName: "worker" });
  store.registerIdentity({ agentPath: "/repo_main", threadId: "t1", parentThreadId: null });

  // attachThread must recognize the parentless derived root as a
  // mis-registration and bind the reserved child path instead.
  const attached = store.attachThread({
    agentPath: allocation.agentPath,
    threadId: "t1",
    parentThreadId: "caller",
  });
  assert.equal(attached.ok, true);
  assert.equal(store.getByThreadId("t1").agentPath, "/self/worker");
  assert.equal(store.getByPath("/repo_main"), null);
  store.dispose();
});

test("attachThread repairing a mis-registered root keeps existing children linked", () => {
  const store = makeStore();
  const allocation = store.allocatePath({ parentPath: "/self", taskName: "worker" });
  store.registerIdentity({ agentPath: "/repo_main", threadId: "t1", parentThreadId: null });
  store.registerIdentity({ agentPath: "/repo_main/kid", threadId: "t2", parentThreadId: "t1" });

  const attached = store.attachThread({
    agentPath: allocation.agentPath,
    threadId: "t1",
    parentThreadId: "caller",
  });
  assert.equal(attached.ok, true);
  const child = store.getByThreadId("t2");
  assert.equal(child.parentThreadId, "t1");
  assert.equal(store.getByThreadId(child.parentThreadId).agentPath, "/self/worker");
  assert.deepEqual(store.subtreeThreadIds("t1").sort(), ["t1", "t2"]);
  store.dispose();
});

test("attachThread that misses its reservation leaves the derived root and children intact", () => {
  const store = makeStore();
  store.registerIdentity({ agentPath: "/repo_main", threadId: "t1", parentThreadId: null });
  store.registerIdentity({ agentPath: "/repo_main/kid", threadId: "t2", parentThreadId: "t1" });

  const attached = store.attachThread({
    agentPath: "/self/missing_reservation",
    threadId: "t1",
    parentThreadId: "caller",
  });
  assert.equal(attached.ok, false);
  assert.equal(attached.error.code, "not_reserved");
  assert.equal(store.getByThreadId("t1").agentPath, "/repo_main");
  assert.equal(store.getByThreadId("t2").parentThreadId, "t1");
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

test("a reserved row (empty thread id) is not addressable until spawn_agent attaches a thread", () => {
  const store = makeStore();
  const allocation = store.allocatePath({ parentPath: "/self", taskName: "worker" });
  assert.equal(allocation.ok, true);

  // `thread/start` has not finished yet, so there is no thread to talk to.
  assert.equal(store.resolveTarget("/self/worker"), null);
  assert.equal(store.resolveTarget(allocation.agentPath), null);

  store.attachThread({ agentPath: allocation.agentPath, threadId: "thread-1", parentThreadId: "caller" });
  assert.equal(store.resolveTarget("/self/worker").threadId, "thread-1");
  store.dispose();
});

test("claimRootIdentity rejects a live path owned by another thread with a typed conflict", () => {
  const store = makeStore();
  const first = store.claimRootIdentity({
    agentPath: "/source_workspace",
    threadId: "thread-1",
  });
  assert.equal(first.ok, true);
  assert.equal(store.getByPath("/source_workspace").threadId, "thread-1");

  // A second live root at the same path must not silently share the row.
  const conflict = store.claimRootIdentity({
    agentPath: "/source_workspace",
    threadId: "thread-2",
  });
  assert.equal(conflict.ok, false);
  assert.equal(conflict.error.code, "agent_path_conflict");
  assert.match(conflict.error.message, /\/source_workspace/);
  assert.equal(store.getByThreadId("thread-2"), null);

  // Re-claiming for the same thread stays idempotent.
  const again = store.claimRootIdentity({
    agentPath: "/source_workspace",
    threadId: "thread-1",
  });
  assert.equal(again.ok, true);
  assert.equal(again.agentPath, "/source_workspace");
  store.dispose();
});

test("claimRootIdentity reclaims a closed row and leaves children untouched", () => {
  const store = makeStore();
  store.claimRootIdentity({ agentPath: "/source_workspace", threadId: "thread-1" });
  store.registerIdentity({
    agentPath: "/source_workspace/worker",
    threadId: "child-1",
    parentThreadId: "thread-1",
  });
  store.close("thread-1");

  const reclaimed = store.claimRootIdentity({
    agentPath: "/source_workspace",
    threadId: "thread-2",
  });
  assert.equal(reclaimed.ok, true);
  assert.equal(store.getByPath("/source_workspace").threadId, "thread-2");
  assert.equal(store.getByPath("/source_workspace").closedAt, null);
  // The legacy child path is not rewritten by a root reclaim.
  assert.equal(store.getByThreadId("child-1").agentPath, "/source_workspace/worker");
  store.dispose();
});
