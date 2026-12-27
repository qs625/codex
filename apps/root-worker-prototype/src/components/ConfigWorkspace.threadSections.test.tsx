import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { localeStore } from "../i18n";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
// ConfigWorkspace imports its stylesheet directly; node's test runner cannot
// load CSS, so stub it while keeping every other module real.
registerHooks({
  load(url, context, nextLoad) {
    if (url.endsWith(".css")) return { format: "module", source: "export default {};", shortCircuit: true };
    return nextLoad(url, context);
  },
});
const { ConfigWorkspace } = await import("./ConfigWorkspace");

function render(pendingThreadConfig?: { threadId: string } | null, cloudThreadIds?: ReadonlySet<string>, threadTitles?: ReadonlyMap<string, string>) {
  return renderToStaticMarkup(
    <ConfigWorkspace selectedThreadId="A" isActive onCloseApproved={() => {}} onOpenFile={() => {}}
      threadTitles={threadTitles} pendingThreadConfig={pendingThreadConfig} cloudThreadIds={cloudThreadIds} />,
  );
}

function tabs(markup: string) {
  return [...markup.matchAll(/<button[^>]*data-tab-id="([a-z-]+)"/g)].map((match) => match[1]);
}

test("a pinned thread keeps all ten navigation items, tagging the local ones", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const markup = render({ threadId: "A" }, undefined, new Map([["A", "Design thread"]]));
    assert.deepEqual(tabs(markup), [
      "config-section-account",
      "config-section-config", "config-section-providers",
      "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
      "config-section-application", "config-sub-terminal", "config-sub-mobile",
    ]);
    // The thread scope line names the thread and its project layer.
    assert.match(markup, /class="config-workspace-header config-scope-line"/);
    assert.match(markup, /Thread Design thread · Project layer/);
    // Local items carry the Local tag; project items do not.
    const items = [...markup.matchAll(/<div class="config-nav-item">([\s\S]*?)<\/div>/g)].map((match) => match[1]!);
    assert.equal(items.length, 10);
    const tagged = items.filter((item) => item.includes("config-nav-tag")).map((item) => item.match(/data-tab-id="([a-z-]+)"/)![1]);
    assert.deepEqual(tagged, [
      "config-section-account", "config-section-providers",
      "config-section-application", "config-sub-terminal", "config-sub-mobile",
    ]);
    assert.match(markup, /Current thread configuration context/);
    assert.doesNotMatch(markup, /Show thread|Back to local config/);
    assert.doesNotMatch(markup, /Shared file|共享文件/);
    assert.doesNotMatch(markup, /Open source file|打开源文件/);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("the local User config keeps all ten items and the local-defaults scope line", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const markup = render(null);
    assert.deepEqual(tabs(markup).length, 10);
    assert.match(markup, /class="config-workspace-header config-scope-line"/);
    assert.match(markup, /Local defaults/);
    assert.doesNotMatch(markup, /config-nav-tag/);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("a pinned cloud thread's Providers item is not local; a local thread's is", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const cloud = new Set(["cloud-1"]);
    const markup = render({ threadId: "cloud-1" }, cloud);
    assert.deepEqual(tabs(markup).length, 10);
    // Account + appearance + terminal + mobile; Providers edits the sandbox User layer.
    assert.equal([...markup.matchAll(/class="config-nav-tag"/g)].length, 4);
    const local = render({ threadId: "A" }, cloud);
    assert.equal([...local.matchAll(/class="config-nav-tag"/g)].length, 5);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("a thread opened while a local-only section is remembered starts on model defaults", () => {
  const storage = new Map<string, string>();
  const previous = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: {
      getItem: (key: string) => storage.get(key) ?? null,
      setItem: (key: string, value: string) => { storage.set(key, value); },
      removeItem: (key: string) => { storage.delete(key); },
    },
  });
  try {
    storage.set("config-workspace:section", "application");
    const markup = render({ threadId: "A" });
    assert.match(markup, /data-tab-id="config-section-config"[^>]*aria-selected="true"|aria-selected="true"[^>]*data-tab-id="config-section-config"/);
  } finally {
    if (previous) Object.defineProperty(globalThis, "localStorage", previous);
    else delete (globalThis as { localStorage?: unknown }).localStorage;
  }
});

test("the local default page is Models & reasoning with no folded execution details", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const markup = render(null);
    assert.match(markup, /<h2 tabindex="-1" id="config-models-heading">Models &amp; reasoning<\/h2>/);
    assert.doesNotMatch(markup, /Execution &amp; other defaults|config-execution"/);
    // Execution is its own navigation item, not a details fold inside Config.
    assert.match(markup, /data-tab-id="config-sub-execution"/);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("the cloud thread's model page names the sandbox User layer in the scope line", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const markup = render({ threadId: "cloud-1" }, new Set(["cloud-1"]));
    assert.match(markup, /Thread cloud-1 · Sandbox User layer/);
  } finally {
    localeStore.setPreference(previous);
  }
});
