const test = require("node:test");
const assert = require("node:assert/strict");
const { normalizeThreadCacheUsage } = require("./cacheUsage.cjs");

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
