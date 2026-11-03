"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const {
  OVERLAY_HTML,
  createComputerUseOverlayController,
  restoreRegularActivationPolicy,
} = require("./computerUseOverlay.cjs");
const {
  createComputerUseOverlayBridgeClient,
  createComputerUseOverlayBridgeServer,
  MAX_OVERLAY_BRIDGE_MESSAGE_BYTES,
  validateScopeBridgeMessage,
} = require("./computerUseOverlayBridge.cjs");

test("scope bridge accepts only bounded allowlisted controller requests", () => {
  assert.doesNotThrow(() =>
    validateScopeBridgeMessage({
      id: "request-1",
      type: "scope",
      operation: "observe",
      arguments: { scopeRef: "opaque" },
    }),
  );
  assert.throws(
    () =>
      validateScopeBridgeMessage({
        id: "request-2",
        type: "scope",
        operation: "exec",
        arguments: {},
      }),
    /Unsupported Computer Use scope bridge operation/,
  );
  assert.throws(
    () =>
      validateScopeBridgeMessage({
        id: "../request",
        type: "scope",
        operation: "observe",
        arguments: {},
      }),
    /Invalid Computer Use scope request id/,
  );
});

test("overlay bridge bounds unterminated input and closes held sockets", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "overlay-bounded-"));
  const socketPath = path.join(root, "bridge.sock");
  const bridge = createComputerUseOverlayBridgeServer({
    socketPath,
    overlayControllerFactory: async () => ({
      destroy: async () => ({ destroyed: true }),
      update: async () => ({ visible: true }),
    }),
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  await bridge.start();
  const socket = net.createConnection(socketPath);
  await new Promise((resolve, reject) => {
    socket.once("connect", resolve);
    socket.once("error", reject);
  });
  socket.on("error", () => {});
  socket.write(Buffer.alloc(MAX_OVERLAY_BRIDGE_MESSAGE_BYTES + 1, "x"));
  await new Promise((resolve) => socket.once("close", resolve));

  const held = net.createConnection(socketPath);
  await new Promise((resolve, reject) => {
    held.once("connect", resolve);
    held.once("error", reject);
  });
  const heldClosed = new Promise((resolve) => held.once("close", resolve));
  await bridge.close();
  await heldClosed;
  assert.equal(held.destroyed, true);
});

test("scope bridge reconnects to the same controller-owned scope", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-reconnect-"));
  const socketPath = path.join(root, "bridge.sock");
  const calls = [];
  const bridge = createComputerUseOverlayBridgeServer({
    socketPath,
    overlayControllerFactory: async () => ({
      destroy: async () => ({ available: true, destroyed: true }),
      update: async () => ({ available: true, visible: true }),
    }),
    scopeRequest: async (operation, argumentsValue) => {
      calls.push({ operation, arguments: argumentsValue });
      return {
        tool: `computer.${operation}`,
        scopeRef: argumentsValue.scopeRef,
        controllerGeneration: "generation-a",
      };
    },
  });
  t.after(async () => {
    await bridge.close();
    fs.rmSync(root, { recursive: true, force: true });
  });
  await bridge.start();

  async function reconnectingRequest(id, operation, argumentsValue) {
    return await new Promise((resolve, reject) => {
      const socket = net.createConnection(socketPath);
      let buffer = "";
      socket.setEncoding("utf8");
      socket.once("error", reject);
      socket.on("data", (chunk) => {
        buffer += chunk;
        if (!buffer.includes("\n")) {
          return;
        }
        socket.end();
        resolve(JSON.parse(buffer.slice(0, buffer.indexOf("\n"))));
      });
      socket.once("connect", () => {
        socket.write(`${JSON.stringify({
          id,
          type: "scope",
          operation,
          arguments: argumentsValue,
        })}\n`);
      });
    });
  }

  const scopeRef = "same-scope";
  for (const operation of ["observe", "act", "stop"]) {
    const response = await reconnectingRequest(
      `request-${operation}`,
      operation,
      operation === "act"
        ? { scopeRef, action: { type: "move", x: 1, y: 1 } }
        : { scopeRef },
    );
    assert.equal(response.ok, true);
    assert.equal(response.scopeRef, scopeRef);
    assert.equal(response.controllerGeneration, "generation-a");
  }
  assert.deepEqual(
    calls.map(({ operation }) => operation),
    ["observe", "act", "stop"],
  );
});

async function waitForOverlayTest(predicate) {
  for (let attempt = 0; attempt < 20; attempt += 1) {
    if (predicate()) {
      return;
    }
    await new Promise((resolve) => setImmediate(resolve));
  }
  assert.ok(predicate(), "overlay test condition did not settle");
}

test("computer use overlay binds a click-through transparent window directly above the resolved target window", async () => {
  const windows = [];
  const activationCalls = [];
  class FakeBrowserWindow {
    constructor(options) {
      this.options = options;
      this.bounds = options;
      this.closed = false;
      this.webContents = {
        scripts: [],
        async executeJavaScript(script) {
          this.scripts.push(script);
        },
      };
      windows.push(this);
    }
    setIgnoreMouseEvents(ignore, options) {
      this.ignoreMouseEvents = { ignore, options };
    }
    loadURL(url) {
      this.url = url;
      return Promise.resolve();
    }
    setBounds(bounds) {
      this.bounds = bounds;
    }
    showInactive() {
      this.shownInactive = true;
    }
    moveAbove(mediaSourceId) {
      this.movedAbove = mediaSourceId;
    }
    getMediaSourceId() {
      return "window:456:0";
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    hostApp: {
      setActivationPolicy(policy) {
        activationCalls.push(["setActivationPolicy", policy]);
      },
      dock: {
        show() {
          activationCalls.push(["dock.show"]);
        },
      },
    },
  });

  const result = await controller.update({
    agentCursor: { x: 240, y: 220 },
    durationMs: 180,
    pathSamples: [{ x: 100, y: 100 }, { x: 240, y: 220 }],
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });

  assert.equal(windows.length, 1);
  assert.equal(windows[0].options.transparent, true);
  assert.equal(windows[0].options.focusable, false);
  assert.equal(windows[0].options.skipTaskbar, true);
  assert.equal(windows[0].options.show, false);
  assert.equal(windows[0].options.alwaysOnTop, undefined);
  assert.deepEqual(windows[0].ignoreMouseEvents, {
    ignore: true,
    options: undefined,
  });
  assert.deepEqual(windows[0].bounds, { x: 10, y: 20, width: 300, height: 200 });
  assert.equal(windows[0].shownInactive, true);
  assert.equal(windows[0].movedAbove, "window:123:0");
  assert.equal(windows[0].alwaysOnTop, undefined);
  assert.equal(windows[0].visibleOnAllWorkspaces, undefined);
  assert.deepEqual(result, {
    available: true,
    visible: true,
    targetWindowId: 123,
    ownerLease: 1,
    hostProcessIdentifier: process.pid,
    hostWindowId: 456,
  });
  assert.equal(windows[0].webContents.scripts.length, 2);
  assert.match(windows[0].webContents.scripts[0], /agentCursor/);
  assert.match(windows[0].webContents.scripts[0], /pathSamples/);
  assert.match(windows[0].webContents.scripts[0], /targetBounds/);
  assert.deepEqual(activationCalls, [
    ["setActivationPolicy", "regular"],
    ["dock.show"],
    ["setActivationPolicy", "regular"],
    ["dock.show"],
  ]);

  await controller.destroy();
  assert.equal(windows[0].closed, true);
  assert.deepEqual(activationCalls.slice(-2), [
    ["setActivationPolicy", "regular"],
    ["dock.show"],
  ]);
});

test("computer use overlay publishes and binds before using the show fallback", async () => {
  const windows = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.scripts = [];
      this.webContents = {
        executeJavaScript: async (script) => {
          this.scripts.push(script);
        },
      };
      windows.push(this);
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds(bounds) {
      this.bounds = bounds;
    }
    show() {
      this.shown = true;
    }
    moveAbove(mediaSourceId) {
      assert.equal(this.shown, undefined);
      assert.equal(this.scripts.length, 1);
      this.movedAbove = mediaSourceId;
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
  });

  const result = await controller.update({
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });

  assert.equal(result.visible, true);
  assert.equal(windows[0].shown, true);
  assert.equal(windows[0].movedAbove, "window:123:0");
  assert.match(windows[0].scripts[0], /"targetWindowId":123/);
  await controller.destroy();
});

