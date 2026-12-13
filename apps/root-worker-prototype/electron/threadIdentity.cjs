"use strict";

// Client-owned thread identity registration.
//
// app-server no longer sends or stores `agentPath`, so the desktop client
// derives root identities and records them in `inter-agents.sqlite`. This
// module is the single place that decides a thread's identity on the client:
//
// - Root threads: derived path (self `/self`, chat `/chat_<id>`, project cwd
//   basename) with no parent.
// - Sub-agent threads: registered by `spawn_agent` directly through
//   `InterAgentStore.allocatePath`. Legacy sub-agents are recovered from the
//   old server spawn source (`agent_path`); once the server stops writing it,
//   such legacy children are simply unrecoverable (brief accepts this).
//
// Registration is idempotent and never overwrites an existing row.

const { rootAgentPathForThread } = require("./agentIdentity.cjs");

function spawnRecord(thread) {
  const source = thread?.source;
  if (!source || typeof source !== "object") {
    return null;
  }
  const subAgent = source.subAgent ?? source.subagent;
  if (!subAgent || typeof subAgent !== "object") {
    return null;
  }
  const spawn = subAgent.thread_spawn ?? subAgent.threadSpawn;
  return spawn && typeof spawn === "object" ? spawn : null;
}

function spawnAgentPath(thread) {
  const spawn = spawnRecord(thread);
  const path = spawn ? (spawn.agent_path ?? spawn.agentPath) : null;
  return typeof path === "string" && path ? path : null;
}

function spawnParentThreadId(thread) {
  const spawn = spawnRecord(thread);
  const parent = spawn ? (spawn.parent_thread_id ?? spawn.parentThreadId) : null;
  return typeof parent === "string" && parent ? parent : null;
}

function isSubagentSource(thread) {
  return Boolean(spawnParentThreadId(thread)) || thread?.threadSource === "subagent";
}

/// Decides the identity to register for `thread`, or null when nothing is
/// recoverable. Root derivation is gated by `deriveRoot`: only callers that
/// *know* the thread is a root (explicit root create, list backfill, self
/// thread) may derive; the generic notification path must not, or a freshly
/// spawned child (which the server no longer marks) would get a bogus root
/// identity before `spawn_agent` attaches its real path.
function identityForThread(thread, { deriveRoot = false } = {}) {
  const threadId = typeof thread?.id === "string" ? thread.id : null;
  if (!threadId) {
    return null;
  }
  const legacyPath = spawnAgentPath(thread);
  if (legacyPath) {
    return {
      agentPath: legacyPath,
      threadId,
      parentThreadId: spawnParentThreadId(thread),
      nickname: thread?.agentNickname ?? null,
      agentRole: thread?.agentRole ?? null,
    };
  }
  if (isSubagentSource(thread)) {
    return null;
  }
  if (!deriveRoot) {
    return null;
  }
  const rootPath = rootAgentPathForThread(thread);
  if (!rootPath) {
    return null;
  }
  return {
    agentPath: rootPath,
    threadId,
    parentThreadId: null,
    nickname: thread?.agentNickname ?? null,
    agentRole: thread?.agentRole ?? null,
  };
}

/// Registers `thread` in `store` idempotently and returns the stored record.
/// Existing rows win; root derivation only happens when `deriveRoot` is set.
function registerThreadIdentity(store, thread, options = {}) {
  const identity = identityForThread(thread, options);
  if (!identity) {
    return store.getByThreadId(thread?.id) ?? null;
  }
  store.registerIdentity(identity);
  return store.getByThreadId(identity.threadId);
}

module.exports = {
  identityForThread,
  registerThreadIdentity,
  spawnAgentPath,
  spawnParentThreadId,
};
