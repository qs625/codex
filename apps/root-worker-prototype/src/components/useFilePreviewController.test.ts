import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import type { FilePreview } from "../types";
import {
  formatFilePreviewTarget,
  normalizeFilePreviewLocation,
  resolveFilePreviewBrowserResult,
} from "./useFilePreviewController";

const controllerSource = readFileSync(
  new URL("./useFilePreviewController.ts", import.meta.url),
  "utf8",
);
const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");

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
  assert.match(
    controllerSource,
    /const \[preview, setPreview\][\s\S]*const \[previewByRootId, setPreviewByRootId\][\s\S]*const \[loading, setLoading\][\s\S]*const \[error, setError\]/,
  );
  assert.match(
    controllerSource,
    /const requestRootId = rootIdRef\.current;[\s\S]*const requestThreadId = threadIdRef\.current;[\s\S]*const requestToken = requestTokenRef\.current \+ 1;[\s\S]*readWithThread\(target, requestThreadId\)/,
  );
  assert.match(
    controllerSource,
    /requestTokenRef\.current !== requestToken \|\|[\s\S]*rootIdRef\.current !== requestRootId/,
  );
  assert.doesNotMatch(appSource, /readLocalFile\(|lspStatus\(/);
  assert.doesNotMatch(
    appSource,
    /filePreviewRequestTokenRef|selectedTreeRootIdRef|symbolBackStackRef|symbolForwardStackRef|filePreviewByRootId/,
  );
  assert.match(
    appSource,
    /const preview = await readFilePreview\(target\)/,
  );
});

test("committed identity changes invalidate before restore without a thread fence", () => {
  assert.match(
    controllerSource,
    /useLayoutEffect\(\(\) => \{[\s\S]*const rootChanged = rootIdRef\.current !== rootId;[\s\S]*rootIdRef\.current = rootId;[\s\S]*threadIdRef\.current = threadId;[\s\S]*requestTokenRef\.current \+= 1;[\s\S]*backStackRef\.current = \[\];[\s\S]*forwardStackRef\.current = \[\];[\s\S]*setLoading\(false\);[\s\S]*\}, \[rootId, threadId\]\);/,
  );
  assert.match(
    controllerSource,
    /useEffect\(\(\) => \{[\s\S]*if \(!restoreActive \|\| loading\)[\s\S]*getProjectFilePreview\(previewByRootId, rootId\)/,
  );
  const loadSource = controllerSource.slice(
    controllerSource.indexOf("const load = useCallback"),
    controllerSource.indexOf("const navigateToLocation"),
  );
  assert.doesNotMatch(
    loadSource,
    /threadIdRef\.current\s*!==\s*requestThreadId/,
  );
});

test("LSP polling and symbol history retain cleanup and ordering contracts", () => {
  assert.match(
    controllerSource,
    /const previewPath = preview\?\.path \?\? null;[\s\S]*shouldPollLspStatus\(preview\.lsp\)[\s\S]*const path = previewPath;[\s\S]*let cancelled = false;[\s\S]*lspStatus\(path\)[\s\S]*if \(cancelled\)[\s\S]*current\?\.path === path/,
  );
  assert.match(
    controllerSource,
    /return \(\) => \{[\s\S]*cancelled = true;[\s\S]*window\.clearInterval\(intervalId\);[\s\S]*\};[\s\S]*\}, \[pollLspStatus, previewPath\]\);/,
  );
  assert.match(
    controllerSource,
    /backStackRef\.current\.push\(currentLocation\);[\s\S]*forwardStackRef\.current = \[\];[\s\S]*navigateToLocation\(nextLocation\)/,
  );
  assert.match(
    controllerSource,
    /const destination = sourceStack\.pop\(\);[\s\S]*targetStack\.push\(currentLocation\);[\s\S]*navigateToLocation\(destination\)/,
  );
});

test("save reconciliation and load errors remain root and path scoped", () => {
  assert.match(
    controllerSource,
    /currentRootId !== saveRootId \|\|[\s\S]*currentPreview\?\.path !== savedPreview\.path[\s\S]*rememberProjectFilePreview\(current, currentRootId, savedPreview\)/,
  );
  assert.match(
    controllerSource,
    /setLoading\(true\);[\s\S]*setError\(null\);[\s\S]*catch \(loadError\)[\s\S]*setPreview\(null\);[\s\S]*setError\(toErrorMessage\(loadError\)\);[\s\S]*finally[\s\S]*setLoading\(false\)/,
  );
});

test("App retains panel, workspace, browser, and global error composition", () => {
  assert.match(
    appSource,
    /async function loadFilePreview[\s\S]*if \(!options\.preserveRightPanel\)[\s\S]*setRightPanelView\("preview"\)[\s\S]*setIsRightPanelCollapsed\(false\)[\s\S]*setFilePanelView\("preview"\)[\s\S]*return loadPreview\(target\)/,
  );
  assert.match(
    appSource.slice(
      appSource.indexOf("function openPreviewInBrowser()"),
      appSource.indexOf("function selectWorkspaceTab("),
    ),
    /const result = browserPreviewResult\(\);\s*if \(result\.type === "ignored"\) \{\s*return;\s*\}\s*if \(result\.type === "unavailable"\) \{\s*setError\(\{ messageKey: "browserUnavailable" \}\);\s*return;\s*\}\s*handleOpenArtifactUrl\(result\.url\);/,
  );
  assert.doesNotMatch(
    controllerSource,
    /setRightPanelView|setFilePanelView|setIsRightPanelCollapsed|setBrowserNavigationRequest|setError\(result/,
  );
});
