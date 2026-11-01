import assert from "node:assert/strict";
import test from "node:test";

import {
  beginFileTreeDirectoryLoad,
  createFileTreeLoadTracker,
  fileTreeDirectoriesToRefresh,
  finishFileTreeDirectoryLoad,
  invalidateFileTreeDirectoryLoads,
  reconcileFileTreeDirectory,
  requestFileTreeDirectoryRefresh,
  resetFileTreeLoadTracker,
} from "./fileTreeLiveRefresh";

test("file changes refresh the nearest loaded directory inside the cwd", () => {
  assert.deepEqual(
    fileTreeDirectoriesToRefresh({
      root: "/workspace",
      changedPaths: [
        "/workspace/src/new.ts",
        "/workspace/src/nested/changed.ts",
        "/outside/ignored.ts",
      ],
      loadedDirectories: ["/workspace", "/workspace/src"],
    }),
    ["/workspace/src"],
  );
  assert.deepEqual(
    fileTreeDirectoriesToRefresh({
      root: "/workspace",
      changedPaths: [],
      loadedDirectories: ["/workspace", "/workspace/src"],
    }),
    ["/workspace", "/workspace/src"],
  );
  assert.deepEqual(
    fileTreeDirectoriesToRefresh({
      root: "/workspace",
      changedPaths: ["/outside/ignored.ts"],
      loadedDirectories: ["/workspace"],
    }),
    [],
  );
});

test("a deleted loaded directory refreshes its parent for cache pruning", () => {
  assert.deepEqual(
    fileTreeDirectoriesToRefresh({
      root: "/workspace",
      changedPaths: ["/workspace/src"],
      loadedDirectories: ["/workspace", "/workspace/src"],
    }),
    ["/workspace"],
  );
});

test("file changes preserve Windows path identities", () => {
  assert.deepEqual(
    fileTreeDirectoriesToRefresh({
      root: "C:\\workspace",
      changedPaths: ["C:\\workspace\\src\\new.ts"],
      loadedDirectories: ["C:\\workspace", "C:\\workspace\\src"],
    }),
    ["C:\\workspace\\src"],
  );
});

test("directory refresh removes deleted descendant caches", () => {
  const current = {
    "/workspace": [],
    "/workspace/src": [],
    "/workspace/src/nested": [],
    "/workspace/docs": [],
  };
  assert.deepEqual(
    reconcileFileTreeDirectory(current, "/workspace", [
      {
        path: "/workspace/docs",
        name: "docs",
        kind: "directory",
      },
      {
        path: "/workspace/README.md",
        name: "README.md",
        kind: "file",
      },
    ]),
    {
      "/workspace": [
        {
          path: "/workspace/docs",
          name: "docs",
          kind: "directory",
        },
        {
          path: "/workspace/README.md",
          name: "README.md",
          kind: "file",
        },
      ],
      "/workspace/docs": [],
    },
  );
});

test("a change during an in-flight load queues one follow-up refresh", () => {
  const tracker = createFileTreeLoadTracker();
  const firstGeneration = beginFileTreeDirectoryLoad(tracker, "/workspace");
  assert.ok(firstGeneration !== null);
  assert.equal(firstGeneration, 1);
  assert.equal(requestFileTreeDirectoryRefresh(tracker, "/workspace"), false);
  assert.deepEqual(
    finishFileTreeDirectoryLoad(tracker, "/workspace", firstGeneration),
    { ownsLoad: true, refreshPending: true },
  );
  assert.equal(beginFileTreeDirectoryLoad(tracker, "/workspace"), 2);
});

test("an old load completion cannot clear a newer load owner", () => {
  const tracker = createFileTreeLoadTracker();
  const firstGeneration = beginFileTreeDirectoryLoad(tracker, "/workspace");
  assert.ok(firstGeneration !== null);
  invalidateFileTreeDirectoryLoads(tracker, ["/workspace"]);
  const secondGeneration = beginFileTreeDirectoryLoad(tracker, "/workspace");
  assert.equal(secondGeneration, 3);

  assert.deepEqual(
    finishFileTreeDirectoryLoad(tracker, "/workspace", firstGeneration),
    { ownsLoad: false, refreshPending: false },
  );
  assert.equal(tracker.loading.has("/workspace"), true);
  assert.equal(tracker.generations.get("/workspace"), secondGeneration);
});

test("session reset never reuses a load generation for the same path", () => {
  const tracker = createFileTreeLoadTracker();
  const oldGeneration = beginFileTreeDirectoryLoad(tracker, "/workspace");
  assert.ok(oldGeneration !== null);
  resetFileTreeLoadTracker(tracker);
  const newGeneration = beginFileTreeDirectoryLoad(tracker, "/workspace");
  assert.ok(newGeneration !== null);
  assert.notEqual(newGeneration, oldGeneration);
  assert.equal(requestFileTreeDirectoryRefresh(tracker, "/workspace"), false);

  assert.deepEqual(
    finishFileTreeDirectoryLoad(tracker, "/workspace", oldGeneration),
    { ownsLoad: false, refreshPending: false },
  );
  assert.equal(tracker.loading.has("/workspace"), true);
  assert.equal(tracker.refreshPending.has("/workspace"), true);
  assert.deepEqual(
    finishFileTreeDirectoryLoad(tracker, "/workspace", newGeneration),
    { ownsLoad: true, refreshPending: true },
  );
});
