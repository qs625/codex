import assert from "node:assert/strict";
import test from "node:test";
import { assertCatalogParity, getTranslator, localeStore } from "./index";
import * as usage from "./catalogs/usage";
import * as terminal from "./catalogs/terminal";
import * as conversation from "./catalogs/conversation";
import * as workspace from "./catalogs/workspace";
import { buildGenerationUsageDisplay } from "../lib/generationUsage";
import { buildCacheUsageDisplay } from "../lib/cacheUsage";
import { relatedThreadLifecycleLabel } from "../lib/relatedThreadContext";
import type { GenerationUsageSnapshot } from "../types";

test("owned catalogs preserve exact keys, interpolations, plural branches and raw terms", () => {
  for (const catalog of [usage, terminal, conversation, workspace]) {
    assertCatalogParity(catalog.en, catalog.zhCN);
  }
  assert.equal(getTranslator("usage", "zh-CN")("unknownSamples", { samples: "2", count: 2 }), "2 个样本 · 覆盖范围未知");
  assert.equal(getTranslator("usage", "en")("unknownSamples", { samples: "1", count: 1 }), "1 sample · Unknown coverage");
  assert.equal(getTranslator("conversation", "zh-CN")("agentMessage", { text: "/root/Raw Thread" }), "Agent：/root/Raw Thread");
});

test("context allocation explanations resolve in the panel workspace namespace", () => {
  for (const locale of ["en", "zh-CN"] as const) {
    const t = getTranslator("workspace", locale);
    assert.notEqual(t("categoryAllocationEstimate"), "categoryAllocationEstimate");
    assert.notEqual(t("reasoningEstimateUnknown"), "reasoningEstimateUnknown");
    assert.ok(t("categoryAllocationEstimate").includes("tokenizer"));
  }
});

test("same usage facts reproject in both languages with independent coverage and exact bigint counts", () => {
  const previous = localeStore.getSnapshot().preference;
  const generation: GenerationUsageSnapshot = {
    completedAttempts: "10", ttftSamples: "10", ttftTotalMicros: "79000000",
    outputSamples: "1", outputTokens: "50", outputTotalMicros: "1000000",
    generationRate: {
      completedAttempts: "2", samples: "1", outputTokens: "240",
      totalMicros: "4000000", unavailable: false,
    },
    incomplete: true, unknownHistory: true, ttftUnavailable: false, outputUnavailable: false, pending: true,
  };
  const cache = {
    epochId: "raw-epoch", reportedRequests: "1", endedRequests: null,
    result: { status: "unknown" as const, reason: "missing_usage" as const },
    reportedUsage: { inputTokens: "9007199254740993", cachedInputTokens: "9007199254740992" },
  };
  const original = JSON.stringify({ generation, cache });
  try {
    localeStore.setPreference("en");
    const english = buildGenerationUsageDisplay(generation);
    assert.equal(english.outputCoverage, "1/2 normal completed attempts since metric update");
    assert.equal(english.output, "60 tok/s");
    const { generationRate: _rate, ...legacy } = generation;
    const legacyDisplay = buildGenerationUsageDisplay(legacy);
    assert.equal(legacyDisplay.output, "—");
    assert.equal(legacyDisplay.outputStatus, "No samples");
    assert.equal(legacyDisplay.outputCoverage, "0/0 normal completed attempts since metric update");
    localeStore.setPreference("zh-CN");
    const chinese = buildGenerationUsageDisplay(generation);
    assert.equal(chinese.ttft, "7.9 秒");
    assert.equal(chinese.output, "60 token/秒");
    assert.equal(chinese.ttftCoverage, "10 个样本 · 覆盖范围未知");
    assert.equal(chinese.outputCoverage, "新口径 2 个正常完成请求中有 1 个有效样本");
    assert.equal(chinese.ttftPartial, true);
    assert.deepEqual(chinese.counts, english.counts);
    const cached = buildCacheUsageDisplay(cache);
    assert.equal(cached.scopeKind, "reported");
    assert.equal(cached.counts?.input, "9,007,199,254,740,993");
    assert.equal(cached.counts?.uncached, "1");
    assert.equal(relatedThreadLifecycleLabel({ type: "active", activeFlags: ["waitingOnApproval"] }), "等待审批");
    localeStore.setPreference("en");
    assert.deepEqual(buildGenerationUsageDisplay(generation), english);
    assert.equal(JSON.stringify({ generation, cache }), original);
  } finally {
    localeStore.setPreference(previous);
  }
});