test("computer use overlay never shows when exact-window moveAbove is unavailable", async () => {
  const windows = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = {
        async executeJavaScript() {},
      };
      windows.push(this);
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds() {
      this.boundsSet = true;
    }
    showInactive() {
      this.shownInactive = true;
    }
    show() {
      this.shown = true;
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
  });

  const result = await controller.update({
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });

  assert.equal(result.available, false);
  assert.equal(result.visible, false);
  assert.match(result.reason, /cannot bind/);
  assert.equal(windows[0].boundsSet, undefined);
  assert.equal(windows[0].shownInactive, undefined);
  assert.equal(windows[0].shown, undefined);
  assert.equal(windows[0].closed, true);
  assert.equal(controller.window, null);
});

test("computer use overlay stays bound to the exact target window while the target is background", async () => {
  const windows = [];
  const activationCalls = [];
  const workspaceSubscriptions = [];
  const workspaceUnsubscriptions = [];
  const orderingSettlements = [];
  class FakeBrowserWindow {
    constructor(options) {
      this.options = options;
      this.closed = false;
      this.webContents = {
        scripts: [],
        async executeJavaScript(script) {
          this.scripts.push(script);
        },
      };
      windows.push(this);
    }
    setIgnoreMouseEvents(ignore, options) {
      this.ignoreMouseEvents = { ignore, options };
    }
    loadURL(url) {
      this.url = url;
      return Promise.resolve();
    }
    setBounds(bounds) {
      this.bounds = bounds;
    }
    showInactive() {
      this.shownInactive = true;
    }
    moveAbove(mediaSourceId) {
      this.movedAbove ??= [];
      this.movedAbove.push(mediaSourceId);
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    hostApp: {
      setActivationPolicy(policy) {
        activationCalls.push(["setActivationPolicy", policy]);
      },
      dock: {
        show() {
          activationCalls.push(["dock.show"]);
        },
      },
    },
    restoreActivationPolicy: false,
    settleWindowOrdering() {
      return new Promise((resolve) => {
        orderingSettlements.push(resolve);
      });
    },
    systemPreferences: {
      subscribeWorkspaceNotification(name, callback) {
        workspaceSubscriptions.push({ name, callback });
        return 17;
      },
      unsubscribeWorkspaceNotification(id) {
        workspaceUnsubscriptions.push(id);
      },
    },
  });

  const result = await controller.update({
    agentCursor: { x: 240, y: 220 },
    targetBounds: { x: 0, y: 0, width: 500, height: 400 },
    targetWindowId: 123,
    targetVisibility: "background",
  });
  assert.equal(windows.length, 1);
  assert.equal(result.visible, true);
  assert.equal(windows[0].shownInactive, true);
  assert.deepEqual(windows[0].movedAbove, ["window:123:0"]);
  assert.equal(windows[0].webContents.scripts.length, 2);
  assert.deepEqual(workspaceSubscriptions.map(({ name }) => name), [
    "NSWorkspaceDidActivateApplicationNotification",
  ]);

  workspaceSubscriptions[0].callback();
  workspaceSubscriptions[0].callback();
  await Promise.resolve();
  assert.equal(orderingSettlements.length, 2);
  orderingSettlements[0]([{ id: "window:123:0" }]);
  await Promise.resolve();
  await Promise.resolve();
  orderingSettlements[1]([{ id: "window:123:0" }]);
  await waitForOverlayTest(() => windows[0].movedAbove.length === 4);
  assert.equal(windows.length, 1);
  assert.deepEqual(windows[0].movedAbove, [
    "window:123:0",
    "window:123:0",
    "window:123:0",
    "window:123:0",
  ]);
  assert.equal(
    windows[0].webContents.scripts.length,
    2,
    "activation reorders the existing host without publishing a new cursor action",
  );

  const oldActivationCallback = workspaceSubscriptions[0].callback;
  oldActivationCallback();
  await Promise.resolve();
  const oldTargetSettlement = orderingSettlements.at(-1);
  const switched = await controller.update({
    agentCursor: { x: 260, y: 240 },
    targetBounds: { x: 0, y: 0, width: 500, height: 400 },
    targetWindowId: 456,
    targetVisibility: "background",
  });
  assert.equal(switched.visible, true);
  assert.equal(windows.length, 2);
  assert.equal(windows[0].closed, true);
  assert.deepEqual(workspaceUnsubscriptions, [17]);
  assert.equal(workspaceSubscriptions.length, 2);
  assert.deepEqual(windows[1].movedAbove, ["window:456:0"]);
  oldActivationCallback();
  oldTargetSettlement([]);
  await Promise.resolve();
  await Promise.resolve();
  assert.deepEqual(
    windows[1].movedAbove,
    ["window:456:0"],
    "a queued callback from the old target must not reorder the replacement host",
  );
  workspaceSubscriptions[1].callback();
  await Promise.resolve();
  const stoppedSettlement = orderingSettlements.at(-1);
  assert.deepEqual(windows[1].movedAbove, [
    "window:456:0",
    "window:456:0",
  ]);

  await controller.destroy();
  stoppedSettlement([{ id: "window:456:0" }]);
  await Promise.resolve();
  await Promise.resolve();

  assert.equal(windows[1].closed, true);
  assert.deepEqual(workspaceUnsubscriptions, [17, 17]);
  workspaceSubscriptions[1].callback();
  assert.equal(windows[1].movedAbove.length, 2);
  assert.deepEqual(activationCalls, []);
});

test("deminiaturized lifecycle waits for exact WindowServer source before restoring", async () => {
  const settlements = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.moves = [];
      this.webContents = { async executeJavaScript() {} };
    }
    setIgnoreMouseEvents() {}
    loadURL() { return Promise.resolve(); }
    setBounds() {}
    showInactive() {}
    moveAbove(source) { this.moves.push(source); }
    isDestroyed() { return this.closed; }
    close() { this.closed = true; }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    settleWindowOrdering() {
      return new Promise((resolve) => settlements.push(resolve));
    },
  });
  const update = controller.update({
    ownerId: "session-a",
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    lifecycleEvent: "AXWindowDeminiaturized",
  });
  await waitForOverlayTest(() => settlements.length === 1);
  assert.equal(settlements.length, 1);
  assert.equal(controller.window.moves.length, 0);

  settlements[0]([{ id: "window:123:0" }]);
  const result = await update;

  assert.equal(result.visible, true);
  assert.deepEqual(controller.window.moves, ["window:123:0"]);
});

test("deminiaturized lifecycle hides a visible published host before exact-source settlement", async () => {
  const settlements = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.visible = false;
      this.moves = [];
      this.webContents = { async executeJavaScript() {} };
    }
    setIgnoreMouseEvents() {}
    loadURL() { return Promise.resolve(); }
    setBounds() {}
    showInactive() { this.visible = true; }
    hide() { this.visible = false; }
    moveAbove(source) { this.moves.push(source); }
    isDestroyed() { return this.closed; }
    close() { this.closed = true; }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    settleWindowOrdering() {
      return new Promise((resolve) => settlements.push(resolve));
    },
  });
  const payload = {
    ownerId: "session-a",
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
  };
  const published = await controller.update(payload);
  const overlayWindow = controller.window;
  assert.equal(published.visible, true);
  assert.equal(overlayWindow.visible, true);

  const restoring = controller.update({
    ...payload,
    lifecycleEvent: "AXWindowDeminiaturized",
  });
  await waitForOverlayTest(() => settlements.length === 1);
  assert.equal(overlayWindow.visible, false);
  assert.equal(controller.hostVisible, false);
  assert.deepEqual(overlayWindow.moves, ["window:123:0"]);

  settlements[0]([]);
  const missingSource = await restoring;
  assert.equal(missingSource.retained, true);
  assert.equal(missingSource.visible, false);
  assert.equal(controller.window, overlayWindow);
  assert.equal(overlayWindow.closed, false);
  assert.equal(overlayWindow.visible, false);
  assert.equal(controller.hostVisible, false);
  assert.deepEqual(overlayWindow.moves, ["window:123:0"]);
});

test("deminiaturized lifecycle does not retain an unpublished host when the exact source is missing", async () => {
  const windows = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = { async executeJavaScript() {} };
      windows.push(this);
    }
    setIgnoreMouseEvents() {}
    loadURL() { return Promise.resolve(); }
    hide() {}
    moveAbove() {}
    isDestroyed() { return this.closed; }
    close() { this.closed = true; }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    settleWindowOrdering: async () => [],
  });

  const result = await controller.update({
    ownerId: "session-a",
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    lifecycleEvent: "AXWindowDeminiaturized",
  });

  assert.equal(result.available, false);
  assert.equal(result.visible, false);
  assert.equal(result.retained, undefined);
  assert.equal(windows.length, 1);
  assert.equal(windows[0].closed, true);
  assert.equal(controller.window, null);
  assert.equal(controller.ownerId, null);
  assert.equal(controller.hasPublishedHost, false);
});

