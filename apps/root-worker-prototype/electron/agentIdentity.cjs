"use strict";

// Client-owned agent identity derivation.
//
// Agent identity lives entirely in the desktop client: app-server no longer
// receives, stores, or projects `agentPath`/`taskName`. Root identities are
// derived locally with the same rules the server used to apply, so existing
// threads keep the path they had before the move:
//
// - Project root: sanitized `cwd` basename (`project_root_agent_path_from_cwd`).
// - Chat root: `/chat_<thread id without dashes>`.
// - Self project root: `/self`.
//
// Child paths stay with `InterAgentStore.allocatePath` (`<parent>/<task_name>`);
// this module only derives root identities.

const path = require("node:path");
const crypto = require("node:crypto");

const SELF_ROOT_AGENT_PATH = "/self";
// Matches InterAgentStore's MAX_TASK_NAME_CHARS: each path segment must fit.
const MAX_AGENT_SEGMENT_CHARS = 64;

function boundedSegment(segment, source) {
  if (segment.length <= MAX_AGENT_SEGMENT_CHARS) {
    return segment;
  }
  const suffix = crypto
    .createHash("sha256")
    .update(source)
    .digest("hex")
    .slice(0, 8);
  const prefixLength = MAX_AGENT_SEGMENT_CHARS - suffix.length - 1;
  return `${segment.slice(0, prefixLength).replace(/_+$/, "")}_${suffix}`;
}

/// Port of the server's `project_root_agent_path_from_cwd`.
function projectRootAgentPathFromCwd(cwd) {
  const raw = typeof cwd === "string" ? cwd.trim() : "";
  const basename = raw ? path.basename(raw.replace(/[\\/]+$/, "")) : "";
  const source = basename || "project";
  let sanitized = "";
  let previousUnderscore = false;
  for (const original of source) {
    const ch = original.toLowerCase();
    if (/^[a-z0-9_]$/.test(ch)) {
      sanitized += ch;
      previousUnderscore = ch === "_";
    } else if (!previousUnderscore) {
      sanitized += "_";
      previousUnderscore = true;
    }
  }
  const segment = sanitized.replace(/^_+|_+$/g, "");
  const resolved = !segment || segment === "root"
    ? "project"
    : boundedSegment(segment, source);
  return `/${resolved}`;
}

/// Port of the server's `chat_root_agent_path`: `/chat_<32 hex>` derived from
/// the thread id. Non-uuid ids are sanitized so the segment stays valid.
function chatRootAgentPath(threadId) {
  const compact = typeof threadId === "string" ? threadId.replace(/-/g, "").toLowerCase() : "";
  const hex = compact.replace(/[^0-9a-f]/g, "");
  if (hex.length >= 32) {
    return `/chat_${hex.slice(0, 32)}`;
  }
  const fallback = compact.replace(/[^a-z0-9_]/g, "_").replace(/^_+|_+$/g, "");
  return `/${boundedSegment(`chat_${fallback || "thread"}`, compact)}`;
}

/// True when the thread is the `/self` system root. Mirrors
/// `isSelfProjectThread`: name, path, or the `systemThread` start flag.
function isSelfProjectRoot(thread) {
  return (
    thread?.name === SELF_ROOT_AGENT_PATH ||
    thread?.path === SELF_ROOT_AGENT_PATH ||
    thread?.systemThread === "selfProject"
  );
}

/// True when the thread is a chat root. `threadMode` is the start-time flag;
/// persisted threads are recognised by their chat-compat cwd.
function isChatRoot(thread) {
  if (thread?.threadMode === "chat") {
    return true;
  }
  const cwd = typeof thread?.cwd === "string" ? thread.cwd.replace(/\\/g, "/").replace(/\/+$/, "") : "";
  return cwd.split("/").at(-1) === ".my-codex-root-worker-chat-cwd";
}

/// Derives the root agent path for a root thread. Returns null when the thread
/// is not a root (no usable cwd and not self/chat).
function rootAgentPathForThread(thread) {
  if (isSelfProjectRoot(thread)) {
    return SELF_ROOT_AGENT_PATH;
  }
  const cwd = typeof thread?.cwd === "string" ? thread.cwd.trim() : "";
  if (!cwd) {
    return null;
  }
  if (isChatRoot(thread)) {
    return chatRootAgentPath(thread.id);
  }
  return projectRootAgentPathFromCwd(cwd);
}

module.exports = {
  MAX_AGENT_SEGMENT_CHARS,
  projectRootAgentPathFromCwd,
  rootAgentPathForThread,
};
