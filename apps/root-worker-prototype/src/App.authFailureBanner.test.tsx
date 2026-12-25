import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import ts from "typescript";
import {
  ancestorOfType,
  findNodes,
  functionBody,
  hasIdentifier,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  normalizeText,
  parseSourceFile,
} from "./test/tsxSource";
import { renderToStaticMarkup } from "react-dom/server";

import { AuthFailureBanner } from "./components/AuthFailureBanner";
import "./i18n/catalogs/app";

(globalThis as typeof globalThis & { React: typeof React }).React = React;

const app = parseSourceFile(new URL("./App.tsx", import.meta.url));

test("App renders the auth-failure banner only when the notice is visible, opening Settings and dismissing", () => {
  const banners = jsxElements(app, "AuthFailureBanner");
  assert.equal(banners.length, 1, "single AuthFailureBanner render site");
  const banner = banners[0]!;
  assert.equal(jsxPropExpression(banner, "failure")?.getText(), "authFailure");
  assert.equal(jsxPropExpression(banner, "onSignIn")?.getText(), "openConfigWorkspace");
  assert.equal(jsxPropExpression(banner, "onDismiss")?.getText(), "dismissAuthNotice");
  // The banner is gated on the visibility helper.
  const gate = ancestorOfType(banner, ts.isConditionalExpression);
  assert.ok(gate, "banner is conditionally rendered");
  assert.equal(
    namedCalls(gate!.condition, "isAuthFailureNoticeVisible").length,
    1,
    "banner gate calls isAuthFailureNoticeVisible",
  );

  // The shell must not track auth state itself; it reads the account only for
  // the permanent failure fact and lets Settings own sign-in.
  const refresh = functionBody(app, "refreshAuthFailure");
  assert.equal(namedCalls(refresh, "readAccount").length, 1, "one account read");
  assert.equal(
    namedCalls(refresh, "readAccount")[0]!.expression.getText(),
    "window.codexDesktop.readAccount",
  );
  // Settings owns sign-in: the shell only forwards the click.
  assert.equal(hasIdentifier(app, "signIn"), false, "the shell never signs in itself");

  // A re-login inside Settings must refresh the shell's failure fact.
  const accountUpdated = findNodes(app, ts.isCaseClause).find(
    (clause) => clause.expression.getText() === '"account/updated"',
  );
  assert.ok(accountUpdated, "account/updated notification case");
  assert.equal(namedCalls(accountUpdated!, "refreshAuthFailure").length, 1);

  // A cleared failure (successful re-login) must drop the dismissal so a later
  // invalidation prompts again; this is the wiring, not just the pure helper.
  const clearedFailure = findNodes(refresh, ts.isIfStatement).find((statement) =>
    statement.expression.getText().replace(/\s+/g, "") === "!failure&&authFailureRef.current",
  );
  assert.ok(clearedFailure, "cleared-failure branch");
  assert.equal(namedCalls(clearedFailure!.thenStatement, "clearDismissedAuthFailureReason").length, 1);

  // Stale reads must not overwrite a newer fact.
  const staleGuard = findNodes(refresh, ts.isIfStatement).find(
    (statement) =>
      normalizeText(statement.expression).replace(/\s+/g, "") ===
      "sequence!==authFailureReadSequenceRef.current",
  );
  assert.ok(staleGuard, "stale response guard");
  assert.ok(
    findNodes(staleGuard!.thenStatement, ts.isReturnStatement).length === 1,
    "stale response returns early",
  );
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
