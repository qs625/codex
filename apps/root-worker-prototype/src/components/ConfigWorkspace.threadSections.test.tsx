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

test("a pinned thread only shows its own navigation items", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const markup = render({ threadId: "A" }, undefined, new Map([["A", "Design thread"]]));
    assert.deepEqual(tabs(markup), [
      "config-section-config",
      "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
    ]);
    assert.equal([...markup.matchAll(/role="group"/g)].length, 2);
    assert.doesNotMatch(markup, /config-nav-tag|Cloud account|Providers|Appearance &amp; language|Terminal|Mobile/);
    // The thread scope line names the thread and its project layer.
    assert.match(markup, /class="config-workspace-header config-scope-line"/);
    assert.match(markup, /Thread Design thread · Project layer/);
    assert.match(markup, /Current thread configuration context/);
    assert.doesNotMatch(markup, /本机|Local setting| · Local/);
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

test("a pinned cloud thread keeps Providers while a local thread hides it", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const cloud = new Set(["cloud-1"]);
    const markup = render({ threadId: "cloud-1" }, cloud);
    assert.deepEqual(tabs(markup), [
      "config-section-config", "config-section-providers",
      "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
    ]);
    assert.doesNotMatch(markup, /config-nav-tag/);
    const local = render({ threadId: "A" }, cloud);
    assert.deepEqual(tabs(local), [
      "config-section-config",
      "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
    ]);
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
    assert.doesNotMatch(markup, /data-tab-id="config-section-application"/);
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
