import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { renderToStaticMarkup } from "react-dom/server";

import {
  AppAnnotation,
  reconciliationContextMatches,
  stopContextMatches,
} from "./AppAnnotation";

test("App annotation exposes one stable global entry", () => {
  const markup = renderToStaticMarkup(<AppAnnotation />);
  assert.match(markup, /app-annotate-trigger/);
  assert.match(markup, />Annotate</);
  assert.match(markup, /aria-haspopup="dialog"/);
  assert.doesNotMatch(markup, /thread picker|browser annotation/i);
});

test("App annotation keeps request generation and typed ack state local", () => {
  const source = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /generationRef\.current !== activeGeneration/);
  assert.match(source, /requestIdRef\.current !== activeRequestId/);
  assert.match(source, /setAcknowledgement\(result\.acknowledgement\)/);
  assert.match(source, /setSelections\(\[\]\);\s*setPhase\("success"\)/);
  assert.doesNotMatch(source, /Retry send to \/self/);
  assert.match(source, /Stop waiting/);
  assert.match(source, /Continue waiting/);
  assert.match(source, /may already have been sent to \/self/);
  assert.match(source, /Destroy local payload/);
  assert.match(source, /role="alert"/);
  assert.match(source, /role="status"/);
  assert.match(source, /event\.key === "Escape"/);
  assert.match(source, /event\.key !== "Tab"/);
});

test("a deferred mount reconciliation cannot replace a newer session", () => {
  const mount = { epoch: 1, generation: 0, requestId: "" };
  assert.equal(reconciliationContextMatches(mount, mount), true);
  assert.equal(
    reconciliationContextMatches(
      { epoch: 2, generation: 1, requestId: "new-request" },
      mount,
    ),
    false,
  );
});

test("a deferred stop rejection cannot replace a newer delivery state", () => {
  const stopped = { epoch: 1, generation: 3, requestId: "request-1" };
  assert.equal(stopContextMatches(stopped, stopped), true);
  assert.equal(
    stopContextMatches(
      { epoch: 2, generation: 4, requestId: "request-2" },
      stopped,
    ),
    false,
  );
});

test("App annotation IPC has no renderer-supplied destination", () => {
  const preloadSource = readFileSync(
    new URL("../../electron/preload.cjs", import.meta.url),
    "utf8",
  );
  const mainSource = readFileSync(
    new URL("../../electron/main.cjs", import.meta.url),
    "utf8",
  );
  const capabilitySource = readFileSync(
    new URL("../../electron/appAnnotation.cjs", import.meta.url),
    "utf8",
  );
  assert.match(preloadSource, /probeAppAnnotation:appAnnotation:probe/);
  assert.doesNotMatch(preloadSource, /appAnnotation:retry/);
  assert.match(preloadSource, /reconcileAppAnnotation:appAnnotation:reconcile/);
  assert.match(
    mainSource,
    /BrowserWindow\.fromWebContents\(event\.sender\)[\s\S]*appAnnotationController\.start\(window, payload\)/,
  );
  assert.doesNotMatch(
    capabilitySource.slice(
      capabilitySource.indexOf("function normalizeSessionIdentity"),
      capabilitySource.indexOf("function normalizeSubmission"),
    ),
    /thread|path|target/i,
  );
  assert.match(
    capabilitySource,
    /const APP_ANNOTATION_DESTINATION = "\/self"/,
  );
  assert.doesNotMatch(capabilitySource, /child_process|exec\(|spawn\(|shell/);
});

test("App and BrowserPanel annotations keep distinct state and delivery APIs", () => {
  const appSource = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  const browserSource = readFileSync(
    new URL("./BrowserPanel.tsx", import.meta.url),
    "utf8",
  );
  assert.doesNotMatch(appSource, /BrowserAnnotationDraft|browserTabId/);
  assert.doesNotMatch(browserSource, /AppAnnotation|appAnnotation/);
});

test("narrow layout removes the desktop minimum and keeps review in a viewport sheet", () => {
  const styles = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  assert.match(
    styles,
    /@media \(max-width: 900px\)[\s\S]*body \{[\s\S]*min-width: 0/,
  );
  const narrowStyles = styles.slice(styles.indexOf("@media (max-width: 900px)"));
  assert.doesNotMatch(narrowStyles, /body \{[\s\S]{0,80}min-width: 760px/);
  assert.match(
    styles,
    /\.app-annotation-layer:not\(\.phase-annotating\)[\s\S]*place-items: end stretch/,
  );
  assert.match(
    styles,
    /\.app-annotation-shell,[\s\S]*\.app-annotation-shell\.compact[\s\S]*bottom: 0/,
  );
});
