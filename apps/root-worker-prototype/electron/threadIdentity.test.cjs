const { test } = require("node:test");
const assert = require("node:assert/strict");

const { InterAgentStore } = require("./interAgentStore.cjs");
const {
  identityForThread,
  registerThreadIdentity,
} = require("./threadIdentity.cjs");

function makeStore() {
  return new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
}

test("root registration derives project path from cwd basename", () => {
  const store = makeStore();
  const record = registerThreadIdentity(
    store,
    { id: "thread-root", cwd: "/Users/x/Projects/sia-agent-session-hub" },
    { deriveRoot: true },
  );
  assert.equal(record.agentPath, "/sia_agent_session_hub");
  assert.equal(record.parentThreadId, null);
  assert.equal(store.getByPath("/sia_agent_session_hub").threadId, "thread-root");
  store.dispose();
});

test("root registration derives /self for the self project", () => {
  const store = makeStore();
  const record = registerThreadIdentity(
    store,
    { id: "self-root", name: "/self", cwd: "/Users/x/.morpheus/source_workspace" },
    { deriveRoot: true },
  );
  assert.equal(record.agentPath, "/self");
  store.dispose();
});

test("chat root registration derives /chat_<id>", () => {
  const store = makeStore();
  const threadId = "0199f26a-1234-5678-9abc-0123456789ab";
  const record = registerThreadIdentity(
    store,
    { id: threadId, cwd: "/tmp/chat-cwd/.my-codex-root-worker-chat-cwd" },
    { deriveRoot: true },
  );
  assert.equal(record.agentPath, "/chat_0199f26a123456789abc0123456789ab");
  store.dispose();
});

test("registration is idempotent and never overwrites an existing identity", () => {
  const store = makeStore();
  const thread = { id: "thread-1", cwd: "/work/project" };
  const first = registerThreadIdentity(store, thread, { deriveRoot: true });
  assert.equal(first.agentPath, "/project");

  // A second pass with a different (but still valid) derivation must not change
  // the stored path: identity is immutable.
  const again = registerThreadIdentity(
    store,
    { id: "thread-1", cwd: "/work/other_project" },
    { deriveRoot: true },
  );
  assert.equal(again.agentPath, "/project");
  assert.equal(store.list().length, 1);
  store.dispose();
});

test("backfill recovers a legacy child from spawn source and skips unregistered roots", () => {
  const store = makeStore();
  // Legacy child: old server wrote agent_path into the spawn source.
  const legacyChild = {
    id: "child-1",
    cwd: "/other/checkout",
    source: {
      subAgent: {
        thread_spawn: {
          parent_thread_id: "parent-1",
          depth: 1,
          agent_path: "/self/worker",
          agent_nickname: "worker",
          agent_role: "worker",
        },
      },
    },
  };
  const childRecord = registerThreadIdentity(store, legacyChild);
  assert.equal(childRecord.agentPath, "/self/worker");
  assert.equal(childRecord.parentThreadId, "parent-1");

  // A child whose spawn source has no agent_path (post-migration) stays
  // unrecoverable: no root is guessed for it.
  const unaddressableChild = {
    id: "child-2",
    cwd: "/other/checkout",
    threadSource: "subagent",
    source: { subAgent: { thread_spawn: { parent_thread_id: "parent-1", depth: 1, agent_path: null } } },
  };
  assert.equal(identityForThread(unaddressableChild, { deriveRoot: true }), null);
  assert.equal(registerThreadIdentity(store, unaddressableChild, { deriveRoot: true }), null);
  assert.equal(store.getByThreadId("child-2"), null);

  store.dispose();
});

test("a plain notification never derives a root for a freshly spawned child", () => {
  const store = makeStore();
  // A child the client just started via spawn_agent has no spawn source yet and
  // no identity row; the notification path (no deriveRoot) must not invent one.
  const child = { id: "new-child", cwd: "/repo/main" };
  assert.equal(registerThreadIdentity(store, child), null);
  assert.equal(store.list().length, 0);
  store.dispose();
});

test("long project basenames are truncated to a bounded segment and still register", () => {
  const store = makeStore();
  const longA = "a".repeat(90);
  const longB = `${"a".repeat(80)}b`;
  const first = registerThreadIdentity(
    store,
    { id: "long-1", cwd: `/work/${longA}` },
    { deriveRoot: true },
  );
  assert.ok(first, "long cwd must still register an identity");
  assert.equal(first.agentPath.length, 65); // leading "/" + 64 chars
  assert.match(first.agentPath, /^\/[a-z0-9_]+$/);
  assert.equal(first.parentThreadId, null);

  const second = registerThreadIdentity(
    store,
    { id: "long-2", cwd: `/work/${longB}` },
    { deriveRoot: true },
  );
  assert.ok(second);
  assert.notEqual(second.agentPath, first.agentPath);
  assert.equal(store.getByPath(first.agentPath).threadId, "long-1");
  assert.equal(store.getByPath(second.agentPath).threadId, "long-2");
  store.dispose();
});

test("plannedRootAgentPath skips chat roots and derives project roots", () => {
  const {
    plannedRootAgentPath,
  } = require("./threadIdentity.cjs");
  assert.equal(
    plannedRootAgentPath({ threadMode: "project", cwd: "/Users/x/source_workspace" }),
    "/source_workspace",
  );
  assert.equal(
    plannedRootAgentPath({ threadMode: "chat", cwd: "/Users/x/.my-codex-root-worker-chat-cwd" }),
    null,
  );
});

test("claimRootThreadIdentity rejects a second root for the same cwd and keeps the first", () => {
  const { claimRootThreadIdentity } = require("./threadIdentity.cjs");
  const store = makeStore();
  const first = claimRootThreadIdentity(store, {
    id: "root-a",
    cwd: "/Users/x/source_workspace",
  });
  assert.equal(first.ok, true);
  assert.equal(first.record.agentPath, "/source_workspace");

  const second = claimRootThreadIdentity(store, {
    id: "root-b",
    cwd: "/Users/x/source_workspace",
  });
  assert.equal(second.ok, false);
  assert.equal(second.error.code, "agent_path_conflict");
  assert.equal(store.getByThreadId("root-b"), null);
  assert.equal(store.getByPath("/source_workspace").threadId, "root-a");
  store.dispose();
});

test("claimRootThreadIdentity keeps existing child paths and legacy rows untouched", () => {
  const { claimRootThreadIdentity } = require("./threadIdentity.cjs");
  const store = makeStore();
  // A legacy child already registered under the shared root path.
  store.registerIdentity({
    agentPath: "/source_workspace/worker",
    threadId: "child-1",
    parentThreadId: "legacy-root",
  });
  const claimed = claimRootThreadIdentity(store, {
    id: "new-root",
    cwd: "/Users/x/source_workspace",
  });
  assert.equal(claimed.ok, true);
  assert.equal(store.getByThreadId("child-1").agentPath, "/source_workspace/worker");
  assert.equal(store.getByThreadId("child-1").parentThreadId, "legacy-root");
  store.dispose();
});
