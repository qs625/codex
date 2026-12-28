import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import {
  compactText,
  findNodes,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
} from "../test/tsxSource";
import {
  configNavGroups,
  configNavItem,
  normalizeConfigSubpage,
  type ConfigNavItem,
} from "../lib/configWorkspace";
import { getTranslator } from "../i18n";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const { ConfigWorkspaceSectionTabs, nextVisibleItem } = await import("./ConfigWorkspaceSectionTabs");

const labels = getTranslator("config", "en");

function renderTabs(scope: "user" | "thread", section: ConfigNavItem["section"], subpage: ConfigNavItem["subpage"] = null, cloud = false, extra: Partial<React.ComponentProps<typeof ConfigWorkspaceSectionTabs>> = {}) {
  const groups = configNavGroups(scope === "thread", cloud);
  const active = configNavItem(section, subpage, scope === "thread", cloud);
  return renderToStaticMarkup(
    <ConfigWorkspaceSectionTabs groups={groups} active={active} labels={(key) => labels(key)}
      ariaLabel="Configuration sections" narrow={false} busy={false} conflict={false} onNavigate={() => {}} {...extra} />,
  );
}

function renderedItems(markup: string) {
  return [...markup.matchAll(/data-tab-id="([a-z-]+)"/g)].map((match) => match[1]);
}

test("user scope renders four groups and ten items in order", () => {
  const markup = renderTabs("user", "config");
  assert.deepEqual(renderedItems(markup), [
    "config-section-account",
    "config-section-config", "config-section-providers",
    "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
    "config-section-application", "config-sub-terminal", "config-sub-mobile",
  ]);
  assert.equal([...markup.matchAll(/role="group"/g)].length, 4);
  assert.equal([...markup.matchAll(/role="tab"/g)].length, 10);
  assert.equal([...markup.matchAll(/tabindex="0"/g)].length, 1);
  assert.match(markup, /data-tab-id="config-section-config"[^>]*aria-selected="true"|aria-selected="true"[^>]*data-tab-id="config-section-config"/);
  // Group labels are plain, non-focusable text.
  assert.equal([...markup.matchAll(/class="config-nav-group-label"/g)].length, 4);
  assert.doesNotMatch(markup, /class="config-nav-group-label"[^>]*tabindex/);
  // The settings entry never renders local-only tags.
  assert.doesNotMatch(markup, /config-nav-tag/);
});

test("thread scope renders only the thread's own groups and items", () => {
  const markup = renderTabs("thread", "config");
  assert.deepEqual(renderedItems(markup), [
    "config-section-config",
    "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
  ]);
  assert.equal([...markup.matchAll(/role="group"/g)].length, 2);
  assert.equal([...markup.matchAll(/role="tab"/g)].length, 5);
  assert.equal([...markup.matchAll(/class="config-nav-group-label"/g)].length, 2);
  assert.doesNotMatch(markup, /config-nav-tag/);
  assert.doesNotMatch(markup, /Cloud account|Providers|Appearance &amp; language|Terminal|Mobile/);
});

test("a cloud thread keeps Providers and hides the other local items", () => {
  const markup = renderTabs("thread", "config", null, true);
  assert.deepEqual(renderedItems(markup), [
    "config-section-config", "config-section-providers",
    "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
  ]);
  assert.equal([...markup.matchAll(/role="group"/g)].length, 2);
  assert.equal([...markup.matchAll(/role="tab"/g)].length, 6);
  assert.doesNotMatch(markup, /config-nav-tag/);
});

test("roving tabindex follows the active item and thread items disable while busy", () => {
  const thread = renderTabs("thread", "skills", null, false, { busy: true, conflict: false });
  assert.match(thread, /data-tab-id="config-section-skills"[^>]*aria-selected="true"[^>]*tabindex="0"|tabindex="0"[^>]*data-tab-id="config-section-skills"/);
  for (const id of ["config-section-config", "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills"]) {
    assert.match(thread, new RegExp(`data-tab-id="${id}"[^>]*disabled=""|disabled=""[^>]*data-tab-id="${id}"`));
  }
  const user = renderTabs("user", "account", null, false, { busy: true, conflict: false });
  assert.doesNotMatch(user, /data-tab-id="config-section-account"[^>]*disabled|disabled=""[^>]*data-tab-id="config-section-account"/);
});

test("arrow-key navigation cycles through the rendered items", () => {
  const items = configNavGroups(false).flatMap((group) => group.items);
  assert.equal(items.length, 10);
  assert.equal(nextVisibleItem(items, items[9]!, 1), items[0]);
  assert.equal(nextVisibleItem(items, items[0]!, -1), items[9]);
  assert.equal(nextVisibleItem(items, items[2]!, 1), items[3]);
  // A stored section that is not in the list starts from the first item.
  const unknown = { ...items[0]!, id: "unknown" };
  assert.equal(nextVisibleItem(items, unknown, 1), items[1]);
  const threadItems = configNavGroups(true).flatMap((group) => group.items);
  assert.equal(threadItems.length, 5);
  assert.equal(nextVisibleItem(threadItems, threadItems[4]!, 1), threadItems[0]);
  assert.equal(nextVisibleItem(threadItems, threadItems[0]!, -1), threadItems[4]);
});

test("legacy section preferences map to the default sub-page", () => {
  assert.equal(normalizeConfigSubpage("config", null), "model");
  assert.equal(normalizeConfigSubpage("config", "execution"), "execution");
  assert.equal(normalizeConfigSubpage("application", null), "appearance");
  assert.equal(normalizeConfigSubpage("application", "terminal"), "terminal");
  assert.equal(normalizeConfigSubpage("application", "mobile"), "mobile");
  assert.equal(normalizeConfigSubpage("providers", "terminal"), null);
  // User-scope items keep the legacy section order inside the new groups.
  assert.deepEqual(
    configNavGroups(false).flatMap((group) => group.items.map((item) => item.section)),
    ["account", "config", "providers", "config", "instructions", "compact", "skills", "application", "application", "application"],
  );
});

test("ConfigWorkspace renders grouped navigation from configNavGroups, not a fixed list", () => {
  const workspace = parseSourceFile(new URL("./ConfigWorkspace.tsx", import.meta.url));
  const groups = findNodes(workspace, ts.isVariableDeclaration).find(
    (declaration) => declaration.name.getText() === "groups",
  );
  assert.ok(groups, "groups declaration");
  assert.equal(namedCalls(groups!.initializer!, "configNavGroups").length, 1);
  const tabs = jsxElements(workspace, "ConfigWorkspaceSectionTabs");
  assert.equal(tabs.length, 1, "single tabs render site");
  assert.equal(jsxPropExpression(tabs[0]!, "groups")?.getText(), "groups");
  assert.equal(jsxPropExpression(tabs[0]!, "active")?.getText(), "activeItem");
  // The old hard-coded label map is gone.
  assert.equal(compactText(workspace).includes("sectionLabels"), false);
  // No folded execution block remains: execution is its own sub-page.
  assert.equal(compactText(workspace).includes("executionOtherDefaults"), false);
});