test("computer use overlay retains its host when activation settlement temporarily omits the target", async () => {
  const workspaceSubscriptions = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.moveCount = 0;
      this.webContents = {
        async executeJavaScript() {},
      };
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds() {}
    showInactive() {}
    moveAbove() {
      this.moveCount += 1;
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    settleWindowOrdering() {
      return Promise.resolve([]);
    },
    systemPreferences: {
      subscribeWorkspaceNotification(_name, callback) {
        workspaceSubscriptions.push(callback);
        return 17;
      },
      unsubscribeWorkspaceNotification() {},
    },
  });

  await controller.update({
    ownerId: "session-a",
    agentCursor: { x: 240, y: 220 },
    targetBounds: { x: 0, y: 0, width: 500, height: 400 },
    targetWindowId: 123,
    targetVisibility: "background",
  });
  const overlayWindow = controller.window;

  workspaceSubscriptions[0]();
  assert.equal(overlayWindow.moveCount, 2);
  await waitForOverlayTest(
    () => controller.workspaceActivationRebindTask === null,
  );

  assert.equal(overlayWindow.closed, false);
  assert.equal(controller.window, overlayWindow);
  assert.equal(controller.targetWindowId, 123);
});

test("computer use overlay retains one published host across transient update failures and minimization", async () => {
  const windows = [];
  const timers = new Map();
  let nextTimerId = 1;
  let stageMode = "success";
  let commitMode = "success";
  let moveFails = false;
  const lateStageExecutions = [];
  const lateCommitExecutions = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.visible = false;
      this.bounds = null;
      this.movedAbove = null;
      this.scripts = [];
      this.stagedScript = null;
      this.committedScript = null;
      this.committedScriptsAtMove = [];
      this.webContents = {
        executeJavaScript: async (script) => {
          if (script.includes("__stageComputerUseCursor")) {
            if (stageMode === "reject") {
              throw new Error("transient publish failure");
            }
            if (stageMode === "pending") {
              return new Promise((resolve) => {
                lateStageExecutions.push(() => {
                  this.scripts.push(script);
                  this.stagedScript = script;
                  resolve(true);
                });
              });
            }
            this.scripts.push(script);
            this.stagedScript = script;
            return true;
          }
          if (commitMode === "pending") {
            return new Promise((resolve) => {
              lateCommitExecutions.push(() => {
                this.scripts.push(script);
                this.committedScript = this.stagedScript;
                resolve(true);
              });
            });
          }
          this.scripts.push(script);
          this.committedScript = this.stagedScript;
          return true;
        },
      };
      windows.push(this);
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds(bounds) {
      this.bounds = bounds;
    }
    showInactive() {
      this.visible = true;
    }
    hide() {
      this.visible = false;
    }
    moveAbove(mediaSourceId) {
      this.committedScriptsAtMove.push(this.committedScript);
      if (moveFails) {
        throw new Error("transient move failure");
      }
      this.movedAbove = mediaSourceId;
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    settleWindowOrdering: async () => [{ id: "window:123:0" }],
    setTimeoutFn(callback) {
      const id = nextTimerId++;
      timers.set(id, callback);
      return id;
    },
    clearTimeoutFn(id) {
      timers.delete(id);
    },
  });
  const payload = {
    ownerId: "session-a",
    agentCursor: { x: 240, y: 220 },
    targetBounds: { x: 0, y: 0, width: 500, height: 400 },
    targetWindowId: 123,
    targetVisibility: "background",
  };
  const first = await controller.update(payload);
  const overlayWindow = controller.window;
  const trustedBounds = overlayWindow.bounds;
  const trustedTarget = controller.targetWindowId;
  const trustedOrdering = overlayWindow.movedAbove;
  const trustedScript = overlayWindow.committedScript;

  stageMode = "reject";
  const rejected = await controller.update({
    ...payload,
    agentCursor: { x: 420, y: 320 },
    targetBounds: { x: 100, y: 100, width: 600, height: 500 },
  });
  assert.equal(rejected.retained, true);
  assert.equal(controller.window, overlayWindow);
  assert.equal(overlayWindow.closed, false);
  assert.equal(controller.ownerLease, first.ownerLease);
  assert.deepEqual(overlayWindow.bounds, trustedBounds);
  assert.equal(controller.targetWindowId, trustedTarget);
  assert.equal(overlayWindow.movedAbove, trustedOrdering);
  assert.equal(overlayWindow.committedScript, trustedScript);

  stageMode = "success";
  moveFails = false;
  const minimized = await controller.update({
    ownerId: "session-a",
    ownerLease: first.ownerLease,
    lifecycleEvent: "target-window-miniaturized",
    targetVisibility: "hidden",
  });
  assert.equal(minimized.retained, true);
  assert.equal(minimized.visible, false);
  assert.equal(overlayWindow.visible, false);
  assert.equal(controller.window, overlayWindow);

  moveFails = true;
  const failedRestore = await controller.update({
    ...payload,
    ownerLease: first.ownerLease,
    lifecycleEvent: "AXWindowDeminiaturized",
    agentCursor: { x: 420, y: 320 },
    targetBounds: { x: 100, y: 100, width: 600, height: 500 },
  });
  assert.equal(failedRestore.retained, true);
  assert.equal(failedRestore.visible, false);
  assert.equal(overlayWindow.visible, false);
  assert.equal(controller.targetWindowId, trustedTarget);
  assert.equal(overlayWindow.movedAbove, trustedOrdering);
  assert.equal(overlayWindow.committedScript, trustedScript);
  assert.equal(overlayWindow.committedScriptsAtMove.at(-1), trustedScript);
  assert.equal(controller.window, overlayWindow);

  moveFails = false;
  const restored = await controller.update({
    ...payload,
    ownerLease: first.ownerLease,
    lifecycleEvent: "AXWindowDeminiaturized",
  });
  assert.equal(restored.visible, true);
  assert.equal(overlayWindow.visible, true);
  assert.equal(controller.window, overlayWindow);

  const restoredBounds = overlayWindow.bounds;
  const restoredOrdering = overlayWindow.movedAbove;
  const restoredScript = overlayWindow.committedScript;
  stageMode = "pending";
  const pending = controller.update({
    ...payload,
    agentCursor: { x: 360, y: 300 },
    targetBounds: { x: 50, y: 50, width: 550, height: 450 },
  });
  await waitForOverlayTest(() => lateStageExecutions.length === 1);
  assert.equal(timers.size, 1);
  timers.values().next().value();
  const timedOut = await pending;
  assert.equal(timedOut.superseded, true);
  assert.equal(controller.window, overlayWindow);
  assert.equal(overlayWindow.closed, false);
  assert.deepEqual(overlayWindow.bounds, restoredBounds);
  assert.equal(controller.targetWindowId, trustedTarget);
  assert.equal(overlayWindow.movedAbove, restoredOrdering);
  assert.equal(overlayWindow.committedScript, restoredScript);
  assert.equal(lateStageExecutions.length, 1);
  lateStageExecutions[0]();
  await Promise.resolve();
  assert.equal(
    overlayWindow.committedScript,
    restoredScript,
    "a timed-out stage may arrive late but cannot change the visible renderer state",
  );
  assert.equal(overlayWindow.visible, true);

  stageMode = "success";
  const recovered = await controller.update(payload);
  assert.equal(recovered.visible, true);
  assert.equal(controller.window, overlayWindow);
  assert.equal(windows.length, 1);

  commitMode = "pending";
  const commitPending = controller.update({
    ...payload,
    agentCursor: { x: 260, y: 230 },
  });
  await waitForOverlayTest(() => lateCommitExecutions.length === 1);
  assert.equal(overlayWindow.visible, false);
  assert.equal(timers.size, 1);
  timers.values().next().value();
  const commitTimedOut = await commitPending;
  assert.equal(commitTimedOut.retained, true);
  assert.equal(commitTimedOut.visible, false);
  assert.equal(controller.hostVisible, false);
  lateCommitExecutions.shift()();
  await Promise.resolve();
  assert.equal(overlayWindow.visible, false);

  commitMode = "success";
  const recoveredAfterCommitTimeout = await controller.update(payload);
  assert.equal(recoveredAfterCommitTimeout.visible, true);
  assert.equal(overlayWindow.visible, true);

  commitMode = "pending";
  const supersededCommit = controller.update({
    ...payload,
    agentCursor: { x: 280, y: 250 },
  });
  await waitForOverlayTest(() => lateCommitExecutions.length === 1);
  assert.equal(overlayWindow.visible, false);
  stageMode = "reject";
  const rejectingSuccessor = controller.update({
    ...payload,
    agentCursor: { x: 300, y: 270 },
  });
  const [supersededResult, rejectingResult] = await Promise.all([
    supersededCommit,
    rejectingSuccessor,
  ]);
  assert.equal(supersededResult.retained, true);
  assert.equal(supersededResult.visible, false);
  assert.equal(rejectingResult.retained, true);
  assert.equal(rejectingResult.visible, false);
  assert.equal(controller.hostVisible, false);
  assert.equal(overlayWindow.visible, false);
  lateCommitExecutions.shift()();
  await Promise.resolve();
  assert.equal(overlayWindow.visible, false);

  stageMode = "success";
  commitMode = "success";
  const recoveredAfterSupersede = await controller.update(payload);
  assert.equal(recoveredAfterSupersede.visible, true);
  assert.equal(overlayWindow.visible, true);
  assert.equal(controller.window, overlayWindow);
  assert.equal(controller.ownerLease, first.ownerLease);
});

