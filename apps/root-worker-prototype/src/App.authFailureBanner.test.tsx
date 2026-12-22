import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { AuthFailureBanner } from "./components/AuthFailureBanner";
import "./i18n/catalogs/app";

(globalThis as typeof globalThis & { React: typeof React }).React = React;

const source = readFileSync(new URL("./App.tsx", import.meta.url), "utf8");

test("App renders the auth-failure banner only when the notice is visible, opening Settings and dismissing", () => {
  const banner = source.indexOf("{isAuthFailureNoticeVisible(");
  assert.ok(banner >= 0, "App must gate the banner on notice visibility");
  const block = source.slice(banner, source.indexOf("{error ?", banner));
  assert.match(block, /<AuthFailureBanner/);
  assert.match(block, /onSignIn=\{openConfigWorkspace\}/);
  assert.match(block, /onDismiss=\{dismissAuthNotice\}/);

  // The shell must not track auth state itself; it reads the account only for
  // the permanent failure fact and lets Settings own sign-in.
  assert.match(source, /window\.codexDesktop\.readAccount\(\{/);
  assert.match(source, /function refreshAuthFailure\(/);
  // A re-login inside Settings must refresh the shell's failure fact.
  assert.match(source, /case "account\/updated":[\s\S]*?refreshAuthFailure\(\)/);
  // A cleared failure (successful re-login) must drop the dismissal so a later
  // invalidation prompts again; this is the wiring, not just the pure helper.
  assert.match(
    source,
    /!failure && authFailureRef\.current[\s\S]*?clearDismissedAuthFailureReason/,
  );
  // Stale reads must not overwrite a newer fact.
  assert.match(source, /sequence !== authFailureReadSequenceRef\.current/);
});

test("AuthFailureBanner shows the expired title and both actions without backend detail", () => {
  const html = renderToStaticMarkup(
    <AuthFailureBanner
      failure={{ reason: "revoked", message: "Your refresh token was already used." }}
      onSignIn={() => {}}
      onDismiss={() => {}}
    />,
  );

  assert.match(html, /auth-failure-banner/);
  assert.match(html, /Sign-in expired/);
  assert.match(html, /Sign in again\./);
  assert.doesNotMatch(html, /refresh token|credentials|refreshed/i);
  assert.match(html, /Sign in again/);
  assert.match(html, /Dismiss/);
});

test("AuthFailureBanner keeps the same copy when the backend message is blank", () => {
  const html = renderToStaticMarkup(
    <AuthFailureBanner
      failure={{ reason: "other", message: "   " }}
      onSignIn={() => {}}
      onDismiss={() => {}}
    />,
  );

  assert.match(html, /Sign-in expired/);
  assert.match(html, /Sign in again\./);
  assert.doesNotMatch(html, /refreshed:/i);
});
