"use strict";

// Retire client-owned agent identities when a thread is archived or deleted.
//
// The desktop client owns `inter-agents.sqlite`. Manual archive/delete in the
// UI only touched app-server + runtime caches, so the archived agent kept
// satisfying `closed_at IS NULL` and `list_agents` / `followup_task` /
// `read_agent` kept addressing a ghost thread. This retires the identity too.
//
// Idempotent by design: `close_agent` may have closed the row already, and a
// repeat archive/delete must not error. A failure is swallowed (logged here) so
// identity cleanup can never block the lifecycle operation.

function retireAgentIdentities(store, threadIds) {
  const ids = Array.isArray(threadIds) ? threadIds : [threadIds];
  for (const threadId of ids) {
    if (typeof threadId !== "string" || !threadId) {
      continue;
    }
    try {
      store.closeByThreadId(threadId);
    } catch (error) {
      console.warn(
        "[prototype] inter-agent identity close skipped",
        error instanceof Error ? error.message : String(error),
      );
    }
  }
}

/// Archives cascade to a thread's subtree on the server; the client identity
/// table must match. Retires the requested thread and every live descendant
/// (walked via the client `parent_thread_id` chain), best-effort.
function retireAgentSubtree(store, threadId) {
  if (typeof threadId !== "string" || !threadId) {
    return;
  }
  let ids = [threadId];
  try {
    ids = store.subtreeThreadIds(threadId);
  } catch (error) {
    console.warn(
      "[prototype] inter-agent subtree walk skipped",
      error instanceof Error ? error.message : String(error),
    );
  }
  retireAgentIdentities(store, ids);
}

module.exports = {
  retireAgentIdentities,
  retireAgentSubtree,
};