for (const settlementFailure of ["rejected", "non-array", "timeout"]) {
  test(`computer use overlay retains its host when activation settlement is ${settlementFailure}`, async () => {
    const workspaceSubscriptions = [];
    const timers = new Map();
    let nextTimerId = 1;
    class FakeBrowserWindow {
      constructor() {
        this.closed = false;
        this.webContents = {
          async executeJavaScript() {},
        };
      }
      setIgnoreMouseEvents() {}
      loadURL() {
        return Promise.resolve();
      }
      setBounds() {}
      showInactive() {}
      moveAbove() {}
      isDestroyed() {
        return this.closed;
      }
      close() {
        this.closed = true;
      }
    }
    const controller = createComputerUseOverlayController({
      BrowserWindow: FakeBrowserWindow,
      restoreActivationPolicy: false,
      settleWindowOrdering() {
        if (settlementFailure === "rejected") {
          return Promise.reject(new Error("enumeration failed"));
        }
        if (settlementFailure === "non-array") {
          return Promise.resolve(null);
        }
        return new Promise(() => {});
      },
      setTimeoutFn(callback) {
        const id = nextTimerId++;
        timers.set(id, callback);
        return id;
      },
      clearTimeoutFn(id) {
        timers.delete(id);
      },
      systemPreferences: {
        subscribeWorkspaceNotification(_name, callback) {
          workspaceSubscriptions.push(callback);
          return 17;
        },
        unsubscribeWorkspaceNotification() {},
      },
    });

    await controller.update({
      ownerId: "session-a",
      agentCursor: { x: 240, y: 220 },
      targetBounds: { x: 0, y: 0, width: 500, height: 400 },
      targetWindowId: 123,
      targetVisibility: "background",
    });
    const overlayWindow = controller.window;
    workspaceSubscriptions[0]();
    await Promise.resolve();
    if (settlementFailure === "timeout") {
      assert.equal(timers.size, 1);
      timers.values().next().value();
    }
    await waitForOverlayTest(
      () => controller.workspaceActivationRebindTask === null,
    );

    assert.equal(overlayWindow.closed, false);
    assert.equal(controller.window, overlayWindow);
    assert.equal(controller.targetWindowId, 123);
    assert.equal(timers.size, 0);
  });
}

test("computer use overlay follows target bounds and recreates instead of crossing target window layers", async () => {
  const windows = [];
  class FakeBrowserWindow {
    constructor(options) {
      this.options = options;
      this.closed = false;
      this.webContents = {
        async executeJavaScript() {},
      };
      windows.push(this);
    }
    setIgnoreMouseEvents(ignore, options) {
      this.ignoreMouseEvents = { ignore, options };
    }
    loadURL() {
      return Promise.resolve();
    }
    setBounds(bounds) {
      this.bounds = bounds;
    }
    showInactive() {}
    moveAbove(mediaSourceId) {
      this.movedAbove = mediaSourceId;
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
  });

  await controller.update({
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });
  await controller.update({
    agentCursor: { x: 80, y: 90 },
    targetBounds: { x: 30, y: 40, width: 500, height: 320 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });

  assert.equal(windows.length, 1);
  assert.deepEqual(windows[0].bounds, { x: 30, y: 40, width: 500, height: 320 });
  assert.equal(windows[0].movedAbove, "window:123:0");

  await controller.update({
    agentCursor: { x: 90, y: 100 },
    targetBounds: { x: 60, y: 70, width: 400, height: 240 },
    targetWindowId: 456,
    targetVisibility: "frontmost",
  });

  assert.equal(windows.length, 2);
  assert.equal(windows[0].closed, true);
  assert.equal(windows[1].movedAbove, "window:456:0");
});

test("computer use overlay cleans up when the resolved target window is invalidated", async () => {
  const windows = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = {
        async executeJavaScript() {},
      };
      windows.push(this);
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds() {}
    showInactive() {}
    moveAbove() {
      throw new Error("window disappeared");
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
  });

  await assert.rejects(
    controller.update({
      agentCursor: { x: 40, y: 50 },
      targetBounds: { x: 10, y: 20, width: 300, height: 200 },
      targetWindowId: 123,
      targetVisibility: "frontmost",
    }),
    /window disappeared/,
  );

  assert.equal(windows[0].closed, true);
  assert.equal(controller.window, null);
});

test("computer use overlay keeps the exact-window host until explicit destroy", async () => {
  const windows = [];
  const timers = new Map();
  let nextTimerId = 1;
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = {
        async executeJavaScript() {},
      };
      windows.push(this);
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds(bounds) {
      this.bounds = bounds;
    }
    showInactive() {}
    moveAbove(mediaSourceId) {
      this.movedAbove = mediaSourceId;
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    setTimeoutFn(callback, delay) {
      const id = nextTimerId++;
      timers.set(id, {
        callback() {
          timers.delete(id);
          callback();
        },
        delay,
      });
      return id;
    },
    clearTimeoutFn(id) {
      timers.delete(id);
    },
  });

  await controller.update({
    ownerId: "session-a",
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });

  assert.equal(windows[0].closed, false);
  assert.equal(timers.size, 0);
  await controller.destroy({ ownerId: "session-a" });
  assert.equal(windows[0].closed, true);
  assert.equal(controller.window, null);
});

test("computer use overlay ignores stale-owner destroy after a newer owner takes over", async () => {
  const windows = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = {
        async executeJavaScript() {},
      };
      windows.push(this);
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds(bounds) {
      this.bounds = bounds;
    }
    showInactive() {}
    moveAbove(mediaSourceId) {
      this.movedAbove = mediaSourceId;
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
  });
  const payload = {
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  };

  await controller.update({ ...payload, ownerId: "session-a" });
  await controller.update({
    ...payload,
    ownerId: "session-b",
    agentCursor: { x: 60, y: 70 },
  });
  const currentWindow = controller.window;
  const staleDestroy = await controller.destroy({ ownerId: "session-a" });

  assert.equal(windows.length, 2);
  assert.equal(windows[0].closed, true);
  assert.equal(currentWindow.closed, false);
  assert.equal(staleDestroy.ignored, true);
  assert.equal(staleDestroy.ownerId, "session-b");
  assert.equal(controller.ownerId, "session-b");

  const currentDestroy = await controller.destroy({ ownerId: "session-b" });
  assert.equal(currentDestroy.destroyed, true);
  assert.equal(currentWindow.closed, true);
});

test("destroyed overlay owner cannot publish late updates", async () => {
  const windows = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = { async executeJavaScript() {} };
      windows.push(this);
    }
    setIgnoreMouseEvents() {}
    loadURL() { return Promise.resolve(); }
    setBounds() {}
    showInactive() {}
    moveAbove() {}
    isDestroyed() { return this.closed; }
    close() { this.closed = true; }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
  });
  const payload = {
    ownerId: "session-retired",
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
  };

  const firstUpdate = await controller.update(payload);
  await controller.destroy({
    ownerId: payload.ownerId,
    ownerLease: firstUpdate.ownerLease,
  });
  const staleUpdate = await controller.update({
    ...payload,
    ownerLease: firstUpdate.ownerLease,
  });

  assert.equal(staleUpdate.superseded, true);
  assert.equal(staleUpdate.ignored, true);
  assert.equal(controller.window, null);
  assert.equal(windows.length, 1);

  const recoveredUpdate = await controller.update(payload);
  assert.equal(recoveredUpdate.visible, true);
  assert.ok(recoveredUpdate.ownerLease > firstUpdate.ownerLease);
  assert.equal(windows.length, 2);
});

