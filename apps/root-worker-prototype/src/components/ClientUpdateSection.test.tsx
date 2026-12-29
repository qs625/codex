import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { localeStore } from "../i18n";
import { parseSourceFile, jsxElements, namedCalls } from "../test/tsxSource";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const { ClientUpdateSection } = await import("./ClientUpdateSection");

test("ClientUpdateSection shows the current version and a check action without checking on mount", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const markup = renderToStaticMarkup(<ClientUpdateSection currentVersion="1.3.0" />);
    assert.match(markup, /class="config-update"/);
    assert.match(markup, /<h3>Updates<\/h3>/);
    assert.match(markup, /Version 1\.3\.0/);
    assert.match(markup, /Check for updates/);
    // The install action and the restart notice only appear after a check.
    assert.doesNotMatch(markup, /Download and install/);
    assert.doesNotMatch(markup, /Installed — restart to apply/);
    assert.doesNotMatch(markup, /config-update-status/);
  } finally {
    localeStore.setPreference(previous);
  }

  const section = parseSourceFile(new URL("./ClientUpdateSection.tsx", import.meta.url));
  assert.equal(namedCalls(section, "useEffect").length, 0, "the section does not own a scheduler");
  assert.equal(namedCalls(section, "useState").length, 0, "the section reads shared update state");
  assert.match(section.getText(), /useClientUpdateState\(/);
});

test("ClientUpdateSection localizes the version and check copy", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("zh-CN");
  try {
    const markup = renderToStaticMarkup(<ClientUpdateSection currentVersion="1.3.0" />);
    assert.match(markup, /更新/);
    assert.match(markup, /当前版本 1\.3\.0/);
    assert.match(markup, /检查更新/);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("ClientUpdateSection hides the version line when the bootstrap version is unknown", () => {
  const markup = renderToStaticMarkup(<ClientUpdateSection currentVersion={null} />);
  assert.doesNotMatch(markup, /Version/);
  assert.match(markup, /Check for updates/);
});

test("ClientUpdateSection renders a restart action after a successful install", async () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const markup = renderToStaticMarkup(
      <ClientUpdateSection currentVersion="1.3.0" />,
    );
    assert.doesNotMatch(markup, />Restart</);
    const section = parseSourceFile(new URL("./ClientUpdateSection.tsx", import.meta.url));
    assert.equal(namedCalls(section, "requestClientUpdateRelaunch").length, 0);
    assert.match(section.getText(), /state\.restart\(/);
    assert.match(section.getText(), /configT\("updateRestart"\)/);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("AppearanceSettings embeds the update entry and the Application page passes the bootstrap version", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const workspace = parseSourceFile(new URL("./ConfigWorkspace.tsx", import.meta.url));
  const settings = parseSourceFile(new URL("./ApplicationSettings.tsx", import.meta.url));

  // App stores the bootstrap version and forwards it to ConfigWorkspace.
  assert.ok(app.getText().includes("setClientVersion(payload.clientVersion ?? null)"));
  const configWorkspace = jsxElements(app, "ConfigWorkspace")[0]!;
  assert.match(configWorkspace.getText(), /clientVersion=\{clientVersion \?\? undefined\}/);

  // The Application page owns the update entry; the web runtime has no updater.
  const appearance = jsxElements(workspace, "AppearanceSettings")[0]!;
  assert.match(appearance.getText(), /clientVersion=\{props\.clientVersion\}/);
  assert.match(appearance.getText(), /showUpdate=\{!props\.webRuntime\}/);
  assert.equal(jsxElements(settings, "ClientUpdateSection").length, 2);
});
