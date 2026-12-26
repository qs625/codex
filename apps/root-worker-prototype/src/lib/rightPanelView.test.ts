import test from "node:test";
import assert from "node:assert/strict";

import {
  isRightPanelViewAvailable,
  readStoredRightPanelThreadStates,
  readStoredRightPanelView,
  rightPanelThreadStorageKey,
  resolveRightPanelCollapsed,
  resolveRightPanelTabClick,
  resolveRightPanelViewForRuntime,
  storeRightPanelThreadStates,
  storeRightPanelView,
} from "./rightPanelView";

function makeStorage(initialValue: string | null = null) {
  let value = initialValue;
  return {
    getItem(_key: string) {
      return value;
    },
    setItem(_key: string, next: string) {
      value = next;
    },
  };
}

test("readStoredRightPanelView restores a valid stored view", () => {
  assert.equal(readStoredRightPanelView(makeStorage("skills")), "skills");
  assert.equal(readStoredRightPanelView(makeStorage("git")), "git");
  assert.equal(readStoredRightPanelView(makeStorage("browser")), "browser");
  assert.equal(
    readStoredRightPanelView(makeStorage("context-inspector")),
    "context-inspector",
  );
  assert.equal(readStoredRightPanelView(makeStorage("terminal")), "terminal");
  assert.equal(readStoredRightPanelView(makeStorage("git")), "git");
});

test("readStoredRightPanelView falls back for invalid stored values", () => {
  // The workflow view was retired from the UI; a stored preference that still
  // points at it must resolve to the default view instead of a blank panel.
  assert.equal(readStoredRightPanelView(makeStorage("workflow")), "skills");
  assert.equal(readStoredRightPanelView(makeStorage("unknown")), "skills");
  assert.equal(readStoredRightPanelView(makeStorage("todo")), "skills");
  assert.equal(readStoredRightPanelView(makeStorage("tool-inspector")), "skills");
  assert.equal(readStoredRightPanelView(makeStorage(null)), "skills");
});

test("the removed project-task-board view falls back to skills", () => {
  // The standalone task board was deleted; a stored preference that still
  // points at it must resolve to the default view instead of a blank panel.
  assert.equal(
    readStoredRightPanelView(makeStorage("project-task-board")),
    "skills",
  );
});

test("readStoredRightPanelView falls back when localStorage is unavailable", () => {
  assert.equal(readStoredRightPanelView(), "skills");
});

test("readStoredRightPanelView falls back when localStorage access throws", () => {
  const originalWindow = Reflect.get(globalThis, "window") as Window | undefined;
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: Object.defineProperty({}, "localStorage", {
      configurable: true,
      get() {
        throw new Error("blocked");
      },
    }),
  });

  try {
    assert.equal(readStoredRightPanelView(), "skills");
  } finally {
    if (originalWindow === undefined) {
      Reflect.deleteProperty(globalThis, "window");
    } else {
      Object.defineProperty(globalThis, "window", {
        configurable: true,
        value: originalWindow,
      });
    }
  }
});

test("storeRightPanelView persists the selected view", () => {
  const storage = makeStorage();

  storeRightPanelView("preview", storage);

  assert.equal(readStoredRightPanelView(storage), "preview");
});

test("resolveRightPanelTabClick toggles collapse for the active view", () => {
  assert.deepEqual(
    resolveRightPanelTabClick({
      activeView: "skills",
      clickedView: "skills",
      isCollapsed: false,
    }),
    { nextView: "skills", nextCollapsed: true },
  );
  assert.deepEqual(
    resolveRightPanelTabClick({
      activeView: "skills",
      clickedView: "skills",
      isCollapsed: true,
    }),
    { nextView: "skills", nextCollapsed: false },
  );
});

test("resolveRightPanelTabClick switches inactive tabs and expands panel", () => {
  assert.deepEqual(
    resolveRightPanelTabClick({
      activeView: "skills",
      clickedView: "browser",
      isCollapsed: true,
    }),
    { nextView: "browser", nextCollapsed: false },
  );
});