test("retired owner cannot reclaim overlay after a newer owner takes over", async () => {
  const windows = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = { async executeJavaScript() {} };
      windows.push(this);
    }
    setIgnoreMouseEvents() {}
    loadURL() { return Promise.resolve(); }
    setBounds() {}
    showInactive() {}
    moveAbove() {}
    isDestroyed() { return this.closed; }
    close() { this.closed = true; }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
  });
  const payload = {
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
  };

  const oldUpdate = await controller.update({
    ...payload,
    ownerId: "session-old",
  });
  await controller.update({ ...payload, ownerId: "session-current" });
  const currentWindow = controller.window;
  const staleUpdate = await controller.update({
    ...payload,
    ownerId: "session-old",
    ownerLease: oldUpdate.ownerLease,
  });

  assert.equal(staleUpdate.superseded, true);
  assert.equal(controller.ownerId, "session-current");
  assert.equal(controller.window, currentWindow);
  assert.equal(currentWindow.closed, false);
  assert.equal(windows.length, 2);
});

test("owner leases reject arbitrarily old callbacks with constant state", async () => {
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = { async executeJavaScript() {} };
    }
    setIgnoreMouseEvents() {}
    loadURL() { return Promise.resolve(); }
    setBounds() {}
    showInactive() {}
    moveAbove() {}
    isDestroyed() { return this.closed; }
    close() { this.closed = true; }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
  });
  const payload = {
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
  };
  const first = await controller.update({
    ...payload,
    ownerId: "session-0",
  });

  for (let index = 0; index < 160; index += 1) {
    await controller.update({
      ...payload,
      ownerId: `session-${index + 1}`,
    });
  }
  const staleUpdate = await controller.update({
    ...payload,
    ownerId: "session-0",
    ownerLease: first.ownerLease,
  });

  assert.equal(staleUpdate.superseded, true);
  assert.equal(controller.ownerId, "session-160");
  assert.equal(Object.hasOwn(controller, "retiredOwnerIds"), false);
});

test("present invalid owner leases fail closed for update and destroy", async () => {
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = { async executeJavaScript() {} };
    }
    setIgnoreMouseEvents() {}
    loadURL() { return Promise.resolve(); }
    setBounds() {}
    showInactive() {}
    moveAbove() {}
    isDestroyed() { return this.closed; }
    close() { this.closed = true; }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
  });
  const payload = {
    ownerId: "session-current",
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
  };
  await controller.update(payload);
  const currentWindow = controller.window;

  for (const ownerLease of [null, 0, -1, 1.5, "bad"]) {
    const update = await controller.update({
      ...payload,
      ownerId: "session-attacker",
      ownerLease,
    });
    const destroy = await controller.destroy({
      ownerId: "session-current",
      ownerLease,
    });
    assert.equal(update.superseded, true);
    assert.equal(destroy.ignored, true);
    assert.equal(controller.window, currentWindow);
    assert.equal(currentWindow.closed, false);
  }
});

test("overlay bridge retains lease controller across normal destroy", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "overlay-bridge-lease-"));
  const socketPath = path.join(root, "bridge.sock");
  let factoryCalls = 0;
  let lease = 0;
  const server = createComputerUseOverlayBridgeServer({
    socketPath,
    overlayControllerFactory() {
      factoryCalls += 1;
      return {
        async update() {
          lease += 1;
          return { available: true, visible: true, ownerLease: lease };
        },
        async destroy() {
          return { available: true, visible: false, destroyed: true };
        },
      };
    },
  });
  t.after(async () => {
    await server.close();
    fs.rmSync(root, { force: true, recursive: true });
  });
  await server.start();
  const client = createComputerUseOverlayBridgeClient({
    socketPath,
    timeoutMs: 1_000,
  });

  const first = await client.update({ ownerId: "session-a" });
  await client.destroy({ ownerId: "session-a", ownerLease: first.ownerLease });
  const second = await client.update({ ownerId: "session-b" });

  assert.equal(factoryCalls, 1);
  assert.equal(first.ownerLease, 1);
  assert.equal(second.ownerLease, 2);
});

test("new target owns final host when an older publish resumes later", { timeout: 2_000 }, async (t) => {
  const timers = new Map();
  let nextTimerId = 1;
  let releaseOldPublish;
  let markOldPublishStarted;
  const oldPublish = new Promise((resolve) => {
    releaseOldPublish = resolve;
  });
  const oldPublishStarted = new Promise((resolve) => {
    markOldPublishStarted = resolve;
  });
  t.after(() => releaseOldPublish());
  const windows = [];
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.scripts = [];
      this.webContents = {
        executeJavaScript: (script) => {
          this.scripts.push(script);
          if (/"targetWindowId":123/.test(script)) {
            markOldPublishStarted();
            return oldPublish;
          }
          return Promise.resolve();
        },
      };
      windows.push(this);
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds(bounds) {
      this.bounds = bounds;
    }
    showInactive() {}
    moveAbove(mediaSourceId) {
      this.movedAbove = mediaSourceId;
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    setTimeoutFn(callback) {
      const id = nextTimerId++;
      timers.set(id, callback);
      return id;
    },
    clearTimeoutFn(id) {
      timers.delete(id);
    },
  });
  const oldUpdate = controller.update({
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });
  await oldPublishStarted;
  assert.equal(controller.targetWindowId, null);
  assert.equal(windows[0].movedAbove, undefined);

  const newResult = await controller.update({
    agentCursor: { x: 100, y: 110 },
    targetBounds: { x: 60, y: 70, width: 400, height: 240 },
    targetWindowId: 456,
    targetVisibility: "frontmost",
  });
  releaseOldPublish();
  const oldResult = await oldUpdate;

  assert.equal(newResult.visible, true);
  assert.equal(newResult.targetWindowId, 456);
  assert.equal(oldResult.visible, false);
  assert.equal(oldResult.superseded, true);
  assert.equal(oldResult.ignored, true);
  assert.match(oldResult.reason, /superseded/);
  assert.equal(windows.length, 1);
  assert.equal(windows[0].closed, false);
  assert.equal(controller.window, windows[0]);
  assert.deepEqual(windows[0].bounds, {
    x: 60,
    y: 70,
    width: 400,
    height: 240,
  });
  assert.equal(windows[0].movedAbove, "window:456:0");
  assert.equal(
    windows[0].scripts.filter((script) => /"targetWindowId":456/.test(script))
      .length,
    1,
  );
  assert.equal(timers.size, 0);
});

test("same-target newer publish keeps ownership when the older publish resolves last", { timeout: 2_000 }, async (t) => {
  const timers = new Map();
  let nextTimerId = 1;
  let releaseOldPublish;
  let markOldPublishStarted;
  let blocked = false;
  const oldPublish = new Promise((resolve) => {
    releaseOldPublish = resolve;
  });
  const oldPublishStarted = new Promise((resolve) => {
    markOldPublishStarted = resolve;
  });
  t.after(() => releaseOldPublish());
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.scripts = [];
      this.webContents = {
        executeJavaScript: (script) => {
          this.scripts.push(script);
          if (!blocked && /"targetWindowId":123/.test(script)) {
            blocked = true;
            markOldPublishStarted();
            return oldPublish;
          }
          return Promise.resolve();
        },
      };
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds(bounds) {
      this.bounds = bounds;
    }
    showInactive() {}
    moveAbove(mediaSourceId) {
      this.movedAbove = mediaSourceId;
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    setTimeoutFn(callback) {
      const id = nextTimerId++;
      timers.set(id, callback);
      return id;
    },
    clearTimeoutFn(id) {
      timers.delete(id);
    },
  });
  const oldUpdate = controller.update({
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });
  await oldPublishStarted;
  const overlayWindow = controller.window;

  const newResult = await controller.update({
    agentCursor: { x: 80, y: 90 },
    targetBounds: { x: 20, y: 30, width: 320, height: 220 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });
  const timerIdsAfterNewPublish = [...timers.keys()];
  releaseOldPublish();
  const oldResult = await oldUpdate;

  assert.equal(newResult.visible, true);
  assert.equal(oldResult.superseded, true);
  assert.equal(controller.window, overlayWindow);
  assert.equal(overlayWindow.closed, false);
  assert.deepEqual(overlayWindow.bounds, {
    x: 20,
    y: 30,
    width: 320,
    height: 220,
  });
  assert.deepEqual([...timers.keys()], timerIdsAfterNewPublish);
  assert.equal(timers.size, 0);
});

