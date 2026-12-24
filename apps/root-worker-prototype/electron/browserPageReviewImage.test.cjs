"use strict";

const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const { browserPanelTabOwnerSurfaceIds } = require("./browserPanelSurface.cjs");

class FakeEventTarget {
  constructor() {
    this.listeners = new Map();
  }

  addEventListener(type, listener) {
    const listeners = this.listeners.get(type) ?? new Set();
    listeners.add(listener);
    this.listeners.set(type, listeners);
  }

  dispatch(type, event = {}) {
    for (const listener of [...(this.listeners.get(type) ?? [])]) {
      listener(event);
    }
  }

  dispatchEvent(event) {
    this.dispatch(event.type, event);
    return true;
  }
}

class FakeElement extends FakeEventTarget {
  constructor(tagName = "button") {
    super();
    this.tagName = tagName.toUpperCase();
    this.attributes = new Map();
    this.focusCount = 0;
  }

  closest(selector) {
    return selector === "[data-morpheus-review-image]" &&
      this.hasAttribute("data-morpheus-review-image")
      ? this
      : null;
  }

  focus() {
    this.focusCount += 1;
  }

  getAttribute(name) {
    return this.attributes.get(name) ?? null;
  }

  hasAttribute(name) {
    return this.attributes.has(name);
  }

  querySelector() {
    return null;
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
  }
}

class FakeImageElement extends FakeElement {
  constructor() {
    super("img");
  }
}

function loadPreload() {
  const document = new FakeEventTarget();
  const window = new FakeEventTarget();
  window.top = window;
  const ipcRenderer = new EventEmitter();
  const sent = [];
  let timerSequence = 0;
  const timers = new Map();
  ipcRenderer.send = (channel, payload) => sent.push({ channel, payload });
  vm.runInNewContext(
    readFileSync(join(__dirname, "browserPagePreload.bundle.cjs"), "utf8"),
    {
      CustomEvent: class {
        constructor(type, options) {
          this.type = type;
          this.detail = options?.detail;
        }
      },
      document,
      Element: FakeElement,
      HTMLElement: FakeElement,
      HTMLImageElement: FakeImageElement,
      MutationObserver: class {},
      Number,
      clearTimeout(timerId) {
        timers.delete(timerId);
      },
      require(specifier) {
        assert.equal(specifier, "electron");
        return { ipcRenderer };
      },
      setTimeout(callback) {
        const timerId = ++timerSequence;
        timers.set(timerId, callback);
        return timerId;
      },
      window,
    },
  );
  return {
    document,
    ipcRenderer,
    sent,
    timers,
    fireAllTimers() {
      const due = [...timers.values()];
      timers.clear();
      for (const callback of due) callback();
    },
  };
}

function activation(target, overrides = {}) {
  let prevented = 0;
  let stopped = 0;
  return {
    event: {
      isTrusted: true,
      target,
      type: "click",
      preventDefault: () => {
        prevented += 1;
      },
      stopImmediatePropagation: () => {
        stopped += 1;
      },
      ...overrides,
    },
    prevented: () => prevented,
    stopped: () => stopped,
  };
}

test("review marker keeps fallback without capability and rejects synthetic activation", () => {
  const { document, ipcRenderer, sent } = loadPreload();
  const trigger = new FakeElement();
  trigger.setAttribute("data-morpheus-review-image", "assets/state.png");
  const absent = activation(trigger);
  document.dispatch("click", absent.event);
  assert.equal(absent.prevented(), 0);
  assert.equal(sent.length, 0);

  ipcRenderer.emit(
    "codex:browser-page:review-image-command",
    {},
    { version: 1, type: "set-capability", enabled: true, generation: 4 },
  );
  const synthetic = activation(trigger, { isTrusted: false });
  document.dispatch("click", synthetic.event);
  assert.equal(synthetic.prevented(), 0);
  assert.equal(sent.length, 0);
});

test("review marker sends bounded trusted click and keyboard requests", () => {
  const { document, ipcRenderer, sent } = loadPreload();
  ipcRenderer.emit(
    "codex:browser-page:review-image-command",
    {},
    { version: 1, type: "set-capability", enabled: true, generation: 7 },
  );
  const trigger = new FakeImageElement();
  trigger.setAttribute("data-morpheus-review-image", "assets/state.png");
  trigger.setAttribute("alt", "State");

  const click = activation(trigger);
  document.dispatch("click", click.event);
  const enter = activation(trigger, { type: "keydown", key: "Enter" });
  document.dispatch("keydown", enter.event);
  const space = activation(trigger, { type: "keydown", key: " " });
  document.dispatch("keydown", space.event);
  const ignored = activation(trigger, { type: "keydown", key: "Escape" });
  document.dispatch("keydown", ignored.event);

  assert.equal(click.prevented(), 1);
  assert.equal(enter.prevented(), 1);
  assert.equal(space.prevented(), 1);
  assert.equal(ignored.prevented(), 0);
  assert.equal(sent.length, 3);
  assert.deepEqual(
    sent.map(({ payload }) => ({
      generation: payload.generation,
      relativeRef: payload.relativeRef,
      alt: payload.alt,
    })),
    Array.from({ length: 3 }, () => ({
      generation: 7,
      relativeRef: "assets/state.png",
      alt: "State",
    })),
  );
});

