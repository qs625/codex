import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";
import {
  assertIdentifiersAbsent,
  compactText,
  findNodes,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
} from "../test/tsxSource";
import { configWorkspaceSections, type ConfigWorkspaceSection } from "../lib/configWorkspace";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const { ConfigWorkspaceSectionTabs, nextVisibleSection } = await import("./ConfigWorkspaceSectionTabs");

const labels: Record<ConfigWorkspaceSection, string> = {
  account: "Account", config: "Config", providers: "Providers",
  instructions: "Instructions", compact: "Compact", skills: "Skills", application: "Application",
};

function tabs(scope: "user" | "thread", section: ConfigWorkspaceSection, extra: Partial<React.ComponentProps<typeof ConfigWorkspaceSectionTabs>> = {}) {
  return renderToStaticMarkup(
    <ConfigWorkspaceSectionTabs sections={configWorkspaceSections(scope)} section={section} labels={labels}
      ariaLabel="Configuration sections" narrow={false} busy={false} conflict={false} onNavigate={() => {}} {...extra} />,
  );
}

function renderedSections(markup: string) {
  return [...markup.matchAll(/data-section="([a-z]+)"/g)].map((match) => match[1]);
}

test("user scope keeps the full seven-section navigation in order", () => {
  assert.deepEqual(renderedSections(tabs("user", "config")), [
    "account", "config", "providers", "instructions", "compact", "skills", "application",
  ]);
});

test("thread scope renders only the thread's own sections and no User-layer tabs", () => {
  const markup = tabs("thread", "config");
  assert.deepEqual(renderedSections(markup), ["config", "instructions", "compact", "skills"]);
  for (const hidden of ["account", "providers", "application"]) {
    assert.doesNotMatch(markup, new RegExp(`data-section="${hidden}"`));
  }
  assert.match(markup, /role="tab"[^>]*aria-selected="true"[^>]*data-section="config"|data-section="config"[^>]*aria-selected="true"/);
  assert.equal([...markup.matchAll(/role="tab"/g)].length, 4);
  assert.equal([...markup.matchAll(/tabindex="0"/g)].length, 1);
});

test("thread scope roving tabindex follows the visible section, and disabling keeps Account reachable", () => {
  const thread = tabs("thread", "skills", { busy: true, conflict: false });
  assert.match(thread, /data-section="skills"[^>]*aria-selected="true"[^>]*tabindex="0"|tabindex="0"[^>]*data-section="skills"/);
  // Every visible thread section is disabled while loading/conflicted.
  for (const item of ["config", "instructions", "compact", "skills"]) {
    assert.match(thread, new RegExp(`data-section="${item}"[^>]*disabled=""|disabled=""[^>]*data-section="${item}"`));
  }
  const user = tabs("user", "account", { busy: true, conflict: false });
  assert.doesNotMatch(user, /data-section="account"[^>]*disabled|disabled=""[^>]*data-section="account"/);
});

test("arrow-key navigation cycles only through the visible sections", () => {
  const thread = configWorkspaceSections("thread");
  assert.deepEqual(thread, ["config", "instructions", "compact", "skills"]);
  assert.equal(nextVisibleSection(thread, "skills", 1), "config");
  assert.equal(nextVisibleSection(thread, "config", -1), "skills");
  assert.equal(nextVisibleSection(thread, "instructions", 1), "compact");
  // A hidden current section (stored User-layer preference) starts at Config.
  assert.equal(nextVisibleSection(thread, "account", 1), "instructions");
  const user = configWorkspaceSections("user");
  assert.equal(nextVisibleSection(user, "application", 1), "account");
  assert.equal(nextVisibleSection(user, "account", -1), "application");
  assert.equal(nextVisibleSection(user, "providers", 1), "instructions");
});

test("a cloud thread adds Providers to its own sections, keeping the User-layer order", () => {
  const cloud = configWorkspaceSections("thread", true);
  assert.deepEqual(cloud, ["config", "providers", "instructions", "compact", "skills"]);
  assert.equal(nextVisibleSection(cloud, "config", 1), "providers");
  assert.equal(nextVisibleSection(cloud, "providers", 1), "instructions");
  assert.equal(nextVisibleSection(cloud, "config", -1), "skills");
  // Account and Application stay local-only even on a cloud thread.
  assert.equal(cloud.includes("account"), false);
  assert.equal(cloud.includes("application"), false);
  // A local thread is unchanged.
  assert.deepEqual(configWorkspaceSections("thread", false), ["config", "instructions", "compact", "skills"]);
});

test("ConfigWorkspace renders tabs from the scope's visible sections, not a fixed list", () => {
  const workspace = parseSourceFile(new URL("./ConfigWorkspace.tsx", import.meta.url));

  // Tabs come from the pinned thread's visible sections, not a hard-coded list.
  const visible = findNodes(workspace, ts.isVariableDeclaration).find(
    (declaration) => declaration.name.getText() === "visibleSections",
  );
  assert.ok(visible, "visibleSections declaration");
  assert.equal(
    namedCalls(visible!.initializer!, "visibleSectionsFor")[0]?.arguments[0]?.getText(),
    "threadTarget",
  );
  // The visible sections come from the layer-aware helper, which takes the
  // cloud-thread flag so a cloud thread can expose its Providers tab.
  const helper = findNodes(workspace, ts.isVariableDeclaration).find(
    (declaration) => declaration.name.getText() === "visibleSectionsFor",
  );
  assert.ok(helper, "visibleSectionsFor declaration");
  const helperCalls = namedCalls(helper!.initializer!, "configWorkspaceSections");
  assert.equal(helperCalls.length, 1);
  assert.equal(helperCalls[0]!.arguments[1]?.getText(), "isCloudThread(threadId)");
  const tabs = jsxElements(workspace, "ConfigWorkspaceSectionTabs");
  assert.equal(tabs.length, 1, "single tabs render site");
  assert.equal(jsxPropExpression(tabs[0]!, "sections")?.getText(), "visibleSections");

  // No hard-coded Section[] list survives.
  assert.equal(
    findNodes(workspace, ts.isVariableDeclaration).some(
      (declaration) =>
        declaration.name.getText() === "sections" &&
        declaration.type?.getText().replace(/\s+/g, "") === "Section[]",
    ),
    false,
    "no fixed sections list",
  );

  // A thread's own config drops User-layer sections from the initial state.
  assert.ok(
    compactText(workspace).includes("pending&&!visibleSectionsFor(pending).includes(initial)"),
  );
});
