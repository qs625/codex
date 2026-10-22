const assert = require("node:assert/strict");
const test = require("node:test");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");

const {
  BROWSER_PAGE_ANNOTATION_VERSION,
  createBrowserPageAnnotationCommand,
  createBrowserPageAnnotationSelectionCommand,
  normalizeBrowserPageAnnotationEvent,
  resolveBrowserPageAnnotationEvent,
} = require("./browserPageAnnotation.cjs");

test("annotation commands require a typed mode and positive generation", () => {
  assert.deepEqual(
    createBrowserPageAnnotationCommand({ enabled: true, generation: 4 }),
    {
      version: BROWSER_PAGE_ANNOTATION_VERSION,
      type: "set-mode",
      enabled: true,
      generation: 4,
    },
  );
  assert.throws(
    () => createBrowserPageAnnotationCommand({ enabled: "yes", generation: 4 }),
    /boolean/,
  );
  assert.throws(
    () => createBrowserPageAnnotationCommand({ enabled: true, generation: 0 }),
    /positive safe integer/,
  );
});

test("selection-state commands are bounded and generation scoped", () => {
  assert.deepEqual(
    createBrowserPageAnnotationSelectionCommand({
      generation: 4,
      retainedSelectionIds: ["one", "two"],
      previewSelectionId: "two",
    }),
    {
      version: 1,
      type: "selection-state",
      generation: 4,
      retainedSelectionIds: ["one", "two"],
      previewSelectionId: "two",
    },
  );
});

test("selected descriptors are bounded and only preserve allowlisted attributes", () => {
  const normalized = normalizeBrowserPageAnnotationEvent({
    version: 1,
    type: "selected",
    generation: 7,
    selectionId: "selection-7",
    url: `https://example.com/${"u".repeat(3_000)}`,
    element: {
      tag: "BUTTON",
      role: "button",
      name: "Submit",
      text: "x".repeat(1_000),
      attributes: {
        id: "submit",
        title: "x".repeat(1_000),
        value: "secret",
        onclick: "steal()",
        "data-private": "secret",
      },
      rect: {
        x: -20_000_000,
        y: 10,
        width: -4,
        height: 20_000_000,
      },
    },
  });

  assert.equal(normalized.url.length, 2_048);
  assert.equal(normalized.selectionId, "selection-7");
  assert.equal(normalized.element.tag, "button");
  assert.equal(normalized.element.text.length, 512);
  assert.deepEqual(Object.keys(normalized.element.attributes), ["id", "title"]);
  assert.equal(normalized.element.attributes.title.length, 512);
  assert.deepEqual(normalized.element.rect, {
    x: -10_000_000,
    y: 10,
    width: 0,
    height: 10_000_000,
  });
});

test("annotation event normalization rejects malformed payloads", () => {
  assert.equal(normalizeBrowserPageAnnotationEvent(null), null);
  assert.equal(
    normalizeBrowserPageAnnotationEvent({
      version: 2,
      type: "ready",
      generation: 1,
      url: "https://example.com/",
      selectionId: "selection-1",
    }),
    null,
  );
  assert.equal(
    normalizeBrowserPageAnnotationEvent({
      version: 1,
      type: "selected",
      generation: 1,
      url: "https://example.com/",
      element: { tag: "div", rect: { x: 0, y: 0, width: NaN, height: 1 } },
    }),
    null,
  );
});

test("sender resolution requires the exact top-frame tab and current enabled generation", () => {
  const sender = { id: 9 };
  const topFrame = {};
  topFrame.top = topFrame;
  const panel = { id: "panel" };
  const tab = {
    id: "browser-tab-1",
    annotationEnabled: true,
    annotationGeneration: 5,
  };
  const payload = {
    version: 1,
    type: "ready",
    generation: 5,
    url: "https://example.com/",
  };
  const findTabByWebContents = (candidate) =>
    candidate === sender ? { panel, tab } : null;

  const resolved = resolveBrowserPageAnnotationEvent({
    event: { sender, senderFrame: topFrame },
    payload,
    findTabByWebContents,
  });
  assert.equal(resolved.panel, panel);
  assert.equal(resolved.tab, tab);
  assert.equal(resolved.annotationEvent.type, "ready");

  const childFrame = { top: topFrame };
  assert.equal(
    resolveBrowserPageAnnotationEvent({
      event: { sender, senderFrame: childFrame },
      payload,
      findTabByWebContents,
    }),
    null,
  );
  assert.equal(
    resolveBrowserPageAnnotationEvent({
      event: { sender: { id: 10 }, senderFrame: topFrame },
      payload,
      findTabByWebContents,
    }),
    null,
  );
  assert.equal(
    resolveBrowserPageAnnotationEvent({
      event: { sender, senderFrame: topFrame },
      payload: { ...payload, generation: 4 },
      findTabByWebContents,
    }),
    null,
  );
  tab.annotationEnabled = false;
  assert.equal(
    resolveBrowserPageAnnotationEvent({
      event: { sender, senderFrame: topFrame },
      payload,
      findTabByWebContents,
    }),
    null,
  );
});

test("browser page preload is isolated, top-frame-only, bounded, and has no raw bridge", () => {
  const source = readFileSync(join(__dirname, "browserPagePreload.cjs"), "utf8");

  assert.match(source, /if \(window\.top === window\)/);
  assert.match(source, /ipcRenderer\.on\(COMMAND_CHANNEL/);
  assert.match(source, /ipcRenderer\.send\(EVENT_CHANNEL/);
  assert.match(source, /MAX_TEXT_LENGTH = 512/);
  assert.match(source, /attachShadow\(\{ mode: "closed" \}\)/);
  assert.match(source, /new MutationObserver\(scheduleOverlayUpdate\)/);
  assert.doesNotMatch(source, /contextBridge|exposeInMainWorld|executeJavaScript/);
  assert.doesNotMatch(source, /innerHTML|outerHTML/);
  assert.doesNotMatch(source, /require\("\.\/browserPageAnnotation\.cjs"\)/);
});

test("main wires sender authority, navigation generations, and dom-ready replay", () => {
  const source = readFileSync(join(__dirname, "main.cjs"), "utf8");

  assert.match(
    source,
    /ipcMain\.on\(BROWSER_PAGE_ANNOTATION_EVENT_CHANNEL,[\s\S]*resolveBrowserPageAnnotationEvent\(\{[\s\S]*findTabByWebContents: browserPanelTabOwnerForWebContents/,
  );
  assert.match(
    source,
    /if \(mainFrame && !isInPlace\) \{[\s\S]*advanceBrowserPageAnnotationGeneration\(tab\)/,
  );
  assert.match(
    source,
    /webContents\.on\("dom-ready", \(\) => \{[\s\S]*sendBrowserPageAnnotationCommand\(tab\)/,
  );
  assert.match(
    source,
    /preloadPath: path\.join\(__dirname, "browserPagePreload\.cjs"\)/,
  );
  assert.doesNotMatch(source, /executeJavaScript/);
});