for (const pendingStage of ["ready", "publish"]) {
  for (const replacementTargetWindowId of [123, 456]) {
    test(`late ${pendingStage} rejection cannot clean up a newer ${replacementTargetWindowId === 123 ? "same-target" : "cross-target"} host`, { timeout: 2_000 }, async (t) => {
      const timers = new Map();
      const windows = [];
      let nextTimerId = 1;
      let resolveOldStage;
      let rejectOldStage;
      let markOldStageStarted;
      const oldStage = new Promise((resolve, reject) => {
        resolveOldStage = resolve;
        rejectOldStage = reject;
      });
      const oldStageStarted = new Promise((resolve) => {
        markOldStageStarted = resolve;
      });
      t.after(() => resolveOldStage());
      class FakeBrowserWindow {
        constructor() {
          this.closed = false;
          this.scripts = [];
          this.webContents = {
            executeJavaScript: (script) => {
              this.scripts.push(script);
              if (
                this === windows[0] &&
                pendingStage === "publish" &&
                /"targetWindowId":123/.test(script)
              ) {
                markOldStageStarted();
                return oldStage;
              }
              return Promise.resolve();
            },
          };
          windows.push(this);
        }
        setIgnoreMouseEvents() {}
        loadURL() {
          if (this === windows[0] && pendingStage === "ready") {
            markOldStageStarted();
            return oldStage;
          }
          return Promise.resolve();
        }
        setBounds(bounds) {
          this.bounds = bounds;
        }
        showInactive() {}
        moveAbove(mediaSourceId) {
          this.movedAbove = mediaSourceId;
        }
        isDestroyed() {
          return this.closed;
        }
        close() {
          this.closed = true;
        }
      }
      const controller = createComputerUseOverlayController({
        BrowserWindow: FakeBrowserWindow,
        restoreActivationPolicy: false,
        logger: { warn() {} },
        setTimeoutFn(callback) {
          const id = nextTimerId++;
          timers.set(id, callback);
          return id;
        },
        clearTimeoutFn(id) {
          timers.delete(id);
        },
      });
      const oldUpdate = controller.update({
        agentCursor: { x: 40, y: 50 },
        targetBounds: { x: 10, y: 20, width: 300, height: 200 },
        targetWindowId: 123,
        targetVisibility: "frontmost",
      });
      await oldStageStarted;
      const oldWindow = controller.window;
      oldWindow.closed = true;

      const newResult = await controller.update({
        agentCursor: { x: 100, y: 110 },
        targetBounds: { x: 60, y: 70, width: 400, height: 240 },
        targetWindowId: replacementTargetWindowId,
        targetVisibility: "frontmost",
      });
      const oldResult = await oldUpdate;
      const newWindow = controller.window;
      const newReadyPromise = controller.readyPromise;
      const timerIdsAfterNewPublish = [...timers.keys()];

      rejectOldStage(new Error(`late ${pendingStage} rejection`));
      await Promise.resolve();
      await Promise.resolve();

      assert.equal(oldResult.superseded, true);
      assert.equal(oldResult.ignored, true);
      assert.equal(newResult.visible, true);
      assert.equal(newResult.targetWindowId, replacementTargetWindowId);
      assert.equal(windows.length, 2);
      assert.equal(oldWindow.closed, true);
      assert.equal(controller.window, newWindow);
      assert.equal(newWindow, windows[1]);
      assert.equal(newWindow.closed, false);
      assert.equal(controller.readyPromise, newReadyPromise);
      assert.equal(controller.targetWindowId, replacementTargetWindowId);
      assert.deepEqual(newWindow.bounds, {
        x: 60,
        y: 70,
        width: 400,
        height: 240,
      });
      assert.equal(
        newWindow.movedAbove,
        `window:${replacementTargetWindowId}:0`,
      );
      assert.deepEqual([...timers.keys()], timerIdsAfterNewPublish);
      assert.equal(timers.size, 0);
    });
  }
}

test("destroy invalidates an in-flight overlay update before it can publish", { timeout: 2_000 }, async (t) => {
  const timers = new Map();
  let releasePublish;
  let markPublishStarted;
  const blockedPublish = new Promise((resolve) => {
    releasePublish = resolve;
  });
  const publishStarted = new Promise((resolve) => {
    markPublishStarted = resolve;
  });
  t.after(() => releasePublish());
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = {
        executeJavaScript(script) {
          if (/"targetWindowId":123/.test(script)) {
            markPublishStarted();
            return blockedPublish;
          }
          return Promise.resolve();
        },
      };
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds() {}
    showInactive() {}
    moveAbove() {}
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    setTimeoutFn(callback) {
      const id = timers.size + 1;
      timers.set(id, callback);
      return id;
    },
    clearTimeoutFn(id) {
      timers.delete(id);
    },
  });
  const update = controller.update({
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });
  await publishStarted;

  await controller.destroy();
  const result = await update;

  assert.equal(result.visible, false);
  assert.equal(result.superseded, true);
  assert.equal(result.ignored, true);
  assert.match(result.reason, /superseded/);
  assert.equal(controller.window, null);
  assert.equal(timers.size, 0);
});

test("destroy settles an overlay update with permanently pending readiness", { timeout: 2_000 }, async (t) => {
  const timers = new Map();
  let releaseReady;
  let markReadyStarted;
  const blockedReady = new Promise((resolve) => {
    releaseReady = resolve;
  });
  const readyStarted = new Promise((resolve) => {
    markReadyStarted = resolve;
  });
  t.after(() => releaseReady());
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = {
        async executeJavaScript() {},
      };
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      markReadyStarted();
      return blockedReady;
    }
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    setTimeoutFn(callback) {
      const id = timers.size + 1;
      timers.set(id, callback);
      return id;
    },
    clearTimeoutFn(id) {
      timers.delete(id);
    },
  });
  const update = controller.update({
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });
  await readyStarted;

  await controller.destroy();
  const result = await update;

  assert.equal(result.visible, false);
  assert.equal(result.superseded, true);
  assert.equal(result.ignored, true);
  assert.equal(controller.window, null);
  assert.equal(timers.size, 0);
});

for (const pendingStage of ["ready", "publish"]) {
  for (const termination of ["destroy", "watchdog"]) {
    for (const lateOutcome of ["resolve", "reject"]) {
      test(`${termination} settles permanently pending ${pendingStage} and ignores late ${lateOutcome}`, { timeout: 2_000 }, async (t) => {
        const timers = new Map();
        let nextTimerId = 1;
        let releasePending;
        let rejectPending;
        let markPendingStarted;
        const pending = new Promise((resolve, reject) => {
          releasePending = resolve;
          rejectPending = reject;
        });
        const pendingStarted = new Promise((resolve) => {
          markPendingStarted = resolve;
        });
        t.after(() => releasePending());
        class FakeBrowserWindow {
          constructor() {
            this.closed = false;
            this.webContents = {
              executeJavaScript(script) {
                if (
                  pendingStage === "publish" &&
                  /"targetWindowId":123/.test(script)
                ) {
                  markPendingStarted();
                  return pending;
                }
                return Promise.resolve();
              },
            };
          }
          setIgnoreMouseEvents() {}
          loadURL() {
            if (pendingStage === "ready") {
              markPendingStarted();
              return pending;
            }
            return Promise.resolve();
          }
          setBounds() {}
          showInactive() {}
          moveAbove() {}
          isDestroyed() {
            return this.closed;
          }
          close() {
            this.closed = true;
          }
        }
        const controller = createComputerUseOverlayController({
          BrowserWindow: FakeBrowserWindow,
          restoreActivationPolicy: false,
          setTimeoutFn(callback) {
            const id = nextTimerId++;
            timers.set(id, () => {
              timers.delete(id);
              callback();
            });
            return id;
          },
          clearTimeoutFn(id) {
            timers.delete(id);
          },
        });
        const update = controller.update({
          agentCursor: { x: 40, y: 50 },
          targetBounds: { x: 10, y: 20, width: 300, height: 200 },
          targetWindowId: 123,
          targetVisibility: "frontmost",
        });
        await pendingStarted;
        const ownedWindow = controller.window;

        if (termination === "destroy") {
          await controller.destroy();
        } else {
          assert.equal(timers.size, 1);
          const [watchdog] = timers.values();
          watchdog();
        }
        const result = await update;

        assert.equal(result.superseded, true);
        assert.equal(result.ignored, true);
        assert.equal(ownedWindow.closed, true);
        assert.equal(controller.window, null);
        assert.equal(controller.readyPromise, null);
        assert.equal(controller.targetWindowId, null);
        assert.equal(timers.size, 0);

        if (lateOutcome === "reject") {
          rejectPending(new Error(`late ${pendingStage} rejection`));
        } else {
          releasePending();
        }
        await Promise.resolve();
        await Promise.resolve();

        assert.equal(controller.window, null);
        assert.equal(controller.readyPromise, null);
        assert.equal(controller.targetWindowId, null);
        assert.equal(timers.size, 0);
      });
    }
  }
}

