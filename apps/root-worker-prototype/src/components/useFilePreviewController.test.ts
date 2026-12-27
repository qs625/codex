import assert from "node:assert/strict";
import test from "node:test";
import {
  assertIdentifiersAbsent,
  assertMarkerOrder,
  compactText,
  findBlockContaining,
  findNodes,
  functionBody,
  namedCalls,
  parseSourceFile,
  statePairs,
  variableInitializer,
} from "../test/tsxSource";
import ts from "typescript";

import type { FilePreview } from "../types";
import {
  formatFilePreviewTarget,
  normalizeFilePreviewLocation,
  resolveFilePreviewBrowserResult,
} from "./useFilePreviewController";

function preview(overrides: Partial<FilePreview> = {}): FilePreview {
  return {
    path: "/repo/index.html",
    displayPath: "index.html",
    content: "",
    language: "html",
    line: null,
    column: null,
    lsp: {
      enabled: false,
      languageId: null,
      lspStatus: { phase: "plain", detail: null },
      serverLabel: null,
      workspaceRoot: null,
      reason: null,
    },
    image: null,
    pdf: null,
    localDocument: {
      handle: "preview-handle",
      url: "morpheus-file-preview://document/preview-handle/index.html",
    },
    ...overrides,
  };
}

test("file location formatting and normalization preserve symbol targets", () => {
  assert.equal(
    formatFilePreviewTarget({ path: "/repo/a.ts", line: null, column: null }),
    "/repo/a.ts",
  );
  assert.equal(
    formatFilePreviewTarget({ path: "/repo/a.ts", line: 8, column: null }),
    "/repo/a.ts:8",
  );
  assert.equal(
    formatFilePreviewTarget({ path: "/repo/a.ts", line: 8, column: 3 }),
    "/repo/a.ts:8:3",
  );
  assert.deepEqual(
    normalizeFilePreviewLocation({
      path: "/repo/a.ts",
      line: 8,
      column: null,
    }),
    { path: "/repo/a.ts", line: 8, column: 1 },
  );
  assert.equal(
    normalizeFilePreviewLocation({
      path: "/repo/a.ts",
      line: null,
      column: null,
    }),
    null,
  );
});

test("browser preview result keeps routing decisions outside the controller", () => {
  assert.deepEqual(resolveFilePreviewBrowserResult(null), { type: "ignored" });
  assert.deepEqual(
    resolveFilePreviewBrowserResult(
      preview({
        path: "/repo/readme.md",
        displayPath: "readme.md",
        language: "markdown",
      }),
    ),
    { type: "ignored" },
  );
  assert.deepEqual(
    resolveFilePreviewBrowserResult(preview({ localDocument: null })),
    {
      type: "unavailable",
    },
  );
  assert.deepEqual(resolveFilePreviewBrowserResult(preview()), {
    type: "url",
    url: "morpheus-file-preview://document/preview-handle/index.html",
  });
});

test("controller uniquely owns preview state, IO, and stale request fencing", () => {
  const controller = parseSourceFile(new URL("./useFilePreviewController.ts", import.meta.url));
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const controllerText = compactText(controller);

  // Preview state lives in the controller, not the shell.
  const pairs = new Map(statePairs(controller).map(([value, setter]) => [value, setter]));
  assert.equal(pairs.get("preview"), "setPreview");
  assert.equal(pairs.get("previewByRootId"), "setPreviewByRootId");
  assert.equal(pairs.get("loading"), "setLoading");
  assert.equal(pairs.get("error"), "setError");

  // Each load captures the root, thread and a fresh token, then fences on them.
  assertMarkerOrder(controller, ["rootIdRef", "threadIdRef", "requestTokenRef", "readWithThread"]);
  const fence = findBlockContaining(controller, [
    "requestTokenRef.current!==requestToken",
    "rootIdRef.current!==requestRootId",
  ]);
  assert.ok(fence, "stale-request fence compares token and root");

  // The App no longer owns preview IO or refs; it just awaits readFilePreview.
  assertIdentifiersAbsent(app, [
    "readLocalFile",
    "lspStatus",
    "filePreviewRequestTokenRef",
    "selectedTreeRootIdRef",
    "symbolBackStackRef",
    "symbolForwardStackRef",
    "filePreviewByRootId",
  ]);
  assert.ok(compactText(app).includes("constpreview=awaitreadFilePreview(target)"));
});

