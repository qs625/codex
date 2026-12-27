"use strict";

// Client-owned root agent path uniqueness.
//
// Agent paths are a client-side namespace: the backend never sees them, so the
// client is the only place that can stop two root threads for the same cwd
// (e.g. a Codex ACP thread and a native thread both under
// `/Users/x/source_workspace`) from sharing `/source_workspace`.
//
// `codex:createThread` runs this gate around the backend creation:
//   1. `planPath` derives the path the new root will claim.
//   2. `checkConflict` rejects a path already owned by another live root (or
//      another in-flight create) before any backend thread exists.
//   3. `reserve` closes the race window between check and claim.
//   4. `claim` writes the identity atomically; on conflict the caller rolls the
//      backend thread back.

const {
  claimRootThreadIdentity,
  plannedRootAgentPath,
} = require("./threadIdentity.cjs");

function createRootAgentPathGate({ getStore, liveAgentPaths = () => [] }) {
  // Paths reserved by in-flight creates whose backend thread does not exist yet.
  const creatingPaths = new Set();

  function checkConflict(path, { excludeThreadId = null } = {}) {
    if (!path) {
      return null;
    }
    if (creatingPaths.has(path)) {
      return "another creation in progress";
    }
    const stored = getStore().getByPath(path);
    if (
      stored &&
      stored.threadId !== excludeThreadId &&
      stored.closedAt == null
    ) {
      return stored.threadId || "another thread";
    }
    for (const [threadId, agentPath] of liveAgentPaths()) {
      if (threadId !== excludeThreadId && agentPath === path) {
        return threadId;
      }
    }
    return null;
  }

  return {
    planPath({ threadMode, cwd }) {
      return plannedRootAgentPath({ threadMode, cwd });
    },
    checkConflict,
    reserve(path) {
      if (path) {
        creatingPaths.add(path);
      }
      return () => {
        if (path) {
          creatingPaths.delete(path);
        }
      };
    },
    claim(thread) {
      return claimRootThreadIdentity(getStore(), thread);
    },
    conflictError(path, owner) {
      const message =
        typeof owner === "string" && owner.includes(" is already in use")
          ? `${owner} Close the existing root thread or choose a different workspace.`
          : `Agent path ${path} is already in use${
              owner && owner !== "another thread" && owner !== "another creation in progress"
                ? ` by thread ${owner}`
                : ""
            }. Close the existing root thread or choose a different workspace.`;
      const error = new Error(message);
      error.code = "agent_path_conflict";
      error.agentPath = path;
      return error;
    },
  };
}

module.exports = {
  createRootAgentPathGate,
};