test("resolveRightPanelCollapsed folds the panel while no thread is selected", () => {
  assert.equal(resolveRightPanelCollapsed(false, false), true);
  assert.equal(resolveRightPanelCollapsed(true, false), true);
});

test("resolveRightPanelCollapsed keeps the user's state for a selected thread", () => {
  assert.equal(resolveRightPanelCollapsed(false, true), false);
  assert.equal(resolveRightPanelCollapsed(true, true), true);
});

test("resolveRightPanelCollapsed forces the panel folded while Config is active", () => {
  assert.equal(resolveRightPanelCollapsed(false, true, true), true);
  assert.equal(resolveRightPanelCollapsed(true, true, true), true);
  assert.equal(resolveRightPanelCollapsed(false, false, true), true);
});

test("web runtime only offers the cloud-backed right panel views", () => {
  // Thread analysis, Init Context and the terminal read the cloud thread over
  // its app-server WebSocket; the local-only views need the Electron bridge.
  assert.equal(isRightPanelViewAvailable("skills", true), true);
  assert.equal(isRightPanelViewAvailable("context-inspector", true), true);
  assert.equal(isRightPanelViewAvailable("terminal", true), true);
  for (const localOnly of ["preview", "git", "browser"] as const) {
    assert.equal(isRightPanelViewAvailable(localOnly, true), false, localOnly);
  }
  // The desktop rail still offers every view.
  for (const view of [
    "preview",
    "skills",
    "git",
    "browser",
    "terminal",
    "context-inspector",
  ] as const) {
    assert.equal(isRightPanelViewAvailable(view, false), true, view);
  }
});

test("web runtime falls back to Thread analysis for local-only views", () => {
  assert.equal(resolveRightPanelViewForRuntime("git", true), "skills");
  assert.equal(resolveRightPanelViewForRuntime("preview", true), "skills");
  assert.equal(resolveRightPanelViewForRuntime("browser", true), "skills");
  assert.equal(resolveRightPanelViewForRuntime("terminal", true), "terminal");
  assert.equal(
    resolveRightPanelViewForRuntime("context-inspector", true),
    "context-inspector",
  );
  assert.equal(resolveRightPanelViewForRuntime("skills", true), "skills");
  // The desktop runtime keeps the user's stored view untouched.
  assert.equal(resolveRightPanelViewForRuntime("git", false), "git");
});

test("per-thread right panel state keeps each thread's own view and collapse", () => {
  const storage = makeStorage();
  storeRightPanelThreadStates(
    {
      "thread-a": { view: "browser", collapsed: false },
      "thread-b": { view: "terminal", collapsed: true },
    },
    storage,
  );
  assert.deepEqual(readStoredRightPanelThreadStates(storage), {
    "thread-a": { view: "browser", collapsed: false },
    "thread-b": { view: "terminal", collapsed: true },
  });
  assert.equal(rightPanelThreadStorageKey("thread-a"), "thread-a");
  assert.equal(rightPanelThreadStorageKey(null), "none");
  assert.equal(rightPanelThreadStorageKey(""), "none");
});

test("per-thread right panel state drops malformed entries and tolerates missing storage", () => {
  assert.deepEqual(readStoredRightPanelThreadStates(makeStorage("not json")), {});
  assert.deepEqual(readStoredRightPanelThreadStates(makeStorage("[]")), {});
  assert.deepEqual(
    readStoredRightPanelThreadStates(
      makeStorage(
        JSON.stringify({
          "thread-a": { view: "browser", collapsed: true },
          "thread-b": { view: "workflow", collapsed: false },
          "thread-c": "bad",
          "thread-d": { view: "git" },
        }),
      ),
    ),
    {
      "thread-a": { view: "browser", collapsed: true },
      "thread-d": { view: "git", collapsed: false },
    },
  );
  assert.deepEqual(readStoredRightPanelThreadStates(), {});
});
