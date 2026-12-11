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
      const result = store.closeByThreadId(threadId);
      // closeByThreadId reports store failures as { ok:false } instead of
      // throwing, so check the result, not just the try/catch.
      if (result && result.ok === false) {
        console.warn(
          "[prototype] inter-agent identity close skipped",
          result.error?.message ?? result.error?.code ?? "store_error",
        );
      }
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

/// Post-archive identity cleanup for the `codex:archiveThread` handler.
/// The server archive cascades to the subtree, so retire the client subtree.
function archiveThreadIdentityCleanup(store, threadId) {
  retireAgentSubtree(store, threadId);
}

/// Post-delete identity cleanup for the `codex:deleteAgent` handler. Retires
/// the requested thread (even when the server returns an empty list on
/// AlreadyDeleted) plus every thread the server reported as deleted, each with
/// its client subtree.
function deleteAgentIdentityCleanup(store, requestedThreadId, deletedThreadIds) {
  const ids = new Set();
  if (typeof requestedThreadId === "string" && requestedThreadId) {
    ids.add(requestedThreadId);
  }
  for (const id of Array.isArray(deletedThreadIds) ? deletedThreadIds : []) {
    if (typeof id === "string" && id) {
      ids.add(id);
    }
  }
  for (const id of ids) {
    retireAgentSubtree(store, id);
  }
}

module.exports = {
  archiveThreadIdentityCleanup,
  deleteAgentIdentityCleanup,
  retireAgentIdentities,
  retireAgentSubtree,
};
