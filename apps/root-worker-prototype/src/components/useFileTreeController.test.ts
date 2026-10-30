import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const controllerSource = readFileSync(
  new URL("./useFileTreeController.ts", import.meta.url),
  "utf8",
);
const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");

test("file tree controller uniquely owns live cache, load, and watch lifecycle", () => {
  assert.match(
    controllerSource,
    /const \[entriesByPath, setEntriesByPath\][\s\S]*const \[loadingPath, setLoadingPath\][\s\S]*const \[errorsByPath, setErrorsByPath\][\s\S]*const \[expandedDirectories, setExpandedDirectories\]/,
  );
  assert.match(
    controllerSource,
    /beginFileTreeDirectoryLoad\([\s\S]*listLocalDirectory\(target\)[\s\S]*reconcileFileTreeDirectory\([\s\S]*finishFileTreeDirectoryLoad\(/,
  );
  assert.match(
    controllerSource,
    /subscribeLocalDirectoryChanges\([\s\S]*startLocalDirectoryWatch\(cwd\)[\s\S]*return \(\) => \{[\s\S]*unsubscribe\(\);[\s\S]*stopLocalDirectoryWatch\(watchId\)/,
  );

  assert.doesNotMatch(appSource, /fileTreeSessionTokenRef/);
  assert.doesNotMatch(appSource, /fileTreeLoadTrackerRef/);
  assert.doesNotMatch(appSource, /subscribeLocalDirectoryChanges/);
  assert.doesNotMatch(appSource, /listLocalDirectory/);
});

test("file tree controller fences stale loads and cleans up late watches", () => {
  assert.match(
    controllerSource,
    /useLayoutEffect\(\(\) => \{[\s\S]*threadIdRef\.current = threadId;[\s\S]*cwdRef\.current = cwd;[\s\S]*\}, \[cwd, threadId\]\);/,
  );
  assert.match(
    controllerSource,
    /sessionTokenRef\.current !== sessionToken[\s\S]*loadTrackerRef\.current\.generations\.get\(target\) !==[\s\S]*requestGeneration[\s\S]*threadIdRef\.current !== requestThreadId[\s\S]*cwdRef\.current !== requestCwd/,
  );
  assert.match(
    controllerSource,
    /\.then\(\(watch\) => \{[\s\S]*if \(disposed\) \{[\s\S]*stopLocalDirectoryWatch\(watch\.watchId\);[\s\S]*return;/,
  );
  assert.match(
    controllerSource,
    /return \(\) => \{[\s\S]*disposed = true;[\s\S]*unsubscribe\(\);[\s\S]*if \(watchId\) \{[\s\S]*stopLocalDirectoryWatch\(watchId\)/,
  );
});

test("file tree controller preserves refresh coalescing and lazy expansion", () => {
  assert.match(
    controllerSource,
    /requestFileTreeDirectoryRefresh\(loadTrackerRef\.current, target\)[\s\S]*loadDirectory\(target\)/,
  );
  assert.match(
    controllerSource,
    /completion\.refreshPending[\s\S]*loadDirectory\(target\)/,
  );
  assert.match(
    controllerSource,
    /const isExpanded = expandedDirectories\.includes\(target\)[\s\S]*setExpandedDirectories\([\s\S]*if \(!isExpanded\) \{[\s\S]*ensureDirectoryLoaded\(target\)[\s\S]*\[ensureDirectoryLoaded, expandedDirectories\]/,
  );
});

test("file tree controller keeps load reset and watch activation conditions distinct", () => {
  assert.match(
    controllerSource,
    /if \(previewActive && cwd\) \{[\s\S]*loadDirectory\(cwd\)/,
  );
  assert.match(
    controllerSource,
    /if \(!previewActive \|\| collapsed \|\| !cwd\) \{[\s\S]*return undefined;/,
  );
  assert.match(
    controllerSource,
    /\}, \[\s*collapsed,\s*cwd,\s*formatError,\s*previewActive,\s*refreshDirectory,\s*threadId,\s*\]\);/,
  );
});
