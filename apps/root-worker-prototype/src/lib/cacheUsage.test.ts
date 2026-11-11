import test from "node:test";
import assert from "node:assert/strict";
import { buildCacheUsageDisplay } from "./cacheUsage";
import type { CacheUsageSnapshot } from "../types";

const snapshot = (result: CacheUsageSnapshot["result"]): CacheUsageSnapshot => ({
  epochId: "epoch",
  reportedRequests: "3",
  endedRequests: "3",
  result,
});

test("cache display uses weighted complete-input totals and exact decimal counts", () => {
  const display = buildCacheUsageDisplay(snapshot({
    status: "known", inputTokens: "30000", cachedInputTokens: "27900",
  }));
  assert.equal(display.label, "93.0%");
  assert.deepEqual(display.counts, { input: "30,000", cached: "27,900", uncached: "2,100" });
  assert.equal(display.coverage, "3 of 3 ended requests reported");
  const large = buildCacheUsageDisplay(snapshot({
    status: "known", inputTokens: "18014398509481986", cachedInputTokens: "9007199254740993",
  }));
  assert.equal(large.label, "50.0%");
  assert.equal(large.counts?.cached, "9,007,199,254,740,993");
});

test("empty, legacy, missing usage, unknown scope and zero input remain distinct", () => {
  assert.equal(buildCacheUsageDisplay(null).label, "Unknown");
  assert.equal(buildCacheUsageDisplay(snapshot({ status: "empty" })).label, "—");
  assert.equal(buildCacheUsageDisplay(snapshot({ status: "not_applicable" })).label, "Unknown");
  const missing = buildCacheUsageDisplay({
    ...snapshot({ status: "unknown", reason: "missing_usage" }), endedRequests: "4",
  });
  assert.equal(missing.label, "Unknown");
  assert.equal(missing.counts, null);
  assert.equal(missing.coverage, "3 of 4 ended requests reported");
  const unknownScope = buildCacheUsageDisplay({
    ...snapshot({ status: "unknown", reason: "unproven_transport" }), endedRequests: null,
  });
  assert.equal(unknownScope.label, "Unknown");
  assert.match(unknownScope.coverage, /total request scope unknown/);
});

test("percentage boundaries preserve real zero/full hits and do not round partials into them", () => {
  for (const [inputTokens, cachedInputTokens, label] of [
    ["1000", "0", "0%"],
    ["1000", "1000", "100%"],
    ["100000", "1", "<0.1%"],
    ["100000", "99999", ">99.9%"],
  ]) {
    assert.equal(buildCacheUsageDisplay(snapshot({ status: "known", inputTokens, cachedInputTokens })).label, label);
  }
  for (const [inputTokens, cachedInputTokens] of [["1", "2"], ["0", "0"], ["-1", "0"]]) {
    assert.equal(buildCacheUsageDisplay(snapshot({ status: "known", inputTokens, cachedInputTokens })).label, "Unknown");
  }
  assert.equal(buildCacheUsageDisplay(snapshot({ status: "unavailable", reason: "overflow" })).label, "Unknown");
});

test("reported subsets keep real ratios independent of overall coverage", () => {
  for (const result of [
    { status: "unknown", reason: "unproven_transport" },
    { status: "unknown", reason: "missing_usage" },
    { status: "unavailable", reason: "invalid_counts" },
  ] as const) {
    const display = buildCacheUsageDisplay({
      ...snapshot(result), endedRequests: null,
      reportedUsage: { inputTokens: "100", cachedInputTokens: "25" },
    });
    assert.equal(display.label, "25.0%");
    assert.equal(display.scope, "Reported requests");
    assert.equal(display.scopeKind, "reported");
    assert.equal(display.explanation, "Partial · Reported requests");
    assert.deepEqual(display.counts, { input: "100", cached: "25", uncached: "75" });
  }
  const partial = { ...snapshot({ status: "unknown", reason: "unproven_transport" }), endedRequests: null };
  assert.equal(buildCacheUsageDisplay({ ...partial, reportedUsage: { inputTokens: "100", cachedInputTokens: "0" } }).label, "0%");
  for (const reportedUsage of [
    { inputTokens: "0", cachedInputTokens: "0" },
    { inputTokens: "1", cachedInputTokens: "2" },
    { inputTokens: "-1", cachedInputTokens: "0" },
  ]) assert.equal(buildCacheUsageDisplay({ ...partial, reportedUsage }).label, "Unknown");
  assert.equal(buildCacheUsageDisplay({ ...snapshot({ status: "unavailable", reason: "overflow" }),
    reportedUsage: { inputTokens: "10", cachedInputTokens: "5" },
  }).counts, null);
  for (const result of [
    { status: "known", inputTokens: "100", cachedInputTokens: "0" },
    { status: "empty" },
    { status: "not_applicable" },
    { status: "unavailable", reason: "overflow" },
  ] as const) {
    assert.deepEqual(
      buildCacheUsageDisplay({ ...snapshot(result), reportedUsage: { inputTokens: "100", cachedInputTokens: "50" } }),
      buildCacheUsageDisplay(snapshot(result)),
    );
  }
});
