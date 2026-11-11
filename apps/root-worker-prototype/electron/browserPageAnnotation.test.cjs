const assert = require("node:assert/strict");
const test = require("node:test");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { EventEmitter } = require("node:events");
const vm = require("node:vm");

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
      acceptedSelectionIds: ["one"],
      generation: 4,
      retainedSelectionIds: ["one", "two"],
      previewSelectionId: "two",
      restoredSelections: [
        {
          id: "two",
          selectorHint: "button#save",
          bounds: { x: 1, y: 2, width: 3, height: 4 },
          comment: "Restore me",
        },
        {
          id: "",
          selectorHint: "button",
          bounds: { x: 1, y: 2, width: 3, height: 4 },
        },
      ],
    }),
    {
      version: 1,
      type: "selection-state",
      generation: 4,
      retainedSelectionIds: ["one", "two"],
      acceptedSelectionIds: ["one"],
      restoredSelections: [
        {
          id: "two",
          selectorHint: "button#save",
          bounds: { x: 1, y: 2, width: 3, height: 4 },
          comment: "Restore me",
        },
      ],
      previewSelectionId: "two",
      error: null,
    },
  );
});

test("selected descriptors are bounded and only preserve allowlisted attributes", () => {
  const normalized = normalizeBrowserPageAnnotationEvent({
    version: 1,
    type: "selected",
    action: "prompt",
    generation: 7,
    selectionId: "selection-7",
    selectorHint: `main > ${"x".repeat(400)}`,
    url: `https://example.com/${"u".repeat(3_000)}`,
    element: {
      tag: "BUTTON",
      role: "button",
      name: "Submit",
      text: "x".repeat(1_000),
      attributes: {
        "id": "submit",
        "title": "x".repeat(1_000),
        "value": "secret",
        "onclick": "steal()",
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
  assert.equal(normalized.selectorHint.length, 300);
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
  assert.deepEqual(
    normalizeBrowserPageAnnotationEvent({
      version: 1,
      type: "cancelled",
      generation: 2,
      url: "https://example.com/",
    }),
    {
      version: 1,
      type: "cancelled",
      generation: 2,
      url: "https://example.com/",
    },
  );
  assert.equal(
    normalizeBrowserPageAnnotationEvent({
      version: 1,
      type: "selected",
      generation: 2,
      url: "https://example.com/",
      selectionId: "2:1",
      selectorHint: "main > button:nth-of-type(2)",
      action: "prompt",
      comment: "x".repeat(2_000),
      element: {
        tag: "button",
        rect: { x: 1, y: 2, width: 3, height: 4 },
      },
    }).comment.length,
    1_200,
  );
  assert.equal(
    normalizeBrowserPageAnnotationEvent({
      version: 1,
      type: "selected",
      generation: 2,
      url: "https://example.com/",
      selectionId: "2:1",
      selectorHint: "button",
      action: "invalid",
      element: {
        tag: "button",
        rect: { x: 1, y: 2, width: 3, height: 4 },
      },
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
  const source = readFileSync(
    join(__dirname, "browserPagePreload.bundle.cjs"),
    "utf8",
  );

  assert.match(source, /if \(window\.top === window\)/);
  assert.match(source, /ipcRenderer\.on\(COMMAND_CHANNEL/);
  assert.match(source, /ipcRenderer\.send\(EVENT_CHANNEL/);
  assert.match(source, /MAX_TEXT_LENGTH = 512/);
  assert.match(source, /attachShadow\(\{ mode: "closed" \}\)/);
  assert.match(source, /new MutationObserver\(scheduleOverlayUpdate\)/);
  assert.match(
    source,
    /browserAnnotationSelectorHint\(event\.target, \{[\s\S]*document,[\s\S]*overlayHost/,
  );
  assert.match(source, /selectorHint,[\s\S]*element: describeElement/);
  assert.doesNotMatch(
    source,
    /contextBridge|exposeInMainWorld|executeJavaScript|XPath|outerHTML|require\("\.\/browserAnnotationLocator\.cjs"\)/,
  );
  assert.doesNotMatch(source, /innerHTML/);
  assert.doesNotMatch(source, /require\("\.\/browserPageAnnotation\.cjs"\)/);
  assert.match(
    source,
    /if \(!selectionId \|\| !element \|\| !selectorHint\) \{/,
  );
  assert.doesNotMatch(source, /!selectionId \|\| !element \|\| !comment/);
});

test("guest preload highlights hover, selects clicks, and clears on toggle off or Escape", () => {
  class FakeEventTarget {
    constructor() {
      this.listeners = new Map();
    }

    addEventListener(type, listener) {
      const listeners = this.listeners.get(type) ?? new Set();
      listeners.add(listener);
      this.listeners.set(type, listeners);
    }

    removeEventListener(type, listener) {
      this.listeners.get(type)?.delete(listener);
    }

    dispatch(type, event = {}) {
      for (const listener of [...(this.listeners.get(type) ?? [])]) {
        listener(event);
      }
    }
  }

  class FakeElement extends FakeEventTarget {
    constructor(tagName) {
      super();
      this.localName = tagName.toLowerCase();
      this.tagName = tagName.toUpperCase();
      this.attributes = new Map();
      this.children = [];
      this.parent = null;
      this.style = {};
      this.isConnected = true;
      this.innerText = "";
      this.textContent = "";
      this.value = "";
      this.focused = false;
      this.rect = { x: 10, y: 20, width: 120, height: 32 };
      this.shadow = null;
    }

    appendChild(child) {
      child.parent = this;
      child.isConnected = true;
      this.children.push(child);
      return child;
    }

    attachShadow() {
      this.shadow = new FakeElement("shadow-root");
      return this.shadow;
    }

    contains(candidate) {
      for (let current = candidate; current; current = current.parent) {
        if (current === this) {
          return true;
        }
      }
      return false;
    }

    getBoundingClientRect() {
      return this.rect;
    }

    focus() {
      this.focused = true;
    }

    setAttribute(name, value) {
      this.attributes.set(name, String(value));
    }

    hasAttribute(name) {
      return this.attributes.has(name);
    }

    getAttribute(name) {
      return this.attributes.get(name) ?? null;
    }

    querySelectorAll(selector) {
      const matches = [];
      const visit = (element) => {
        for (const child of element.children) {
          if (selector === "[data-annotation-label]" && child.hasAttribute("data-annotation-label")) matches.push(child);
          visit(child);
        }
      };
      visit(this);
      return matches;
    }

    remove() {
      this.isConnected = false;
      if (this.parent) {
        this.parent.children = this.parent.children.filter(
          (child) => child !== this,
        );
      }
      this.parent = null;
    }
  }

  const document = new FakeEventTarget();
  document.documentElement = new FakeElement("html");
  document.createElement = (tagName) => new FakeElement(tagName);
  document.querySelectorAll = (selector) => {
    const matches = [];
    const visit = (element) => {
      if (selector === element.localName) {
        matches.push(element);
      }
      for (const child of element.children) {
        visit(child);
      }
    };
    visit(document.documentElement);
    return matches;
  };
  const window = new FakeEventTarget();
  window.top = window;
  window.location = { href: "https://example.com/components" };
  window.innerWidth = 800;
  window.innerHeight = 600;
  const ipcRenderer = new EventEmitter();
  const sent = [];
  ipcRenderer.send = (channel, payload) => sent.push({ channel, payload });
  const frames = [];
  const preloadSource = readFileSync(
    join(__dirname, "browserPagePreload.bundle.cjs"),
    "utf8",
  );

  vm.runInNewContext(preloadSource, {
    Element: FakeElement,
    MutationObserver: class {
      observe() {}
      disconnect() {}
    },
    cancelAnimationFrame() {},
    document,
    requestAnimationFrame(callback) {
      frames.push(callback);
      return frames.length;
    },
    require(specifier) {
      if (specifier === "electron") {
        return { ipcRenderer };
      }
      throw new Error(`sandbox preload cannot require ${specifier}`);
    },
    window,
  });
  const flushFrames = () => {
    while (frames.length > 0) {
      frames.shift()();
    }
  };
  const commandChannel = "codex:browser-page:annotation-command";
  const eventChannel = "codex:browser-page:annotation-event";
  const setMode = (enabled, generation, locale) =>
    ipcRenderer.emit(
      commandChannel,
      {},
      {
        version: 1,
        type: "set-mode",
        enabled,
        generation,
        locale,
      },
    );

  setMode(true, 1);
  const overlayHost = document.documentElement.children.find((element) =>
    element.hasAttribute("data-morpheus-browser-annotation"),
  );
  const hoverOutline = overlayHost.shadow.children[0];
  const button = new FakeElement("button");
  button.innerText = "Save changes";
  button.textContent = "Save changes";
  button.setAttribute("role", "button");
  document.documentElement.appendChild(button);
  const secondButton = new FakeElement("button");
  secondButton.innerText = "Publish changes";
  secondButton.textContent = "Publish changes";
  secondButton.setAttribute("role", "button");
  document.documentElement.appendChild(secondButton);
  const thirdButton = new FakeElement("button");
  thirdButton.innerText = "Archive changes";
  thirdButton.textContent = "Archive changes";
  thirdButton.setAttribute("role", "button");
  document.documentElement.appendChild(thirdButton);

  ipcRenderer.emit(
    commandChannel,
    {},
    {
      version: 1,
      type: "selection-state",
      generation: 1,
      retainedSelectionIds: ["restored-a"],
      restoredSelections: [
        {
          id: "restored-a",
          selectorHint: "button#radix:menu.sm:hover:bg-blue/50",
          bounds: { x: 10, y: 20, width: 120, height: 32 },
          comment: "Restore this comment.",
        },
      ],
      previewSelectionId: "restored-a",
      error: null,
    },
  );
  const restoredEditor = overlayHost.shadow.children.find(
    (element) =>
      element.getAttribute("aria-label") === "Browser annotation comment",
  );
  assert.equal(restoredEditor.children[2].value, "Restore this comment.");
  restoredEditor.children[2].value = "Unsent local comment.";
  ipcRenderer.emit(
    commandChannel,
    {},
    {
      version: 1,
      type: "selection-state",
      generation: 1,
      retainedSelectionIds: ["restored-a"],
      restoredSelections: [
        {
          id: "restored-a",
          selectorHint: "button",
          bounds: { x: 10, y: 20, width: 120, height: 32 },
          comment: "Unrelated remote draft update.",
        },
      ],
      previewSelectionId: "restored-a",
      error: null,
    },
  );
  const editorAfterUnrelatedSync = overlayHost.shadow.children.find(
    (element) =>
      element.isConnected &&
      element.getAttribute("aria-label") === "Browser annotation comment",
  );
  assert.equal(editorAfterUnrelatedSync, restoredEditor);
  assert.equal(
    editorAfterUnrelatedSync.children[2].value,
    "Unsent local comment.",
  );
  const pendingInput = editorAfterUnrelatedSync.children[2];
  pendingInput.selectionStart = 4;
  pendingInput.selectionEnd = 9;
  const eventCount = sent.length;
  const localeCommand = (generation, locale) => ipcRenderer.emit(commandChannel, {}, {
    version: 1, type: "set-locale", generation, locale,
  });
  localeCommand(999, "zh-CN");
  assert.equal(restoredEditor.getAttribute("aria-label"), "Browser annotation comment");
  localeCommand(1, "zh-CN");
  assert.equal(restoredEditor.isConnected, true);
  assert.equal(restoredEditor.getAttribute("aria-label"), "Browser 标注评论");
  assert.equal(restoredEditor.getAttribute("lang"), "zh-CN");
  assert.equal(pendingInput.getAttribute("placeholder"), "描述需要修改的内容…");
  assert.equal(pendingInput.value, "Unsent local comment.");
  assert.equal(pendingInput.selectionStart, 4);
  assert.equal(pendingInput.selectionEnd, 9);
  assert.equal(pendingInput.focused, true);
  assert.deepEqual(restoredEditor.querySelectorAll("[data-annotation-label]").map(item => item.textContent), ["取消", "加入 prompt", "立即发送"]);
  assert.equal(button.textContent, "Save changes");
  assert.equal(sent.length, eventCount, "locale projection emits no annotation lifecycle events");
  localeCommand(1, "fr");
  assert.equal(restoredEditor.getAttribute("lang"), "zh-CN");
  localeCommand(1, "en");
  assert.equal(restoredEditor.getAttribute("aria-label"), "Browser annotation comment");

  document.dispatch("mouseover", { target: button });
  assert.equal(hoverOutline.style.display, "block");
  assert.equal(hoverOutline.style.left, "10px");

  let prevented = 0;
  let stopped = 0;
  document.dispatch("click", {
    target: button,
    preventDefault: () => prevented++,
    stopImmediatePropagation: () => stopped++,
  });
  assert.equal(prevented, 1);
  assert.equal(stopped, 1);
  assert.equal(
    sent.filter(
      ({ channel, payload }) =>
        channel === eventChannel && payload.type === "selected",
    ).length,
    0,
  );
  const firstPreviewEditor = overlayHost.shadow.children.find(
    (element) =>
      element.getAttribute("aria-label") === "Browser annotation comment",
  );
  document.dispatch("click", {
    target: button,
    preventDefault: () => prevented++,
    stopImmediatePropagation: () => stopped++,
  });
  assert.equal(firstPreviewEditor.isConnected, false);
  assert.equal(
    sent.filter(({ payload }) => payload.type === "editing").length,
    2,
  );
  assert.deepEqual(
    overlayHost.shadow.children
      .filter(
        (element) =>
          element.style.borderRadius === "999px" &&
          element.style.display === "block",
      )
      .map((badge) => badge.textContent),
    ["1"],
    "an unaccepted preview is replaced instead of accumulating",
  );
  const editor = overlayHost.shadow.children.find(
    (element) =>
      element.isConnected &&
      element.getAttribute("aria-label") === "Browser annotation comment",
  );
  const editorInput = editor.children[2];
  editorInput.value = " \n\t ";
  const actions = editor.children[4];
  actions.children[1].dispatch("click");
  assert.equal(
    sent.filter(
      ({ channel, payload }) =>
        channel === eventChannel && payload.type === "selected",
    ).length,
    1,
  );
  assert.equal(
    sent.find(({ payload }) => payload.type === "selected").payload.comment,
    "",
  );
  assert.equal(
    sent.find(({ payload }) => payload.type === "selected").payload.action,
    "prompt",
  );
  assert.equal(
    overlayHost.shadow.children
      .filter((element) => element.style.border === "2px solid #2563eb")
      .at(-1).style.display,
    "block",
  );
  const promptSelectionId = sent.find(
    ({ payload }) =>
      payload.type === "selected" && payload.action === "prompt",
  ).payload.selectionId;
  const pendingEditor = overlayHost.shadow.children.find(
    (element) =>
      element.getAttribute("aria-label") === "Browser annotation comment",
  );
  document.dispatch("click", {
    target: button,
    preventDefault: () => prevented++,
    stopImmediatePropagation: () => stopped++,
  });
  assert.equal(pendingEditor.isConnected, true);
  assert.equal(
    sent.filter(({ payload }) => payload.type === "editing").length,
    2,
  );
  assert.equal(
    sent.filter(({ payload }) => payload.type === "selected").length,
    1,
  );
  ipcRenderer.emit(
    commandChannel,
    {},
    {
      version: 1,
      type: "selection-state",
      generation: 1,
      retainedSelectionIds: [promptSelectionId],
      acceptedSelectionIds: [promptSelectionId],
      previewSelectionId: null,
      error: null,
    },
  );
  assert.equal(editor.isConnected, false);
  assert.equal(overlayHost.isConnected, true);
  assert.equal(
    sent.filter(({ payload }) => payload.type === "cancelled").length,
    0,
  );
  const acceptedBadges = () =>
    overlayHost.shadow.children.filter(
      (element) =>
        element.style.borderRadius === "999px" &&
        element.style.display === "block",
    );
  assert.deepEqual(
    acceptedBadges().map((badge) => badge.textContent),
    ["1"],
  );

  document.dispatch("mouseover", { target: secondButton });
  assert.deepEqual(
    acceptedBadges().map((badge) => badge.textContent),
    ["2", "1"],
    "the next prospective selection follows the accepted selection",
  );
  document.dispatch("mouseout", {
    target: secondButton,
    relatedTarget: null,
  });
  document.dispatch("click", {
    target: secondButton,
    preventDefault() {},
    stopImmediatePropagation() {},
  });
  const sendEditor = overlayHost.shadow.children.find(
    (element) =>
      element.getAttribute("aria-label") === "Browser annotation comment",
  );
  assert.equal(sendEditor.isConnected, true);
  assert.deepEqual(
    acceptedBadges().map((badge) => badge.textContent),
    ["1", "2"],
  );
  document.dispatch("mouseover", { target: thirdButton });
  assert.deepEqual(
    acceptedBadges().map((badge) => badge.textContent),
    ["2", "1", "2"],
    "a prospective selection replaces the current preview ordinal",
  );
  document.dispatch("mouseout", {
    target: thirdButton,
    relatedTarget: null,
  });
  sendEditor.children[2].value = "   ";
  const submitEvent = {
    preventDefault() {},
    stopImmediatePropagation() {},
  };
  sendEditor.dispatch("submit", submitEvent);
  sendEditor.dispatch("submit", submitEvent);
  const sendEvents = () =>
    sent.filter(
      ({ payload }) => payload.type === "selected" && payload.action === "send",
    );
  assert.equal(sendEvents().length, 1);
  assert.equal(sendEvents()[0].payload.comment, "");
  const sendSelectionId = sendEvents()[0].payload.selectionId;
  sendEditor.children[2].focused = false;
  ipcRenderer.emit(
    commandChannel,
    {},
    {
      version: 1,
      type: "selection-state",
      generation: 1,
      retainedSelectionIds: [promptSelectionId, sendSelectionId],
      acceptedSelectionIds: [promptSelectionId],
      previewSelectionId: sendSelectionId,
      error: "Temporary send failure.",
    },
  );
  assert.equal(sendEditor.isConnected, true);
  assert.equal(sendEditor.children[3].textContent, "Temporary send failure.");
  assert.equal(sendEditor.children[2].focused, true);
  sendEditor.children[2].value = "Unsent retry comment.";
  ipcRenderer.emit(
    commandChannel,
    {},
    {
      version: 1,
      type: "selection-state",
      generation: 1,
      retainedSelectionIds: [promptSelectionId, sendSelectionId],
      acceptedSelectionIds: [promptSelectionId],
      previewSelectionId: sendSelectionId,
      restoredSelections: [
        {
          id: promptSelectionId,
          selectorHint: "button",
          bounds: { x: 10, y: 20, width: 120, height: 32 },
          comment: "Other accepted draft changed.",
        },
      ],
    },
  );
  const sendEditorAfterPassiveSync = overlayHost.shadow.children.find(
    (element) =>
      element.isConnected &&
      element.getAttribute("aria-label") === "Browser annotation comment",
  );
  assert.equal(sendEditorAfterPassiveSync, sendEditor);
  assert.equal(sendEditor.children[2].value, "Unsent retry comment.");
  assert.equal(sendEditor.children[3].textContent, "Temporary send failure.");
  assert.equal(sendEditor.children[2].focused, true);
  sendEditor.dispatch("submit", submitEvent);
  assert.equal(sendEvents().length, 2);
  assert.equal(sendEvents()[1].payload.comment, "Unsent retry comment.");
  assert.equal(sendEditor.children[3].textContent, "");
  assert.equal(sendEditor.children[3].style.display, "none");
  const restoredSelections = [
    {
      id: promptSelectionId,
      selectorHint: "button",
      bounds: { x: 10, y: 20, width: 120, height: 32 },
      comment: "Make this action clearer.",
    },
    {
      id: sendSelectionId,
      selectorHint: "button",
      bounds: { x: 10, y: 20, width: 120, height: 32 },
      comment: "Send this once.",
    },
  ];
  ipcRenderer.emit(
    commandChannel,
    {},
    {
      version: 1,
      type: "selection-state",
      generation: 1,
      retainedSelectionIds: [promptSelectionId, sendSelectionId],
      acceptedSelectionIds: [promptSelectionId, sendSelectionId],
      previewSelectionId: null,
      restoredSelections,
      error: null,
    },
  );
  assert.equal(sendEditor.isConnected, false);
  assert.deepEqual(
    acceptedBadges().map((badge) => badge.textContent),
    ["1", "2"],
  );

  ipcRenderer.emit(
    commandChannel,
    {},
    {
      version: 1,
      type: "selection-state",
      generation: 1,
      retainedSelectionIds: [promptSelectionId, sendSelectionId],
      acceptedSelectionIds: [promptSelectionId, sendSelectionId],
      previewSelectionId: promptSelectionId,
      restoredSelections,
      error: null,
    },
  );
  const reopenedEditor = overlayHost.shadow.children.find(
    (element) =>
      element.isConnected &&
      element.getAttribute("aria-label") === "Browser annotation comment",
  );
  assert.equal(reopenedEditor.children[2].value, "Make this action clearer.");
  reopenedEditor.children[2].value = "Updated action comment.";
  reopenedEditor.children[4].children[1].dispatch("click");
  const promptEvents = sent.filter(
    ({ payload }) =>
      payload.type === "selected" && payload.action === "prompt",
  );
  assert.equal(promptEvents.length, 2);
  assert.equal(promptEvents[1].payload.selectionId, promptSelectionId);
  assert.equal(promptEvents[1].payload.comment, "Updated action comment.");
  ipcRenderer.emit(
    commandChannel,
    {},
    {
      version: 1,
      type: "selection-state",
      generation: 1,
      retainedSelectionIds: [promptSelectionId, sendSelectionId],
      acceptedSelectionIds: [promptSelectionId, sendSelectionId],
      previewSelectionId: null,
      restoredSelections,
      error: null,
    },
  );
  assert.equal(reopenedEditor.isConnected, false);
  assert.deepEqual(
    acceptedBadges().map((badge) => badge.textContent),
    ["1", "2"],
  );

  setMode(false, 2);
  assert.equal(overlayHost.isConnected, false);
  setMode(true, 3);
  const restoredOverlayHost = document.documentElement.children
    .filter((element) =>
      element.hasAttribute("data-morpheus-browser-annotation"),
    )
    .at(-1);
  ipcRenderer.emit(
    commandChannel,
    {},
    {
      version: 1,
      type: "selection-state",
      generation: 3,
      retainedSelectionIds: [promptSelectionId, sendSelectionId],
      acceptedSelectionIds: [promptSelectionId, sendSelectionId],
      previewSelectionId: null,
      restoredSelections,
      error: null,
    },
  );
  flushFrames();
  assert.equal(
    restoredOverlayHost.shadow.children.filter(
      (element) =>
        element.style.borderRadius === "999px" &&
        element.style.display === "block",
    ).length,
    2,
  );
  assert.equal(
    restoredOverlayHost.shadow.children.some(
      (element) =>
        element.isConnected &&
        element.getAttribute("aria-label") === "Browser annotation comment",
    ),
    false,
  );
  setMode(false, 4);
  const deliveredEventCount = sent.filter(
    ({ payload }) => payload.type === "selected",
  ).length;
  document.dispatch("click", {
    target: button,
    preventDefault: () => prevented++,
    stopImmediatePropagation: () => stopped++,
  });
  assert.equal(
    sent.filter(({ payload }) => payload.type === "selected").length,
    deliveredEventCount,
  );

  setMode(true, 3);
  document.dispatch("click", {
    target: button,
    preventDefault() {},
    stopImmediatePropagation() {},
  });
  const cancelEditor = document.documentElement.children
    .find((element) => element.hasAttribute("data-morpheus-browser-annotation"))
    .shadow.children.find(
      (element) =>
        element.getAttribute("aria-label") === "Browser annotation comment",
    );
  cancelEditor.children[4].children[0].dispatch("click");
  assert.equal(
    sent.filter(({ payload }) => payload.type === "cancelled").length,
    1,
  );

  setMode(true, 4);
  const escapeEvent = {
    key: "Escape",
    preventDefault: () => prevented++,
    stopImmediatePropagation: () => stopped++,
  };
  document.dispatch("keydown", escapeEvent);
  flushFrames();
  assert.equal(
    sent.filter(({ payload }) => payload.type === "cancelled").length,
    2,
  );
  assert.equal(
    document.documentElement.children.some((element) =>
      element.hasAttribute("data-morpheus-browser-annotation"),
    ),
    false,
  );

  setMode(true, 5);
  document.dispatch("click", {
    target: button,
    preventDefault() {},
    stopImmediatePropagation() {},
  });
  button.isConnected = false;
  window.dispatch("scroll");
  flushFrames();
  assert.equal(
    sent.some(
      ({ payload }) =>
        payload.type === "error" && payload.code === "selection-stale",
    ),
    true,
  );
  assert.equal(
    document.documentElement.children.some((element) =>
      element.hasAttribute("data-morpheus-browser-annotation"),
    ),
    false,
  );
  button.isConnected = true;
  setMode(true, 6, "zh-CN");
  localeCommand(5, "en");
  document.dispatch("click", { target: button, preventDefault() {}, stopImmediatePropagation() {} });
  const initialLocaleHost = document.documentElement.children.find((element) => element.hasAttribute("data-morpheus-browser-annotation"));
  assert.equal(initialLocaleHost.shadow.children.some((element) => element.getAttribute("aria-label") === "Browser 标注评论"), true);
  setMode(false, 7, "zh-CN");
  localeCommand(6, "en");
  localeCommand(7, "en");
  assert.equal(document.documentElement.children.some((element) => element.hasAttribute("data-morpheus-browser-annotation")), false, "late locale updates do not reopen annotation");
});

test("main wires sender authority, navigation generations, and dom-ready replay", () => {
  const source = readFileSync(join(__dirname, "main.cjs"), "utf8");

  assert.equal(
    source.match(/ipcMain\.handle\("codex:browser:annotation:set"/g)?.length,
    1,
  );
  assert.equal(
    source.match(/"codex:browser:annotation:selections"/g)?.length,
    1,
  );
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
    /webContents\.on\("dom-ready", \(\) => \{[\s\S]*sendBrowserPageAnnotationCommand\(tab, panel\.uiLocale\)/,
  );
  assert.match(
    source,
    /ipcMain\.handle\("codex:browser:annotation:set"[\s\S]*advanceBrowserPageAnnotationGeneration\(tab\)[\s\S]*sendBrowserPageAnnotationCommand\(tab, panel\.uiLocale\)/,
  );
  assert.match(
    source,
    /preloadPath: path\.join\(__dirname, "browserPagePreload\.bundle\.cjs"\)/,
  );
  assert.doesNotMatch(source, /executeJavaScript/);
});