test("review marker rejection never falls back, restores focus, and caps outstanding requests", () => {
  const { document, ipcRenderer, sent } = loadPreload();
  ipcRenderer.emit(
    "codex:browser-page:review-image-command",
    {},
    { version: 1, type: "set-capability", enabled: true, generation: 2 },
  );
  const triggers = Array.from({ length: 9 }, (_, index) => {
    const trigger = new FakeElement();
    trigger.setAttribute(
      "data-morpheus-review-image",
      `assets/state-${index}.png`,
    );
    return trigger;
  });
  let rejectedCode = null;
  triggers[8].addEventListener("morpheus-review-image-rejected", (event) => {
    rejectedCode = event.detail.code;
  });
  for (const trigger of triggers) {
    document.dispatch("click", activation(trigger).event);
  }
  assert.equal(sent.length, 8);
  assert.equal(rejectedCode, "request-limit");
  assert.equal(
    triggers[8].getAttribute("data-morpheus-review-image-error"),
    "request-limit",
  );

  const first = sent[0].payload;
  ipcRenderer.emit(
    "codex:browser-page:review-image-command",
    {},
    {
      version: 1,
      type: "rejected",
      generation: 2,
      requestId: first.requestId,
      code: "missing",
    },
  );
  assert.equal(
    triggers[0].getAttribute("data-morpheus-review-image-error"),
    "missing",
  );
  assert.equal(sent.length, 8);

  const second = sent[1].payload;
  ipcRenderer.emit(
    "codex:browser-page:review-image-command",
    {},
    {
      version: 1,
      type: "restore-focus",
      generation: 2,
      requestId: second.requestId,
    },
  );
  assert.equal(triggers[1].focusCount, 1);
});

test("typed invalid-ref rejection releases the guest slot without fallback", () => {
  const { document, ipcRenderer, sent } = loadPreload();
  ipcRenderer.emit(
    "codex:browser-page:review-image-command",
    {},
    { version: 1, type: "set-capability", enabled: true, generation: 5 },
  );
  const invalid = Array.from({ length: 8 }, (_, index) => {
    const trigger = new FakeElement();
    trigger.setAttribute(
      "data-morpheus-review-image",
      `../invalid-${index}.png`,
    );
    return trigger;
  });
  for (const trigger of invalid) {
    const request = activation(trigger);
    document.dispatch("click", request.event);
    const payload = sent.at(-1).payload;
    ipcRenderer.emit(
      "codex:browser-page:review-image-command",
      {},
      {
        version: 1,
        type: "rejected",
        generation: 5,
        requestId: payload.requestId,
        code: "invalid-ref",
      },
    );
    assert.equal(request.prevented(), 1);
    assert.equal(
      trigger.getAttribute("data-morpheus-review-image-error"),
      "invalid-ref",
    );
  }
  const valid = new FakeElement();
  valid.setAttribute("data-morpheus-review-image", "assets/valid.png");
  document.dispatch("click", activation(valid).event);
  assert.equal(sent.length, 9);
  assert.equal(sent.at(-1).payload.relativeRef, "assets/valid.png");
});

test("unanswered review image requests time out and release the guest slots", () => {
  const { document, fireAllTimers, ipcRenderer, sent, timers } = loadPreload();
  ipcRenderer.emit(
    "codex:browser-page:review-image-command",
    {},
    { version: 1, type: "set-capability", enabled: true, generation: 9 },
  );
  const triggers = Array.from({ length: 8 }, (_, index) => {
    const trigger = new FakeElement();
    trigger.setAttribute(
      "data-morpheus-review-image",
      `assets/state-${index}.png`,
    );
    return trigger;
  });
  for (const trigger of triggers) {
    document.dispatch("click", activation(trigger).event);
  }
  assert.equal(sent.length, 8);
  assert.equal(timers.size, 8);
  let rejectedCount = 0;
  triggers[0].addEventListener("morpheus-review-image-rejected", () => {
    rejectedCount += 1;
  });

  fireAllTimers();

  assert.equal(rejectedCount, 0);
  assert.equal(
    triggers[0].getAttribute("data-morpheus-review-image-error"),
    null,
  );
  const retry = new FakeElement();
  retry.setAttribute("data-morpheus-review-image", "assets/retry.png");
  document.dispatch("click", activation(retry).event);
  assert.equal(sent.length, 9);
  assert.equal(sent.at(-1).payload.relativeRef, "assets/retry.png");
});

