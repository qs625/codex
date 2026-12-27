import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertIdentifiersAbsent,
  assertStringsAbsent,
  compactText,
  findNodes,
  jsxElements,
  jsxPropExpression,
  jsxStringProp,
  parseSourceFile,
} from "../test/tsxSource";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { localeStore } from "../i18n";
import type { Thread } from "../types";
import { ComposerUsageFooter } from "./ComposerUsageFooter";

(globalThis as typeof globalThis & { React: typeof React }).React = React;

function makeThread(
  compactTriggerTokens: number | null,
  cacheUsage?: Thread["cacheUsage"],
): Thread {
  return {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "active", activeFlags: [] },
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [],
    tokenUsage: {
      total: { totalTokens: 450000, inputTokens: 0, cachedInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0 },
      last: { totalTokens: 450000, inputTokens: 0, cachedInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0 },
      modelContextWindow: 500000,
    },
    contextUsage: {
      totalBytes: 3,
      budgetUsedPercent: null,
      categories: { compact: 0, skillsMetadata: 0, concreteSkills: 0, toolsMetadata: 0, toolCalls: 0, userMessages: 0, llmMessages: 0, reasoning: 0 },
      loadedSkills: { loadedCount: 0, totalCount: 0, skills: [] },
      compactTriggerTokens,
    },
    cacheUsage,
  };
}

function render(thread: Thread, open: "context" | null = null): string {
  const shellRef = { current: null };
  return renderToStaticMarkup(
    <ComposerUsageFooter
      thread={thread}
      shellRef={shellRef}
      open={open}
      onOpenChange={() => {}}
    />,
  );
}

test("renders compact threshold marker on the progress bar at the right offset", () => {
  localeStore.setPreference("en");
  const markup = render(makeThread(450000));
  assert.match(markup, /composer-context-compact-marker/);
  // 450000 / 500000 = 90%
  assert.match(markup, /composer-context-compact-marker[^>]*style="left:90%"/);
});

test("does not render the compact marker without a threshold", () => {
  localeStore.setPreference("en");
  const markup = render(makeThread(null));
  assert.doesNotMatch(markup, /composer-context-compact-marker/);
});

test("context trigger title carries the compact threshold for assistive tech", () => {
  localeStore.setPreference("en");
  const markup = render(makeThread(450000));
  // The marker is aria-hidden, so the threshold must also surface via the
  // trigger title (e.g. "Context window estimate · Auto-compact at 450K").
  assert.match(markup, /composer-context-trigger[^>]*title="[^"]*Auto-compact at 450K/);
});

test("context popover no longer renders the compact threshold text block", () => {
  // The popover only lays out client-side (effects), so guard the source: the
  // text block and its class must be gone from the component.
  const source = parseSourceFile(new URL("./ComposerUsageFooter.tsx", import.meta.url));
  assertStringsAbsent(source, ["composer-context-compact-threshold"]);
});

test("context legend uses the shared square category swatch", () => {
  const source = parseSourceFile(new URL("./ComposerUsageFooter.tsx", import.meta.url));
  const legend = jsxElements(source, "ul").find(
    (element) => jsxStringProp(element, "className") === "composer-context-legend",
  );
  assert.ok(legend, "context legend is rendered");
  const swatches = jsxElements(legend!, "ContextCategorySwatch");
  assert.equal(swatches.length, 1);
  assert.equal(jsxPropExpression(swatches[0]!, "color")?.getText(), "category.color");
  assert.equal(jsxStringProp(swatches[0]!, "size"), "sm");
  assert.equal(jsxElements(legend!, "i").length, 0, "legend no longer renders a round <i> dot");
});

