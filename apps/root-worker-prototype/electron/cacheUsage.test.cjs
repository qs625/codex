const test = require("node:test");
const assert = require("node:assert/strict");
const { normalizeThreadCacheUsage } = require("./cacheUsage.cjs");
const { mergeThreadSnapshots } = require("./threadSnapshots.cjs");

test("cache facts preserve exact decimal counts and unknown coverage", () => {
  const snapshot = {
    epochId: "epoch",
    reportedRequests: "9007199254740993",
    endedRequests: null,
    result: { status: "unknown", reason: "unproven_transport" },
  };
  assert.equal(normalizeThreadCacheUsage(snapshot), snapshot);
  for (const value of [undefined, null, {}, { ...snapshot, reportedRequests: 9007199254740992 }]) {
    assert.equal(normalizeThreadCacheUsage(value), null);
  }
  const known = {
    ...snapshot,
    endedRequests: "9007199254740993",
    result: { status: "known", inputTokens: "18014398509481986", cachedInputTokens: "0" },
  };
  assert.equal(normalizeThreadCacheUsage(known), known);
  assert.equal(normalizeThreadCacheUsage({ ...known, result: { ...known.result, cachedInputTokens: -1 } }), null);
});

test("cache-only snapshot keeps context unknown and token-only snapshot keeps cache", () => {
  const cacheUsage = {
    epochId: "epoch",
    reportedRequests: "0",
    endedRequests: "0",
    result: { status: "empty" },
  };
  const existing = { id: "thread", turns: [], tokenUsage: null, contextUsage: null };
  const cached = mergeThreadSnapshots(existing, { id: "thread", turns: [], cacheUsage });
  assert.equal(cached.tokenUsage, null);
  assert.equal(cached.contextUsage, null);
  assert.equal(cached.cacheUsage, cacheUsage);
  const next = mergeThreadSnapshots(cached, { id: "thread", turns: [], tokenUsage: null });
  assert.equal(next.cacheUsage, cacheUsage);
});
