import assert from "node:assert/strict";
import test from "node:test";
import ts from "typescript";
import {
  assertCallSequence,
  assertIdentifiersAbsent,
  compactText,
  findBlockContaining,
  findNodes,
  namedCalls,
  parseSourceFile,
  statePairs,
} from "../test/tsxSource";

const controller = parseSourceFile(new URL("./useFileTreeController.ts", import.meta.url));
const app = parseSourceFile(new URL("../App.tsx", import.meta.url));

test("file tree controller uniquely owns live cache, load, and watch lifecycle", () => {
  // All file-tree state lives in the controller: entries, loading, errors and
  // expansion.
  const pairs = new Map(statePairs(controller).map(([value, setter]) => [value, setter]));
  assert.equal(pairs.get("entriesByPath"), "setEntriesByPath");
  assert.equal(pairs.get("loadingPath"), "setLoadingPath");
  assert.equal(pairs.get("errorsByPath"), "setErrorsByPath");
  assert.equal(pairs.get("expandedDirectories"), "setExpandedDirectories");

  // One load path: begin -> list -> reconcile -> finish.
  assertCallSequence(controller, [
    "beginFileTreeDirectoryLoad",
    "listLocalDirectory",
    "reconcileFileTreeDirectory",
    "finishFileTreeDirectoryLoad",
  ]);

  // The watch effect subscribes, starts the watch, and cleans both up.
  const watchEffect = namedCalls(controller, "useEffect").find((call) =>
    call.arguments[0]?.getText().includes("subscribeLocalDirectoryChanges"),
  );
  assert.ok(watchEffect, "watch lifecycle effect");
  const watchBody = watchEffect!.arguments[0]!;
  assertCallSequence(watchBody, [
    "subscribeLocalDirectoryChanges",
    "startLocalDirectoryWatch",
  ]);
  // The returned cleanup unsubscribes and stops the watch it owns.
  const cleanup = findNodes(watchBody, ts.isArrowFunction).find((fn) => {
    const text = compactText(fn);
    return text.includes("disposed=true") && text.includes("unsubscribe()") &&
      text.includes("stopLocalDirectoryWatch");
  });
  assert.ok(cleanup, "watch effect returns a cleanup that unsubscribes and stops the watch");

  // The App no longer owns file-tree refs or IO.
  assertIdentifiersAbsent(app, [
    "fileTreeSessionTokenRef",
    "fileTreeLoadTrackerRef",
    "subscribeLocalDirectoryChanges",
    "listLocalDirectory",
  ]);
});

test("file tree controller fences stale loads and cleans up late watches", () => {
  // Identity is mirrored into refs for the async fences.
  const identityEffect = namedCalls(controller, "useLayoutEffect")[0];
  assert.ok(identityEffect, "identity sync layout effect");
  const identityBody = compactText(identityEffect!.arguments[0]!);
  assert.ok(identityBody.includes("threadIdRef.current=threadId"));
  assert.ok(identityBody.includes("cwdRef.current=cwd"));
  assert.equal(compactText(identityEffect!.arguments[1]!), "[cwd,threadId]");

  // A load completion is dropped when any of the four fences moved.
  const fence = findBlockContaining(controller, [
    "sessionTokenRef.current!==sessionToken",
    "loadTrackerRef.current.generations.get(target)!==requestGeneration",
    "threadIdRef.current!==requestThreadId",
    "cwdRef.current!==requestCwd",
  ]);
  assert.ok(fence, "stale-load fence consults all four identities");

  // A watch that arrives after disposal is stopped immediately; unmount stops
  // the watch it owns.
  assert.ok(namedCalls(controller, "stopLocalDirectoryWatch").length >= 2);
  const disposedGuard = findNodes(controller, ts.isIfStatement).find(
    (statement) =>
      statement.expression.getText() === "disposed" &&
      statement.thenStatement.getText().includes("stopLocalDirectoryWatch"),
  );
  assert.ok(disposedGuard, "late watch is stopped when disposed");
  const cleanupReturn = findNodes(controller, ts.isReturnStatement).find((statement) => {
    const text = compactText(statement);
    return text.includes("disposed=true") && text.includes("stopLocalDirectoryWatch");
  });
  assert.ok(cleanupReturn, "effect cleanup disposes and stops the watch");
});

test("file tree controller preserves refresh coalescing and lazy expansion", () => {
  // Refresh requests coalesce through the tracker, then load the target.
  const refresh = findBlockContaining(controller, [
    "requestFileTreeDirectoryRefresh",
    "loadDirectory(target)",
  ]);
  assert.ok(refresh, "refreshDirectory coalesces then loads the target");
  assertCallSequence(refresh!, ["requestFileTreeDirectoryRefresh", "loadDirectory"]);

  // Expanding a directory lazily loads it only when it was collapsed.
  const toggle = findBlockContaining(controller, [
    "expandedDirectories.includes(target)",
    "ensureDirectoryLoaded(target)",
  ]);
  assert.ok(toggle, "toggleDirectory checks expansion and lazily loads");
  const toggleText = compactText(toggle!);
  assert.ok(toggleText.includes("if(!isExpanded)"));
  assert.ok(toggleText.includes("ensureDirectoryLoaded(target)"));
});

test("file tree controller keeps load reset and watch activation conditions distinct", () => {
  // Loading and watching are gated separately: preview-active loads the cwd,
  // collapsed/preview-inactive/unset-cwd does not watch.
  const loadGuard = findNodes(controller, ts.isIfStatement).find(
    (statement) =>
      compactText(statement.expression) === "previewActive&&cwd" &&
      statement.thenStatement.getText().includes("loadDirectory(cwd)"),
  );
  assert.ok(loadGuard, "preview-active cwd load guard");

  const watchGuard = findNodes(controller, ts.isIfStatement).find(
    (statement) =>
      compactText(statement.expression) === "!previewActive||collapsed||!cwd" &&
      statement.thenStatement.getText().includes("return undefined"),
  );
  assert.ok(watchGuard, "watch guard returns undefined when inactive");

  // The watch effect's dependency list covers every input it reads.
  const watchEffect = namedCalls(controller, "useEffect").find((call) =>
    call.arguments[0]?.getText().includes("startLocalDirectoryWatch"),
  );
  assert.ok(watchEffect, "watch effect");
  const deps = watchEffect!.arguments[1];
  assert.ok(deps && ts.isArrayLiteralExpression(deps));
  assert.deepEqual(
    deps.elements.map((element) => element.getText()).sort(),
    ["collapsed", "cwd", "formatError", "previewActive", "refreshDirectory", "threadId"],
  );
});
