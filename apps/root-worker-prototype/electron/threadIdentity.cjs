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

/// Root agent paths are a client-owned namespace: a root thread is addressed by
/// its derived path (`/self`, `/chat_<id>`, or the cwd basename such as
/// `/source_workspace`), and two roots must never share one. Returns the path a
/// thread created from `thread` will claim, or null when it has no root path
/// (chat roots get a per-thread `/chat_<id>` path and never conflict).
function plannedRootAgentPath(thread) {
  if (thread?.threadMode === "chat") {
    return null;
  }
  return rootAgentPathForThread(thread);
}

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

/// Claims the derived root path for a brand-new thread, returning a typed
/// conflict instead of silently dropping the registration. Existing rows for
/// the same thread are idempotent; rows owned by a different live thread
/// return `{ ok: false, error: { code: "agent_path_conflict", message } }`.
function claimRootThreadIdentity(store, thread) {
  const identity = identityForThread(thread, { deriveRoot: true });
  if (!identity) {
    return { ok: true, record: null };
  }
  const result = store.claimRootIdentity({
    agentPath: identity.agentPath,
    threadId: identity.threadId,
    parentThreadId: identity.parentThreadId,
    nickname: identity.nickname,
    agentRole: identity.agentRole,
  });
  if (!result || result.ok === false) {
    return {
      ok: false,
      error: result?.error ?? {
        code: "store_error",
        message: "Could not register the root agent identity.",
      },
    };
  }
  return { ok: true, record: store.getByThreadId(identity.threadId) };
}

module.exports = {
  identityForThread,
  registerThreadIdentity,
  claimRootThreadIdentity,
  plannedRootAgentPath,
};