for (const destroyedStage of ["ready", "publish"]) {
  test(`current overlay reports a host destroyed after ${destroyedStage} resolves`, { timeout: 2_000 }, async (t) => {
    const timers = new Map();
    const activationCalls = [];
    let nextTimerId = 1;
    let resolveStage;
    let markStageStarted;
    const stageGate = new Promise((resolve) => {
      resolveStage = resolve;
    });
    const stageStarted = new Promise((resolve) => {
      markStageStarted = resolve;
    });
    t.after(() => resolveStage());
    class FakeBrowserWindow {
      constructor() {
        this.closed = false;
        this.webContents = {
          executeJavaScript: (script) => {
            if (
              destroyedStage === "publish" &&
              /"targetWindowId":123/.test(script)
            ) {
              markStageStarted();
              return stageGate;
            }
            return Promise.resolve();
          },
        };
      }
      setIgnoreMouseEvents() {}
      loadURL() {
        if (destroyedStage === "ready") {
          markStageStarted();
          return stageGate;
        }
        return Promise.resolve();
      }
      setBounds() {}
      showInactive() {}
      moveAbove() {}
      isDestroyed() {
        return this.closed;
      }
      close() {
        this.closed = true;
      }
    }
    const controller = createComputerUseOverlayController({
      BrowserWindow: FakeBrowserWindow,
      hostApp: {
        setActivationPolicy(policy) {
          activationCalls.push(["setActivationPolicy", policy]);
        },
        dock: {
          show() {
            activationCalls.push(["dock.show"]);
          },
        },
      },
      setTimeoutFn(callback) {
        const id = nextTimerId++;
        timers.set(id, callback);
        return id;
      },
      clearTimeoutFn(id) {
        timers.delete(id);
      },
    });
    const update = controller.update({
      agentCursor: { x: 40, y: 50 },
      targetBounds: { x: 10, y: 20, width: 300, height: 200 },
      targetWindowId: 123,
      targetVisibility: "frontmost",
    });
    await stageStarted;
    const ownedWindow = controller.window;
    const activationCallCountBeforeFailure = activationCalls.length;

    ownedWindow.closed = true;
    resolveStage();

    const expectedFailure = {
      ready: /destroyed while becoming ready/,
      publish: /destroyed while publishing proof/,
    }[destroyedStage];
    await assert.rejects(update, expectedFailure);

    assert.equal(ownedWindow.closed, true);
    assert.equal(controller.window, null);
    assert.equal(controller.readyPromise, null);
    assert.equal(controller.targetWindowId, null);
    assert.equal(timers.size, 0);
    assert.equal(
      activationCalls.length,
      activationCallCountBeforeFailure + 2,
    );
    assert.deepEqual(
      activationCalls.slice(activationCallCountBeforeFailure),
      [
        ["setActivationPolicy", "regular"],
        ["dock.show"],
      ],
    );
  });
}

for (const initializationStage of [
  "constructor",
  "setIgnoreMouseEvents",
  "loadURL",
]) {
  test(`overlay cleans up when ${initializationStage} throws synchronously`, async () => {
    const windows = [];
    const timers = new Map();
    const activationCalls = [];
    class FakeBrowserWindow {
      constructor() {
        if (initializationStage === "constructor") {
          throw new Error("constructor failed");
        }
        this.closed = false;
        this.webContents = {
          async executeJavaScript() {},
        };
        windows.push(this);
      }
      setIgnoreMouseEvents() {
        if (initializationStage === "setIgnoreMouseEvents") {
          throw new Error("setIgnoreMouseEvents failed");
        }
      }
      loadURL() {
        if (initializationStage === "loadURL") {
          throw new Error("loadURL failed");
        }
        return Promise.resolve();
      }
      isDestroyed() {
        return this.closed;
      }
      close() {
        this.closed = true;
      }
    }
    const controller = createComputerUseOverlayController({
      BrowserWindow: FakeBrowserWindow,
      hostApp: {
        setActivationPolicy(policy) {
          activationCalls.push(["setActivationPolicy", policy]);
        },
        dock: {
          show() {
            activationCalls.push(["dock.show"]);
          },
        },
      },
      setTimeoutFn(callback) {
        const id = timers.size + 1;
        timers.set(id, callback);
        return id;
      },
      clearTimeoutFn(id) {
        timers.delete(id);
      },
    });
    if (initializationStage === "constructor") {
      controller.window = {
        isDestroyed() {
          return true;
        },
      };
      controller.readyPromise = Promise.resolve();
      controller.targetWindowId = 123;
    }

    await assert.rejects(
      controller.update({
        agentCursor: { x: 40, y: 50 },
        targetBounds: { x: 10, y: 20, width: 300, height: 200 },
        targetWindowId: 123,
        targetVisibility: "frontmost",
      }),
      new RegExp(`${initializationStage} failed`),
    );

    assert.equal(windows.length, initializationStage === "constructor" ? 0 : 1);
    if (windows[0]) {
      assert.equal(windows[0].closed, true);
    }
    assert.equal(controller.window, null);
    assert.equal(controller.readyPromise, null);
    assert.equal(controller.targetWindowId, null);
    assert.equal(timers.size, 0);
    const activationRestore = [
      ["setActivationPolicy", "regular"],
      ["dock.show"],
    ];
    assert.deepEqual(
      activationCalls,
      initializationStage === "loadURL"
        ? [...activationRestore, ...activationRestore]
        : activationRestore,
    );
  });
}

for (const rejectionStage of [
  "ready",
  "setBounds",
  "showInactive",
  "show",
  "moveAbove",
  "publish",
  "publishDestroyed",
]) {
  test(`current overlay ${rejectionStage} rejection destroys its owned host`, async () => {
    const windows = [];
    const timers = new Map();
    let nextTimerId = 1;
    class FakeBrowserWindow {
      constructor() {
        this.closed = false;
        const overlayWindow = this;
        if (rejectionStage === "show") {
          this.showInactive = undefined;
        }
        this.webContents = {
          executeJavaScript(script) {
            if (
              rejectionStage === "publish" &&
              /"targetWindowId":123/.test(script)
            ) {
              return Promise.reject(new Error("publish rejected"));
            }
            if (
              rejectionStage === "publishDestroyed" &&
              /"targetWindowId":123/.test(script)
            ) {
              overlayWindow.closed = true;
              return Promise.reject(
                new Error("publishDestroyed rejected"),
              );
            }
            return Promise.resolve();
          },
        };
        windows.push(this);
      }
      setIgnoreMouseEvents() {}
      loadURL() {
        return rejectionStage === "ready"
          ? Promise.reject(new Error("ready rejected"))
          : Promise.resolve();
      }
      setBounds() {
        if (rejectionStage === "setBounds") {
          throw new Error("setBounds rejected");
        }
      }
      showInactive() {
        if (rejectionStage === "showInactive") {
          throw new Error("showInactive rejected");
        }
      }
      show() {
        if (rejectionStage === "show") {
          throw new Error("show rejected");
        }
      }
      moveAbove() {
        if (rejectionStage === "moveAbove") {
          throw new Error("moveAbove rejected");
        }
      }
      isDestroyed() {
        return this.closed;
      }
      close() {
        this.closed = true;
      }
    }
    const controller = createComputerUseOverlayController({
      BrowserWindow: FakeBrowserWindow,
      restoreActivationPolicy: false,
      logger: { warn() {} },
      setTimeoutFn(callback) {
        const id = nextTimerId++;
        timers.set(id, callback);
        return id;
      },
      clearTimeoutFn(id) {
        timers.delete(id);
      },
    });

    await assert.rejects(
      controller.update({
        agentCursor: { x: 40, y: 50 },
        targetBounds: { x: 10, y: 20, width: 300, height: 200 },
        targetWindowId: 123,
        targetVisibility: "frontmost",
      }),
      new RegExp(`${rejectionStage} rejected`),
    );

    assert.equal(windows[0].closed, true);
    assert.equal(controller.window, null);
    assert.equal(timers.size, 0);
  });
}

