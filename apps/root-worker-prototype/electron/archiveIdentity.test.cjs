const { test } = require("node:test");
const assert = require("node:assert/strict");

const { InterAgentStore } = require("./interAgentStore.cjs");
const { retireAgentIdentities } = require("./archiveIdentity.cjs");

function makeStore() {
  return new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
}

test("archiving a thread closes its identity and hides it from list", () => {
  const store = makeStore();
  store.registerIdentity({ agentPath: "/project/worker", threadId: "thread-1", parentThreadId: null });
  assert.equal(store.list().length, 1);

  retireAgentIdentities(store, "thread-1");

  assert.notEqual(store.getByThreadId("thread-1").closedAt, null);
  assert.equal(store.list().length, 0);
  // A second archive is idempotent and does not throw.
  assert.doesNotThrow(() => retireAgentIdentities(store, "thread-1"));
  store.dispose();
});

test("deleteAgent retires every returned thread id", () => {
  const store = makeStore();
  store.registerIdentity({ agentPath: "/project", threadId: "root", parentThreadId: null });
  store.registerIdentity({ agentPath: "/project/a", threadId: "a", parentThreadId: "root" });
  store.registerIdentity({ agentPath: "/project/b", threadId: "b", parentThreadId: "root" });

  retireAgentIdentities(store, ["root", "a", "b"]);

  for (const threadId of ["root", "a", "b"]) {
    assert.notEqual(store.getByThreadId(threadId).closedAt, null);
  }
  assert.equal(store.list().length, 0);
  store.dispose();
});

test("retiring unknown or blank ids is a no-op", () => {
  const store = makeStore();
  assert.doesNotThrow(() => retireAgentIdentities(store, ["missing", "", null]));
  assert.equal(store.list().length, 0);
  store.dispose();
});

const { retireAgentSubtree } = require("./archiveIdentity.cjs");

test("AlreadyDeleted (empty deletedThreadIds) still retires the requested id", () => {
  // The IPC handler retires the requested thread id unconditionally, because
  // `agent/delete` may return an empty list on AlreadyDeleted. This mirrors
  // that call shape at the helper level.
  const store = makeStore();
  store.registerIdentity({ agentPath: "/project/worker", threadId: "thread-1", parentThreadId: null });

  const deletedThreadIds = [];
  retireAgentIdentities(store, "thread-1");
  retireAgentIdentities(store, deletedThreadIds);

  assert.notEqual(store.getByThreadId("thread-1").closedAt, null);
  assert.equal(store.list().length, 0);
  store.dispose();
});

test("archiving a root retires its live subtree via the client parent chain", () => {
  const store = makeStore();
  store.registerIdentity({ agentPath: "/project", threadId: "root", parentThreadId: null });
  store.registerIdentity({ agentPath: "/project/a", threadId: "a", parentThreadId: "root" });
  store.registerIdentity({ agentPath: "/project/a/b", threadId: "b", parentThreadId: "a" });
  store.registerIdentity({ agentPath: "/other", threadId: "other", parentThreadId: null });

  retireAgentSubtree(store, "root");

  for (const threadId of ["root", "a", "b"]) {
    assert.notEqual(store.getByThreadId(threadId).closedAt, null);
  }
  // A separate tree is untouched.
  assert.equal(store.getByThreadId("other").closedAt, null);
  assert.deepEqual(store.list().map((record) => record.threadId), ["other"]);
  store.dispose();
});
