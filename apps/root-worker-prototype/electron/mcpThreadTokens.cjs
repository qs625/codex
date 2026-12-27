"use strict";

const { randomBytes, timingSafeEqual } = require("node:crypto");

const VALID_KINDS = new Set(["native", "acp"]);

function createMcpThreadTokenStore({
  randomToken = () => randomBytes(32).toString("hex"),
  now = Date.now,
} = {}) {
  // token -> { threadId, kind, issuedAt }
  const byToken = new Map();
  // threadId -> { token, kind, issuedAt }
  const byThread = new Map();
  // threadId -> kind. Thread kind is a thread property and survives token
  // revocation so an ACP thread cannot fall back to native tool exposure.
  const kindByThread = new Map();

  function normalizeThreadId(threadId) {
    if (typeof threadId !== "string") return null;
    const trimmed = threadId.trim();
    return trimmed ? trimmed : null;
  }

  function normalizeKind(kind) {
    return VALID_KINDS.has(kind) ? kind : "native";
  }

  function removeEntry(threadId, entry) {
    if (byThread.get(threadId) === entry) byThread.delete(threadId);
    if (byToken.get(entry.token) === entry) byToken.delete(entry.token);
  }

  function issue(threadId, { kind = "native" } = {}) {
    const normalizedThreadId = normalizeThreadId(threadId);
    if (!normalizedThreadId) {
      throw new Error("MCP thread token requires a non-empty threadId");
    }
    const normalizedKind = normalizeKind(kind);
    const previous = byThread.get(normalizedThreadId);
    if (previous) removeEntry(normalizedThreadId, previous);

    let token = randomToken();
    while (typeof token !== "string" || !token || byToken.has(token)) {
      token = randomToken();
    }
    const entry = {
      token,
      threadId: normalizedThreadId,
      kind: normalizedKind,
      issuedAt: now(),
    };
    byToken.set(token, entry);
    byThread.set(normalizedThreadId, entry);
    kindByThread.set(normalizedThreadId, normalizedKind);
    return {
      token,
      threadId: normalizedThreadId,
      kind: normalizedKind,
      issuedAt: entry.issuedAt,
    };
  }

  function revoke(threadId) {
    const normalizedThreadId = normalizeThreadId(threadId);
    if (!normalizedThreadId) return false;
    const entry = byThread.get(normalizedThreadId);
    if (!entry) return false;
    removeEntry(normalizedThreadId, entry);
    return true;
  }

  /// Drop the remembered thread kind so a deleted/archived ACP thread id can
  /// be reused as a native thread. `revoke` intentionally keeps the kind (a
  /// revoked ACP thread must not fall back to native tool exposure); this is
  /// the explicit "thread is gone" escape hatch for archive/delete.
  function forgetThreadKind(threadId) {
    const normalizedThreadId = normalizeThreadId(threadId);
    if (!normalizedThreadId) return false;
    return kindByThread.delete(normalizedThreadId);
  }

  function resolveEntry(token) {
    if (typeof token !== "string" || !token) return null;
    const candidate = byToken.get(token);
    if (!candidate) return null;
    const expected = Buffer.from(candidate.token);
    const provided = Buffer.from(token);
    if (expected.length !== provided.length || !timingSafeEqual(expected, provided)) {
      return null;
    }
    return {
      threadId: candidate.threadId,
      kind: candidate.kind,
      issuedAt: candidate.issuedAt,
    };
  }

  function resolve(token) {
    return resolveEntry(token)?.threadId ?? null;
  }

  function kindForThread(threadId) {
    const normalizedThreadId = normalizeThreadId(threadId);
    if (!normalizedThreadId) return null;
    return kindByThread.get(normalizedThreadId) ?? null;
  }

  function isAcpThread(threadId) {
    return kindForThread(threadId) === "acp";
  }

  function clear() {
    byToken.clear();
    byThread.clear();
    kindByThread.clear();
  }

  return {
    issue,
    revoke,
    forgetThreadKind,
    resolve,
    resolveEntry,
    kindForThread,
    isAcpThread,
    clear,
  };
}

module.exports = {
  createMcpThreadTokenStore,
};
