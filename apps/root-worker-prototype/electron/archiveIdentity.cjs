"use strict";

// Retire client-owned agent identities when a thread is archived or deleted.
//
// The desktop client owns `inter-agents.sqlite`. Manual archive/delete in the
// UI only touched app-server + runtime caches, so the archived agent kept
// satisfying `closed_at IS NULL` and `list_agents` / `followup_task` /
// `read_agent` kept addressing a ghost thread. This retires the identity too.
//
// Idempotent by design: `close_agent` may have closed the row already, and a
// repeat archive/delete must not error. A failure is swallowed (logged by the
// caller) so identity cleanup can never block the lifecycle operation.

function retireAgentIdentities(store, threadIds) {
  const ids = Array.isArray(threadIds) ? threadIds : [threadIds];
  for (const threadId of ids) {
    if (typeof threadId !== "string" || !threadId) {
      continue;
    }
    try {
      store.closeByThreadId(threadId);
    } catch {
      // Identity cleanup is best-effort; never block archive/delete.
    }
  }
}

module.exports = {
  retireAgentIdentities,
};