test("committed identity changes invalidate before restore without a thread fence", () => {
  const controller = parseSourceFile(new URL("./useFilePreviewController.ts", import.meta.url));
  const layoutEffect = namedCalls(controller, "useLayoutEffect")[0];
  assert.ok(layoutEffect, "identity layout effect");
  const effectText = compactText(layoutEffect!.arguments[0]!);
  assertMarkerOrder(layoutEffect!.arguments[0]!, [
    "rootIdRef",
    "threadIdRef",
    "requestTokenRef",
    "backStackRef",
    "forwardStackRef",
    "setLoading",
  ]);
  assert.ok(effectText.includes("rootIdRef.current!==rootId"), "detects root change");
  assert.ok(effectText.includes("backStackRef.current=[]"), "clears back stack");
  assert.ok(effectText.includes("forwardStackRef.current=[]"), "clears forward stack");
  assert.equal(compactText(layoutEffect!.arguments[1]!), "[rootId,threadId]");

  // Restoring a preview is gated on the active flag and not loading, and — the
  // important part — on the absence of a load error: a failed load clears
  // `loading`, which must not re-enter the restore effect and wipe the message.
  const restoreEffect = namedCalls(controller, "useEffect").find((call) =>
    compactText(call.arguments[0]!).includes("getProjectFilePreview"),
  );
  assert.ok(restoreEffect, "restore effect");
  assert.ok(compactText(restoreEffect!.arguments[0]!).includes("if(!restorePreview)"));
  assert.equal(
    compactText(restoreEffect!.arguments[1]!),
    "[restorePreview,previewByRootId,rootId]",
    "restore no longer reacts to the loading flag",
  );
  const restoreGate = variableInitializer(controller, "restorePreview");
  const gateCall = namedCalls(restoreGate, "canRestoreProjectFilePreview")[0];
  assert.ok(gateCall, "restorePreview goes through canRestoreProjectFilePreview");
  assert.equal(
    compactText(gateCall!.arguments[0]!),
    "{restoreActive,loading,error,}",
  );
  // The error teardown lives on the committed root change instead, so a new
  // root still clears the previous project's failure before restoring.
  assert.ok(effectText.includes("setError(null)"), "root change clears the previous error");
  assert.ok(
    compactText(layoutEffect!.arguments[1]!).includes("rootId"),
    "error reset is tied to the root/thread identity effect",
  );
});

test("LSP polling and symbol history retain cleanup and ordering contracts", () => {
  const controller = parseSourceFile(new URL("./useFilePreviewController.ts", import.meta.url));
  const poll = findBlockContaining(controller, [
    "shouldPollLspStatus",
    "letcancelled=false",
    "lspStatus(path)",
  ]);
  assert.ok(poll, "LSP polling effect");
  const pollText = compactText(poll!);
  assert.ok(pollText.includes("if(cancelled)"), "guards against cancelled poll results");
  assert.ok(pollText.includes("current?.path===path"), "drops results for a replaced preview");
  assert.ok(pollText.includes("cancelled=true"), "cleanup cancels");
  assert.ok(pollText.includes("clearInterval(intervalId)"), "cleanup clears the interval");

  // Symbol navigation pushes the current location and clears forward history.
  const forward = findBlockContaining(controller, [
    "backStackRef.current.push(currentLocation)",
    "forwardStackRef.current=[]",
    "navigateToLocation(nextLocation)",
  ]);
  assert.ok(forward, "forward navigation ordering");
  const back = findBlockContaining(controller, [
    "sourceStack.pop()",
    "targetStack.push(currentLocation)",
    "navigateToLocation(destination)",
  ]);
  assert.ok(back, "back navigation ordering");
});

test("save reconciliation and load errors remain root and path scoped", () => {
  const controller = parseSourceFile(new URL("./useFilePreviewController.ts", import.meta.url));
  const reconcile = findBlockContaining(controller, [
    "currentRootId!==saveRootId",
    "currentPreview?.path!==savedPreview.path",
    "rememberProjectFilePreview(current,currentRootId,savedPreview)",
  ]);
  assert.ok(reconcile, "save reconciliation checks root and path");

  const loadError = findBlockContaining(controller, [
    "setLoading(true)",
    "setError(null)",
    "catch(loadError)",
    "setError(toErrorMessage(loadError))",
  ]);
  assert.ok(loadError, "load resets loading/error and reports failures");
});

test("App retains panel, workspace, browser, and global error composition", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const controller = parseSourceFile(new URL("./useFilePreviewController.ts", import.meta.url));

  // Opening a preview routes the right panel to the preview view.
  const loadFilePreview = functionBody(app, "loadFilePreview");
  assertMarkerOrder(loadFilePreview, [
    "preserveRightPanel",
    "setRightPanelView",
    "setIsRightPanelCollapsed",
    "setFilePanelView",
    "loadPreview",
  ]);
  assert.ok(compactText(loadFilePreview).includes('setRightPanelView("preview")'));
  assert.ok(compactText(loadFilePreview).includes('setFilePanelView("preview")'));

  // Browser preview outcomes: ignored returns, unavailable reports an error,
  // otherwise the URL is opened.
  const openInBrowser = functionBody(app, "openPreviewInBrowser");
  const result = namedCalls(openInBrowser, "browserPreviewResult")[0];
  assert.ok(result, "reads the browser preview result");
  assert.ok(
    findNodes(openInBrowser, ts.isIfStatement).some((statement) =>
      compactText(statement.expression) === 'result.type==="ignored"',
    ),
    "ignored result returns",
  );
  assert.ok(
    compactText(openInBrowser).includes('messageKey:"browserUnavailable"'),
    "unavailable result reports browserUnavailable",
  );
  assert.equal(namedCalls(openInBrowser, "handleOpenArtifactUrl").length, 1);

  // The preview controller never touches the panel/browser shell state.
  assertIdentifiersAbsent(controller, [
    "setRightPanelView",
    "setFilePanelView",
    "setIsRightPanelCollapsed",
    "setBrowserNavigationRequest",
  ]);
});
