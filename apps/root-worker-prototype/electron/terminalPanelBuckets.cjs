// Per-thread terminal panel buckets for one application window.
//
// Every terminal panel is scoped to one thread: tabs created while thread A is
// selected live in A's bucket and are never visible or writable from thread B.
// The "none" bucket holds terminals opened with no thread selected.

const { detachedKeyMatchesUserProcessId } = require("./terminalPanel.cjs");

function terminalBucketKey(threadId) {
  return typeof threadId === "string" && threadId.length > 0
    ? threadId
    : "none";
}

function createTerminalPanelBuckets({ createPanel, sessionKey }) {
  if (typeof createPanel !== "function") {
    throw new Error("createTerminalPanelBuckets requires createPanel");
  }
  const buckets = new Map();
  // User shells are per app-server connection: the server reports their
  // thread id as null, so the client records which thread created each
  // process id. A shell only ever appears in the thread that owns it.
  const userShellThreads = new Map();

  function recordUserShellOwner(processId, threadId) {
    if (typeof processId !== "string" || !processId) {
      return;
    }
    const key = terminalBucketKey(threadId);
    userShellThreads.set(processId, key);
  }

  /// User terminals are per app-server connection, not per thread, so a
  /// thread's session list can include user shells that another bucket already
  /// owns (or already closed). Those descriptors must not be re-created in
  /// this bucket, or the same shell would appear on two threads.
  function ownedByOtherBucket(panel, descriptor) {
    if (descriptor?.origin !== "user") {
      return false;
    }
    const processId = descriptor.processId;
    if (typeof processId !== "string" || !processId) {
      return false;
    }
    const ownerKey = userShellThreads.get(processId);
    if (ownerKey !== undefined) {
      return ownerKey !== terminalBucketKey(panel.threadId);
    }
    for (const other of buckets.values()) {
      if (other === panel) {
        continue;
      }
      // User shells are identified by their process id; the server generation
      // can change between the optimistic tab and the session listing.
      if (
        other.state.tabs.some(
          (tab) => tab.origin === "user" && tab.processId === processId,
        )
      ) {
        return true;
      }
      const detached = [...(other.state.detachedSessionKeys ?? [])];
      if (
        detached.some((key) =>
          detachedKeyMatchesUserProcessId(key, processId),
        )
      ) {
        return true;
      }
    }
    return false;
  }

  function sessionsFor(panel, sessions) {
    if (!Array.isArray(sessions)) {
      return sessions;
    }
    const filtered = sessions.filter((descriptor) => {
      if (ownedByOtherBucket(panel, descriptor)) {
        return false;
      }
      // A user shell the server lists for the first time is attributed to the
      // thread whose panel showed it, so it never appears in another thread.
      if (descriptor?.origin === "user") {
        recordUserShellOwner(descriptor.processId, panel.threadId);
      }
      return true;
    });
    const activeProcessIds = new Set();
    for (const descriptor of sessions) {
      if (
        descriptor?.origin === "user" &&
        typeof descriptor.processId === "string"
      ) {
        activeProcessIds.add(descriptor.processId);
      }
    }
    for (const [processId, ownerKey] of [...userShellThreads]) {
      if (
        ownerKey !== terminalBucketKey(panel.threadId) ||
        activeProcessIds.has(processId)
      ) {
        continue;
      }
      const tabStillPresent = panel.state.tabs.some(
        (tab) => tab.origin === "user" && tab.processId === processId,
      );
      if (!tabStillPresent) {
        userShellThreads.delete(processId);
      }
    }
    return filtered;
  }

  function get(threadId) {
    const key = terminalBucketKey(threadId);
    let panel = buckets.get(key);
    if (!panel) {
      panel = createPanel(key === "none" ? null : key);
      buckets.set(key, panel);
    }
    return panel;
  }

  /// Resolves the bucket that owns `tabId`. A caller that names a thread gets
  /// that thread's bucket (the bucket key is authoritative); a caller without
  /// one falls back to the bucket that actually holds the tab.
  function forTab(threadId, tabId) {
    if (typeof threadId === "string" && threadId.length > 0) {
      return get(threadId);
    }
    for (const panel of buckets.values()) {
      if (panel.state.tabs.some((tab) => tab.id === tabId)) {
        return panel;
      }
    }
    return get(null);
  }

  function values() {
    return [...buckets.values()];
  }

  function dispose() {
    for (const panel of buckets.values()) {
      panel.fallbackRefreshScheduler?.dispose?.();
      panel.state?.detachedSessionKeys?.clear?.();
      panel.userTerminalResumeTokens?.clear?.();
    }
    buckets.clear();
    userShellThreads.clear();
  }

  return {
    get,
    forTab,
    values,
    dispose,
    sessionsFor,
    recordUserShellOwner,
    key: terminalBucketKey,
  };
}

module.exports = { createTerminalPanelBuckets, terminalBucketKey };
