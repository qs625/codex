import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { assertCatalogParity, getTranslator, localeStore } from "./index";
import { en, zhCN } from "./catalogs/config";
import { AndroidConnectionSection } from "../components/SettingsPanel";
import { validateAndroidConnectionEndpoint, buildAndroidConnectionPayload } from "../lib/androidConnectionPayload";
import { resolveOpenAiAuthState } from "../lib/accountSettings";
import { workspaceReferenceErrors } from "../lib/configWorkspace";
import type { ConfigWorkspaceReadResponse } from "../types";

test("Config catalog has exact key, interpolation and plural parity", () => {
  assertCatalogParity(en, zhCN);
  const english = getTranslator("config", "en");
  const chinese = getTranslator("config", "zh-CN");
  assert.equal(english("items", { count: 1 }), "1 item");
  assert.equal(english("items", { count: 3 }), "3 items");
  assert.equal(chinese("items", { count: 1 }), "1 项");
  assert.equal(chinese("items", { count: 3 }), "3 项");
  for (const t of [english, chinese]) {
    assert.ok(t("savedTarget", { path: "/tmp/中文 workspace/config.toml" }).includes("/tmp/中文 workspace/config.toml"));
    assert.ok(t("missingModelProvider", { model: "raw-model", provider: "raw-provider" }).includes("raw-provider"));
    assert.ok(t("missingImageProvider", { provider: "raw-image" }).includes("raw-image"));
  }
});

test("Config/account projections follow locale while payload and source IDs stay raw", () => {
  const endpoint = "ws://127.0.0.1:9876/raw-path";
  const payload = buildAndroidConnectionPayload({ endpoint, token: "raw-token" });
  const snapshot = {
    target: null, providers: [], values: { model_provider: "raw-provider" }, modelOptions: [],
  } as unknown as ConfigWorkspaceReadResponse;
  const draft = { fields: {}, providers: {}, models: {} };
  try {
    localeStore.setPreference("en");
    const englishError = validateAndroidConnectionEndpoint("https://invalid.test");
    const englishAuth = resolveOpenAiAuthState(null).label;
    const englishRef = workspaceReferenceErrors(snapshot, draft)[0]!;
    const englishMarkup = renderToStaticMarkup(<AndroidConnectionSection endpoint="" token="raw-token" onEndpointChange={() => {}} onTokenChange={() => {}} />);
    localeStore.setPreference("zh-CN");
    assert.notEqual(validateAndroidConnectionEndpoint("https://invalid.test"), englishError);
    assert.notEqual(resolveOpenAiAuthState(null).label, englishAuth);
    const chineseRef = workspaceReferenceErrors(snapshot, draft)[0]!;
    assert.equal(chineseRef.id, englishRef.id);
    assert.equal(chineseRef.target, englishRef.target);
    assert.ok(chineseRef.message.includes("raw-provider"));
    assert.notEqual(chineseRef.message, englishRef.message);
    const chineseMarkup = renderToStaticMarkup(<AndroidConnectionSection endpoint="" token="raw-token" onEndpointChange={() => {}} onTokenChange={() => {}} />);
    // The payload button became an icon-only action with a descriptive
    // aria-label/title, so assert on the localized label instead of the old
    // visible "Copy Payload" text.
    assert.match(englishMarkup, /Copy Android connection/);
    assert.match(chineseMarkup, /复制 Android 连接/);
    assert.equal(buildAndroidConnectionPayload({ endpoint, token: "raw-token" }), payload);
    assert.match(chineseMarkup, /raw-token/);
  } finally { localeStore.setPreference("en"); }
});
