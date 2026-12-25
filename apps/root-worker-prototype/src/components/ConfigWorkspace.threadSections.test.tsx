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
  return [...markup.matchAll(/<button[^>]*role="tab"[^>]*data-section="([a-z]+)"|<button[^>]*data-section="([a-z]+)"[^>]*role="tab"/g)]
    .map((match) => match[1] ?? match[2]);
}

test("a pinned thread's config only renders its own sections as tabs", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const markup = render({ threadId: "A" }, undefined, new Map([["A", "Design thread"]]));
    assert.deepEqual(tabs(markup), ["config", "instructions", "compact", "skills"]);
    for (const hidden of ["account", "providers", "application"]) {
      assert.doesNotMatch(markup, new RegExp(`data-section="${hidden}"`));
    }
    assert.match(markup, /class="config-workspace-header"/);
    assert.match(markup, /Design thread/);
    assert.doesNotMatch(markup, /Thread: A|Thread：A/);
    assert.doesNotMatch(markup, /Show thread|Back to local config/);
    assert.doesNotMatch(markup, /Shared file|共享文件/);
    assert.doesNotMatch(markup, /Open source file|打开源文件/);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("the local User config keeps all seven tabs", () => {
  const markup = render(null);
  assert.deepEqual(tabs(markup), ["account", "config", "providers", "instructions", "compact", "skills", "application"]);
  assert.doesNotMatch(markup, /class="config-workspace-header"/);
});

test("a pinned cloud thread also exposes Providers, since its User layer lives on the sandbox", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const cloud = new Set(["cloud-1"]);
    const markup = render({ threadId: "cloud-1" }, cloud);
    assert.deepEqual(tabs(markup), ["config", "providers", "instructions", "compact", "skills"]);
    assert.doesNotMatch(markup, /data-section="account"/);
    assert.doesNotMatch(markup, /data-section="application"/);
    assert.match(markup, /class="config-workspace-header"/);
    // A local thread keeps its project-layer tabs only, even when other
    // threads are cloud threads.
    const local = render({ threadId: "A" }, cloud);
    assert.deepEqual(tabs(local), ["config", "instructions", "compact", "skills"]);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("a thread opened while a User-layer section is remembered starts on Config", () => {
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
    storage.set("config-workspace:section", "providers");
    const markup = render({ threadId: "A" });
    assert.deepEqual(tabs(markup), ["config", "instructions", "compact", "skills"]);
    assert.match(markup, /data-section="config"[^>]*aria-selected="true"|aria-selected="true"[^>]*data-section="config"/);
  } finally {
    if (previous) Object.defineProperty(globalThis, "localStorage", previous);
    else delete (globalThis as { localStorage?: unknown }).localStorage;
  }
});
