const { test } = require("node:test");
const assert = require("node:assert/strict");

const { InterAgentStore } = require("./interAgentStore.cjs");
const { createRootAgentPathGate } = require("./rootAgentPathGate.cjs");

function makeGate() {
  const store = new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
  const live = new Map();
  const gate = createRootAgentPathGate({
    getStore: () => store,
    liveAgentPaths: () => live.entries(),
  });
  return { store, live, gate };
}

test("planPath derives a root path for project threads and none for chat", () => {
  const { gate, store } = makeGate();
  assert.equal(
    gate.planPath({ threadMode: "project", cwd: "/Users/x/source_workspace" }),
    "/source_workspace",
  );
  assert.equal(gate.planPath({ threadMode: "chat", cwd: "/tmp/chat" }), null);
  store.dispose();
});

test("checkConflict rejects a path claimed by another live root", () => {
  const { store, gate } = makeGate();
  assert.equal(gate.checkConflict("/source_workspace"), null);
  store.claimRootIdentity({ agentPath: "/source_workspace", threadId: "thread-1" });
  assert.equal(gate.checkConflict("/source_workspace"), "thread-1");
  // The owning thread re-checking its own path is not a conflict.
  assert.equal(
    gate.checkConflict("/source_workspace", { excludeThreadId: "thread-1" }),
    null,
  );
  store.dispose();
});

test("checkConflict rejects a path held by a live in-memory thread before SQLite", () => {
  const { store, live, gate } = makeGate();
  live.set("thread-live", "/source_workspace");
  assert.equal(gate.checkConflict("/source_workspace"), "thread-live");
  store.dispose();
});

test("reserve blocks a concurrent create for the same path until released", () => {
  const { store, gate } = makeGate();
  const release = gate.reserve("/source_workspace");
  assert.equal(gate.checkConflict("/source_workspace"), "another creation in progress");
  release();
  assert.equal(gate.checkConflict("/source_workspace"), null);
  store.dispose();
});

test("conflictError carries a typed code and the conflicting path", () => {
  const { store, gate } = makeGate();
  const error = gate.conflictError("/source_workspace", "thread-1");
  assert.equal(error.code, "agent_path_conflict");
  assert.equal(error.agentPath, "/source_workspace");
  assert.match(error.message, /\/source_workspace/);
  assert.match(error.message, /thread-1/);
  store.dispose();
});

test("claim writes the root identity and surfaces a typed conflict for another thread", () => {
  const { store, gate } = makeGate();
  const first = gate.claim({ id: "thread-1", cwd: "/Users/x/source_workspace" });
  assert.equal(first.ok, true);
  assert.equal(first.record.agentPath, "/source_workspace");

  const second = gate.claim({ id: "thread-2", cwd: "/Users/x/source_workspace" });
  assert.equal(second.ok, false);
  assert.equal(second.error.code, "agent_path_conflict");
  assert.equal(store.getByThreadId("thread-2"), null);
  store.dispose();
});