for (const newerTargetWindowId of [123, 456]) {
  test(`stale synchronous error does not destroy newer ${newerTargetWindowId === 123 ? "same-target" : "cross-target"} host`, async () => {
    const windows = [];
    const timers = new Map();
    let nextTimerId = 1;
    let controller;
    let newerUpdate;
    let armReentrantError = false;
    class FakeBrowserWindow {
      constructor() {
        this.closed = false;
        this.webContents = {
          async executeJavaScript() {},
        };
        windows.push(this);
      }
      setIgnoreMouseEvents() {}
      loadURL() {
        return Promise.resolve();
      }
      setBounds(bounds) {
        if (armReentrantError) {
          armReentrantError = false;
          newerUpdate = controller.update({
            agentCursor: { x: 100, y: 110 },
            targetBounds: { x: 60, y: 70, width: 400, height: 240 },
            targetWindowId: newerTargetWindowId,
            targetVisibility: "frontmost",
          });
          throw new Error("stale setBounds rejected");
        }
        this.bounds = bounds;
      }
      showInactive() {}
      moveAbove(mediaSourceId) {
        this.movedAbove = mediaSourceId;
      }
      isDestroyed() {
        return this.closed;
      }
      close() {
        this.closed = true;
      }
    }
    controller = createComputerUseOverlayController({
      BrowserWindow: FakeBrowserWindow,
      restoreActivationPolicy: false,
      setTimeoutFn(callback) {
        const id = nextTimerId++;
        timers.set(id, callback);
        return id;
      },
      clearTimeoutFn(id) {
        timers.delete(id);
      },
    });
    await controller.update({
      agentCursor: { x: 40, y: 50 },
      targetBounds: { x: 10, y: 20, width: 300, height: 200 },
      targetWindowId: 123,
      targetVisibility: "frontmost",
    });
    armReentrantError = true;

    const staleResult = await controller.update({
      agentCursor: { x: 50, y: 60 },
      targetBounds: { x: 10, y: 20, width: 300, height: 200 },
      targetWindowId: 123,
      targetVisibility: "frontmost",
    });
    const newerResult = await newerUpdate;

    assert.equal(staleResult.superseded, true);
    assert.equal(staleResult.ignored, true);
    assert.equal(newerResult.visible, true);
    assert.equal(controller.window.closed, false);
    assert.equal(controller.targetWindowId, newerTargetWindowId);
    assert.equal(timers.size, 0);
    if (newerTargetWindowId === 456) {
      assert.equal(windows.length, 2);
      assert.equal(windows[0].closed, true);
      assert.equal(controller.window, windows[1]);
    } else {
      assert.equal(windows.length, 1);
    }
  });
}

test("in-flight overlay watchdog bounds a permanently blocked publish", { timeout: 2_000 }, async (t) => {
  const timers = new Map();
  let nextTimerId = 1;
  let releasePublish;
  let markPublishStarted;
  const blockedPublish = new Promise((resolve) => {
    releasePublish = resolve;
  });
  const publishStarted = new Promise((resolve) => {
    markPublishStarted = resolve;
  });
  t.after(() => releasePublish());
  class FakeBrowserWindow {
    constructor() {
      this.closed = false;
      this.webContents = {
        executeJavaScript(script) {
          if (/"targetWindowId":123/.test(script)) {
            markPublishStarted();
            return blockedPublish;
          }
          return Promise.resolve();
        },
      };
    }
    setIgnoreMouseEvents() {}
    loadURL() {
      return Promise.resolve();
    }
    setBounds() {}
    showInactive() {}
    moveAbove() {}
    isDestroyed() {
      return this.closed;
    }
    close() {
      this.closed = true;
    }
  }
  const controller = createComputerUseOverlayController({
    BrowserWindow: FakeBrowserWindow,
    restoreActivationPolicy: false,
    setTimeoutFn(callback, delay) {
      const id = nextTimerId++;
      timers.set(id, {
        callback() {
          timers.delete(id);
          callback();
        },
        delay,
      });
      return id;
    },
    clearTimeoutFn(id) {
      timers.delete(id);
    },
  });
  const update = controller.update({
    agentCursor: { x: 40, y: 50 },
    targetBounds: { x: 10, y: 20, width: 300, height: 200 },
    targetWindowId: 123,
    targetVisibility: "frontmost",
  });
  await publishStarted;
  assert.equal(timers.size, 1);
  const [{ callback, delay }] = timers.values();
  assert.equal(delay, 900);

  callback();
  await Promise.resolve();
  const result = await update;

  assert.equal(result.superseded, true);
  assert.equal(result.ignored, true);
  assert.equal(controller.window, null);
  assert.equal(timers.size, 0);
});

test("computer use overlay destroy restores regular app activation without a window", async () => {
  const activationCalls = [];
  const controller = createComputerUseOverlayController({
    hostApp: {
      setActivationPolicy(policy) {
        activationCalls.push(["setActivationPolicy", policy]);
      },
      dock: {
        show() {
          activationCalls.push(["dock.show"]);
        },
      },
    },
  });

  await controller.destroy();

  assert.deepEqual(activationCalls, [
    ["setActivationPolicy", "regular"],
    ["dock.show"],
  ]);
});

test("regular activation restore is a no-op without Electron app APIs", async () => {
  assert.doesNotThrow(() => restoreRegularActivationPolicy(null));
  assert.doesNotThrow(() => restoreRegularActivationPolicy({}));
  assert.doesNotThrow(() =>
    restoreRegularActivationPolicy({
      setActivationPolicy() {
        throw new Error("activation policy unavailable");
      },
      dock: {
        show() {
          throw new Error("dock unavailable");
        },
      },
    }),
  );
  assert.doesNotThrow(() =>
    restoreRegularActivationPolicy({
      dock: {
        show() {
          return Promise.reject(new Error("dock show rejected"));
        },
      },
    }),
  );
  await Promise.resolve();
});

test("computer use overlay html contains cursor and trail surfaces", () => {
  assert.match(OVERLAY_HTML, /__setComputerUseCursor/);
  assert.match(OVERLAY_HTML, /__stageComputerUseCursor/);
  assert.match(OVERLAY_HTML, /__commitComputerUseCursor/);
  assert.match(OVERLAY_HTML, /generation < latestGeneration/);
  assert.match(OVERLAY_HTML, /<polyline id="path"/);
  assert.match(OVERLAY_HTML, /id="agent-trail-gradient"/);
  assert.match(OVERLAY_HTML, /id="trail-tip"/);
  assert.match(OVERLAY_HTML, /class="cursor-gem"/);
  assert.match(OVERLAY_HTML, /class="cursor-halo"/);
  assert.match(OVERLAY_HTML, /class="cursor-dot"/);
  assert.match(OVERLAY_HTML, /id="action-label"/);
  assert.match(OVERLAY_HTML, /data-state/);
  assert.match(OVERLAY_HTML, /failure/);
  assert.match(OVERLAY_HTML, /success/);
  assert.match(OVERLAY_HTML, /transition-property: left, top/);
  assert.doesNotMatch(OVERLAY_HTML, /border-left: 14px solid/);
});

test("overlay renderer ignores older cursor generations", () => {
  const elements = new Map();
  const element = (id) => {
    if (!elements.has(id)) {
      elements.set(id, {
        style: {},
        dataset: {},
        attributes: {},
        textContent: "",
        setAttribute(name, value) {
          this.attributes[name] = value;
        },
      });
    }
    return elements.get(id);
  };
  const script = OVERLAY_HTML.match(/<script>([\s\S]*?)<\/script>/)?.[1];
  assert.ok(script);
  const context = {
    window: {},
    document: {
      getElementById: element,
    },
    setTimeout() {
      return 1;
    },
    clearTimeout() {},
  };
  vm.runInNewContext(script, context);
  const newerPayload = {
    agentCursor: { x: 80, y: 90 },
    bounds: { x: 10, y: 20 },
    durationMs: 0,
    pathSamples: [],
    status: "success",
  };
  const olderPayload = {
    ...newerPayload,
    agentCursor: { x: 30, y: 40 },
  };

  assert.equal(context.window.__setComputerUseCursor(newerPayload, 2), true);
  assert.equal(context.window.__setComputerUseCursor(olderPayload, 1), false);
  assert.equal(element("cursor").style.left, "70px");
  assert.equal(element("cursor").style.top, "70px");
  assert.equal(
    context.window.__stageComputerUseCursor(
      { ...newerPayload, agentCursor: { x: 100, y: 110 } },
      3,
    ),
    true,
  );
  assert.equal(
    element("cursor").style.left,
    "70px",
    "staging a cursor does not mutate the visible renderer state",
  );
  assert.equal(context.window.__stageComputerUseCursor(olderPayload, 1), false);
  assert.equal(context.window.__commitComputerUseCursor(3), true);
  assert.equal(element("cursor").style.left, "90px");
  assert.equal(context.window.__commitComputerUseCursor(2), false);
  assert.equal(context.window.__setComputerUseCursor(null, 1), false);
  assert.equal(element("cursor").style.display, "block");
});