test("rejected and restore-focus commands cancel pending request timers", () => {
  const { document, ipcRenderer, sent, timers } = loadPreload();
  ipcRenderer.emit(
    "codex:browser-page:review-image-command",
    {},
    { version: 1, type: "set-capability", enabled: true, generation: 11 },
  );
  const first = new FakeElement();
  first.setAttribute("data-morpheus-review-image", "assets/state.png");
  document.dispatch("click", activation(first).event);
  assert.equal(timers.size, 1);
  ipcRenderer.emit(
    "codex:browser-page:review-image-command",
    {},
    {
      version: 1,
      type: "rejected",
      generation: 11,
      requestId: sent[0].payload.requestId,
      code: "missing",
    },
  );
  assert.equal(timers.size, 0);

  document.dispatch("click", activation(first).event);
  assert.equal(timers.size, 1);
  ipcRenderer.emit(
    "codex:browser-page:review-image-command",
    {},
    {
      version: 1,
      type: "restore-focus",
      generation: 11,
      requestId: sent[1].payload.requestId,
    },
  );
  assert.equal(timers.size, 0);
});

test("main binds review capability to the exact top-frame document and rechecks async completion", () => {
  const source = readFileSync(join(__dirname, "main.cjs"), "utf8");
  assert.match(
    source,
    /event\.senderFrame\.top !== event\.senderFrame/,
  );
  assert.match(
    source,
    /currentToken !== tab\.localDocumentToken[\s\S]*sameLocalHtmlDocumentTarget\([\s\S]*document\?\.kind !== "trusted-local-review"/,
  );
  assert.match(
    source,
    /request\.generation !== owner\.tab\.reviewImageGeneration/,
  );
  assert.match(
    source,
    /request\.errorCode \|\| !request\.relativeRef[\s\S]*type: "rejected"[\s\S]*requestId: request\.requestId/,
  );
  assert.match(
    source,
    /resolveTrustedReviewImage\([\s\S]*reviewImageBindingMatches\(owner\.tab, binding\)/,
  );
  assert.match(
    source,
    /invalidateReviewImageDocument\(tab\)[\s\S]*sendReviewImageCapability\(tab\)/,
  );
});

test("MCP local review registration drives the real guest request into the owning root, never another tab binding", { timeout: 5000 }, async () => {
  const fs = require("node:fs/promises");
  const path = require("node:path");
  const { pathToFileURL } = require("node:url");
  const { createLocalHtmlDocumentRegistry, sameLocalHtmlDocumentTarget } = require("./localHtmlDocument.cjs");
  const { createBrowserMcpLocalFiles } = require("./browserMcpLocalFiles.cjs");
  const review = require("./reviewImagePreview.cjs");
  const root = await fs.mkdtemp(path.join(require("node:os").tmpdir(), "mcp-review-"));
  try {
    const directory = path.join(root, ".morpheus/design/test");
    await fs.mkdir(path.join(directory, "assets"), { recursive: true });
    const html = path.join(directory, "review.html");
    await fs.writeFile(html, "<button data-morpheus-review-image='assets/state.png'>Image</button>");
    await fs.writeFile(path.join(directory, "assets/state.png"), Buffer.from([137,80,78,71,13,10,26,10,0]));
    const contents = new EventEmitter();
    let destroyed = false;
    Object.assign(contents, { id: 71, url: "", isDestroyed: () => destroyed, getURL() { return this.url; } });
    const guestCommands = [];
    contents.send = (channel, payload) => guestCommands.push({ channel, payload });
    const tab = { state: { threadId: "caller-A" }, id: "A-tab", view: { webContents: contents }, reviewImageGeneration: 4 };
    const window = {}; // BaseWindow intentionally has no webContents.
    const panel = {
      window,
      tabs: [tab],
      attachedTabIdBySurfaceId: new Map([["workspace-surface", "A-tab"]]),
    };
    const localHtmlDocumentRegistry = createLocalHtmlDocumentRegistry({ protocolName: "morpheus-file-preview" });
    const controller = createBrowserMcpLocalFiles({
      registry: localHtmlDocumentRegistry,
      localHtmlContext: async threadId => { assert.equal(threadId, "caller-A"); return { projectRoot: root }; },
      navigate: async (_entry, url) => { contents.url = url; contents.emit("did-navigate", {}, url); },
    });
    await controller.navigate({ tab }, pathToFileURL(html).href, new AbortController().signal);
    const ipcMain = new EventEmitter(), rootEvents = [];
    const reviewImageAssetRegistry = review.createReviewImageAssetRegistry();
    const reviewResolutions = [];
    const resolveTrustedReviewImageForTest = (...args) => {
      const resolution = review.resolveTrustedReviewImage(...args);
      reviewResolutions.push(resolution);
      return resolution;
    };
    let complete;
    const rootContents = { send(channel, payload) { rootEvents.push({ channel, payload }); complete?.(); } };
    const source = readFileSync(join(__dirname, "main.cjs"), "utf8");
    const bindingStart = source.indexOf("function trustedReviewImageBinding(");
    const bindingEnd = source.indexOf("function invalidateReviewImageDocument(", bindingStart);
    const routeStart = source.indexOf("ipcMain.on(REVIEW_IMAGE_GUEST_EVENT_CHANNEL");
    const routeEnd = source.indexOf('ipcMain.handle("codex:terminal:getState"', routeStart);
    const context = vm.createContext({
      ...review, localHtmlDocumentRegistry, sameLocalHtmlDocumentTarget,
      resolveTrustedReviewImage: resolveTrustedReviewImageForTest,
      ipcMain, reviewImageAssetRegistry,
      browserPanelTabOwnerSurfaceIds,
      browserPanelTabOwnerForWebContents: sender => sender === contents ? { panel, tab } : null,
      rootContentsForWindow: host => { assert.equal(host, window); return rootContents; },
    });
    vm.runInContext(source.slice(bindingStart, bindingEnd) + source.slice(routeStart, routeEnd), context);
    context.tab = tab;
    vm.runInContext("sendReviewImageCapability(tab)", context);
    const preload = loadPreload();
    preload.ipcRenderer.emit(guestCommands[0].channel, {}, guestCommands[0].payload);
    const trigger = new FakeElement();
    trigger.setAttribute("data-morpheus-review-image", "assets/state.png");
    const click = activation(trigger);
    preload.document.dispatch("click", click.event);
    assert.equal(click.prevented(), 1);
    assert.equal(click.stopped(), 1);
    const frame = {}; frame.top = frame;
    const event = { sender: contents, senderFrame: frame };
    const request = preload.sent[0];
    const opened = new Promise(resolve => { complete = resolve; });
    ipcMain.emit(request.channel, event, request.payload);
    await opened;
    assert.equal(rootEvents[0].payload.tabId, "A-tab");
    // The window-level host channel reaches every mounted Browser panel, so the
    // open event must name the surface that owns the tab. Without this a mounted
    // non-owner panel revokes the shared handle and the owner's read goes stale.
    assert.equal(rootEvents[0].payload.surfaceId, "workspace-surface");
    assert.deepEqual(
      [...panel.attachedTabIdBySurfaceId],
      [["workspace-surface", "A-tab"]],
    );
    const handle = rootEvents[0].payload.assetHandle;
    const binding = vm.runInContext("trustedReviewImageBinding(tab)", context);
    assert.equal(reviewImageAssetRegistry.read(handle, binding).mimeType, "image/png");
    assert.throws(() => reviewImageAssetRegistry.read(handle, { ...binding, webContentsId: 72 }), { code: "stale-handle" });
    for (const rejected of [
      { sender: {}, senderFrame: frame },
      { sender: contents, senderFrame: { top: frame } },
    ]) ipcMain.emit(request.channel, rejected, request.payload);
    assert.equal(rootEvents.length, 1);
    // A tab that is no longer attached to any surface has no owner to deliver
    // to, so no handle may be issued at all.
    panel.attachedTabIdBySurfaceId.clear();
    const resolutionsBeforeUnattachedRequest = reviewResolutions.length;
    ipcMain.emit(request.channel, event, request.payload);
    assert.equal(reviewResolutions.length, resolutionsBeforeUnattachedRequest + 1);
    // Wait for the real async resolution instead of a fixed sleep. If the
    // surface is restored while this resolution is still pending, the handler's
    // `.then` would legitimately emit an open event after restoration.
    await reviewResolutions.at(-1);
    assert.equal(rootEvents.length, 1);
    panel.attachedTabIdBySurfaceId.set("workspace-surface", "A-tab");
    const token = tab.localDocumentToken;
    // Ordinary HTML with the same marker cannot acquire a guest capability.
    await fs.writeFile(path.join(directory, "ordinary.html"), "<button data-morpheus-review-image='assets/state.png'>Image</button>");
    await controller.navigate({ tab }, pathToFileURL(path.join(directory, "ordinary.html")).href, new AbortController().signal);
    assert.equal(localHtmlDocumentRegistry.documentForToken(token), null);
    vm.runInContext("sendReviewImageCapability(tab)", context);
    assert.equal(guestCommands.at(-1).payload.enabled, false);
    ipcMain.emit(request.channel, event, request.payload);
    assert.equal(rootEvents.length, 1);
    destroyed = true; contents.emit("destroyed");
    assert.equal(vm.runInContext("trustedReviewImageBinding(tab)", context), null);
    ipcMain.emit(request.channel, event, request.payload);
    assert.equal(rootEvents.length, 1);
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});
