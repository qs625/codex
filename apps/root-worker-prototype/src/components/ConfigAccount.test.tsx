import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertCallCount,
  assertIdentifiersAbsent,
  compactText,
  findNodes,
  namedCalls,
  parseSourceFile,
} from "../test/tsxSource";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { localeStore } from "../i18n";
import { cloudLoginErrorMessage } from "../lib/cloudLogin";
import { setCloudAuthStatus } from "../lib/useCloudAuthStatus";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const { ConfigAccount } = await import("./ConfigAccount");

test("ConfigAccount renders the signed-out card with a primary sign-in button", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("zh-CN");
  setCloudAuthStatus({ state: "loggedOut", username: null });
  try {
    const markup = renderToStaticMarkup(<ConfigAccount />);
    assert.match(markup, /<h2[^>]*>云端账号<\/h2>/);
    assert.match(markup, /未登录/);
    assert.match(markup, /登录后连接云端 Agent 与对话/);
    assert.match(markup, /config-account-primary[^>]*>登录</);
    assert.doesNotMatch(markup, /退出登录/);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("ConfigAccount renders the signed-in card with initial avatar and sign-out action", () => {
  setCloudAuthStatus({ state: "loggedIn", username: "alice" });
  try {
    const markup = renderToStaticMarkup(<ConfigAccount />);
    assert.match(markup, /config-account-avatar signed-in/);
    assert.match(markup, /A<\/span>/);
    assert.match(markup, /alice/);
    assert.match(markup, /Signed in to cloud account/);
    assert.match(markup, /Sign out/);
    // Never leak session/connection details.
    assert.doesNotMatch(markup, /session|ticket|jwt/i);
  } finally {
    setCloudAuthStatus({ state: "loggedOut", username: null });
  }
});

test("cloud login errors map typed codes to localized copy and never echo raw messages", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("zh-CN");
  try {
    assert.equal(cloudLoginErrorMessage("timeout"), "登录超时，请重试");
    assert.equal(cloudLoginErrorMessage("state_mismatch"), "登录校验失败，请重试");
    assert.equal(cloudLoginErrorMessage("open_failed"), "无法打开浏览器，请检查默认浏览器");
    assert.equal(cloudLoginErrorMessage("not_configured"), "云端服务未配置");
    assert.equal(cloudLoginErrorMessage("write_failed"), "无法保存登录状态");
    assert.equal(cloudLoginErrorMessage("anything_else"), "登录失败，请重试");
    assert.equal(cloudLoginErrorMessage(undefined), "登录失败，请重试");
  } finally {
    localeStore.setPreference(previous);
  }
});

test("ConfigAccount does not refresh auth on mount; the shared store owns refreshes", () => {
  const account = parseSourceFile(new URL("./ConfigAccount.tsx", import.meta.url));

  // The component never refreshes auth itself; the shared store owns that.
  assertIdentifiersAbsent(account, ["refreshCloudAuthStatus"]);
  // Cleanup still invalidates in-flight login requests on unmount.
  assert.ok(
    findNodes(account, ts.isBinaryExpression).some(
      (binary) =>
        binary.operatorToken.kind === ts.SyntaxKind.PlusEqualsToken &&
        compactText(binary.left) === "requestRef.current",
    ),
    "unmount invalidates in-flight requests via requestRef",
  );
  // Direct login/logout results still update the shared store and broadcast.
  assertCallCount(account, "setCloudAuthStatus", 2);
  assert.equal(namedCalls(account, "broadcastCloudAuthChanged").length >= 1, true);
});
