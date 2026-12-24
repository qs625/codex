import test from "node:test";
import assert from "node:assert/strict";

import {
  readStoredRightPanelView,
  resolveRightPanelCollapsed,
  resolveRightPanelTabClick,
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
