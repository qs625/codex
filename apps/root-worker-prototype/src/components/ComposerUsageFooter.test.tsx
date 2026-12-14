import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { localeStore } from "../i18n";
import type { Thread } from "../types";
import { ComposerUsageFooter } from "./ComposerUsageFooter";

(globalThis as typeof globalThis & { React: typeof React }).React = React;

function makeThread(compactTriggerTokens: number | null): Thread {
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
  const source = readFileSync(new URL("./ComposerUsageFooter.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(source, /composer-context-compact-threshold/);
});