test("usage popovers keep only values: no titles, close buttons or explanations", () => {
  const source = parseSourceFile(new URL("./ComposerUsageFooter.tsx", import.meta.url));
  // Headers, close button, cache title/status/coverage and the context metadata
  // note were removed from the popovers; only concrete numbers stay.
  assert.equal(jsxElements(source, "header").length, 0, "no <header> in the footer popovers");
  assert.equal(
    findNodes(source, ts.isCallExpression).some(
      (call) => call.arguments[0]?.getText() === '"close"',
    ),
    false,
    "no close label lookup",
  );
  assertIdentifiersAbsent(source, ["cacheStatus"]);
  assert.equal(
    findNodes(source, ts.isPropertyAccessExpression).some(
      (access) => ["title", "coverage", "explanation"].includes(access.name.text) &&
        access.expression.getText() === "cache",
    ),
    false,
    "no cache title/coverage/explanation lookups",
  );
  for (const key of ["updating", "metadataUnavailable"]) {
    assert.equal(
      findNodes(source, ts.isCallExpression).some(
        (call) => call.arguments[0]?.getText() === `"${key}"`,
      ),
      false,
      `no ${key} label lookup`,
    );
  }
  // Sample counts stay for both generation metrics.
  assert.ok(compactText(source).includes("ttftSamples"));
  assert.ok(compactText(source).includes("outputSamples"));
});

test("usage popovers open on hover without a click-pin state", () => {
  const source = parseSourceFile(new URL("./ComposerUsageFooter.tsx", import.meta.url));
  for (const panel of ["context", "cache", "generation"]) {
    assert.ok(
      findNodes(source, ts.isJsxAttribute).some(
        (attribute) =>
          attribute.name.getText() === "onMouseEnter" &&
          compactText(attribute.initializer ?? attribute) ===
            `{()=>scheduleHoverOpen("${panel}")}`,
      ),
      `${panel} trigger opens on mouse enter`,
    );
    assert.ok(
      findNodes(source, ts.isJsxAttribute).some(
        (attribute) =>
          attribute.name.getText() === "onFocus" &&
          compactText(attribute.initializer ?? attribute) ===
            `{()=>{cancelHoverOpen();cancelHoverClose();show("${panel}");}}`,
      ),
      `${panel} trigger opens on focus`,
    );
  }
  assertIdentifiersAbsent(source, ["generationPinned"]);
});

test("footer triggers drop the click-pin popup semantics", () => {
  localeStore.setPreference("en");
  const markup = render(makeThread(450000));
  assert.doesNotMatch(markup, /aria-haspopup/);
});

test("footer triggers show only the numbers: no cache scope or partial marker", () => {
  localeStore.setPreference("en");
  const markup = render(makeThread(450000, {
    epochId: "epoch", reportedRequests: "2", endedRequests: null,
    result: { status: "unknown", reason: "missing_usage" },
    reportedUsage: { inputTokens: "100", cachedInputTokens: "25" },
    generation: {
      generationRate: {
        completedAttempts: "10", samples: "7", outputTokens: "294",
        totalMicros: "7000000", unavailable: false,
      },
      completedAttempts: "20", ttftSamples: "18", ttftTotalMicros: "37800000",
      outputSamples: "7", outputTokens: "294", outputTotalMicros: "7000000",
      incomplete: false, unknownHistory: false, ttftUnavailable: false,
      outputUnavailable: false, pending: false,
    },
  }));
  assert.match(markup, /composer-cache-trigger[^>]*>Cache <strong[^>]*>25\.0%<\/strong><\/button>/);
  assert.match(markup, /composer-generation-trigger[^>]*>.*?TTFT <strong>2\.1 s<\/strong>.*?Gen <strong>42 tok\/s<\/strong><\/span><\/button>/);
  assert.doesNotMatch(markup, /composer-usage-scope|Partial/);
  const source = parseSourceFile(new URL("./ComposerUsageFooter.tsx", import.meta.url));
  assertIdentifiersAbsent(source, ["ttftPartial", "outputPartial"]);
  assertStringsAbsent(source, ["composer-usage-scope"]);
  assert.equal(
    findNodes(source, ts.isCallExpression).some(
      (call) => call.arguments[0]?.getText() === '"partial"',
    ),
    false,
    "no partial label lookup",
  );
  assert.equal(
    findNodes(source, ts.isPropertyAccessExpression).some(
      (access) => access.name.text === "scope" && access.expression.getText() === "cache",
    ),
    false,
    "no cache.scope lookup",
  );
});
