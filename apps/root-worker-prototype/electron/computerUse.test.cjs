const assert = require("node:assert/strict");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  buildAgentCursorPath,
  classifyComputerUseAction,
  createComputerUseManager,
  createMacNativeComputerUseClientWithAdapters,
  normalizeAction,
  resolveMacNativeComputerUseBackend,
  resolveMacNativeComputerUseExecutablePath,
  resolveMacNativeComputerUseScriptPath,
  runNativeComputerUseExecutable,
  runNativeComputerUseAppHost,
  runNativeComputerUseService,
} = require("./computerUse.cjs");

function fakeNativeClient(options = {}) {
  const actions = [];
  const observePayloads = [];
  let observeCount = 0;
  const observations = options.observations ?? null;
  let latestTargetVisibility = options.targetVisibility ?? null;
  return {
    actions,
    observePayloads,
    async observe(payload = {}) {
      observePayloads.push(payload);
      observeCount += 1;
      if (options.failObserveAt === observeCount) {
        throw new Error(`Native observe ${observeCount} failed`);
      }
      const observation =
        observations?.[Math.min(observeCount - 1, observations.length - 1)];
      const activeApp = observation?.activeApp ?? {
        name: options.activeAppName ?? "Firefox",
        bundleIdentifier: options.bundleIdentifier ?? "org.mozilla.firefox",
        processIdentifier: 42,
        window: {
          windowId: 123,
          title: `Window ${observeCount}`,
          position: { x: 0, y: 0 },
          size: { width: 800, height: 600 },
        },
      };
      const recipientWindow = activeApp?.window ?? null;
      const accessibilityTrusted =
        observation && Object.hasOwn(observation, "accessibilityTrusted")
          ? observation.accessibilityTrusted
          : Object.hasOwn(options, "accessibilityTrusted")
            ? options.accessibilityTrusted
            : true;
      const targetVisibility =
        observation?.targetVisibility ?? options.targetVisibility;
      if (
        targetVisibility === "frontmost" ||
        targetVisibility === "background"
      ) {
        latestTargetVisibility = targetVisibility;
      }
      return {
        cursor: observation?.cursor ?? {
          x: 100 + observeCount,
          y: 200 + observeCount,
        },
        activeApp,
        frontmostApp: observation?.frontmostApp ?? activeApp,
        frontmostEvidence: observation?.frontmostEvidence,
        recipientProof: observation?.recipientProof ?? {
          kind: "keyboard-recipient",
          verified: true,
          source: "system-focused-application",
          application: {
            name: activeApp?.name,
            identifier: activeApp?.bundleIdentifier,
          },
          window: recipientWindow
            ? {
                id: recipientWindow.windowId,
                bounds: recipientWindow.position &&
                  recipientWindow.size
                  ? {
                      x: recipientWindow.position.x,
                      y: recipientWindow.position.y,
                      width: recipientWindow.size.width,
                      height: recipientWindow.size.height,
                    }
                  : undefined,
                category: "standard",
              }
            : null,
          verifiedBy: [
            "system-focused-application",
            "system-focused-window",
            "workspace-frontmost-application",
          ],
          limitations: [],
        },
        interference: observation?.interference,
        targetApp: observation?.targetApp,
        targetVisibility,
        accessibilityTrusted,
        perception: observation?.perception,
        screenshot: {
          path: `/tmp/screen-${observeCount}.png`,
          mimeType: "image/png",
          byteSize: 10,
          dataUrl: "data:image/png;base64,AA==",
        },
      };
    },
    async act(action) {
      actions.push(action);
      if (typeof options.act === "function") {
        return options.act(action);
      }
      if (options.failActionType === action.type) {
        throw new Error(`Native ${action.type} failed`);
      }
      if (
        [
          "doubleClick",
          "rightClick",
          "drag",
          "scroll",
        ].includes(action.type)
      ) {
        return {
          ok: false,
          method: "pointer-routing",
          dispatchMode: "unsupported",
          dispatched: false,
          limitation: {
            code: "background-exact-window-routing-unsupported",
            message: "No verified exact-window raw pointer route.",
          },
        };
      }
      if (action.type === "paste") {
        return {
          ok: false,
          method: "pasteboard-keyboard-fallback",
          dispatchMode: "unsupported",
          dispatched: false,
          limitation: {
            code: "paste-consumption-unverifiable",
            message: "Paste consumption cannot be acknowledged.",
          },
        };
      }
      if (["type", "typeText", "key", "pressKey", "hotkey"].includes(action.type)) {
        if ((options.targetVisibility ?? "frontmost") === "frontmost") {
          return {
            ok: true,
            method: "keyboard-pid-fallback",
            dispatchMode: "verified-foreground-fallback",
            dispatchState: "complete",
            dispatched: true,
            recipientInitial: { verified: true },
            recipientBefore: { verified: true },
            recipientAfter: { verified: true },
          };
        }
        return {
          ok: false,
          method: "keyboard-pid-fallback",
          dispatchMode: "unsupported",
          dispatched: false,
          limitation: {
            code: "verified-foreground-recipient-required",
            message: "Exact foreground recipient proof unavailable.",
          },
        };
      }
      if (action.type === "click") {
        if (options.clickResult !== undefined) {
          return options.clickResult;
        }
        return {
          ok: true,
          method: "accessibility-press",
          dispatchMode: "target-bound-background",
          targetVisibility:
            options.nativeActionTargetVisibility ??
            latestTargetVisibility ??
            "background",
          point: { x: action.x, y: action.y },
          matchStatus: "unique",
          matchedElement: {
            role: "AXButton",
            title: "Coordinate target",
            pressable: true,
            bounds: { x: action.x - 20, y: action.y - 10, width: 40, height: 20 },
            center: { x: action.x, y: action.y },
          },
          dispatched: true,
        };
      }
      if (action.type === "setText") {
        return {
          ok: true,
          method: "accessibility-set-value",
          targetVisibility:
            options.nativeActionTargetVisibility ??
            latestTargetVisibility ??
            "background",
          query: action.query,
          matchStatus: "unique",
          matchedElement: {
            role: "AXTextField",
            title: action.query,
            writable: true,
            bounds: { x: 30, y: 40, width: 200, height: 30 },
            center: { x: 130, y: 55 },
          },
          characterCount: action.text.length,
        };
      }
      if (action.type === "pressText") {
        return {
          ok: true,
          method: "accessibility-press",
          targetVisibility:
            options.nativeActionTargetVisibility ??
            latestTargetVisibility ??
            "background",
          query: action.text,
          matchStatus: "unique",
          matchedElement: {
            role: "AXButton",
            title: action.text,
            pressable: true,
            bounds: { x: 30, y: 40, width: 80, height: 30 },
            center: { x: 70, y: 55 },
          },
        };
      }
      if (action.type === "confirmText") {
        if (options.confirmUnsupported) {
          return {
            ok: false,
            targetVisibility:
              options.nativeActionTargetVisibility ??
              latestTargetVisibility ??
              "background",
            matchStatus: "unique",
            matchedElement: {
              role: "AXTextField",
              title: action.query,
              writable: true,
              bounds: { x: 30, y: 40, width: 200, height: 30 },
              center: { x: 130, y: 55 },
            },
            dispatched: false,
            limitation: {
              code: "target-bound-action-unsupported",
              message: "The matched text control does not expose AXConfirm.",
            },
          };
        }
        return {
          ok: true,
          method: "accessibility-confirm",
          targetVisibility:
            options.nativeActionTargetVisibility ??
            latestTargetVisibility ??
            "background",
          query: action.query,
          matchStatus: "unique",
          matchedElement: {
            role: "AXTextField",
            title: action.query,
            writable: true,
            bounds: { x: 30, y: 40, width: 200, height: 30 },
            center: { x: 130, y: 55 },
          },
          dispatched: true,
        };
      }
      return { ok: true };
    },
    async cleanup() {
      actions.push({ type: "cleanup" });
    },
  };
}

async function startFakeNativeService(socketPath, handler) {
  await fs.promises.mkdir(path.dirname(socketPath), { recursive: true });
  await fs.promises.rm(socketPath, { force: true });
  const server = net.createServer((socket) => {
    let buffer = "";
    socket.setEncoding("utf8");
    socket.on("data", async (chunk) => {
      buffer += chunk;
      const newline = buffer.indexOf("\n");
      if (newline === -1) {
        return;
      }
      const request = JSON.parse(buffer.slice(0, newline));
      try {
        const response = await handler(request);
        socket.end(`${JSON.stringify({ id: request.id, ...response })}\n`);
      } catch (error) {
        socket.end(
          `${JSON.stringify({
            id: request.id,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          })}\n`,
        );
      }
    });
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(socketPath, () => {
      server.off("error", reject);
      resolve();
    });
  });
  return server;
}

async function closeServer(server) {
  await new Promise((resolve, reject) => {
    server.close((error) => (error ? reject(error) : resolve()));
  });
}

function fakeServiceIdentity(
  root,
  executablePath,
  payloadElectronPath = process.execPath,
) {
  return {
    bundlePath: path.join(root, "Root Worker Computer Use.app"),
    executablePath,
    payloadElectronPath,
    protocolVersion: 1,
  };
}

function fakeOverlayController() {
  const updates = [];
  const destroys = [];
  return {
    updates,
    destroys,
    destroyed: 0,
    async update(payload) {
      updates.push(payload);
    },
    async destroy(payload) {
      destroys.push(payload);
      this.destroyed += 1;
    },
  };
}

function assertHiddenOverlayClaim(overlayController, ownerId) {
  const hiddenUpdates = overlayController.updates.filter(
    (update) => update.targetVisibility === "hidden",
  );
  assert.ok(hiddenUpdates.length >= 1);
  assert.equal(hiddenUpdates.at(-1).ownerId, ownerId);
}

test("start session immediately publishes a window-scoped cursor without action semantics", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        cursor: { x: 900, y: 900 },
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            title: "Firefox background",
            position: { x: 40, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        targetVisibility: "background",
        accessibilityTrusted: true,
        screenshot: {
          available: false,
          permission: "denied",
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });

  const state = await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  assert.deepEqual(state.agentCursor, { x: 290, y: 250 });
  assert.equal(state.cursorEstablished, true);
  assert.equal(state.cursorEstablishedByAction, false);
  assert.equal(state.cursorSource, "session-start");
  assert.equal(state.cursorTargetWindowId, 123);
  assert.deepEqual(state.cursorWindowOffset, { x: 250, y: 200 });
  assert.equal(state.overlay.visible, true);
  assert.equal(state.overlay.publication, "window-bound");
  assert.equal(overlayController.updates.length, 1);
  assert.equal(overlayController.updates[0].targetWindowId, 123);
  assert.equal(overlayController.updates[0].targetVisibility, "background");
  assert.deepEqual(overlayController.updates[0].pathSamples, []);

  const observed = await manager.observe("manual");
  assert.deepEqual(observed.agentCursor, { x: 290, y: 250 });
  assert.equal(overlayController.updates.length, 1);

  const stopped = await manager.stopSession();
  assert.equal(stopped.cursorEstablished, false);
  assert.equal(stopped.agentCursor, null);
  assert.equal(overlayController.destroyed, 1);
});

test("start session reuses an in-window cursor and follows session-start window geometry", async () => {
  const window = (position) => ({
    windowId: 123,
    position,
    size: { width: 500, height: 400 },
  });
  const nativeClient = fakeNativeClient({
    observations: [
      {
        cursor: { x: 90, y: 100 },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: window({ x: 40, y: 50 }),
        },
        targetVisibility: "background",
      },
      {
        cursor: { x: 900, y: 900 },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: window({ x: 140, y: 150 }),
        },
        targetVisibility: "background",
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });

  const started = await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });
  assert.deepEqual(started.agentCursor, { x: 90, y: 100 });
  assert.deepEqual(started.cursorWindowOffset, { x: 50, y: 50 });

  const moved = await manager.observe("manual");
  assert.deepEqual(moved.agentCursor, { x: 190, y: 200 });
  assert.equal(moved.cursorSource, "session-start");
  assert.deepEqual(overlayController.updates.at(-1).pathSamples, []);
});

test("failed or minimized first observation initializes when an exact window becomes available", async () => {
  const nativeClient = fakeNativeClient({
    failObserveAt: 1,
    observations: [
      {},
      {
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            minimized: true,
            position: { x: 40, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        targetVisibility: "background",
      },
      {
        cursor: { x: 90, y: 100 },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            minimized: false,
            position: { x: 40, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        targetVisibility: "background",
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });

  const failed = await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });
  assert.equal(failed.cursorEstablished, false);

  const minimized = await manager.observe("manual");
  assert.equal(minimized.cursorEstablished, false);
  assert.equal(minimized.overlay.visible, false);

  const restored = await manager.observe("manual");
  assert.equal(restored.cursorEstablished, true);
  assert.deepEqual(restored.agentCursor, { x: 90, y: 100 });
  assert.equal(restored.overlay.visible, true);
});

test("active start with a new exact window retires the old owner and rebuilds its anchor", async () => {
  const observation = (windowId, x) => ({
    cursor: { x: x + 20, y: 80 },
    targetApp: {
      name: "Firefox",
      bundleIdentifier: "org.mozilla.firefox",
      processIdentifier: 42,
      window: {
        windowId,
        position: { x, y: 50 },
        size: { width: 500, height: 400 },
      },
    },
    targetVisibility: "background",
  });
  const nativeClient = fakeNativeClient({
    observations: [observation(123, 40), observation(456, 700)],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });

  const first = await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });
  const firstOwner = first.id;
  const rebound = await manager.startSession({
    windowId: 456,
  });

  assert.notEqual(rebound.id, firstOwner);
  assert.equal(rebound.target.app, "org.mozilla.firefox");
  assert.equal(rebound.target.windowId, 456);
  assert.equal(rebound.cursorTargetWindowId, 456);
  assert.deepEqual(rebound.agentCursor, { x: 720, y: 80 });
  assert.deepEqual(rebound.cursorWindowOffset, { x: 20, y: 30 });
  assert.equal(rebound.cursorSource, "session-start");
  assert.deepEqual(overlayController.destroys, [{ ownerId: firstOwner }]);
  assert.equal(overlayController.updates.at(-1).ownerId, rebound.id);
});

test("app-only rebind clears the old app window id and resolves the new exact window", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            position: { x: 40, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        targetVisibility: "background",
      },
      {
        targetApp: {
          name: "Safari",
          bundleIdentifier: "com.apple.Safari",
          processIdentifier: 44,
          window: {
            windowId: 789,
            position: { x: 700, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        targetVisibility: "background",
      },
    ],
  });
  const manager = createComputerUseManager({
    nativeClient,
    overlayController: fakeOverlayController(),
  });
  await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  const rebound = await manager.startSession({ app: "com.apple.Safari" });

  assert.equal(nativeClient.observePayloads.at(-1).targetApp, "com.apple.Safari");
  assert.equal(nativeClient.observePayloads.at(-1).targetWindowId, null);
  assert.equal(rebound.target.app, "com.apple.Safari");
  assert.equal(rebound.target.windowId, 789);
  assert.equal(rebound.cursorTargetWindowId, 789);
});

test("replacement drains an in-flight old-owner publication before installing the new owner", async () => {
  let releaseOldUpdate;
  let markOldUpdateStarted;
  const oldUpdate = new Promise((resolve) => {
    releaseOldUpdate = resolve;
  });
  const oldUpdateStarted = new Promise((resolve) => {
    markOldUpdateStarted = resolve;
  });
  const observations = [
    {
      targetApp: {
        name: "Firefox",
        bundleIdentifier: "org.mozilla.firefox",
        processIdentifier: 42,
        window: {
          windowId: 123,
          position: { x: 40, y: 50 },
          size: { width: 500, height: 400 },
        },
      },
      targetVisibility: "background",
    },
    {
      targetApp: {
        name: "Firefox",
        bundleIdentifier: "org.mozilla.firefox",
        processIdentifier: 42,
        window: {
          windowId: 123,
          position: { x: 140, y: 150 },
          size: { width: 500, height: 400 },
        },
      },
      targetVisibility: "background",
    },
    {
      targetApp: {
        name: "Firefox",
        bundleIdentifier: "org.mozilla.firefox",
        processIdentifier: 42,
        window: {
          windowId: 456,
          position: { x: 700, y: 50 },
          size: { width: 500, height: 400 },
        },
      },
      targetVisibility: "background",
    },
  ];
  const nativeClient = fakeNativeClient({ observations });
  const overlayController = fakeOverlayController();
  let blockOldOwner = false;
  const baseUpdate = overlayController.update.bind(overlayController);
  overlayController.update = async (payload) => {
    await baseUpdate(payload);
    if (blockOldOwner && payload.targetWindowId === 123) {
      blockOldOwner = false;
      markOldUpdateStarted();
      await oldUpdate;
    }
  };
  const manager = createComputerUseManager({ nativeClient, overlayController });
  const started = await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });
  blockOldOwner = true;
  const oldObservation = manager.observe("old-window-move");
  await oldUpdateStarted;

  let replacementFinished = false;
  const replacement = manager.startSession({ windowId: 456 }).then((state) => {
    replacementFinished = true;
    return state;
  });
  await Promise.resolve();
  assert.equal(replacementFinished, false);
  assert.equal(overlayController.destroys.length, 0);

  releaseOldUpdate();
  await oldObservation;
  const rebound = await replacement;

  assert.deepEqual(overlayController.destroys, [{ ownerId: started.id }]);
  assert.equal(rebound.cursorTargetWindowId, 456);
  assert.equal(overlayController.updates.at(-1).ownerId, rebound.id);
  assert.notEqual(overlayController.updates.at(-1).ownerId, started.id);
});

for (const terminalMethod of ["stopSession", "cleanup"]) {
  test(`${terminalMethod} drains an in-flight observation before publishing the final stopped state`, async () => {
    let releaseUpdate;
    let markUpdateStarted;
    const blockedUpdate = new Promise((resolve) => {
      releaseUpdate = resolve;
    });
    const updateStarted = new Promise((resolve) => {
      markUpdateStarted = resolve;
    });
    const observation = (x) => ({
      targetApp: {
        name: "Firefox",
        bundleIdentifier: "org.mozilla.firefox",
        processIdentifier: 42,
        window: {
          windowId: 123,
          position: { x, y: 50 },
          size: { width: 500, height: 400 },
        },
      },
      targetVisibility: "background",
    });
    const nativeClient = fakeNativeClient({
      observations: [observation(40), observation(140)],
    });
    const overlayController = fakeOverlayController();
    const baseUpdate = overlayController.update.bind(overlayController);
    let blockNextUpdate = false;
    overlayController.update = async (payload) => {
      await baseUpdate(payload);
      if (blockNextUpdate && payload.targetBounds?.x === 140) {
        blockNextUpdate = false;
        markUpdateStarted();
        await blockedUpdate;
      }
    };
    const manager = createComputerUseManager({
      nativeClient,
      overlayController,
    });
    await manager.startSession({
      app: "org.mozilla.firefox",
      windowId: 123,
    });
    blockNextUpdate = true;
    const pendingObservation = manager.observe("pending-terminal");
    await updateStarted;

    let terminalFinished = false;
    const terminal = manager[terminalMethod]().then((result) => {
      terminalFinished = true;
      return result;
    });
    await Promise.resolve();
    assert.equal(terminalFinished, false);
    assert.equal(overlayController.destroyed, 0);

    releaseUpdate();
    await pendingObservation;
    await terminal;
    const finalState = manager.state();

    assert.equal(finalState.status, "stopped");
    assert.equal(finalState.overlay.visible, false);
    assert.equal(finalState.cursorEstablished, false);
    assert.equal(finalState.agentCursor, null);
    assert.equal(overlayController.destroyed, 1);
  });
}

function assertVisualStateCleared(state, reasonPattern) {
  assert.equal(state.overlay.visible, false);
  assert.match(state.overlay.reason, reasonPattern);
  assert.equal(state.agentCursor, null);
  assert.equal(state.cursor, null);
  assert.deepEqual(state.pointerPath, []);
  assert.equal(state.lastVisualProof, null);
}

function completedTraceSnapshot(state) {
  const trace = state.trace.at(-1);
  assert.equal(trace.status, "completed");
  assert.equal(trace.audit.completion.status, "completed");
  assert.notEqual(trace.visualProof, null);
  return structuredClone(trace);
}

function assertCompletedTracePreserved(state, snapshot, index = 0) {
  assert.deepEqual(state.trace[index], snapshot);
}

function axButton(title, bounds = { x: 10, y: 10, width: 80, height: 30 }) {
  return {
    role: "AXButton",
    title,
    bounds,
    center: {
      x: bounds.x + bounds.width / 2,
      y: bounds.y + bounds.height / 2,
    },
  };
}

function axPressableButton(
  title,
  bounds = { x: 80, y: 90, width: 80, height: 30 },
) {
  return {
    ...axButton(title, bounds),
    pressable: true,
  };
}

function axTextField(title, bounds = { x: 80, y: 90, width: 200, height: 30 }) {
  return {
    role: "AXTextField",
    title,
    writable: true,
    bounds,
    center: {
      x: bounds.x + bounds.width / 2,
      y: bounds.y + bounds.height / 2,
    },
  };
}

function axStaticText(title, overrides = {}) {
  const bounds = overrides.bounds ?? { x: 80, y: 90, width: 80, height: 30 };
  return {
    role: "AXStaticText",
    title,
    bounds,
    center: {
      x: bounds.x + bounds.width / 2,
      y: bounds.y + bounds.height / 2,
    },
    ...overrides,
  };
}

function frontmostPerceptionObservation(perception) {
  return {
    targetVisibility: "frontmost",
    perception,
  };
}

test("computer use session starts with observe evidence", async () => {
  const nativeClient = fakeNativeClient();
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });

  const state = await manager.startSession({ app: "Firefox" });

  assert.equal(state.status, "active");
  assert.equal(state.target.app, "Firefox");
  assert.equal(state.observation.sequence, 1);
  assert.equal(state.observation.activeApp.name, "Firefox");
  assert.equal(state.observation.screenshot.mimeType, "image/png");
  assert.deepEqual(state.systemCursor, { x: 101, y: 201 });
  assert.deepEqual(state.agentCursor, { x: 101, y: 201 });
  assert.deepEqual(state.cursor, state.agentCursor);
  assert.equal(state.cursorEstablished, true);
  assert.equal(state.cursorEstablishedByAction, false);
  assert.equal(state.cursorSource, "session-start");
  assert.equal(overlayController.updates.length, 1);
  assert.deepEqual(overlayController.updates[0].pathSamples, []);
});

test("observe adds bounded foreground perception facts", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [
            {
              role: "AXButton",
              title: "Save",
              bounds: { x: 20, y: 30, width: 100, height: 40 },
              center: { x: 70, y: 50 },
              confidence: 0.9,
              source: "macos-accessibility",
            },
            {
              role: "AXStaticText",
              title: "Ignored by limit",
              bounds: { x: 20, y: 80, width: 140, height: 20 },
              center: { x: 90, y: 90 },
            },
          ],
        },
      },
    ],
  });
  const manager = createComputerUseManager({
    nativeClient,
    perceptionLimit: 1,
  });

  const state = await manager.startSession({ app: "Firefox" });

  assert.deepEqual(state.observation.perception.windowCrop.bounds, {
    x: 0,
    y: 0,
    width: 800,
    height: 600,
  });
  assert.equal(
    state.observation.perception.windowCrop.screenshot.derivedFrom,
    "full-screenshot",
  );
  assert.equal(state.observation.perception.accessibilityElements.length, 1);
  assert.equal(
    state.observation.perception.accessibilityElements[0].title,
    "Save",
  );
  assert.equal(
    state.observation.perception.limitations.some(
      (item) => item.code === "accessibility-elements-truncated",
    ),
    true,
  );
});

test("background target observe accepts real window and AX perception evidence", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "background",
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            title: "Background",
            position: { x: 40, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        frontmostApp: {
          name: "Mail",
          bundleIdentifier: "com.apple.mail",
          processIdentifier: 84,
        },
        perception: {
          windowCrop: {
            bounds: { x: 40, y: 50, width: 500, height: 400 },
          },
          accessibilityElements: [axTextField("Search")],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });

  const state = await manager.startSession({ app: "Firefox" });

  assert.equal(state.targetVisibility, "background");
  assert.deepEqual(state.observation.perception.windowCrop.bounds, {
    x: 40,
    y: 50,
    width: 500,
    height: 400,
  });
  assert.equal(state.observation.perception.windowCrop.screenshot, null);
  assert.equal(state.observation.perception.accessibilityElements.length, 1);
  assert.equal(
    state.observation.perception.accessibilityElements[0].writable,
    true,
  );
  assert.equal(
    state.observation.perception.limitations.some(
      (item) => item.code === "background-window-capture-unavailable",
    ),
    true,
  );
});

test("clickText requires a unique pressable accessibility match before AXPress", async () => {
  const nativeClient = fakeNativeClient({
    nativeActionTargetVisibility: "background",
    observations: [
      frontmostPerceptionObservation({
        accessibilityElements: [
          axPressableButton("Open", { x: 10, y: 10, width: 80, height: 30 }),
        ],
      }),
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({
    nativeClient,
    overlayController,
  });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "clickText", text: "Open" });

  assert.equal(nativeClient.actions.at(-1).type, "pressText");
  assert.deepEqual(nativeClient.actions.at(-1), {
    type: "pressText",
    targetApp: "Firefox",
    targetWindowId: 123,
    text: "Open",
  });
  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "unique");
  assert.equal(state.trace.at(-1).evidence.method, "accessibility-press");
  assert.equal(state.trace.at(-1).evidence.compiledAction, undefined);
  const trace = state.trace.at(-1);
  assert.deepEqual(trace.audit.completion, {
    status: "completed",
    completedAtMs: trace.completedAtMs,
    actionEvidence: {
      source: "native-bridge",
      ok: true,
      method: "accessibility-press",
      matchStatus: "unique",
      targetVisibility: "background",
      compiledAction: null,
      dispatchAttempted: true,
      dispatched: true,
      error: null,
      visualProof: {
        visualization: "targetBound",
        visualAction: "press",
        nativeExecution: "targetBoundAX",
        targetVisibility: "background",
        method: "target-bound-overlay",
        proofStatus: "completed",
        logicalMovement: "completed",
        overlayPublication: "window-bound",
        nativeDispatch: "completed",
        systemCursorMoved: false,
        backgroundDesktopOverlaySuppressed: false,
      },
    },
    afterObservationSequence: 3,
  });
  assert.equal(state.overlay.visible, true);
  assert.equal(overlayController.destroyed, 0);
});

for (const transitionCase of [
  {
    type: "clickText",
    action: { type: "clickText", text: "Open" },
    element: axPressableButton("Open"),
    nativeType: "pressText",
  },
  {
    type: "pressText",
    action: { type: "pressText", text: "Send" },
    element: axPressableButton("Send"),
    nativeType: "pressText",
  },
  {
    type: "setText",
    action: { type: "setText", query: "Search", text: "hello" },
    element: axTextField("Search"),
    nativeType: "setText",
  },
  {
    type: "confirmText",
    action: { type: "confirmText", query: "Search" },
    element: axTextField("Search"),
    nativeType: "confirmText",
  },
]) {
  test(`${transitionCase.type} keeps the overlay bound when native visibility changes to background`, async () => {
    const nativeClient = fakeNativeClient({
      nativeActionTargetVisibility: "background",
      observations: [
        {
          targetVisibility: "frontmost",
          perception: {
            accessibilityElements: [transitionCase.element],
          },
        },
      ],
    });
    const overlayController = fakeOverlayController();
    const manager = createComputerUseManager({
      nativeClient,
      overlayController,
    });
    await manager.startSession({ app: "Firefox" });

    const state = await manager.act(transitionCase.action);

    const trace = state.trace[0];
    assert.equal(trace.status, "completed");
    assert.equal(trace.audit.before.targetVisibility, "frontmost");
    assert.equal(trace.evidence.targetVisibility, "background");
    assert.equal(trace.evidence.dispatched, true);
    assert.equal(trace.visualProof.targetVisibility, "background");
    assert.equal(
      trace.visualProof.backgroundDesktopOverlaySuppressed,
      false,
    );
    assert.equal(trace.visualProof.proofStatus, "completed");
    assert.equal(
      trace.audit.completion.actionEvidence.dispatched,
      true,
    );
    assert.equal(
      trace.audit.completion.actionEvidence.visualProof.targetVisibility,
      "background",
    );
    assert.equal(
      trace.audit.completion.actionEvidence.visualProof
        .backgroundDesktopOverlaySuppressed,
      false,
    );
    assert.equal(state.overlay.visible, true);
    assert.equal(overlayController.destroyed, 0);
    assert.deepEqual(
      nativeClient.actions.map((action) => action.type),
      [transitionCase.nativeType],
    );
  });
}

for (const transitionCase of [
  {
    type: "clickText",
    action: { type: "clickText", text: "Open" },
    element: axPressableButton("Open"),
    nativeType: "pressText",
  },
  {
    type: "pressText",
    action: { type: "pressText", text: "Send" },
    element: axPressableButton("Send"),
    nativeType: "pressText",
  },
  {
    type: "setText",
    action: { type: "setText", query: "Search", text: "hello" },
    element: axTextField("Search"),
    nativeType: "setText",
  },
  {
    type: "confirmText",
    action: { type: "confirmText", query: "Search" },
    element: axTextField("Search"),
    nativeType: "confirmText",
  },
]) {
  test(`${transitionCase.type} does not promote observed background visibility from a native frontmost result`, async () => {
    const nativeClient = fakeNativeClient({
      nativeActionTargetVisibility: "frontmost",
      observations: [
        {
          targetVisibility: "background",
          perception: {
            accessibilityElements: [transitionCase.element],
          },
        },
      ],
    });
    const overlayController = fakeOverlayController();
    const manager = createComputerUseManager({
      nativeClient,
      overlayController,
    });
    await manager.startSession({ app: "Firefox" });

    const state = await manager.act(transitionCase.action);

    const trace = state.trace[0];
    assert.equal(trace.status, "completed");
    assert.equal(trace.audit.before.targetVisibility, "background");
    assert.equal(trace.evidence.targetVisibility, "frontmost");
    assert.equal(trace.evidence.dispatched, true);
    assert.equal(trace.visualProof.targetVisibility, "background");
    assert.equal(
      trace.visualProof.backgroundDesktopOverlaySuppressed,
      false,
    );
    assert.equal(trace.visualProof.proofStatus, "completed");
    assert.equal(
      trace.audit.completion.actionEvidence.visualProof.targetVisibility,
      "background",
    );
    assert.equal(
      trace.audit.completion.actionEvidence.visualProof
        .backgroundDesktopOverlaySuppressed,
      false,
    );
    assert.equal(state.overlay.visible, true);
    assert.equal(overlayController.destroyed, 0);
    assert.deepEqual(
      nativeClient.actions.map((action) => action.type),
      [transitionCase.nativeType],
    );
  });
}

test("clickText blocks ambiguous accessibility matches before native click", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      frontmostPerceptionObservation({
        accessibilityElements: [
          axPressableButton("Open"),
          axPressableButton("Open Recent", { x: 110, y: 10, width: 100, height: 30 }),
        ],
      }),
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "clickText", text: "Open" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "multiple");
  assert.match(
    state.trace.at(-1).error,
    /Multiple visible accessibility elements/,
  );
});

test("confirmed clickText still blocks multiple matches before native click", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      frontmostPerceptionObservation({
        accessibilityElements: [
          axPressableButton("Delete"),
          axPressableButton("Delete Message", { x: 110, y: 10, width: 120, height: 30 }),
        ],
      }),
    ],
  });
  const manager = createComputerUseManager({
    nativeClient,
    safety: { confirmRisk: "high" },
  });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "clickText", text: "Delete" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).policy.confirmationSatisfied, true);
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "multiple");
  assert.equal(state.trace.at(-1).evidence.compiledAction, undefined);
  assert.equal(state.trace.at(-1).audit.completion.status, "failed");
  assert.equal(
    state.trace.at(-1).audit.completion.actionEvidence.source,
    "perception",
  );
});

test("clickText maxMatches only limits evidence and cannot hide ambiguity", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      frontmostPerceptionObservation({
        accessibilityElements: [
          axPressableButton("Open"),
          axPressableButton("Open Recent", { x: 110, y: 10, width: 100, height: 30 }),
        ],
      }),
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({
    type: "clickText",
    text: "Open",
    maxMatches: 1,
  });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "multiple");
  assert.equal(state.trace.at(-1).evidence.matchCount, 2);
  assert.equal(state.trace.at(-1).evidence.candidates.length, 1);
});

test("clickText fails when perception candidates are truncated", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      frontmostPerceptionObservation({
        limitations: [
          {
            code: "accessibility-elements-truncated",
            message:
              "Accessibility element output reached the configured candidate limit before traversal completed.",
          },
        ],
        accessibilityElements: [axPressableButton("Open")],
      }),
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "clickText", text: "Open" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "incomplete");
  assert.match(state.trace.at(-1).error, /candidate limit/);
});

test("foreground semantic action publishes cursor movement before target-bound AX dispatch", async () => {
  const overlayController = fakeOverlayController();
  const events = [];
  const nativeClient = fakeNativeClient({
    observations: [
      frontmostPerceptionObservation({
        accessibilityElements: [axPressableButton("Send")],
      }),
    ],
    act(action) {
      events.push("native-dispatch");
      assert.equal(action.type, "pressText");
      const actionUpdate = overlayController.updates.at(-1);
      assert.equal(overlayController.updates.length, 2);
      assert.deepEqual(actionUpdate.agentCursor, {
        x: 120,
        y: 105,
      });
      assert.equal(
        actionUpdate.visualProof.nativeDispatch,
        "pending",
      );
      return {
        ok: true,
        method: "accessibility-press",
        targetVisibility: "frontmost",
        query: action.text,
        matchStatus: "unique",
        matchedElement: axPressableButton("Send"),
        dispatched: true,
      };
    },
  });
  const originalUpdate = overlayController.update.bind(overlayController);
  overlayController.update = async (payload) => {
    events.push("overlay-publish");
    return originalUpdate(payload);
  };
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });
  events.length = 0;

  const state = await manager.act({ type: "pressText", text: "Send" });

  assert.equal(state.trace.at(-1).status, "completed");
  assert.deepEqual(events.slice(0, 2), ["overlay-publish", "native-dispatch"]);
  assert.equal(state.trace.at(-1).visualProof.logicalMovement, "completed");
  assert.equal(
    state.trace.at(-1).visualProof.overlayPublication,
    "window-bound",
  );
  assert.equal(state.trace.at(-1).visualProof.nativeDispatch, "completed");
});

test("background setText writes one unique writable AX element without activation", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            title: "Firefox background",
            position: { x: 40, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        targetVisibility: "background",
        perception: {
          accessibilityElements: [axTextField("Search")],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({
    type: "setText",
    query: "Search",
    text: "hello background",
  });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["setText"],
  );
  assert.equal(nativeClient.actions[0].targetApp, "org.mozilla.firefox");
  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).policy.kind, "side-effect");
  assert.equal(state.trace.at(-1).action.text, undefined);
  assert.equal(state.trace.at(-1).action.textOmitted, true);
  assert.equal(state.trace.at(-1).action.characterCount, 16);
  assert.equal(state.trace.at(-1).evidence.method, "accessibility-set-value");
  assert.equal(state.trace.at(-1).evidence.targetVisibility, "background");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "unique");
  assert.equal(state.trace.at(-1).evidence.characterCount, 16);
  assert.equal(state.trace.at(-1).evidence.matchedElement.writable, true);
  assert.equal(
    state.trace.at(-1).evidence.visualProof.visualization,
    "targetBound",
  );
  assert.equal(state.trace.at(-1).evidence.visualProof.visualAction, "type");
  assert.equal(
    state.trace.at(-1).evidence.visualProof.nativeExecution,
    "targetBoundAX",
  );
  assert.equal(
    state.trace.at(-1).evidence.visualProof.systemCursorMoved,
    false,
  );
  assert.equal(
    state.trace.at(-1).evidence.visualProof.backgroundDesktopOverlaySuppressed,
    false,
  );
  assert.equal(
    state.trace.at(-1).evidence.visualProof.logicalMovement,
    "completed",
  );
  assert.equal(
    state.trace.at(-1).evidence.visualProof.overlayPublication,
    "window-bound",
  );
  assert.equal(
    state.trace.at(-1).evidence.visualProof.nativeDispatch,
    "completed",
  );
  assert.equal(
    state.trace.at(-1).visualProof.method,
    "target-bound-overlay",
  );
  assert.equal(state.trace.at(-1).visualProof.characterCount, 16);
  assert.ok(state.trace.at(-1).visualProof.pathSamples.length >= 2);
  assert.deepEqual(state.lastVisualProof, state.trace.at(-1).visualProof);
  assert.equal(
    state.trace.at(-1).audit.completion.actionEvidence.method,
    "accessibility-set-value",
  );
  assert.equal(
    state.trace.at(-1).audit.completion.actionEvidence.visualProof
      .nativeExecution,
    "targetBoundAX",
  );
  assert.equal(state.overlay.visible, true);
  assert.deepEqual(state.agentCursor, { x: 180, y: 105 });
  assert.equal(state.cursorEstablishedByAction, true);
  assert.equal(overlayController.destroyed, 0);
});

test("selectText dispatches one exact editable candidate with cursor and context semantics", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "background",
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            position: { x: 40, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        perception: {
          accessibilityElements: [
            {
              ...axTextField("Editor"),
              value: "before draft after before draft end",
            },
          ],
        },
      },
    ],
    act(action) {
      assert.equal(action.type, "selectText");
      assert.equal(action.targetWindowId, 123);
      assert.equal(action.selectionType, "cursor_after");
      assert.equal(action.text, "draft");
      assert.equal(action.prefix, "before ");
      assert.equal(action.suffix, " after");
      return {
        ok: true,
        method: "accessibility-set-selected-text-range",
        matchStatus: "unique",
        dispatched: true,
        selectionType: "cursor_after",
        range: { location: 12, length: 0 },
      };
    },
  });
  const manager = createComputerUseManager({
    nativeClient,
    overlayController: fakeOverlayController(),
  });
  await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  const state = await manager.act({
    type: "selectText",
    query: "Editor",
    selectionType: "cursor_after",
    text: "draft",
    prefix: "before ",
    suffix: " after",
  });

  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).evidence.dispatched, true);
  assert.equal(state.trace.at(-1).action.text, undefined);
  assert.equal(state.trace.at(-1).action.prefix, undefined);
  assert.equal(state.trace.at(-1).action.suffix, undefined);
});

test("selectText rejects read-only and ambiguous editable candidates before native dispatch", async () => {
  for (const accessibilityElements of [
    [axStaticText("Editor")],
    [axTextField("Editor"), axTextField("Editor")],
  ]) {
    const nativeClient = fakeNativeClient({
      observations: [
        {
          targetVisibility: "frontmost",
          perception: { accessibilityElements },
        },
      ],
    });
    const manager = createComputerUseManager({ nativeClient });
    await manager.startSession({ app: "Firefox" });
    const state = await manager.act({
      type: "selectText",
      query: "Editor",
      selectionType: "text",
      text: "draft",
    });
    assert.equal(state.trace.at(-1).status, "failed");
    assert.equal(nativeClient.actions.length, 0);
  }
});

test("full AX detail uses a fixed hard cap while remaining composable with screenshots", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          detail: "full",
          hardCap: 400,
          limit: 400,
          accessibilityElements: [],
          limitations: [
            {
              code: "accessibility-elements-truncated",
              message: "hard cap reached",
            },
          ],
        },
      },
    ],
  });
  const manager = createComputerUseManager({
    nativeClient,
    axDetail: "full",
    includeScreenshotData: true,
  });

  const state = await manager.startSession({ app: "Firefox" });

  assert.equal(nativeClient.observePayloads[0].axDetail, "full");
  assert.equal(nativeClient.observePayloads[0].perceptionLimit, 400);
  assert.equal(nativeClient.observePayloads[0].includeScreenshotData, true);
  assert.equal(state.observation.perception.detail, "full");
  assert.equal(state.observation.perception.hardCap, 400);
  assert.equal(
    state.observation.perception.limitations[0].code,
    "accessibility-elements-truncated",
  );
  assert.equal(state.observation.screenshot.mimeType, "image/png");
});

test("background setText matches a writable AXComboBox by description only", async () => {
  const bounds = { x: 376.5, y: 36, width: 1077.5, height: 32 };
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
        },
        targetApp: {
          name: "Browser",
          bundleIdentifier: "example.browser",
          processIdentifier: 42,
          window: {
            windowId: 299068,
            title: "Background browser",
            position: { x: 300, y: 20 },
            size: { width: 1200, height: 800 },
          },
        },
        targetVisibility: "background",
        perception: {
          accessibilityElements: [
            {
              role: "AXComboBox",
              description: "Ｕｓｅ\u200B Search,\n or enter address",
              writable: true,
              bounds,
              center: {
                x: bounds.x + bounds.width / 2,
                y: bounds.y + bounds.height / 2,
              },
            },
          ],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "example.browser", windowId: 299068 });

  const state = await manager.act({
    type: "setText",
    query: "enter address",
    text: "https://example.com",
  });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["setText"],
  );
  assert.equal(nativeClient.actions[0].targetWindowId, 299068);
  assert.deepEqual(nativeClient.actions[0].selector, {
    version: "ax-candidate-selector-v1",
    role: "AXComboBox",
    description: "use search, or enter address",
    bounds,
  });
  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "unique");
  assert.equal(state.trace.at(-1).evidence.candidates[0].role, "AXComboBox");
  assert.equal(
    state.trace.at(-1).evidence.candidates[0].description,
    "Use Search, or enter address",
  );
  assert.equal(state.trace.at(-1).evidence.targetVisibility, "background");
  assert.equal(state.trace.at(-1).evidence.visualProof.systemCursorMoved, false);
  assert.equal(state.overlay.visible, true);
  assert.equal(overlayController.destroyed, 0);
});

test("setText preserves typed selector mismatch evidence with dispatched false", async () => {
  const candidate = {
    ...axTextField("Search"),
    value: "Address",
    description: "Dynamic status",
  };
  const nativeFailure = {
    ok: false,
    method: "accessibility-set-value",
    query: "Search",
    matchStatus: "none",
    candidates: [candidate],
    dispatched: false,
    error: "Observed AX candidate selector no longer matched.",
  };
  const nativeClient = fakeNativeClient({
    bundleIdentifier: "example.browser",
    observations: [
      {
        targetVisibility: "background",
        perception: {
          accessibilityElements: [candidate],
        },
      },
    ],
    async act(action) {
      assert.deepEqual(action.selector, {
        version: "ax-candidate-selector-v1",
        role: "AXTextField",
        title: "search",
        bounds: candidate.bounds,
      });
      return nativeFailure;
    },
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "example.browser" });

  const state = await manager.act({
    type: "setText",
    query: "Search",
    text: "draft",
  });

  const trace = state.trace.at(-1);
  assert.equal(trace.status, "failed");
  assert.equal(trace.error, nativeFailure.error);
  assert.equal(trace.evidence.ok, false);
  assert.equal(trace.evidence.method, "accessibility-set-value");
  assert.equal(trace.evidence.matchStatus, "none");
  assert.equal(trace.evidence.dispatchAttempted, true);
  assert.equal(trace.evidence.dispatched, false);
  assert.deepEqual(trace.evidence.candidates, [candidate]);
  assert.equal(trace.audit.completion.actionEvidence.dispatched, false);
});

test("setText rejects cross-field and normalized-empty queries before native dispatch", async () => {
  for (const query of ["search address", "\u200B", "\u0001"]) {
    const nativeClient = fakeNativeClient({
      bundleIdentifier: "example.browser",
      observations: [
        {
          targetVisibility: "background",
          perception: {
            accessibilityElements: [
              {
                ...axTextField("Search"),
                value: "Address",
                description: "Dynamic status",
              },
            ],
          },
        },
      ],
    });
    const manager = createComputerUseManager({ nativeClient });
    await manager.startSession({ app: "example.browser" });

    const state = await manager.act({
      type: "setText",
      query,
      text: "draft",
    });

    assert.deepEqual(nativeClient.actions, [], `query=${JSON.stringify(query)}`);
    assert.equal(state.trace.at(-1).status, "failed");
    assert.equal(state.trace.at(-1).evidence.matchStatus, "none");
    assert.equal(state.trace.at(-1).evidence.dispatchAttempted, undefined);
  }
});

test("background pressText presses one unique pressable AX element without activation", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
        },
        targetApp: {
          name: "ChatGPT",
          bundleIdentifier: "com.openai.codex",
          processIdentifier: 42,
          window: {
            windowId: 123,
            title: "ChatGPT background",
            position: { x: 40, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        targetVisibility: "background",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "com.openai.codex" });

  const state = await manager.act({ type: "pressText", text: "Send" });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["pressText"],
  );
  assert.equal(nativeClient.actions[0].targetApp, "com.openai.codex");
  assert.equal(nativeClient.actions[0].text, "Send");
  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).policy.kind, "side-effect");
  assert.equal(state.trace.at(-1).evidence.method, "accessibility-press");
  assert.equal(state.trace.at(-1).evidence.targetVisibility, "background");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "unique");
  assert.equal(state.trace.at(-1).evidence.matchedElement.pressable, true);
  assert.equal(
    state.trace.at(-1).evidence.visualProof.visualization,
    "targetBound",
  );
  assert.equal(state.trace.at(-1).evidence.visualProof.visualAction, "press");
  assert.equal(
    state.trace.at(-1).evidence.visualProof.nativeExecution,
    "targetBoundAX",
  );
  assert.equal(
    state.trace.at(-1).evidence.visualProof.systemCursorMoved,
    false,
  );
  assert.equal(
    state.trace.at(-1).evidence.visualProof.backgroundDesktopOverlaySuppressed,
    false,
  );
  assert.equal(
    state.trace.at(-1).visualProof.method,
    "target-bound-overlay",
  );
  assert.deepEqual(state.trace.at(-1).visualProof.point, { x: 120, y: 105 });
  assert.deepEqual(state.agentCursor, { x: 120, y: 105 });
  assert.equal(state.cursorEstablishedByAction, true);
  assert.equal(
    state.trace.at(-1).audit.completion.actionEvidence.method,
    "accessibility-press",
  );
  assert.equal(state.overlay.visible, true);
  assert.equal(overlayController.destroyed, 0);
});

test("background-to-frontmost transition preserves the already-bound cursor without replaying trails", async () => {
  const observation = (targetVisibility) => ({
    activeApp: {
      name: targetVisibility === "frontmost" ? "Firefox" : "Finder",
      bundleIdentifier:
        targetVisibility === "frontmost"
          ? "org.mozilla.firefox"
          : "com.apple.finder",
      processIdentifier: targetVisibility === "frontmost" ? 42 : 43,
      window: {
        windowId: targetVisibility === "frontmost" ? 123 : 999,
        position: { x: 0, y: 0 },
        size: { width: 800, height: 600 },
      },
    },
    targetApp: {
      name: "Firefox",
      bundleIdentifier: "org.mozilla.firefox",
      processIdentifier: 42,
      window: {
        windowId: 123,
        title: "Firefox",
        position: { x: 20, y: 30 },
        size: { width: 600, height: 400 },
      },
    },
    targetVisibility,
    perception: {
      accessibilityElements: [axPressableButton("Send")],
    },
  });
  const nativeClient = fakeNativeClient({
    observations: [
      observation("background"),
      observation("background"),
      observation("background"),
      observation("frontmost"),
      observation("frontmost"),
      observation("frontmost"),
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const background = await manager.act({ type: "pressText", text: "Send" });
  assert.equal(background.trace.at(-1).status, "completed");
  assert.equal(background.overlay.visible, true);
  assert.deepEqual(background.agentCursor, { x: 120, y: 105 });
  const backgroundUpdateCount = overlayController.updates.length;

  const frontmostObservation = await manager.observe("visibility-change");
  assert.equal(frontmostObservation.targetVisibility, "frontmost");
  assert.equal(overlayController.updates.length, backgroundUpdateCount);

  const frontmost = await manager.act({ type: "pressText", text: "Send" });
  assert.equal(frontmost.trace.at(-1).status, "completed");
  assert.equal(frontmost.overlay.visible, true);
  assert.equal(overlayController.updates.length, backgroundUpdateCount + 2);
  assert.equal(overlayController.updates.at(-1).targetWindowId, 123);
  assert.deepEqual(frontmost.agentCursor, { x: 120, y: 105 });
  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["pressText", "pressText"],
  );
});

test("manual observation keeps an existing persistent target-bound cursor without republishing", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "org.mozilla.firefox" });
  const startUpdateCount = overlayController.updates.length;

  const acted = await manager.act({ type: "pressText", text: "Send" });
  assert.equal(acted.trace.at(-1).status, "completed");
  assert.equal(overlayController.updates.length, startUpdateCount + 2);

  const observed = await manager.observe("manual");

  assert.equal(observed.overlay.visible, true);
  assert.deepEqual(observed.agentCursor, acted.agentCursor);
  assert.equal(
    overlayController.updates.length,
    startUpdateCount + 2,
    "unchanged observation must not replay cursor movement",
  );
});

test("persistent target-bound cursor does not expire with time", async () => {
  let now = 1_000;
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({
    nativeClient,
    overlayController,
    clock: () => now,
  });
  await manager.startSession({ app: "org.mozilla.firefox" });
  const startUpdateCount = overlayController.updates.length;

  const acted = await manager.act({ type: "pressText", text: "Send" });
  assert.equal(acted.overlay.visible, true);
  assert.notEqual(acted.lastVisualProof, null);
  const completedTrace = completedTraceSnapshot(acted);

  now = 10_000;
  const persistent = manager.state();

  assert.equal(persistent.overlay.visible, true);
  assert.deepEqual(persistent.agentCursor, acted.agentCursor);
  assert.deepEqual(persistent.lastVisualProof, acted.lastVisualProof);
  assertCompletedTracePreserved(persistent, completedTrace);
  assert.equal(overlayController.updates.length, startUpdateCount + 2);
});

test("observation repositions the persistent cursor when target geometry changes", async () => {
  const observation = (position) => ({
    activeApp: {
      name: "Firefox",
      bundleIdentifier: "org.mozilla.firefox",
      processIdentifier: 42,
      window: {
        windowId: 123,
        position,
        size: { width: 800, height: 600 },
      },
    },
    targetVisibility: "frontmost",
    perception: {
      accessibilityElements: [axPressableButton("Send")],
    },
  });
  const nativeClient = fakeNativeClient({
    observations: [
      observation({ x: 0, y: 0 }),
      observation({ x: 0, y: 0 }),
      observation({ x: 0, y: 0 }),
      observation({ x: 40, y: 50 }),
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "org.mozilla.firefox" });
  const startUpdateCount = overlayController.updates.length;
  await manager.act({ type: "pressText", text: "Send" });
  assert.equal(overlayController.updates.length, startUpdateCount + 2);

  const observed = await manager.observe("manual");

  assert.equal(observed.overlay.visible, true);
  assert.deepEqual(observed.agentCursor, { x: 160, y: 155 });
  assert.equal(observed.cursorEstablishedByAction, true);
  assert.notEqual(observed.lastVisualProof, null);
  assert.equal(overlayController.updates.length, startUpdateCount + 3);
  assert.deepEqual(overlayController.updates.at(-1).agentCursor, {
    x: 160,
    y: 155,
  });
  assert.deepEqual(overlayController.updates.at(-1).pathSamples, []);
});

test("pre-action background transition keeps the logical cursor and completes target-bound dispatch", async () => {
  const observation = (targetVisibility) => ({
    activeApp: {
      name: targetVisibility === "frontmost" ? "Firefox" : "Finder",
      bundleIdentifier:
        targetVisibility === "frontmost"
          ? "org.mozilla.firefox"
          : "com.apple.finder",
      processIdentifier: targetVisibility === "frontmost" ? 42 : 43,
      window: {
        windowId: targetVisibility === "frontmost" ? 123 : 999,
        position: { x: 0, y: 0 },
        size: { width: 800, height: 600 },
      },
    },
    targetApp: {
      name: "Firefox",
      bundleIdentifier: "org.mozilla.firefox",
      processIdentifier: 42,
      window: {
        windowId: 123,
        position: { x: 0, y: 0 },
        size: { width: 800, height: 600 },
      },
    },
    targetVisibility,
    perception: {
      accessibilityElements: [axPressableButton("Send")],
    },
  });
  const nativeClient = fakeNativeClient({
    observations: [
      observation("frontmost"),
      observation("frontmost"),
      observation("frontmost"),
      observation("background"),
      observation("background"),
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "org.mozilla.firefox" });
  await manager.act({ type: "pressText", text: "Send" });

  const state = await manager.act({ type: "pressText", text: "Send" });
  const trace = state.trace.at(-1);

  assert.equal(trace.status, "completed");
  assert.equal(trace.visualProof.backgroundDesktopOverlaySuppressed, false);
  assert.equal(trace.visualProof.nativeDispatch, "completed");
  assert.deepEqual(state.agentCursor, { x: 120, y: 105 });
  assert.equal(state.cursorEstablishedByAction, true);
  assert.equal(state.overlay.visible, true);
  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["pressText", "pressText"],
  );
});

test("all target-bound actions fail closed when the observed window is minimized", async () => {
  const actions = [
    { type: "click", x: 120, y: 105 },
    { type: "clickText", text: "Continue" },
    { type: "pressText", text: "Continue" },
    { type: "setText", query: "Search", text: "draft" },
    { type: "confirmText", query: "Search" },
  ];
  for (const action of actions) {
    const nativeClient = fakeNativeClient({
      observations: [
        {
          activeApp: {
            name: "Firefox",
            bundleIdentifier: "org.mozilla.firefox",
            processIdentifier: 42,
            window: {
              windowId: 123,
              minimized: true,
              position: { x: 20, y: 30 },
              size: { width: 600, height: 400 },
            },
          },
          targetVisibility: "frontmost",
          perception: {
            accessibilityElements: [
              axPressableButton("Continue"),
              axTextField("Search"),
            ],
          },
        },
      ],
    });
    const overlayController = fakeOverlayController();
    const manager = createComputerUseManager({ nativeClient, overlayController });
    const started = await manager.startSession({ app: "org.mozilla.firefox" });

    const state = await manager.act(action);

    assert.equal(started.target.windowId, null);
    assert.equal(state.trace.at(-1).status, "blocked");
    assert.equal(state.trace.at(-1).policy.kind, "target-window-unavailable");
    assert.deepEqual(nativeClient.actions, []);
    assert.equal(state.overlay.visible, false);
    assert.equal(overlayController.destroyed, 0);
  }
});

test("background confirmText uses AXConfirm without activation", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            title: "Firefox background",
            position: { x: 40, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        targetVisibility: "background",
        perception: {
          accessibilityElements: [axTextField("Search")],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({ type: "confirmText", query: "Search" });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["confirmText"],
  );
  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).evidence.method, "accessibility-confirm");
  assert.equal(state.trace.at(-1).evidence.dispatched, true);
});

test("unsupported AXConfirm keeps the host bound and preserves the persistent logical cursor", async () => {
  const nativeClient = fakeNativeClient({
    confirmUnsupported: true,
    nativeActionTargetVisibility: "background",
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axTextField("Search")],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "confirmText", query: "Search" });

  const trace = state.trace.at(-1);
  assert.equal(trace.status, "blocked");
  assert.equal(
    trace.policy.kind,
    "target-bound-action-unsupported",
  );
  assert.equal(trace.evidence.ok, false);
  assert.equal(trace.evidence.dispatchAttempted, true);
  assert.equal(trace.evidence.dispatched, false);
  assert.equal(trace.evidence.targetVisibility, "background");
  assert.equal(
    trace.evidence.limitation.code,
    "target-bound-action-unsupported",
  );
  assert.equal(trace.visualProof.proofStatus, "failed");
  assert.equal(trace.visualProof.targetVisibility, "background");
  assert.equal(
    trace.visualProof.backgroundDesktopOverlaySuppressed,
    false,
  );
  assert.match(trace.visualProof.error, /does not expose AXConfirm/);
  assert.equal(trace.evidence.visualProof.proofStatus, "failed");
  assert.equal(trace.evidence.visualProof.targetVisibility, "background");
  assert.match(trace.evidence.visualProof.error, /does not expose AXConfirm/);
  assert.equal(
    trace.visualProof.reason,
    trace.evidence.limitation.message,
  );
  assert.equal(
    trace.evidence.visualProof.reason,
    trace.evidence.limitation.message,
  );
  assert.deepEqual(trace.audit.completion, {
    status: "blocked",
    completedAtMs: trace.completedAtMs,
    actionEvidence: {
      source: "native-bridge",
      ok: false,
      method: "accessibility-text-match",
      dispatchAttempted: true,
      dispatched: false,
      error: null,
      visualProof: {
        visualization: "targetBound",
        visualAction: "confirm",
        nativeExecution: "targetBoundAX",
        targetVisibility: "background",
        method: "target-bound-overlay",
        proofStatus: "failed",
        logicalMovement: "completed",
        overlayPublication: "window-bound",
        nativeDispatch: "failed",
        systemCursorMoved: false,
        backgroundDesktopOverlaySuppressed: false,
      },
    },
    afterObservationSequence: 2,
  });
  assert.equal(overlayController.destroyed, 0);
  assert.equal(state.overlay.visible, true);
  assert.deepEqual(state.agentCursor, { x: 180, y: 105 });
  assert.equal(state.cursorEstablishedByAction, true);
});

test("failed semantic native action leaves a persistent failed visual proof", async () => {
  const nativeClient = fakeNativeClient({
    failActionType: "pressText",
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "pressText", text: "Send" });

  assert.equal(state.trace.at(-1).status, "failed");
  assert.match(state.trace.at(-1).error, /Native pressText failed/);
  assert.equal(state.trace.at(-1).visualProof.proofStatus, "failed");
  assert.equal(state.trace.at(-1).visualProof.nativeDispatch, "failed");
  assert.equal(state.trace.at(-1).evidence.visualProof.proofStatus, "failed");
  assert.equal(state.lastVisualProof.proofStatus, "failed");
  assert.equal(
    overlayController.updates.some(
      (update) => update.visualProof?.visualAction === "press",
    ),
    true,
  );
});

test("frontmost pressText shows target-bound proxy cursor proof without real cursor claims", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "pressText", text: "Send" });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["pressText"],
  );
  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).visualProof.method, "target-bound-overlay");
  assert.equal(state.trace.at(-1).visualProof.proofStatus, "completed");
  assert.equal(state.trace.at(-1).visualProof.systemCursorMoved, false);
  assert.equal(
    state.trace.at(-1).visualProof.backgroundDesktopOverlaySuppressed,
    false,
  );
  const proofUpdate = overlayController.updates.find(
    (update) =>
      update.status === "success" &&
      update.visualProof?.visualAction === "press",
  );
  assert.equal(proofUpdate.status, "success");
  assert.equal(proofUpdate.visualProof.nativeExecution, "targetBoundAX");
  assert.deepEqual(proofUpdate.agentCursor, { x: 120, y: 105 });
  assert.equal(proofUpdate.targetWindowId, 123);
  assert.deepEqual(proofUpdate.pathSamples, []);
  const movementUpdate = overlayController.updates.find(
    (update) =>
      update.status === "press" &&
      update.visualProof?.visualAction === "press",
  );
  assert.ok(movementUpdate.pathSamples.length >= 2);
});

test("semantic actions preserve the explicit target window id", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            title: "Primary",
            position: { x: 0, y: 0 },
            size: { width: 800, height: 600 },
          },
        },
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [
            axPressableButton("Send"),
            axTextField("Search"),
          ],
        },
      },
    ],
  });
  const manager = createComputerUseManager({
    nativeClient,
    overlayController: fakeOverlayController(),
  });
  await manager.startSession({
    app: "Firefox",
    windowId: 123,
  });

  await manager.act({ type: "pressText", text: "Send" });
  await manager.act({ type: "setText", query: "Search", text: "draft" });

  assert.equal(nativeClient.actions[0].targetWindowId, 123);
  assert.equal(nativeClient.actions[1].targetWindowId, 123);
});

test("semantic foreground dispatch remains target-bound when overlay publication throws", async () => {
  let destroyed = 0;
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const overlayController = {
    async update(payload) {
      if (payload.visualProof) {
        throw new Error("overlay unavailable");
      }
      return { available: true, visible: true };
    },
    async destroy() {
      destroyed += 1;
    },
  };
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "pressText", text: "Send" });

  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).evidence.dispatchAttempted, true);
  assert.equal(state.trace.at(-1).evidence.dispatched, true);
  assert.equal(state.trace.at(-1).evidence.visualProof.proofStatus, "failed");
  assert.match(
    state.trace.at(-1).evidence.visualProof.error,
    /unavailable for visual proof/,
  );
  assert.equal(state.trace.at(-1).audit.completion.status, "completed");
  assert.equal(
    state.trace.at(-1).audit.completion.actionEvidence.visualProof.proofStatus,
    "failed",
  );
  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["pressText"],
  );
  assert.equal(state.overlay.visible, true);
  assert.deepEqual(state.agentCursor, { x: 120, y: 105 });
  assert.ok(state.pointerPath.length >= 2);
  assert.equal(destroyed, 0);
});

test("semantic background dispatch continues when overlay publication throws", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "background",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  let updateCount = 0;
  const overlayController = {
    async update() {
      updateCount += 1;
      if (updateCount === 1) {
        return { available: true, visible: true };
      }
      throw new Error("overlay unavailable");
    },
    async destroy() {},
  };
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "pressText", text: "Send" });
  const trace = state.trace.at(-1);

  assert.equal(trace.status, "completed");
  assert.equal(trace.evidence.dispatchAttempted, true);
  assert.equal(trace.evidence.dispatched, true);
  assert.equal(trace.visualProof.targetVisibility, "background");
  assert.equal(trace.visualProof.overlayPublication, "failed");
  assert.equal(trace.visualProof.nativeDispatch, "completed");
  assert.match(trace.visualProof.error, /unavailable for visual proof/);
  assert.match(trace.visualProof.reason, /unavailable for visual proof/);
  assert.match(trace.evidence.visualProof.reason, /unavailable for visual proof/);
  assert.match(
    trace.audit.completion.actionEvidence.visualProof.reason,
    /unavailable for visual proof/,
  );
  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["pressText"],
  );
  assert.equal(state.overlay.visible, true);
  assert.equal(state.overlay.publication, "window-bound");
});

test("completed dispatch records a failed proof when post-dispatch publication throws", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  let updateCount = 0;
  const overlayController = {
    async update() {
      updateCount += 1;
      if (updateCount === 2) {
        throw new Error("final proof unavailable");
      }
      return { available: true, visible: true };
    },
    async destroy() {},
  };
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });
  updateCount = 0;

  const state = await manager.act({ type: "pressText", text: "Send" });
  const trace = state.trace.at(-1);

  assert.equal(trace.status, "completed");
  assert.equal(trace.evidence.dispatchAttempted, true);
  assert.equal(trace.evidence.dispatched, true);
  assert.equal(trace.visualProof.proofStatus, "failed");
  assert.equal(trace.visualProof.overlayPublication, "failed");
  assert.match(trace.visualProof.reason, /unavailable for visual proof/);
  assert.equal(trace.evidence.visualProof.overlayPublication, "failed");
  assert.match(trace.evidence.visualProof.reason, /unavailable for visual proof/);
  assert.equal(
    trace.audit.completion.actionEvidence.visualProof.overlayPublication,
    "failed",
  );
  assert.match(
    trace.audit.completion.actionEvidence.visualProof.reason,
    /unavailable for visual proof/,
  );
  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["pressText"],
  );
});

test("semantic foreground dispatch remains target-bound when overlay declines visibility", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const overlayController = {
    destroyed: 0,
    async update(payload) {
      if (payload.visualProof) {
        return {
          available: true,
          visible: false,
          reason: "target window disappeared",
        };
      }
      return { available: true, visible: true };
    },
    async destroy() {
      this.destroyed += 1;
    },
  };
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "pressText", text: "Send" });

  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).evidence.dispatchAttempted, true);
  assert.equal(state.trace.at(-1).evidence.dispatched, true);
  assert.equal(state.trace.at(-1).evidence.visualProof.proofStatus, "failed");
  assert.match(
    state.trace.at(-1).evidence.visualProof.error,
    /unavailable for visual proof/,
  );
  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["pressText"],
  );
  assert.equal(state.overlay.visible, true);
  assert.deepEqual(state.agentCursor, { x: 120, y: 105 });
  assert.ok(state.pointerPath.length >= 2);
  assert.equal(overlayController.destroyed, 0);
});

test("direct move remains completed when overlay declines visibility", async () => {
  const nativeClient = fakeNativeClient();
  let updateCount = 0;
  const overlayController = {
    destroyed: 0,
    async update() {
      updateCount += 1;
      if (updateCount === 1) {
        return { available: true, visible: true };
      }
      return {
        available: true,
        visible: false,
        reason: "target window disappeared",
      };
    },
    async destroy() {
      this.destroyed += 1;
    },
  };
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "move", x: 320, y: 240 });

  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).error, null);
  assert.equal(state.overlay.visible, true);
  assert.equal(state.overlay.reason, null);
  assert.deepEqual(state.agentCursor, { x: 320, y: 240 });
  assert.ok(state.pointerPath.length >= 2);
  assert.equal(overlayController.destroyed, 0);
});

test("typed ignored overlay result cancels current manager visual ownership", async () => {
  let updateCount = 0;
  const overlayController = {
    destroyed: 0,
    async update() {
      updateCount += 1;
      if (updateCount === 1) {
        return { available: true, visible: true, targetWindowId: 123 };
      }
      return {
        available: true,
        visible: false,
        superseded: true,
        ignored: true,
        reason: "newer proof owns the overlay",
      };
    },
    async destroy() {
      this.destroyed += 1;
    },
  };
  const manager = createComputerUseManager({
    nativeClient: fakeNativeClient(),
    overlayController,
  });
  await manager.startSession({ app: "Firefox" });
  updateCount = 0;
  const first = await manager.act({ type: "move", x: 320, y: 240 });
  assert.equal(first.overlay.visible, true);

  const second = await manager.act({ type: "move", x: 330, y: 250 });

  assert.equal(second.trace.at(-1).status, "completed");
  assert.equal(second.trace.at(-1).visualSuperseded, true);
  assert.equal(second.overlay.visible, true);
  assert.equal(second.overlay.reason, null);
  assert.deepEqual(second.agentCursor, { x: 330, y: 250 });
  assert.ok(second.pointerPath.length >= 2);
  assert.equal(overlayController.destroyed, 0);
});

test("stop cancels a semantic proof awaiting a typed ignored overlay result", { timeout: 2_000 }, async () => {
  let resolveUpdate;
  let markUpdateStarted;
  const updateStarted = new Promise((resolve) => {
    markUpdateStarted = resolve;
  });
  let blockNextUpdate = false;
  const overlayController = {
    destroyed: 0,
    update() {
      if (blockNextUpdate) {
        blockNextUpdate = false;
        markUpdateStarted();
        return new Promise((resolve) => {
          resolveUpdate = resolve;
        });
      }
      return { available: true, visible: true, targetWindowId: 123 };
    },
    async destroy() {
      this.destroyed += 1;
    },
  };
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });
  blockNextUpdate = true;

  const action = manager.act({ type: "pressText", text: "Send" });
  await updateStarted;
  const stopping = manager.stopSession();
  resolveUpdate({
    available: true,
    visible: false,
    superseded: true,
    ignored: true,
  });
  const stopped = await stopping;
  const finalState = await action;

  assert.equal(stopped.status, "stopped");
  assert.equal(finalState.status, "stopped");
  assert.equal(finalState.trace[0].status, "superseded");
  assert.equal(finalState.trace[0].actionSuperseded, true);
  assert.equal(finalState.trace[0].visualSuperseded, true);
  assert.equal(finalState.trace[0].visualProof.proofStatus, "superseded");
  assertVisualStateCleared(finalState, /stopped/);
  assert.equal(nativeClient.observePayloads.length, 2);
});

test("manual observation cancels a semantic proof awaiting a typed ignored overlay result", { timeout: 2_000 }, async () => {
  let resolveUpdate;
  let markUpdateStarted;
  const updateStarted = new Promise((resolve) => {
    markUpdateStarted = resolve;
  });
  let blockNextUpdate = false;
  const overlayController = {
    async update() {
      if (blockNextUpdate) {
        blockNextUpdate = false;
        markUpdateStarted();
        return new Promise((resolve) => {
          resolveUpdate = resolve;
        });
      }
      return { available: true, visible: true, targetWindowId: 123 };
    },
    async destroy() {},
  };
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });
  blockNextUpdate = true;

  const action = manager.act({ type: "pressText", text: "Send" });
  await updateStarted;
  const observed = await manager.observe("manual");
  resolveUpdate({
    available: true,
    visible: false,
    superseded: true,
    ignored: true,
  });
  const finalState = await action;

  assert.equal(observed.status, "active");
  assert.equal(finalState.status, "active");
  assert.equal(finalState.trace[0].status, "superseded");
  assert.equal(finalState.trace[0].actionSuperseded, true);
  assert.equal(finalState.trace[0].visualSuperseded, true);
  assert.equal(finalState.trace[0].visualProof.proofStatus, "superseded");
  assert.equal(finalState.overlay.visible, true);
  assert.notEqual(finalState.agentCursor, null);
  assert.equal(finalState.lastVisualProof, null);
  assert.ok(finalState.pointerPath.length >= 2);
  assert.equal(nativeClient.observePayloads.length, 3);
});

for (const olderOverlayOutcome of ["visible", "declined", "rejected"]) {
  test(`newer semantic proof survives an older ${olderOverlayOutcome} overlay result`, { timeout: 2_000 }, async (t) => {
    let blockNextUpdate = false;
    let releaseOlderUpdate;
    let markOlderUpdateStarted;
    const olderUpdate = new Promise((resolve) => {
      releaseOlderUpdate = resolve;
    });
    const olderUpdateStarted = new Promise((resolve) => {
      markOlderUpdateStarted = resolve;
    });
    t.after(() => releaseOlderUpdate());
    const overlayController = {
      destroyed: 0,
      async update() {
        if (blockNextUpdate) {
          blockNextUpdate = false;
          markOlderUpdateStarted();
          await olderUpdate;
          if (olderOverlayOutcome === "rejected") {
            throw new Error("older overlay rejected");
          }
          return {
            available: true,
            visible: olderOverlayOutcome === "visible",
            reason:
              olderOverlayOutcome === "declined"
                ? "older overlay declined"
                : null,
          };
        }
        return { available: true, visible: true, targetWindowId: 123 };
      },
      async destroy() {
        this.destroyed += 1;
      },
    };
    const nativeClient = fakeNativeClient({
      observations: [
        {
          targetVisibility: "frontmost",
          perception: {
            accessibilityElements: [
              axPressableButton("Older", {
                x: 80,
                y: 90,
                width: 80,
                height: 30,
              }),
              axPressableButton("Newer", {
                x: 220,
                y: 90,
                width: 80,
                height: 30,
              }),
            ],
          },
        },
      ],
    });
    const manager = createComputerUseManager({ nativeClient, overlayController });
    await manager.startSession({ app: "Firefox" });
    blockNextUpdate = true;

    const olderAction = manager.act({ type: "pressText", text: "Older" });
    await olderUpdateStarted;
    const newerState = await manager.act({ type: "pressText", text: "Newer" });
    releaseOlderUpdate();
    const finalState = await olderAction;

    assert.equal(newerState.lastVisualProof.matchedElement.title, "Newer");
    assert.equal(finalState.lastVisualProof.matchedElement.title, "Newer");
    assert.equal(finalState.overlay.visible, true);
    assert.equal(finalState.trace[0].status, "superseded");
    assert.equal(finalState.trace[0].actionSuperseded, true);
    assert.equal(finalState.trace[0].visualSuperseded, true);
    assert.equal(finalState.trace[0].visualProof.proofStatus, "superseded");
    assert.equal(finalState.trace[1].visualProof.proofStatus, "completed");
    assert.ok(finalState.pointerPath.length <= 20);
    assert.deepEqual(finalState.agentCursor, { x: 260, y: 105 });
    assert.equal(overlayController.destroyed, 0);
    assert.equal(nativeClient.observePayloads.length, 4);
  });
}

test("newer semantic proof owns session state when older native dispatch resolves last", { timeout: 2_000 }, async (t) => {
  let releaseOlderDispatch;
  let markOlderDispatchStarted;
  const olderDispatch = new Promise((resolve) => {
    releaseOlderDispatch = resolve;
  });
  const olderDispatchStarted = new Promise((resolve) => {
    markOlderDispatchStarted = resolve;
  });
  t.after(() => releaseOlderDispatch());
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [
            axPressableButton("Older", {
              x: 80,
              y: 90,
              width: 80,
              height: 30,
            }),
            axPressableButton("Newer", {
              x: 220,
              y: 90,
              width: 80,
              height: 30,
            }),
          ],
        },
      },
    ],
    async act(action) {
      if (action.text === "Older") {
        markOlderDispatchStarted();
        await olderDispatch;
      }
      return {
        ok: true,
        method: "accessibility-press",
        targetVisibility: "frontmost",
        dispatched: true,
      };
    },
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const olderAction = manager.act({ type: "pressText", text: "Older" });
  await olderDispatchStarted;
  const newerState = await manager.act({ type: "pressText", text: "Newer" });
  releaseOlderDispatch();
  const finalState = await olderAction;

  assert.equal(newerState.lastVisualProof.matchedElement.title, "Newer");
  assert.equal(finalState.lastVisualProof.matchedElement.title, "Newer");
  assert.equal(finalState.trace[0].status, "superseded");
  assert.equal(finalState.trace[0].actionSuperseded, true);
  assert.equal(finalState.trace[0].visualProof.proofStatus, "superseded");
  assert.equal(finalState.trace[1].visualProof.proofStatus, "completed");
  assert.deepEqual(finalState.agentCursor, { x: 260, y: 105 });
  assert.equal(nativeClient.observePayloads.length, 4);
});

test("newer native failure prevents an older native dispatch from reviving visual state", { timeout: 2_000 }, async (t) => {
  let releaseOlderDispatch;
  let markOlderDispatchStarted;
  const olderDispatch = new Promise((resolve) => {
    releaseOlderDispatch = resolve;
  });
  const olderDispatchStarted = new Promise((resolve) => {
    markOlderDispatchStarted = resolve;
  });
  t.after(() => releaseOlderDispatch());
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [
            axPressableButton("Older", {
              x: 80,
              y: 90,
              width: 80,
              height: 30,
            }),
            axPressableButton("Newer", {
              x: 220,
              y: 90,
              width: 80,
              height: 30,
            }),
          ],
        },
      },
    ],
    async act(action) {
      if (action.text === "Older") {
        markOlderDispatchStarted();
        await olderDispatch;
        return {
          ok: true,
          method: "accessibility-press",
          targetVisibility: "frontmost",
          dispatched: true,
        };
      }
      throw new Error("newer native dispatch failed");
    },
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const olderAction = manager.act({ type: "pressText", text: "Older" });
  await olderDispatchStarted;
  const newerState = await manager.act({ type: "pressText", text: "Newer" });
  assert.equal(newerState.status, "error");
  releaseOlderDispatch();
  const finalState = await olderAction;

  assert.equal(finalState.status, "error");
  assert.equal(finalState.trace[0].status, "superseded");
  assert.equal(finalState.trace[0].actionSuperseded, true);
  assert.equal(finalState.trace[0].visualProof.proofStatus, "superseded");
  assert.equal(finalState.trace[1].status, "failed");
  assert.equal(finalState.trace[1].evidence.ok, false);
  assert.equal(
    finalState.trace[1].evidence.error,
    "newer native dispatch failed",
  );
  assert.equal(finalState.overlay.visible, true);
  assert.notEqual(finalState.agentCursor, null);
  assert.equal(finalState.lastVisualProof.proofStatus, "failed");
  assert.equal(finalState.lastVisualProof.nativeDispatch, "failed");
  assert.equal(overlayController.destroyed, 0);
  assert.equal(nativeClient.observePayloads.length, 3);
});

test("newer pre-action observation failure prevents an older native dispatch from reviving visual state", { timeout: 2_000 }, async (t) => {
  let releaseOlderDispatch;
  let markOlderDispatchStarted;
  const olderDispatch = new Promise((resolve) => {
    releaseOlderDispatch = resolve;
  });
  const olderDispatchStarted = new Promise((resolve) => {
    markOlderDispatchStarted = resolve;
  });
  t.after(() => releaseOlderDispatch());
  const nativeClient = fakeNativeClient({
    failObserveAt: 3,
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [
            axPressableButton("Older", {
              x: 80,
              y: 90,
              width: 80,
              height: 30,
            }),
            axPressableButton("Newer", {
              x: 220,
              y: 90,
              width: 80,
              height: 30,
            }),
          ],
        },
      },
    ],
    async act(action) {
      markOlderDispatchStarted();
      await olderDispatch;
      return {
        ok: true,
        method: "accessibility-press",
        targetVisibility: "frontmost",
        dispatched: true,
        query: action.text,
      };
    },
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const olderAction = manager.act({ type: "pressText", text: "Older" });
  await olderDispatchStarted;
  const newerState = await manager.act({ type: "pressText", text: "Newer" });
  assert.equal(newerState.status, "error");
  assert.equal(newerState.error.phase, "pre-action");
  releaseOlderDispatch();
  const finalState = await olderAction;

  assert.equal(finalState.status, "error");
  assert.equal(finalState.trace[0].status, "superseded");
  assert.equal(finalState.trace[0].actionSuperseded, true);
  assert.equal(finalState.trace[0].visualProof.proofStatus, "superseded");
  assert.equal(finalState.trace[1].status, "failed");
  assert.equal(finalState.trace[1].error, "Native observe 3 failed");
  assert.equal(finalState.overlay.visible, true);
  assert.notEqual(finalState.agentCursor, null);
  assert.equal(finalState.lastVisualProof, null);
  assert.equal(
    overlayController.updates.filter(
      (update) => update.targetVisibility === "hidden",
    ).length,
    0,
  );
  assert.equal(overlayController.destroyed, 0);
  assert.equal(nativeClient.observePayloads.length, 3);
  assert.deepEqual(
    nativeClient.actions.map((action) => action.text),
    ["Older"],
  );
});

for (const olderObservationOutcome of ["resolved", "rejected"]) {
  test(`newer action survives an older pre-action observation that ${olderObservationOutcome} last`, { timeout: 2_000 }, async (t) => {
    let releaseOlderObservation;
    let markOlderObservationStarted;
    const olderObservation = new Promise((resolve) => {
      releaseOlderObservation = resolve;
    });
    const olderObservationStarted = new Promise((resolve) => {
      markOlderObservationStarted = resolve;
    });
    t.after(() => releaseOlderObservation());
    const nativeClient = fakeNativeClient({
      observations: [
        {
          targetVisibility: "frontmost",
          perception: {
            accessibilityElements: [
              axPressableButton("Older"),
              axPressableButton("Newer", {
                x: 220,
                y: 90,
                width: 80,
                height: 30,
              }),
            ],
          },
        },
      ],
    });
    const baseObserve = nativeClient.observe.bind(nativeClient);
    let observeCount = 0;
    nativeClient.observe = async (payload) => {
      observeCount += 1;
      const callIndex = observeCount;
      const observation = await baseObserve(payload);
      if (callIndex === 2) {
        markOlderObservationStarted();
        await olderObservation;
        if (olderObservationOutcome === "rejected") {
          throw new Error("older pre-action observation rejected");
        }
      }
      return observation;
    };
    const overlayController = fakeOverlayController();
    const manager = createComputerUseManager({ nativeClient, overlayController });
    await manager.startSession({ app: "Firefox" });

    const olderAction = manager.act({ type: "pressText", text: "Older" });
    await olderObservationStarted;
    const newerState = await manager.act({ type: "pressText", text: "Newer" });
    releaseOlderObservation();
    const finalState = await olderAction;

    assert.equal(newerState.lastVisualProof.matchedElement.title, "Newer");
    assert.equal(finalState.status, "active");
    assert.equal(finalState.error, null);
    assert.equal(finalState.lastVisualProof.matchedElement.title, "Newer");
    assert.equal(finalState.trace[0].status, "superseded");
    assert.equal(finalState.trace[0].actionSuperseded, true);
    assert.equal(finalState.trace[1].status, "completed");
    assert.deepEqual(
      nativeClient.actions.map((action) => action.text),
      ["Newer"],
    );
    assert.equal(nativeClient.observePayloads.length, 4);
    assert.equal(overlayController.destroyed, 0);
  });
}

test("older post-action observation cannot overwrite a newer completed action", { timeout: 2_000 }, async (t) => {
  let releaseOlderObservation;
  let markOlderObservationStarted;
  const olderObservation = new Promise((resolve) => {
    releaseOlderObservation = resolve;
  });
  const olderObservationStarted = new Promise((resolve) => {
    markOlderObservationStarted = resolve;
  });
  t.after(() => releaseOlderObservation());
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [
            axPressableButton("Older"),
            axPressableButton("Newer", {
              x: 220,
              y: 90,
              width: 80,
              height: 30,
            }),
          ],
        },
      },
    ],
  });
  const baseObserve = nativeClient.observe.bind(nativeClient);
  let observeCount = 0;
  nativeClient.observe = async (payload) => {
    observeCount += 1;
    const callIndex = observeCount;
    const observation = await baseObserve(payload);
    if (callIndex === 3) {
      markOlderObservationStarted();
      await olderObservation;
    }
    return observation;
  };
  let olderDispatchCompleted = false;
  const baseAct = nativeClient.act.bind(nativeClient);
  nativeClient.act = async (action) => {
    const result = await baseAct(action);
    if (action.text === "Older") {
      olderDispatchCompleted = true;
    }
    return result;
  };
  const manager = createComputerUseManager({
    nativeClient,
    overlayController: fakeOverlayController(),
  });
  await manager.startSession({ app: "Firefox" });

  const olderAction = manager.act({ type: "pressText", text: "Older" });
  await olderObservationStarted;
  assert.equal(olderDispatchCompleted, true);
  assert.deepEqual(
    nativeClient.actions.map((action) => action.text),
    ["Older"],
  );
  const newerState = await manager.act({ type: "pressText", text: "Newer" });
  releaseOlderObservation();
  const finalState = await olderAction;

  assert.equal(newerState.lastVisualProof.matchedElement.title, "Newer");
  assert.equal(finalState.lastVisualProof.matchedElement.title, "Newer");
  assert.equal(finalState.trace[0].status, "completed");
  assert.equal(finalState.trace[0].actionSuperseded, true);
  assert.equal(finalState.trace[1].status, "completed");
  assert.equal(finalState.observation.sequence, 4);
  assert.equal(nativeClient.observePayloads.length, 5);
});

for (const observeReason of ["start", "manual"]) {
  for (const olderObservationOutcome of ["resolved", "rejected"]) {
    test(`newer action survives an older ${observeReason} observation that ${olderObservationOutcome} last`, { timeout: 2_000 }, async (t) => {
      let releaseOlderObservation;
      let markOlderObservationStarted;
      const olderObservation = new Promise((resolve) => {
        releaseOlderObservation = resolve;
      });
      const olderObservationStarted = new Promise((resolve) => {
        markOlderObservationStarted = resolve;
      });
      t.after(() => releaseOlderObservation());
      const nativeClient = fakeNativeClient({
        observations: [
          {
            targetVisibility: "frontmost",
            perception: {
              accessibilityElements: [axPressableButton("Newer")],
            },
          },
        ],
      });
      const baseObserve = nativeClient.observe.bind(nativeClient);
      const blockedCall = observeReason === "start" ? 1 : 2;
      let observeCount = 0;
      nativeClient.observe = async (payload) => {
        observeCount += 1;
        const callIndex = observeCount;
        const observation = await baseObserve(payload);
        if (callIndex === blockedCall) {
          markOlderObservationStarted();
          await olderObservation;
          if (olderObservationOutcome === "rejected") {
            throw new Error(`older ${observeReason} observation rejected`);
          }
          return {
            ...observation,
            frontmostApp: {
              name: "Other",
              bundleIdentifier: "com.example.other",
              processIdentifier: 77,
              window: null,
            },
            targetVisibility: "background",
            perception: {
              accessibilityElements: [axPressableButton("Older")],
            },
          };
        }
        return {
          ...observation,
          targetVisibility: "frontmost",
          perception: {
            accessibilityElements: [axPressableButton("Newer")],
          },
        };
      };
      const overlayController = fakeOverlayController();
      const manager = createComputerUseManager({
        nativeClient,
        overlayController,
      });
      let olderObserve;
      if (observeReason === "start") {
        olderObserve = manager.startSession({ app: "Firefox" });
        await olderObservationStarted;
      } else {
        await manager.startSession({ app: "Firefox" });
        olderObserve = manager.observe("manual");
        await olderObservationStarted;
      }

      const newerState = await manager.act({
        type: "pressText",
        text: "Newer",
      });
      releaseOlderObservation();
      const finalState = await olderObserve;

      assert.equal(newerState.status, "active");
      assert.equal(finalState.status, "active");
      assert.equal(finalState.error, null);
      assert.equal(finalState.observation.reason, "post-action");
      assert.equal(finalState.targetVisibility, "frontmost");
      assert.equal(finalState.lastVisualProof.matchedElement.title, "Newer");
      assert.equal(finalState.trace[0].status, "completed");
      assert.equal(finalState.trace[0].actionSuperseded, undefined);
      assert.equal(overlayController.destroyed, 0);
      assert.deepEqual(
        nativeClient.actions.map((action) => action.text),
        ["Newer"],
      );
      assert.equal(
        nativeClient.observePayloads.length,
        observeReason === "start" ? 3 : 4,
      );
    });
  }
}

for (const takeover of ["stop", "cleanup", "newer-manual"]) {
  for (const olderObservationOutcome of ["resolved", "rejected"]) {
    test(`${takeover} cancels an older manual observation that ${olderObservationOutcome} last`, { timeout: 2_000 }, async (t) => {
      let releaseOlderObservation;
      let markOlderObservationStarted;
      const olderObservation = new Promise((resolve) => {
        releaseOlderObservation = resolve;
      });
      const olderObservationStarted = new Promise((resolve) => {
        markOlderObservationStarted = resolve;
      });
      t.after(() => releaseOlderObservation());
      const nativeClient = fakeNativeClient({
        observations: [
          {
            targetVisibility: "frontmost",
            perception: {
              accessibilityElements: [axPressableButton("Current")],
            },
          },
        ],
      });
      const baseObserve = nativeClient.observe.bind(nativeClient);
      let observeCount = 0;
      nativeClient.observe = async (payload) => {
        observeCount += 1;
        const callIndex = observeCount;
        const observation = await baseObserve(payload);
        if (callIndex === 2) {
          markOlderObservationStarted();
          await olderObservation;
          if (olderObservationOutcome === "rejected") {
            throw new Error("older manual observation rejected");
          }
          return {
            ...observation,
            targetVisibility: "background",
          };
        }
        return observation;
      };
      const overlayController = fakeOverlayController();
      const manager = createComputerUseManager({
        nativeClient,
        overlayController,
      });
      await manager.startSession({ app: "Firefox" });

      const olderObserve = manager.observe("older-manual");
      await olderObservationStarted;
      let takeoverState;
      if (takeover === "stop") {
        takeoverState = await manager.stopSession();
      } else if (takeover === "cleanup") {
        await manager.cleanup();
        takeoverState = manager.state();
      } else {
        takeoverState = await manager.observe("newer-manual");
      }
      releaseOlderObservation();
      const finalState = await olderObserve;

      assert.equal(finalState.error, null);
      assert.equal(finalState.status, takeoverState.status);
      assert.equal(
        finalState.observation.reason,
        takeover === "newer-manual" ? "newer-manual" : "start",
      );
      assert.equal(
        finalState.observation.sequence,
        takeover === "newer-manual" ? 2 : 1,
      );
      assert.equal(
        finalState.targetVisibility,
        takeoverState.targetVisibility,
      );
      if (takeover === "newer-manual") {
        assert.equal(finalState.status, "active");
        assert.equal(overlayController.destroyed, 0);
      } else {
        assert.equal(finalState.status, "stopped");
        assertVisualStateCleared(finalState, /stopped/);
        assert.equal(overlayController.destroyed, 1);
      }
    });
  }
}

test("newer action survives ownership switching while an older observation awaits overlay reposition", { timeout: 2_000 }, async (t) => {
  let releaseOlderUpdate;
  let markOlderUpdateStarted;
  const olderUpdate = new Promise((resolve) => {
    releaseOlderUpdate = resolve;
  });
  const olderUpdateStarted = new Promise((resolve) => {
    markOlderUpdateStarted = resolve;
  });
  t.after(() => releaseOlderUpdate());
  const observation = (position) => ({
    activeApp: {
      name: "Firefox",
      bundleIdentifier: "org.mozilla.firefox",
      processIdentifier: 42,
      window: {
        windowId: 123,
        position,
        size: { width: 800, height: 600 },
      },
    },
    targetVisibility: "frontmost",
    perception: {
      accessibilityElements: [axPressableButton("Send")],
    },
  });
  const nativeClient = fakeNativeClient({
    observations: [
      observation({ x: 0, y: 0 }),
      observation({ x: 0, y: 0 }),
      observation({ x: 0, y: 0 }),
      observation({ x: 40, y: 50 }),
      observation({ x: 40, y: 50 }),
      observation({ x: 40, y: 50 }),
    ],
  });
  const overlayController = {
    updates: [],
    destroyed: 0,
    blockOlderGeometry: false,
    async update(payload) {
      this.updates.push(payload);
      if (
        this.blockOlderGeometry &&
        payload.durationMs === 0 &&
        payload.pathSamples.length === 0 &&
        payload.targetBounds?.x === 40
      ) {
        this.blockOlderGeometry = false;
        markOlderUpdateStarted();
        await olderUpdate;
      }
    },
    async destroy() {
      this.destroyed += 1;
    },
  };
  const manager = createComputerUseManager({
    nativeClient,
    overlayController,
  });
  await manager.startSession({ app: "Firefox" });
  const previous = await manager.act({
    type: "pressText",
    text: "Send",
  });
  assert.equal(previous.overlay.visible, true);
  overlayController.blockOlderGeometry = true;

  const olderObserve = manager.observe("older-geometry");
  await olderUpdateStarted;
  const newerState = await manager.act({
    type: "pressText",
    text: "Send",
  });
  releaseOlderUpdate();
  const finalState = await olderObserve;

  assert.equal(newerState.trace[1].status, "completed");
  assert.equal(newerState.trace[1].visualProof.proofStatus, "completed");
  assert.equal(newerState.observation.reason, "post-action");
  assert.equal(finalState.status, "active");
  assert.equal(finalState.error, null);
  assert.equal(finalState.observation.reason, "post-action");
  assert.equal(finalState.trace[1].status, "completed");
  assert.equal(finalState.trace[1].visualProof.proofStatus, "completed");
  assert.equal(finalState.lastVisualProof.proofStatus, "completed");
  assert.equal(finalState.overlay.visible, true);
  assert.ok(overlayController.updates.length >= 4);
  assert.equal(overlayController.destroyed, 0);
  assert.equal(nativeClient.observePayloads.length, 6);
});

for (const olderNativeOutcome of ["limitation", "rejection"]) {
  test(`stale native ${olderNativeOutcome} only updates its own trace`, { timeout: 2_000 }, async (t) => {
    let releaseOlderDispatch;
    let markOlderDispatchStarted;
    const olderDispatch = new Promise((resolve) => {
      releaseOlderDispatch = resolve;
    });
    const olderDispatchStarted = new Promise((resolve) => {
      markOlderDispatchStarted = resolve;
    });
    t.after(() => releaseOlderDispatch());
    const nativeClient = fakeNativeClient({
      observations: [
        {
          targetVisibility: "frontmost",
          perception: {
            accessibilityElements: [
              axTextField("Older"),
              axTextField("Newer", {
                x: 220,
                y: 90,
                width: 180,
                height: 30,
              }),
            ],
          },
        },
      ],
      async act(action) {
        if (action.query === "Older") {
          markOlderDispatchStarted();
          await olderDispatch;
          if (olderNativeOutcome === "rejection") {
            throw new Error("older native rejection");
          }
          return {
            ok: false,
            dispatched: false,
            limitation: {
              code: "target-bound-action-unsupported",
              message: "Older confirm is unsupported.",
            },
          };
        }
        return {
          ok: true,
          method: "accessibility-confirm",
          targetVisibility: "frontmost",
          dispatched: true,
        };
      },
    });
    const overlayController = fakeOverlayController();
    const manager = createComputerUseManager({ nativeClient, overlayController });
    await manager.startSession({ app: "Firefox" });

    const olderAction = manager.act({
      type: "confirmText",
      query: "Older",
    });
    await olderDispatchStarted;
    const newerState = await manager.act({
      type: "confirmText",
      query: "Newer",
    });
    releaseOlderDispatch();
    const finalState = await olderAction;

    assert.equal(newerState.status, "active");
    assert.equal(finalState.status, "active");
    assert.equal(finalState.error, null);
    assert.equal(finalState.lastVisualProof.matchedElement.title, "Newer");
    assert.equal(finalState.trace[0].actionSuperseded, true);
    assert.equal(
      finalState.trace[0].status,
      olderNativeOutcome === "rejection" ? "failed" : "superseded",
    );
    assert.equal(finalState.trace[1].status, "completed");
    assert.equal(overlayController.destroyed, 0);
  });
}

test("older action completion cannot clear a newer pending action", { timeout: 2_000 }, async (t) => {
  const releases = new Map();
  const starts = new Map();
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [
            axPressableButton("Older"),
            axPressableButton("Newer"),
          ],
        },
      },
    ],
    async act(action) {
      const pending = new Promise((resolve) => {
        releases.set(action.text, resolve);
      });
      starts.get(action.text)?.();
      await pending;
      return {
        ok: true,
        method: "accessibility-press",
        targetVisibility: "frontmost",
        dispatched: true,
      };
    },
  });
  const olderStarted = new Promise((resolve) => starts.set("Older", resolve));
  const newerStarted = new Promise((resolve) => starts.set("Newer", resolve));
  t.after(() => {
    releases.get("Older")?.();
    releases.get("Newer")?.();
  });
  const manager = createComputerUseManager({
    nativeClient,
    overlayController: fakeOverlayController(),
  });
  await manager.startSession({ app: "Firefox" });

  const olderAction = manager.act({ type: "pressText", text: "Older" });
  await olderStarted;
  const newerAction = manager.act({ type: "pressText", text: "Newer" });
  await newerStarted;
  releases.get("Older")();
  const afterOlder = await olderAction;

  assert.equal(afterOlder.trace[0].status, "superseded");
  assert.equal(afterOlder.pendingAction.text, "Newer");
  assert.equal(afterOlder.status, "acting");

  releases.get("Newer")();
  const finalState = await newerAction;
  assert.equal(finalState.pendingAction, null);
  assert.equal(finalState.status, "active");
});

test("background pressText blocks ambiguous pressable matches before native action", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "background",
        targetApp: {
          name: "ChatGPT",
          bundleIdentifier: "com.openai.codex",
          processIdentifier: 42,
          window: { windowId: 123 },
        },
        perception: {
          accessibilityElements: [
            axPressableButton("Continue"),
            axPressableButton("Continue feedback", {
              x: 180,
              y: 90,
              width: 120,
              height: 30,
            }),
          ],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "com.openai.codex" });

  const state = await manager.act({ type: "pressText", text: "Continue" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "multiple");
  assert.match(
    state.trace.at(-1).error,
    /Multiple visible accessibility elements/,
  );
});

test("background pressText blocks non-pressable matches before native action", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "background",
        targetApp: {
          name: "ChatGPT",
          bundleIdentifier: "com.openai.codex",
          processIdentifier: 42,
          window: { windowId: 123 },
        },
        perception: {
          accessibilityElements: [
            axStaticText("Continue", { pressable: false }),
          ],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "com.openai.codex" });

  const state = await manager.act({ type: "pressText", text: "Continue" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "none");
  assert.match(state.trace.at(-1).error, /No pressable accessibility element/);
});

test("background pressText blocks no-match before native action", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "background",
        targetApp: {
          name: "ChatGPT",
          bundleIdentifier: "com.openai.codex",
          processIdentifier: 42,
          window: { windowId: 123 },
        },
        perception: {
          accessibilityElements: [axPressableButton("New chat")],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "com.openai.codex" });

  const state = await manager.act({ type: "pressText", text: "Continue" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "none");
  assert.match(state.trace.at(-1).error, /No visible accessibility element/);
});

test("background pressText fails when perception candidates are truncated", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "background",
        targetApp: {
          name: "ChatGPT",
          bundleIdentifier: "com.openai.codex",
          processIdentifier: 42,
          window: { windowId: 123 },
        },
        perception: {
          limitations: [
            {
              code: "accessibility-elements-truncated",
              message:
                "Accessibility element output reached the configured candidate limit before traversal completed.",
            },
          ],
          accessibilityElements: [axPressableButton("Continue")],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "com.openai.codex" });

  const state = await manager.act({ type: "pressText", text: "Continue" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "incomplete");
  assert.match(state.trace.at(-1).error, /candidate limit/);
});

test("background setText blocks non-writable matches before native action", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "background",
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            title: "Firefox background",
            position: { x: 40, y: 50 },
            size: { width: 500, height: 400 },
          },
        },
        perception: {
          accessibilityElements: [
            axStaticText("Search", {
              writable: false,
              bounds: { x: 80, y: 90, width: 200, height: 30 },
            }),
          ],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({
    type: "setText",
    query: "Search",
    text: "hello",
  });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "none");
  assert.match(state.trace.at(-1).error, /No writable accessibility element/);
});

test("high-risk background setText requires confirmation before native action", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        targetVisibility: "background",
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
        },
        perception: {
          accessibilityElements: [axTextField("Token")],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({
    type: "setText",
    query: "Token",
    text: "secret token",
  });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "blocked");
  assert.equal(state.trace.at(-1).policy.kind, "requires-confirmation");
});

test("move updates agent cursor and overlay path without moving native cursor", async () => {
  const nativeClient = fakeNativeClient();
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession();

  const state = await manager.act({ type: "move", x: 320, y: 240 });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.status, "active");
  assert.deepEqual(state.agentCursor, { x: 320, y: 240 });
  assert.notDeepEqual(state.systemCursor, state.agentCursor);
  assert.equal(state.trace.length, 1);
  assert.equal(state.trace[0].status, "completed");
  assert.equal(state.trace[0].policy.kind, "low-risk");
  assert.ok(state.trace[0].agentCursorPath.length >= 2);
  assert.equal(state.observation.sequence, 3);
  assert.ok(
    state.pointerPath.some(
      (point) => point.x === 320 && point.source === "move",
    ),
  );
  const animatedUpdate = overlayController.updates.find(
    (update) => update.durationMs > 0,
  );
  assert.deepEqual(animatedUpdate.agentCursor, { x: 320, y: 240 });
  assert.deepEqual(animatedUpdate.targetBounds, {
    x: 0,
    y: 0,
    width: 800,
    height: 600,
  });
  assert.ok(animatedUpdate.pathSamples.length >= 2);
  assert.equal(animatedUpdate.pathSamples.at(-1).x, 320);
});

test("frontmost target without window bounds clears and destroys the target-bound overlay", async () => {
  const activeAppWithoutBounds = {
    name: "Firefox",
    bundleIdentifier: "org.mozilla.firefox",
    processIdentifier: 42,
    window: { title: "Firefox without bounds" },
  };
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: activeAppWithoutBounds,
        frontmostApp: activeAppWithoutBounds,
        targetApp: activeAppWithoutBounds,
        targetVisibility: "frontmost",
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession();

  const state = await manager.act({ type: "move", x: 320, y: 240 });

  assert.equal(state.targetVisibility, "frontmost");
  assert.equal(state.overlay.mode, "target-bound");
  assert.equal(state.overlay.visible, false);
  assert.match(state.overlay.reason, /resolved target window is invalid/);
  assert.equal(overlayController.updates.some((update) => !update.agentCursor), false);
  assert.equal(state.agentCursor, null);
  assert.equal(overlayController.destroyed, 1);
});

test("frontmost target move outside target window retains the last trusted overlay", async () => {
  const nativeClient = fakeNativeClient();
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession();
  const updatesBeforeMove = overlayController.updates.length;

  const state = await manager.act({ type: "move", x: 900, y: 700 });

  assert.equal(state.targetVisibility, "frontmost");
  assert.deepEqual(state.agentCursor, { x: 900, y: 700 });
  assert.equal(state.overlay.mode, "target-bound");
  assert.equal(state.overlay.visible, true);
  assert.equal(state.overlay.reason, null);
  assert.equal(
    overlayController.updates.some(
      (update) =>
        update.targetVisibility === "frontmost" &&
        update.agentCursor?.x === 900 &&
        update.agentCursor?.y === 700,
    ),
    false,
  );
  assert.equal(overlayController.updates.length, updatesBeforeMove);
  assert.equal(overlayController.destroyed, 0);
});

test("pointer actions remain unsupported while raw keyboard requires verified foreground", async () => {
  const pointerActions = [
    { type: "doubleClick", x: 320, y: 240 },
    { type: "rightClick", x: 320, y: 240 },
    { type: "scroll", x: 320, y: 240, deltaY: -240 },
    { type: "drag", from: { x: 10, y: 20 }, to: { x: 30, y: 40 } },
  ];
  const keyboardActions = [
    { type: "type", text: "hello" },
    { type: "key", key: "Tab" },
    { type: "hotkey", key: "p", modifiers: ["cmd", "shift"] },
  ];
  const pasteAction = { type: "paste", text: "unicode 😀" };

  for (const targetVisibility of ["frontmost", "background"]) {
    const nativeClient = fakeNativeClient({ targetVisibility });
    const manager = createComputerUseManager({ nativeClient });
    await manager.startSession({ app: "org.mozilla.firefox" });

    for (const action of pointerActions) {
      const state = await manager.act(action);
      const trace = state.trace.at(-1);
      assert.equal(trace.status, "blocked");
      assert.equal(trace.policy.kind, "target-bound-action-unsupported");
      assert.equal(trace.evidence.ok, false);
      assert.equal(trace.evidence.dispatched, false);
      assert.equal(
        trace.evidence.limitation.code,
        "background-exact-window-routing-unsupported",
      );
      assert.equal(trace.evidence.dispatchMode, "unsupported");
    }
    for (const action of keyboardActions) {
      const state = await manager.act(action);
      const trace = state.trace.at(-1);
      const dispatchedAction = nativeClient.actions.at(-1);
      assert.equal(dispatchedAction.dispatchGuard.requireGeometry, true);
      assert.deepEqual(dispatchedAction.dispatchGuard.geometry, {
        x: 0,
        y: 0,
        width: 800,
        height: 600,
      });
      assert.equal(dispatchedAction.dispatchGuard.processIdentifier, 42);
      assert.equal(dispatchedAction.dispatchGuard.windowId, 123);
      if (targetVisibility === "frontmost") {
        assert.equal(trace.status, "completed");
        assert.equal(trace.evidence.dispatched, true);
        assert.equal(
          trace.evidence.dispatchMode,
          "verified-foreground-fallback",
        );
      } else {
        assert.equal(trace.status, "blocked");
        assert.equal(trace.evidence.dispatched, false);
        assert.equal(trace.evidence.dispatchMode, "unsupported");
      }
    }
    const pasteState = await manager.act(pasteAction);
    assert.equal(pasteState.trace.at(-1).status, "blocked");
    assert.equal(pasteState.trace.at(-1).evidence.dispatchMode, "unsupported");
    assert.equal(
      nativeClient.actions.length,
      pointerActions.length + keyboardActions.length + 1,
    );
    assert.equal(
      nativeClient.actions.every((action) => action.targetPid === 42),
      true,
    );
  }
});

test("partial keyboard dispatch is failed with paired-event evidence, never completed", async () => {
  const nativeClient = fakeNativeClient({
    targetVisibility: "frontmost",
    act(action) {
      assert.equal(action.type, "key");
      return {
        ok: false,
        method: "keyboard-pid-fallback",
        dispatchMode: "verified-foreground-fallback",
        dispatchState: "partial",
        dispatched: true,
        error: "recipient drifted after paired dispatch",
        limitation: {
          code: "keyboard-recipient-focus-drift",
          message: "recipient drifted after paired dispatch",
        },
      };
    },
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  const state = await manager.act({ type: "key", key: "Tab" });
  const trace = state.trace.at(-1);
  assert.equal(trace.status, "failed");
  assert.equal(trace.evidence.ok, false);
  assert.equal(trace.evidence.dispatched, true);
  assert.equal(trace.evidence.dispatchState, "partial");
  assert.equal(trace.evidence.dispatchMode, "verified-foreground-fallback");
});

test("coordinate focus partial evidence is bounded before entering session trace", async () => {
  const nativeClient = fakeNativeClient({
    clickResult: {
      ok: true,
      method: `method-${"x".repeat(200)}`,
      dispatchMode: `mode-${"y".repeat(200)}`,
      dispatched: true,
    },
    failObserveAt: 3,
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  const state = await manager.act({
    type: "typeText",
    x: 20,
    y: 30,
    text: "not retained in partial evidence",
  });
  const trace = state.trace.at(-1);
  assert.ok(trace.evidence.focusDispatch, JSON.stringify(trace.evidence));
  assert.equal(
    trace.status,
    "reconciliation-required",
    JSON.stringify(trace.evidence),
  );
  assert.equal(trace.evidence.focusDispatch.method.length, 64);
  assert.equal(trace.evidence.focusDispatch.method.endsWith("…"), true);
  assert.equal(trace.evidence.focusDispatch.dispatchMode, undefined);
  assert.deepEqual(trace.evidence.partialSideEffect, {
    kind: "coordinate-focus-click",
    focusDispatched: true,
    textDispatched: false,
  });
});

test("verified keyboard fallback fails closed without complete recipient proof", async () => {
  for (const incompleteResult of [
    {
      dispatched: true,
      recipientInitial: { verified: true },
      recipientBefore: { verified: true },
    },
    {
      dispatched: false,
      recipientInitial: { verified: true },
      recipientBefore: { verified: true },
      recipientAfter: { verified: true },
    },
    {
      recipientInitial: { verified: true },
      recipientBefore: { verified: true },
      recipientAfter: { verified: true },
    },
    {
      dispatched: null,
      recipientInitial: { verified: true },
      recipientBefore: { verified: true },
      recipientAfter: { verified: true },
    },
  ]) {
    const nativeClient = fakeNativeClient({
      targetVisibility: "frontmost",
      act() {
        return {
          ok: true,
          method: "keyboard-pid-fallback",
          dispatchMode: "verified-foreground-fallback",
          dispatchState: "complete",
          ...incompleteResult,
        };
      },
    });
    const manager = createComputerUseManager({ nativeClient });
    await manager.startSession({ app: "org.mozilla.firefox", windowId: 123 });

    const state = await manager.act({ type: "key", key: "Tab" });
    assert.equal(state.trace.at(-1).status, "failed");
    assert.match(state.trace.at(-1).error, /full recipient proof/);
  }
});

test("coordinate fallback preserves stable exact-window recipient and evidence strength", async () => {
  const recipient = {
    verified: true,
    targetPid: 42,
    targetBundleIdentifier: "org.openai.codex",
    targetWindowId: 123,
    verifiedBy: [
      "workspace-frontmost-application",
      "system-focused-exact-window",
    ],
    visibility: {
      verified: true,
      source: "window-server-z-order",
      topmostCoveringPid: 42,
      topmostCoveringWindowId: 123,
      point: { x: 320, y: 240 },
      trustedOverlayPid: 9001,
      trustedOverlayWindowId: 9002,
      verifiedBy: [
        "window-server-onscreen-order",
        "topmost-point-coverage",
      ],
    },
  };
  const nativeClient = fakeNativeClient({
    bundleIdentifier: "org.openai.codex",
    targetVisibility: "frontmost",
    clickResult: {
      ok: true,
      method: "coordinate-pid-fallback",
      dispatchMode: "verified-foreground-fallback",
      dispatchState: "complete",
      dispatched: true,
      recipientInitial: recipient,
      recipientBefore: recipient,
      recipientAfter: recipient,
      executionEvidence: {
        strength: "recipient-stable",
        consumptionAcknowledged: false,
        verifiedBy: ["post-dispatch-recipient-stability"],
      },
    },
  });
  const manager = createComputerUseManager({
    nativeClient,
    overlayController: {
      async update() {
        return {
          available: true,
          visible: true,
          targetWindowId: 123,
          hostProcessIdentifier: 9001,
          hostWindowId: 9002,
        };
      },
      async destroy() {},
    },
  });
  await manager.startSession({
    app: "org.openai.codex",
    windowId: 123,
  });

  const state = await manager.act(
    { type: "click", x: 320, y: 240 },
    {
      guard: {
        binding: {
          processIdentifier: 42,
          bundleIdentifier: "org.openai.codex",
          windowId: 123,
        },
        trustedOverlayPid: 6661,
        trustedOverlayWindowId: 6662,
        requireGeometry: true,
        geometry: { x: 0, y: 0, width: 800, height: 600 },
      },
    },
  );
  const evidence = state.trace.at(-1).evidence;

  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(evidence.method, "coordinate-pid-fallback");
  assert.equal(evidence.dispatchMode, "verified-foreground-fallback");
  assert.deepEqual(evidence.recipientInitial, {
    verified: true,
    targetPid: 42,
    targetBundleIdentifier: "org.openai.codex",
    targetWindowId: 123,
    verifiedBy: [
      "workspace-frontmost-application",
      "system-focused-exact-window",
    ],
    visibility: {
      verified: true,
      source: "window-server-z-order",
      topmostCoveringPid: 42,
      topmostCoveringWindowId: 123,
      point: { x: 320, y: 240 },
      trustedOverlayPid: 9001,
      trustedOverlayWindowId: 9002,
      verifiedBy: [
        "window-server-onscreen-order",
        "topmost-point-coverage",
      ],
    },
  });
  assert.deepEqual(evidence.recipientAfter, evidence.recipientInitial);
  assert.deepEqual(evidence.executionEvidence, {
    strength: "recipient-stable",
    consumptionAcknowledged: false,
    verifiedBy: ["post-dispatch-recipient-stability"],
  });
  assert.equal(nativeClient.actions[0].dispatchGuard.trustedOverlayPid, 9001);
  assert.equal(
    nativeClient.actions[0].dispatchGuard.trustedOverlayWindowId,
    9002,
  );
});

test("coordinate hierarchy rejection preserves bounded typed diagnostics", async () => {
  const nativeClient = fakeNativeClient({
    bundleIdentifier: "org.openai.codex",
    targetVisibility: "frontmost",
    clickResult: {
      ok: false,
      method: "accessibility-coordinate-action",
      dispatchMode: "unsupported",
      dispatched: false,
      limitation: {
        code: "target-bound-action-unsupported",
        message:
          "The coordinate did not resolve through a verified exact-window AX hierarchy.",
      },
      coordinateHitTest: {
        version: "coordinate-hit-test-v1",
        stage: "parent-traversal",
        reason: "parent-exhausted",
        depth: 0,
        hitPid: 42,
        hitWindowId: 9002,
        hitIdentityStatus: "window-id-unresolved",
        trustedOverlayStatus: "indistinguishable-window",
        elementRole: "window",
        elementWindowId: 9002,
        secretAxText: "must-not-propagate",
        oversized: "x".repeat(1_000),
      },
    },
  });
  const manager = createComputerUseManager({
    nativeClient,
    overlayController: fakeOverlayController(),
  });
  await manager.startSession({
    app: "org.openai.codex",
    windowId: 123,
  });

  const state = await manager.act({ type: "click", x: 320, y: 240 });
  const trace = state.trace.at(-1);

  assert.equal(trace.status, "blocked");
  assert.equal(trace.policy.kind, "target-bound-action-unsupported");
  assert.equal(
    trace.evidence.limitation.code,
    "target-bound-action-unsupported",
  );
  assert.deepEqual(trace.evidence.coordinateHitTest, {
    version: "coordinate-hit-test-v1",
    stage: "parent-traversal",
    reason: "parent-exhausted",
    hitIdentityStatus: "window-id-unresolved",
    trustedOverlayStatus: "indistinguishable-window",
    elementRole: "window",
    depth: 0,
    hitPid: 42,
    hitWindowId: 9002,
    elementWindowId: 9002,
  });
});

test("coordinate click dispatches only through exact-window native Accessibility for frontmost and background targets", async () => {
  for (const targetVisibility of ["frontmost", "background"]) {
    const nativeClient = fakeNativeClient({ targetVisibility });
    const manager = createComputerUseManager({
      nativeClient,
      overlayController: fakeOverlayController(),
    });
    await manager.startSession({ app: "org.mozilla.firefox" });

    const state = await manager.act({ type: "click", x: 320, y: 240 });
    const trace = state.trace.at(-1);

    assert.equal(trace.status, "completed");
    assert.equal(trace.evidence.method, "accessibility-press");
    assert.equal(trace.evidence.dispatched, true);
    assert.equal(trace.visualProof.nativeExecution, "targetBoundAX");
    assert.equal(trace.visualProof.systemCursorMoved, false);
    assert.deepEqual(nativeClient.actions, [
      {
        type: "click",
        targetApp: "org.mozilla.firefox",
        targetPid: 42,
        targetWindowId: 123,
        x: 320,
        y: 240,
      },
    ]);
  }
});

test("coordinate click focuses Firefox-like writable AXComboBox controls in frontmost and background states", async () => {
  for (const targetVisibility of ["frontmost", "background"]) {
    const nativeClient = fakeNativeClient({
      targetVisibility,
      clickResult: {
        ok: true,
        method: "accessibility-focus",
        targetVisibility,
        point: { x: 320, y: 64 },
        matchStatus: "unique",
        matchedElement: {
          role: "AXComboBox",
          description: "Search or enter address",
          pressable: true,
          writable: true,
          bounds: { x: 120, y: 48, width: 500, height: 32 },
          center: { x: 370, y: 64 },
        },
        dispatched: true,
      },
    });
    const manager = createComputerUseManager({
      nativeClient,
      overlayController: fakeOverlayController(),
    });
    await manager.startSession({
      app: "org.mozilla.firefox",
      windowId: 123,
    });

    const state = await manager.act({ type: "click", x: 320, y: 64 });
    const trace = state.trace.at(-1);

    assert.equal(trace.status, "completed");
    assert.equal(trace.evidence.method, "accessibility-focus");
    assert.equal(trace.evidence.matchedElement.role, "AXComboBox");
    assert.equal(trace.evidence.matchedElement.pressable, true);
    assert.equal(trace.evidence.matchedElement.writable, true);
    assert.equal(trace.evidence.dispatched, true);
    assert.equal(nativeClient.actions[0].targetWindowId, 123);
  }
});

test("coordinate click preserves typed non-dispatch evidence for conflicting unknown AX roles", async () => {
  const nativeClient = fakeNativeClient({
    clickResult: {
      ok: false,
      method: "accessibility-coordinate-action",
      targetVisibility: "background",
      matchedElement: {
        role: "AXUnknown",
        pressable: true,
        writable: true,
      },
      dispatched: false,
      limitation: {
        code: "target-bound-action-unsupported",
        message:
          "The coordinate resolved to conflicting Accessibility capabilities on an unknown role.",
      },
    },
  });
  const manager = createComputerUseManager({
    nativeClient,
    overlayController: fakeOverlayController(),
  });
  await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  const state = await manager.act({ type: "click", x: 320, y: 240 });
  const trace = state.trace.at(-1);

  assert.equal(trace.status, "blocked");
  assert.equal(trace.policy.kind, "target-bound-action-unsupported");
  assert.equal(trace.evidence.dispatched, false);
  assert.equal(
    trace.evidence.limitation.code,
    "target-bound-action-unsupported",
  );
  assert.equal(nativeClient.actions.length, 1);
});

test("background coordinate click leaves the foreground application sentinel unchanged", async () => {
  const finder = {
    name: "Finder",
    bundleIdentifier: "com.apple.finder",
    processIdentifier: 7,
    window: {
      windowId: 700,
      title: "Foreground sentinel",
      position: { x: 0, y: 0 },
      size: { width: 800, height: 600 },
    },
  };
  const firefox = {
    name: "Firefox",
    bundleIdentifier: "org.mozilla.firefox",
    processIdentifier: 42,
    window: {
      windowId: 123,
      title: "Background browser",
      position: { x: 0, y: 0 },
      size: { width: 800, height: 600 },
    },
  };
  const nativeClient = fakeNativeClient({
    nativeActionTargetVisibility: "background",
    observations: [
      {
        activeApp: finder,
        frontmostApp: finder,
        targetApp: firefox,
        targetVisibility: "background",
      },
    ],
  });
  const manager = createComputerUseManager({
    nativeClient,
    overlayController: fakeOverlayController(),
  });
  await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  const state = await manager.act({ type: "click", x: 320, y: 240 });

  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.frontmostApp.bundleIdentifier, "com.apple.finder");
  assert.equal(
    state.observation.frontmostApp.window.title,
    "Foreground sentinel",
  );
  assert.equal(state.targetApp.bundleIdentifier, "org.mozilla.firefox");
});

test("legacy executionMode is rejected before observation or native dispatch", async () => {
  const nativeClient = fakeNativeClient();
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession();
  const observationsBefore = nativeClient.observePayloads.length;

  await assert.rejects(
    manager.act({ type: "key", key: "Tab", executionMode: "foreground" }),
    /executionMode is no longer supported/,
  );

  assert.equal(nativeClient.observePayloads.length, observationsBefore);
  assert.deepEqual(nativeClient.actions, []);
});

test("wait remains low-risk for background targets without native side effects", async () => {
  const nativeClient = fakeNativeClient({
    targetVisibility: "background",
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({ type: "pause", ms: 0 });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace[0].action.type, "wait");
  assert.equal(state.trace[0].status, "completed");
  assert.equal(state.trace[0].policy.kind, "low-risk");
  assert.equal(state.trace[0].policy.requiresConfirmation, false);
  assert.equal(state.trace[0].evidence.waitMs, 0);
});

test("keyboard input delegates to the verified native recipient gate", async () => {
  const nativeClient = fakeNativeClient();
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession();

  const state = await manager.act({ type: "key", key: "Tab" });

  assert.equal(nativeClient.actions.length, 1);
  assert.equal(nativeClient.actions[0].targetPid, 42);
  assert.equal(nativeClient.actions[0].targetWindowId, 123);
  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(
    state.trace.at(-1).evidence.dispatchMode,
    "verified-foreground-fallback",
  );
  assert.equal(state.trace.at(-1).evidence.dispatched, true);
});

test("confirmText query participates in high-risk confirmation", async () => {
  const nativeClient = fakeNativeClient();
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession();

  const state = await manager.act({
    type: "confirmText",
    query: "Delete account permanently",
  });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "blocked");
  assert.equal(state.trace.at(-1).policy.kind, "requires-confirmation");
  assert.equal(state.trace.at(-1).policy.riskLevel, "high");
});

test("policy keeps safe keyboard shortcuts available", () => {
  const safeShortcut = classifyComputerUseAction({
    type: "key",
    key: "t",
    modifiers: ["cmd"],
  });
  assert.equal(safeShortcut.kind, "side-effect");
  assert.equal(safeShortcut.allowed, true);
  assert.equal(safeShortcut.riskLevel, "medium");

  const riskyQuit = classifyComputerUseAction(
    normalizeAction({
      type: "key",
      key: "q",
      modifiers: ["command"],
    }),
  );
  assert.equal(riskyQuit.kind, "side-effect-warning");
  assert.equal(riskyQuit.allowed, true);
  assert.equal(riskyQuit.riskLevel, "high");
  assert.equal(riskyQuit.requiresConfirmation, false);

  const riskyClose = classifyComputerUseAction(
    normalizeAction({
      type: "hotkey",
      key: "w",
      modifiers: ["meta"],
    }),
  );
  assert.equal(riskyClose.kind, "side-effect-warning");
  assert.equal(riskyClose.allowed, true);
  assert.equal(riskyClose.riskLevel, "high");

  const findText = classifyComputerUseAction({
    type: "findText",
    text: "Open",
  });
  assert.equal(findText.kind, "low-risk");
  assert.equal(findText.requiresConfirmation, false);

  const sendPress = classifyComputerUseAction(
    normalizeAction({
      type: "pressText",
      text: "Send",
    }),
  );
  assert.equal(sendPress.kind, "side-effect");
  assert.equal(sendPress.riskLevel, "medium");

  const deletePress = classifyComputerUseAction(
    normalizeAction({
      type: "pressText",
      text: "Delete",
    }),
  );
  assert.equal(deletePress.kind, "side-effect-warning");
  assert.equal(deletePress.riskLevel, "high");
});

test("hotkey normalization accepts MCP and CLI-style shortcut shapes", () => {
  assert.deepEqual(
    normalizeAction({ type: "hotkey", key: "a", modifiers: ["cmd"] }),
    { type: "hotkey", key: "a", modifiers: ["cmd"] },
  );
  assert.deepEqual(normalizeAction({ type: "hotkey", key: "cmd+a" }), {
    type: "hotkey",
    key: "a",
    modifiers: ["cmd"],
  });
  assert.deepEqual(
    normalizeAction({ type: "hotkey", keys: ["command", "a"] }),
    {
      type: "hotkey",
      key: "a",
      modifiers: ["cmd"],
    },
  );
  assert.equal(
    classifyComputerUseAction(normalizeAction({ type: "hotkey", key: "cmd+q" }))
      .riskLevel,
    "high",
  );
  assert.throws(
    () => normalizeAction({ type: "hotkey", keys: [] }),
    /requires key/,
  );
});

       test("background target without window metadata does not inherit frontmost window", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder should not become target" },
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
        },
        targetVisibility: "background",
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });

  const state = await manager.startSession({
    app: "org.mozilla.firefox",
    includeScreenshotData: true,
  });

  assert.equal(
    state.frontmostApp.window.title,
    "Finder should not become target",
  );
  assert.equal(state.targetApp.bundleIdentifier, "org.mozilla.firefox");
  assert.equal(state.targetVisibility, "background");
  assert.equal(state.target.window, null);
  assert.equal(state.observation.perception.windowCrop, null);
  assert(
    state.observation.perception.limitations.some(
      (limitation) => limitation.code === "target-window-bounds-unavailable",
    ),
  );
});

test("actions are blocked until observe proves accessibility permission", async () => {
  const nativeClient = fakeNativeClient({ accessibilityTrusted: false });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession();

  const state = await manager.act({ type: "pressText", text: "Continue" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace[0].status, "blocked");
  assert.equal(state.trace[0].policy.kind, "needs-permission");
});

test("wait and agent cursor move do not require Accessibility permission", async () => {
  const nativeClient = fakeNativeClient({ accessibilityTrusted: false });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession();

  const waited = await manager.act({ type: "wait", ms: 0 });
  const moved = await manager.act({ type: "move", x: 10, y: 10 });

  assert.equal(waited.trace.at(-1).status, "completed");
  assert.equal(moved.trace.at(-1).status, "completed");
  assert.deepEqual(nativeClient.actions, []);
});

test("unknown Accessibility permission blocks side effects", async () => {
  const nativeClient = fakeNativeClient({ accessibilityTrusted: null });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession();

  const state = await manager.act({ type: "pressText", text: "Continue" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "blocked");
  assert.equal(state.trace.at(-1).policy.kind, "needs-permission");
});

test("target-bound semantic actions remain blocked by permission and explicit-window gates", async () => {
  for (const testCase of [
    {
      name: "denied permission",
      windowId: null,
      accessibilityTrusted: false,
      expectedPolicy: "needs-permission",
    },
    {
      name: "unknown permission",
      windowId: null,
      accessibilityTrusted: null,
      expectedPolicy: "needs-permission",
    },
    {
      name: "missing explicit window",
      windowId: 456,
      accessibilityTrusted: true,
      expectedPolicy: "target-window-mismatch",
    },
    {
      name: "bound window disappeared",
      windowId: null,
      accessibilityTrusted: true,
      expectedPolicy: "target-window-unavailable",
    },
    {
      name: "bound window minimized",
      windowId: 123,
      minimized: true,
      accessibilityTrusted: true,
      expectedPolicy: "target-window-unavailable",
    },
  ]) {
    const nativeClient = fakeNativeClient({
      observations: [
        {
          activeApp: {
            name: "Finder",
            bundleIdentifier: "com.apple.finder",
            processIdentifier: 43,
            window: {
              windowId: 999,
              position: { x: 0, y: 0 },
              size: { width: 800, height: 600 },
            },
          },
          targetApp: {
            name: "Target",
            bundleIdentifier: "target.app",
            processIdentifier: 42,
            window:
              testCase.windowId == null
                ? null
                : {
                    windowId: testCase.windowId,
                    minimized: testCase.minimized === true,
                    position: { x: 0, y: 0 },
                    size: { width: 800, height: 600 },
                  },
          },
          targetVisibility: "background",
          accessibilityTrusted: testCase.accessibilityTrusted,
        },
      ],
    });
    const manager = createComputerUseManager({ nativeClient });
    await manager.startSession({ app: "target.app", windowId: 123 });

    const state = await manager.act({
      type: "pressText",
      text: "Continue",
    });

    assert.deepEqual(
      nativeClient.actions,
      [],
      `${testCase.name} must not activate or dispatch native input`,
    );
    assert.equal(state.trace.at(-1).status, "blocked");
    assert.equal(state.trace.at(-1).policy.kind, testCase.expectedPolicy);
    assert.equal(
      state.trace.at(-1).audit.before.observationSequence,
      state.trace.at(-1).audit.dispatch.observationSequence,
    );
  }
});

test("permission gate preserves semantic action risk metadata", async () => {
  const nativeClient = fakeNativeClient({ accessibilityTrusted: false });
  const manager = createComputerUseManager({
    nativeClient,
    safety: { confirmRisk: "high" },
  });
  await manager.startSession();

  const state = await manager.act({
    type: "pressText",
    text: "Delete",
  });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace[0].status, "blocked");
  assert.equal(state.trace[0].policy.kind, "needs-permission");
  assert.equal(state.trace[0].policy.riskLevel, "high");
  assert.equal(state.trace[0].policy.requiresConfirmation, true);
  assert.equal(state.trace[0].policy.confirmationSatisfied, true);
  assert.equal(state.trace[0].audit.riskLevel, "high");
  assert.equal(
    state.trace[0].audit.riskCategories.includes("sensitive-or-destructive"),
    true,
  );
  assert.equal(state.trace[0].audit.completion.status, "blocked");
});

test("actions without a prior observation first preflight observe the desktop", async () => {
  const nativeClient = fakeNativeClient();
  const manager = createComputerUseManager({ nativeClient });

  const state = await manager.act({ type: "move", x: 10, y: 10 });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace[0].status, "completed");
  assert.equal(state.trace[0].policy.kind, "low-risk");
  assert.equal(state.observation.sequence, 2);
});

test("explicit target window id is preserved and forwarded to native observe", async () => {
  const nativeClient = fakeNativeClient();
  const manager = createComputerUseManager({ nativeClient });

  const state = await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  assert.equal(state.target.windowId, 123);
  assert.equal(nativeClient.observePayloads[0].targetWindowId, 123);
});

test("stale explicit target window id blocks instead of using another window", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 456,
            title: "Different window",
            position: { x: 0, y: 0 },
            size: { width: 800, height: 600 },
          },
        },
        targetVisibility: "frontmost",
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  const state = await manager.act({
    type: "pressText",
    text: "Continue",
  });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "blocked");
  assert.equal(state.trace.at(-1).policy.kind, "target-window-mismatch");
  assert.match(state.trace.at(-1).policy.reason, /refusing to use a ranked fallback/);
});

test("app-only sessions bind the first exact window and block every AX action after a same-app window switch", async () => {
  const windowObservation = (windowId) => {
    const app = {
      name: "Firefox",
      bundleIdentifier: "org.mozilla.firefox",
      processIdentifier: 42,
      window: {
        windowId,
        title: `Window ${windowId}`,
        position: { x: 0, y: 0 },
        size: { width: 800, height: 600 },
      },
    };
    return {
      activeApp: app,
      frontmostApp: app,
      targetApp: app,
      targetVisibility: "frontmost",
      perception: {
        accessibilityElements: [
          axPressableButton("Continue"),
          axTextField("Search"),
        ],
      },
    };
  };
  const actions = [
    { type: "click", x: 120, y: 105 },
    { type: "clickText", text: "Continue" },
    { type: "pressText", text: "Continue" },
    { type: "setText", query: "Search", text: "draft" },
    { type: "confirmText", query: "Search" },
  ];

  for (const action of actions) {
    const nativeClient = fakeNativeClient({
      observations: [windowObservation(123), windowObservation(456)],
    });
    const manager = createComputerUseManager({ nativeClient });
    const started = await manager.startSession({
      app: "org.mozilla.firefox",
    });
    assert.equal(started.target.windowId, 123);

    const state = await manager.act(action);

    assert.equal(nativeClient.observePayloads.at(-1).targetWindowId, 123);
    assert.deepEqual(nativeClient.actions, []);
    assert.equal(state.trace.at(-1).status, "blocked");
    assert.equal(state.trace.at(-1).policy.kind, "target-window-mismatch");
  }
});

test("all target-bound actions fail closed when observation has no exact window id", async () => {
  const actions = [
    { type: "click", x: 120, y: 105 },
    { type: "clickText", text: "Continue" },
    { type: "pressText", text: "Continue" },
    { type: "setText", query: "Search", text: "draft" },
    { type: "confirmText", query: "Search" },
  ];
  for (const action of actions) {
    const app = {
      name: "Firefox",
      bundleIdentifier: "org.mozilla.firefox",
      processIdentifier: 42,
      window: {
        title: "Unmapped AX window",
        position: { x: 0, y: 0 },
        size: { width: 800, height: 600 },
      },
    };
    const nativeClient = fakeNativeClient({
      observations: [
        {
          activeApp: app,
          frontmostApp: app,
          targetApp: app,
          targetVisibility: "frontmost",
          perception: {
            accessibilityElements: [
              axPressableButton("Continue"),
              axTextField("Search"),
            ],
          },
        },
      ],
    });
    const manager = createComputerUseManager({ nativeClient });
    const started = await manager.startSession({ app: "org.mozilla.firefox" });

    const state = await manager.act(action);

    assert.equal(started.target.windowId, null);
    assert.equal(state.trace.at(-1).status, "blocked");
    assert.equal(state.trace.at(-1).policy.kind, "target-window-unavailable");
    assert.deepEqual(nativeClient.actions, []);
  }
});

test("stale explicit window does not block wait or agent cursor move", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 456,
            title: "Different window",
            position: { x: 0, y: 0 },
            size: { width: 800, height: 600 },
          },
        },
        targetVisibility: "frontmost",
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  const waited = await manager.act({ type: "wait", ms: 0 });
  const moved = await manager.act({ type: "move", x: 20, y: 30 });

  assert.equal(waited.trace.at(-1).status, "completed");
  assert.equal(moved.trace.at(-1).status, "completed");
  assert.deepEqual(nativeClient.actions, []);
});

test("target-bound semantic actions without an explicit target bind to the observed frontmost app", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            title: "Firefox",
            position: { x: 0, y: 0 },
            size: { width: 800, height: 600 },
          },
        },
        perception: {
          accessibilityElements: [axPressableButton("Continue")],
        },
      },
      {
        activeApp: {
          name: "Safari",
          bundleIdentifier: "com.apple.Safari",
          processIdentifier: 43,
          window: {
            windowId: 456,
            title: "Safari",
            position: { x: 0, y: 0 },
            size: { width: 800, height: 600 },
          },
        },
        perception: {
          accessibilityElements: [axPressableButton("Continue")],
        },
      },
    ],
  });
  const manager = createComputerUseManager({
    nativeClient,
    overlayController: fakeOverlayController(),
  });

  const state = await manager.act({
    type: "pressText",
    text: "Continue",
  });

  assert.deepEqual(nativeClient.actions, [
    {
      type: "pressText",
      targetApp: "org.mozilla.firefox",
      targetWindowId: 123,
      text: "Continue",
    },
  ]);
  assert.equal(state.trace[0].status, "completed");
  assert.equal(state.trace[0].policy.kind, "side-effect");
  assert.equal(state.trace[0].observationSequence, 1);
  assert.equal(state.target.app, "org.mozilla.firefox");
  assert.equal(state.frontmostApp.bundleIdentifier, "com.apple.Safari");
  assert.equal(state.targetVisibility, "unknown");
});

test("stop and cleanup destroy the agent cursor overlay", async () => {
  const createManagerWithProof = async () => {
    const nativeClient = fakeNativeClient({
      observations: [
        {
          targetVisibility: "frontmost",
          perception: {
            accessibilityElements: [axPressableButton("Send")],
          },
        },
      ],
    });
    const overlayController = fakeOverlayController();
    const manager = createComputerUseManager({
      nativeClient,
      overlayController,
    });
    await manager.startSession();
    const acted = await manager.act({ type: "pressText", text: "Send" });
    assert.equal(acted.overlay.visible, true);
    assert.notEqual(acted.lastVisualProof, null);
    return {
      manager,
      overlayController,
      completedTrace: completedTraceSnapshot(acted),
    };
  };

  const stoppedCase = await createManagerWithProof();
  const stopped = await stoppedCase.manager.stopSession();
  assert.equal(stopped.status, "stopped");
  assertVisualStateCleared(stopped, /stopped/);
  assertCompletedTracePreserved(stopped, stoppedCase.completedTrace);
  assert.equal(stoppedCase.overlayController.destroyed, 1);
  assert.equal(
    stoppedCase.overlayController.destroys[0].ownerId,
    stopped.id,
  );

  const cleanupCase = await createManagerWithProof();
  await cleanupCase.manager.cleanup();
  const cleaned = cleanupCase.manager.state();
  assert.equal(cleaned.status, "stopped");
  assertVisualStateCleared(cleaned, /stopped/);
  assertCompletedTracePreserved(cleaned, cleanupCase.completedTrace);
  assert.equal(cleanupCase.overlayController.destroyed, 1);
  assert.equal(
    cleanupCase.overlayController.destroys[0].ownerId,
    cleaned.id,
  );
});

test("observation failure retains the host and persistent logical cursor", async () => {
  const nativeClient = fakeNativeClient({
    failObserveAt: 4,
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession();
  const acted = await manager.act({ type: "pressText", text: "Send" });
  assert.equal(acted.overlay.visible, true);
  const updateCount = overlayController.updates.length;
  const completedTrace = completedTraceSnapshot(acted);

  const failed = await manager.observe("manual");

  assert.equal(failed.status, "error");
  assert.equal(failed.error.phase, "observe");
  assert.deepEqual(failed.overlay, acted.overlay);
  assert.deepEqual(failed.agentCursor, acted.agentCursor);
  assert.deepEqual(failed.lastVisualProof, acted.lastVisualProof);
  assertCompletedTracePreserved(failed, completedTrace);
  assert.equal(overlayController.updates.length, updateCount);
  assert.equal(overlayController.destroyed, 0);
});

test("post-action observation failure preserves completed action evidence", async () => {
  const nativeClient = fakeNativeClient({
    failObserveAt: 3,
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({
    nativeClient,
    overlayController,
    clock: () => 1_000,
  });
  await manager.startSession();

  const state = await manager.act({ type: "pressText", text: "Send" });

  const trace = state.trace[0];
  assert.equal(state.status, "error");
  assert.equal(state.error.phase, "observe");
  assert.equal(state.trace.length, 1);
  assert.equal(trace.status, "completed");
  assert.equal(trace.completedAtMs, 1_000);
  assert.equal(trace.policy.kind, "side-effect");
  assert.equal(trace.initialObservation.observationSequence, 1);
  assert.equal(trace.audit.before.observationSequence, 2);
  assert.equal(trace.audit.dispatch.observationSequence, 2);
  assert.equal(trace.audit.after.observationSequence, 2);
  assert.equal(trace.visualProof.proofStatus, "completed");
  assert.equal(trace.evidence.visualProof.proofStatus, "completed");
  assert.equal(
    trace.evidence.visualProof.matchedElement.title,
    trace.visualProof.matchedElement.title,
  );
  assert.deepEqual(trace.audit.completion, {
    status: "completed",
    completedAtMs: 1_000,
    actionEvidence: {
      source: "native-bridge",
      ok: true,
      method: "accessibility-press",
      matchStatus: "unique",
      targetVisibility: "frontmost",
      dispatchAttempted: true,
      dispatched: true,
      error: null,
      visualProof: {
        visualization: "targetBound",
        visualAction: "press",
        nativeExecution: "targetBoundAX",
        targetVisibility: "frontmost",
        method: "target-bound-overlay",
        proofStatus: "completed",
        logicalMovement: "completed",
        overlayPublication: "window-bound",
        nativeDispatch: "completed",
        systemCursorMoved: false,
        backgroundDesktopOverlaySuppressed: false,
      },
    },
    afterObservationSequence: 2,
  });
  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["pressText"],
  );
  assert.equal(state.overlay.visible, true);
  assert.notEqual(state.agentCursor, null);
  assert.notEqual(state.lastVisualProof, null);
  assert.equal(
    overlayController.updates.filter(
      (update) => update.targetVisibility === "hidden",
    ).length,
    0,
  );
  assert.equal(overlayController.destroyed, 0);
});

test("pre-action observation failure retains the host and completed persistent cursor", async () => {
  const nativeClient = fakeNativeClient({
    failObserveAt: 4,
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({
    nativeClient,
    overlayController,
    clock: () => 1_000,
  });
  await manager.startSession();
  const acted = await manager.act({ type: "pressText", text: "Send" });
  assert.equal(acted.overlay.visible, true);
  const updateCount = overlayController.updates.length;
  const completedTrace = completedTraceSnapshot(acted);

  const failed = await manager.act({ type: "pressText", text: "Send" });

  const failedTrace = failed.trace.at(-1);
  assert.equal(failedTrace.status, "failed");
  assert.equal(failedTrace.error, "Native observe 4 failed");
  assert.equal(failedTrace.completedAtMs, 1_000);
  assert.equal(failedTrace.initialObservation.observationSequence, 3);
  assert.equal(failedTrace.audit.before.observationSequence, 3);
  assert.equal(failedTrace.audit.after.observationSequence, 3);
  assert.deepEqual(failedTrace.audit.completion, {
    status: "failed",
    completedAtMs: 1_000,
    actionEvidence: {
      source: "perception",
      ok: false,
      method: null,
      matchStatus: null,
      targetVisibility: null,
      dispatchAttempted: false,
      dispatched: null,
      error: null,
      visualProof: null,
    },
    afterObservationSequence: 3,
  });
  assert.equal(failed.error.phase, "pre-action");
  assert.deepEqual(failed.overlay, acted.overlay);
  assert.deepEqual(failed.agentCursor, acted.agentCursor);
  assert.deepEqual(failed.lastVisualProof, acted.lastVisualProof);
  assertCompletedTracePreserved(failed, completedTrace);
  assert.equal(overlayController.updates.length, updateCount);
  assert.equal(overlayController.destroyed, 0);
});

for (const failureCase of [
  {
    type: "clickText",
    action: { type: "clickText", text: "Open" },
    element: axPressableButton("Open"),
    nativeType: "pressText",
    actionEvidence: {
      source: "native-bridge",
      ok: false,
      method: "accessibility-text-match",
      matchStatus: "unique",
      targetVisibility: null,
      compiledAction: null,
      dispatchAttempted: true,
      dispatched: null,
      error: "clickText native dispatch failed",
      visualProof: {
        visualization: "targetBound",
        visualAction: "press",
        nativeExecution: "targetBoundAX",
        targetVisibility: "frontmost",
        method: "target-bound-overlay",
        proofStatus: "failed",
        logicalMovement: "completed",
        overlayPublication: "window-bound",
        nativeDispatch: "failed",
        systemCursorMoved: false,
        backgroundDesktopOverlaySuppressed: false,
      },
    },
  },
  {
    type: "setText",
    action: { type: "setText", query: "Search", text: "hello" },
    element: axTextField("Search"),
    nativeType: "setText",
    actionEvidence: {
      source: "native-bridge",
      ok: false,
      method: "accessibility-text-match",
      matchStatus: "unique",
      targetVisibility: "frontmost",
      characterCount: 5,
      dispatchAttempted: true,
      dispatched: null,
      error: "setText native dispatch failed",
      visualProof: {
        visualization: "targetBound",
        visualAction: "type",
        nativeExecution: "targetBoundAX",
        targetVisibility: "frontmost",
        method: "target-bound-overlay",
        proofStatus: "failed",
        logicalMovement: "completed",
        overlayPublication: "window-bound",
        nativeDispatch: "failed",
        systemCursorMoved: false,
        backgroundDesktopOverlaySuppressed: false,
      },
    },
  },
  {
    type: "pressText",
    action: { type: "pressText", text: "Send" },
    element: axPressableButton("Send"),
    nativeType: "pressText",
    actionEvidence: {
      source: "native-bridge",
      ok: false,
      method: "accessibility-text-match",
      matchStatus: "unique",
      targetVisibility: "frontmost",
      dispatchAttempted: true,
      dispatched: null,
      error: "pressText native dispatch failed",
      visualProof: {
        visualization: "targetBound",
        visualAction: "press",
        nativeExecution: "targetBoundAX",
        targetVisibility: "frontmost",
        method: "target-bound-overlay",
        proofStatus: "failed",
        logicalMovement: "completed",
        overlayPublication: "window-bound",
        nativeDispatch: "failed",
        systemCursorMoved: false,
        backgroundDesktopOverlaySuppressed: false,
      },
    },
  },
]) {
  test(`${failureCase.type} native failure retains its dedicated audit summary`, async () => {
    const nativeClient = fakeNativeClient({
      observations: [
        {
          targetVisibility: "frontmost",
          perception: {
            accessibilityElements: [failureCase.element],
          },
        },
      ],
      async act() {
        throw new Error(`${failureCase.type} native dispatch failed`);
      },
    });
    const overlayController = fakeOverlayController();
    const manager = createComputerUseManager({
      nativeClient,
      overlayController,
      clock: () => 1_000,
    });
    await manager.startSession({ app: "Firefox" });

    const state = await manager.act(failureCase.action);

    const trace = state.trace[0];
    assert.equal(trace.status, "failed");
    assert.equal(
      trace.error,
      `${failureCase.type} native dispatch failed`,
    );
    assert.equal(trace.evidence.ok, false);
    assert.equal(trace.evidence.dispatchAttempted, true);
    assert.equal(trace.evidence.dispatched, null);
    assert.equal(
      trace.evidence.error,
      `${failureCase.type} native dispatch failed`,
    );
    assert.deepEqual(trace.audit.completion, {
      status: "failed",
      completedAtMs: 1_000,
      actionEvidence: failureCase.actionEvidence,
      afterObservationSequence: 2,
    });
    assert.deepEqual(
      nativeClient.actions.map((action) => action.type),
      [failureCase.nativeType],
    );
    assert.equal(state.error.phase, "action");
    assert.equal(state.overlay.visible, true);
    assert.notEqual(state.agentCursor, null);
    assert.ok(state.pointerPath.length >= 2);
    assert.equal(state.lastVisualProof.proofStatus, "failed");
    assert.equal(state.lastVisualProof.logicalMovement, "completed");
    assert.equal(state.lastVisualProof.overlayPublication, "window-bound");
    assert.equal(state.lastVisualProof.nativeDispatch, "failed");
    assert.match(state.lastVisualProof.error, /native dispatch failed/);
    assert.equal(overlayController.destroyed, 0);
  });
}

test("action failure replaces the current proof while preserving the cursor", async () => {
  const nativeClient = fakeNativeClient({
    failActionType: "confirmText",
    observations: [
      {
        targetVisibility: "frontmost",
        perception: {
          accessibilityElements: [
            axPressableButton("Send"),
            axTextField("Search"),
          ],
        },
      },
    ],
  });
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({
    nativeClient,
    overlayController,
    clock: () => 1_000,
  });
  await manager.startSession();
  const acted = await manager.act({ type: "pressText", text: "Send" });
  assert.equal(acted.overlay.visible, true);
  const completedTrace = completedTraceSnapshot(acted);

  const failed = await manager.act({
    type: "confirmText",
    query: "Search",
  });

  const failedTrace = failed.trace.at(-1);
  assert.equal(failedTrace.status, "failed");
  assert.equal(failedTrace.error, "Native confirmText failed");
  assert.equal(failedTrace.completedAtMs, 1_000);
  assert.equal(failedTrace.initialObservation.observationSequence, 3);
  assert.equal(failedTrace.audit.before.observationSequence, 4);
  assert.equal(failedTrace.audit.dispatch.observationSequence, 4);
  assert.equal(failedTrace.audit.after.observationSequence, 4);
  assert.equal(failedTrace.evidence.matchStatus, "unique");
  assert.equal(failedTrace.evidence.ok, false);
  assert.equal(failedTrace.evidence.dispatchAttempted, true);
  assert.equal(failedTrace.evidence.dispatched, null);
  assert.equal(failedTrace.evidence.error, "Native confirmText failed");
  assert.deepEqual(failedTrace.audit.completion, {
    status: "failed",
    completedAtMs: 1_000,
    actionEvidence: {
      source: "native-bridge",
      ok: false,
      method: "accessibility-text-match",
      dispatchAttempted: true,
      dispatched: null,
      error: "Native confirmText failed",
      visualProof: {
        visualization: "targetBound",
        visualAction: "confirm",
        nativeExecution: "targetBoundAX",
        targetVisibility: "frontmost",
        method: "target-bound-overlay",
        proofStatus: "failed",
        logicalMovement: "completed",
        overlayPublication: "window-bound",
        nativeDispatch: "failed",
        systemCursorMoved: false,
        backgroundDesktopOverlaySuppressed: false,
      },
    },
    afterObservationSequence: 4,
  });
  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["pressText", "confirmText"],
  );
  assert.equal(failed.error.phase, "action");
  assert.equal(failed.overlay.visible, true);
  assert.notEqual(failed.agentCursor, null);
  assert.ok(failed.pointerPath.length >= 2);
  assert.equal(failed.lastVisualProof.proofStatus, "failed");
  assert.equal(failed.lastVisualProof.logicalMovement, "completed");
  assert.equal(failed.lastVisualProof.overlayPublication, "window-bound");
  assert.equal(failed.lastVisualProof.nativeDispatch, "failed");
  assert.match(failed.lastVisualProof.error, /Native confirmText failed/);
  assertCompletedTracePreserved(failed, completedTrace);
  assert.equal(overlayController.destroyed, 0);
});

test("agent cursor path samples are bounded and end at the destination", () => {
  const samples = buildAgentCursorPath(
    { x: 0, y: 0 },
    { x: 100, y: 50 },
    { steps: 6, atMs: 1000, source: "move" },
  );

  assert.equal(samples.length, 6);
  assert.deepEqual(samples[0], { x: 0, y: 0, atMs: 1000, source: "move" });
  assert.equal(samples.at(-1).x, 100);
  assert.equal(samples.at(-1).y, 50);
});

test("native screenshot cache removes the previous observe evidence", async () => {
  const removed = [];
  let count = 0;
  const client = createMacNativeComputerUseClientWithAdapters({
    scriptPath: "/tmp/native.swift",
    tmpDir: "/tmp",
    async runNative() {
      return {
        cursor: { x: 1, y: 2 },
        activeApp: null,
        accessibilityTrusted: true,
      };
    },
    async screenshotCapture() {
      count += 1;
      return {
        path: `/tmp/screen-${count}.png`,
        mimeType: "image/png",
        byteSize: 1,
        dataUrl: "data:image/png;base64,AA==",
      };
    },
    async removeFile(file) {
      removed.push(file);
    },
  });

  await client.observe({ includeScreenshotData: true });
  await client.observe({ includeScreenshotData: true });
  await client.cleanup();

  assert.deepEqual(removed, ["/tmp/screen-1.png", "/tmp/screen-2.png"]);
});

test("native adapter skips screenshot capture by default and uses preflight permission status", async () => {
  const nativeCalls = [];
  let screenshotCount = 0;
  const client = createMacNativeComputerUseClientWithAdapters({
    executablePath: "/helper/Contents/MacOS/Root Worker Computer Use",
    tmpDir: "/tmp",
    async runNative(targetPath, command, payload) {
      nativeCalls.push({ targetPath, command, payload });
      if (command === "permissionsStatus") {
        return {
          accessibilityTrusted: true,
          screenRecording: "granted",
        };
      }
      return {
        accessibilityTrusted: true,
        cursor: { x: 1, y: 2 },
      };
    },
    async screenshotCapture() {
      screenshotCount += 1;
      return {
        path: "/tmp/should-not-exist.png",
        mimeType: "image/png",
        byteSize: 1,
        dataUrl: "data:image/png;base64,AA==",
      };
    },
    async removeFile() {},
  });

  const observed = await client.observe();
  const permissions = await client.permissionsStatus();

  assert.equal(screenshotCount, 0);
  assert.equal(observed.screenshot, undefined);
  assert.deepEqual(permissions, {
    accessibilityTrusted: true,
    screenRecording: "granted",
  });
  assert.deepEqual(
    nativeCalls.map(({ command }) => command),
    ["observe", "permissionsStatus"],
  );
});

test("native adapter captures background target window by window id", async () => {
  const captureTargets = [];
  const client = createMacNativeComputerUseClientWithAdapters({
    scriptPath: "/tmp/native.swift",
    tmpDir: "/tmp",
    async runNative() {
      return {
        cursor: { x: 1, y: 2 },
        activeApp: null,
        targetVisibility: "background",
        targetApp: {
          window: {
            windowId: 123,
            position: { x: 10, y: 20 },
            size: { width: 300, height: 200 },
          },
        },
        perception: {
          windowCrop: {
            bounds: { x: 10, y: 20, width: 300, height: 200 },
          },
        },
        accessibilityTrusted: true,
      };
    },
    async screenshotCapture(_root, target = null) {
      captureTargets.push(target);
      return {
        path: `/tmp/screen-${captureTargets.length}.png`,
        mimeType: "image/png",
        byteSize: 1,
        dataUrl: "data:image/png;base64,AA==",
      };
    },
    async removeFile() {},
  });

  const observed = await client.observe({
    includePerception: true,
    includeScreenshotData: true,
  });

  assert.deepEqual(captureTargets, [null, { windowId: 123 }]);
  assert.equal(
    observed.perception.windowCrop.screenshot.path,
    "/tmp/screen-2.png",
  );
});

test("native adapter does not crop a fallback window when explicit window is missing", async () => {
  const captureTargets = [];
  const client = createMacNativeComputerUseClientWithAdapters({
    scriptPath: "/tmp/native.swift",
    tmpDir: "/tmp",
    async runNative() {
      return {
        cursor: { x: 1, y: 2 },
        targetWindowId: 999,
        targetVisibility: "frontmost",
        targetApp: {
          windowSelection: {
            source: "explicit-window-id",
            status: "not-found",
            explicitWindowId: 999,
          },
        },
        frontmostApp: {
          window: {
            windowId: 123,
            position: { x: 10, y: 20 },
            size: { width: 300, height: 200 },
          },
        },
        perception: {
          limitations: [
            {
              code: "explicit-target-window-unavailable",
              message: "Explicit target window is unavailable.",
            },
          ],
        },
        accessibilityTrusted: true,
      };
    },
    async screenshotCapture(_root, target = null) {
      captureTargets.push(target);
      return {
        path: `/tmp/screen-${captureTargets.length}.png`,
        mimeType: "image/png",
        byteSize: 1,
        dataUrl: "data:image/png;base64,AA==",
      };
    },
    async removeFile() {},
  });

  const observed = await client.observe({
    includePerception: true,
    includeScreenshotData: true,
    targetWindowId: 999,
  });

  assert.deepEqual(captureTargets, [null]);
  assert.equal(observed.perception.windowCrop?.screenshot, undefined);
});

test("background target window capture failure keeps observe with typed limitation", async () => {
  const captureTargets = [];
  const client = createMacNativeComputerUseClientWithAdapters({
    scriptPath: "/tmp/native.swift",
    tmpDir: "/tmp",
    async runNative() {
      return {
        cursor: { x: 1, y: 2 },
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
        },
        targetVisibility: "background",
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 123,
            position: { x: 10, y: 20 },
            size: { width: 300, height: 200 },
          },
        },
        perception: {
          windowCrop: {
            bounds: { x: 10, y: 20, width: 300, height: 200 },
          },
          accessibilityElements: [
            {
              role: "AXTextField",
              title: "Search",
              writable: true,
              bounds: { x: 20, y: 30, width: 120, height: 30 },
              center: { x: 80, y: 45 },
            },
          ],
        },
        accessibilityTrusted: true,
      };
    },
    async screenshotCapture(_root, target = null) {
      captureTargets.push(target);
      if (target) {
        throw new Error("window capture failed");
      }
      return {
        path: "/tmp/screen-1.png",
        mimeType: "image/png",
        byteSize: 1,
        dataUrl: "data:image/png;base64,AA==",
      };
    },
    async removeFile() {},
  });
  const manager = createComputerUseManager({
    nativeClient: client,
    includeScreenshotData: true,
  });

  const state = await manager.startSession({
    app: "org.mozilla.firefox",
    includeScreenshotData: true,
  });

  assert.deepEqual(captureTargets, [null, { windowId: 123 }]);
  assert.equal(state.observation.perception.windowCrop.screenshot, null);
  assert.equal(state.observation.perception.accessibilityElements.length, 1);
  assert(
    state.observation.perception.limitations.some(
      (limitation) =>
        limitation.code === "background-window-capture-unavailable",
    ),
  );
});

test("native observe failure does not capture a screenshot", async () => {
  const removed = [];
  let screenshotCount = 0;
  const client = createMacNativeComputerUseClientWithAdapters({
    scriptPath: "/tmp/native.swift",
    tmpDir: "/tmp",
    async runNative() {
      throw new Error("native observe failed");
    },
    async screenshotCapture() {
      screenshotCount += 1;
      return {
        path: "/tmp/screen-failed.png",
        mimeType: "image/png",
        byteSize: 1,
        dataUrl: "data:image/png;base64,AA==",
      };
    },
    async removeFile(file) {
      removed.push(file);
    },
  });

  await assert.rejects(
    () => client.observe({ includeScreenshotData: true }),
    /native observe failed/,
  );

  assert.equal(screenshotCount, 0);
  assert.deepEqual(removed, []);
});

test("mac native script resolver prefers packaged resource file", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-resource-"));
  try {
    const resourcesPath = path.join(root, "Resources");
    const resourceScript = path.join(
      resourcesPath,
      "native",
      "computerUseMacNative.swift",
    );
    fs.mkdirSync(path.dirname(resourceScript), { recursive: true });
    fs.writeFileSync(resourceScript, "// bridge");

    assert.equal(
      resolveMacNativeComputerUseScriptPath({
        resourcesPath,
        sourceDirectory: "/repo/apps/root-worker-prototype/electron",
      }),
      resourceScript,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native script resolver falls back to source tree path", () => {
  assert.equal(
    resolveMacNativeComputerUseScriptPath({
      resourcesPath: "/missing/Resources",
      sourceDirectory: "/repo/apps/root-worker-prototype/electron",
      fileExists: () => false,
    }),
    path.join(
      "/repo/apps/root-worker-prototype/electron",
      "computerUseMacNative.swift",
    ),
  );
});

test("mac native backend resolver prefers packaged native helper executable", () => {
  const helperBundlePath =
    "/Applications/Morpheus.app/Contents/Resources/computer-use-helper/Root Worker Computer Use.app";
  const executablePath = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );

  assert.equal(
    resolveMacNativeComputerUseExecutablePath({
      helperBundlePath,
      isExecutable: (targetPath) => targetPath === executablePath,
    }),
    executablePath,
  );
  assert.deepEqual(
    resolveMacNativeComputerUseBackend({
      helperBundlePath,
      isExecutable: (targetPath) => targetPath === executablePath,
      sourceDirectory: "/repo/apps/root-worker-prototype/electron",
    }),
    {
      mode: "packaged-native-helper-executable",
      executablePath,
      invocationMode: "launchservices-service-socket",
      scriptPath: null,
    },
  );
});

test("mac native backend resolver keeps legacy nested helper as fallback", () => {
  const helperBundlePath =
    "/Applications/Morpheus.app/Contents/Resources/computer-use-helper/Root Worker Computer Use.app";
  const executablePath = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "morpheus-computer-use-native",
  );

  assert.equal(
    resolveMacNativeComputerUseExecutablePath({
      helperBundlePath,
      isExecutable: (targetPath) => targetPath === executablePath,
    }),
    executablePath,
  );
});

test("mac native backend resolver falls back when env executable is missing", () => {
  assert.deepEqual(
    resolveMacNativeComputerUseBackend({
      executablePath: "/missing/morpheus-computer-use-native",
      resourcesPath: "/missing/Resources",
      sourceDirectory: "/repo/apps/root-worker-prototype/electron",
      isExecutable: () => false,
      fileExists: () => false,
    }),
    {
      mode: "delegated-swift-script",
      executablePath: null,
      invocationMode: "direct-exec",
      scriptPath: path.join(
        "/repo/apps/root-worker-prototype/electron",
        "computerUseMacNative.swift",
      ),
    },
  );
});

test("mac native backend resolver keeps delegated Swift fallback honest", () => {
  assert.deepEqual(
    resolveMacNativeComputerUseBackend({
      resourcesPath: "/missing/Resources",
      sourceDirectory: "/repo/apps/root-worker-prototype/electron",
      fileExists: () => false,
      isExecutable: () => false,
    }),
    {
      mode: "delegated-swift-script",
      executablePath: null,
      invocationMode: "direct-exec",
      scriptPath: path.join(
        "/repo/apps/root-worker-prototype/electron",
        "computerUseMacNative.swift",
      ),
    },
  );
});

test("mac native executable adapter uses native helper for observe and screenshots", async () => {
  const nativeCalls = [];
  const screenshotCalls = [];
  const client = createMacNativeComputerUseClientWithAdapters({
    executablePath: "/helper/Contents/MacOS/Root Worker Computer Use",
    tmpDir: "/tmp",
    async runNative(targetPath, command, payload) {
      nativeCalls.push({ targetPath, command, payload });
      return {
        accessibilityTrusted: true,
        cursor: { x: 1, y: 2 },
        frontmostApp: { name: "Finder" },
        targetVisibility: "frontmost",
      };
    },
    async screenshotCapture(root, bounds, executablePath) {
      screenshotCalls.push({ root, bounds, executablePath });
      return {
        path: `/tmp/screen-${screenshotCalls.length}.png`,
        mimeType: "image/png",
        byteSize: 1,
        dataUrl: "data:image/png;base64,AA==",
      };
    },
    async removeFile() {},
  });

  await client.observe({ includeScreenshotData: true });

  assert.deepEqual(nativeCalls, [
    {
      targetPath: "/helper/Contents/MacOS/Root Worker Computer Use",
      command: "observe",
      payload: { includeScreenshotData: true },
    },
  ]);
  assert.deepEqual(screenshotCalls, [
    {
      root: "/tmp",
      bounds: null,
      executablePath: "/helper/Contents/MacOS/Root Worker Computer Use",
    },
  ]);
});

test("mac native app-host runner launches bundle with IPC request and response", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-app-host-"));
  try {
    const executablePath = path.join(
      root,
      "Root Worker Computer Use.app",
      "Contents",
      "MacOS",
      "Root Worker Computer Use",
    );
    const launches = [];
    const result = await runNativeComputerUseAppHost(
      executablePath,
      "observe",
      { includePerception: true },
      {
        root,
        async launchAppHost({ bundlePath, requestPath, responsePath }) {
          launches.push({ bundlePath, requestPath, responsePath });
          const request = JSON.parse(fs.readFileSync(requestPath, "utf8"));
          assert.deepEqual(request, {
            command: "observe",
            payload: { includePerception: true },
          });
          fs.writeFileSync(
            responsePath,
            JSON.stringify({
              ok: true,
              accessibilityTrusted: true,
              targetVisibility: "frontmost",
            }),
          );
        },
      },
    );

    assert.deepEqual(result, {
      accessibilityTrusted: true,
      targetVisibility: "frontmost",
    });
    assert.equal(launches.length, 1);
    assert.equal(
      launches[0].bundlePath,
      path.join(root, "Root Worker Computer Use.app"),
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native app-host runner propagates native action failures", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-app-host-"));
  try {
    const executablePath = path.join(
      root,
      "Root Worker Computer Use.app",
      "Contents",
      "MacOS",
      "Root Worker Computer Use",
    );
    await assert.rejects(
      () =>
        runNativeComputerUseAppHost(
          executablePath,
          "click",
          { x: 1, y: 2 },
          {
            root,
            async launchAppHost({ requestPath, responsePath }) {
              const request = JSON.parse(fs.readFileSync(requestPath, "utf8"));
              assert.deepEqual(request, {
                command: "click",
                payload: { x: 1, y: 2 },
              });
              fs.writeFileSync(
                responsePath,
                JSON.stringify({ ok: false, error: "blocked by test" }),
              );
            },
          },
        ),
      /blocked by test/,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native executable and app-host preserve typed non-dispatched match failures", async () => {
  const typedFailure = {
    ok: false,
    method: "accessibility-set-value",
    query: "Search",
    matchStatus: "none",
    candidates: [
      {
        role: "AXTextField",
        title: "Search",
        writable: true,
        bounds: { x: 20, y: 90, width: 240, height: 30 },
      },
    ],
    dispatched: false,
    error: "Observed AX candidate selector no longer matched.",
  };
  const executableRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), "computer-use-executable-"),
  );
  try {
    const executablePath = path.join(executableRoot, "native-helper");
    fs.writeFileSync(
      executablePath,
      `#!/bin/sh\nprintf '%s\\n' '${JSON.stringify(typedFailure)}'\nexit 1\n`,
      { mode: 0o700 },
    );
    assert.deepEqual(
      await runNativeComputerUseExecutable(
        executablePath,
        "setText",
        { query: "Search" },
      ),
      typedFailure,
    );
  } finally {
    fs.rmSync(executableRoot, { force: true, recursive: true });
  }

  const appHostRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), "computer-use-app-host-"),
  );
  try {
    const executablePath = path.join(
      appHostRoot,
      "Root Worker Computer Use.app",
      "Contents",
      "MacOS",
      "Root Worker Computer Use",
    );
    const result = await runNativeComputerUseAppHost(
      executablePath,
      "setText",
      { query: "Search" },
      {
        root: appHostRoot,
        async launchAppHost({ responsePath }) {
          fs.writeFileSync(responsePath, JSON.stringify(typedFailure));
        },
      },
    );
    assert.deepEqual(result, typedFailure);
  } finally {
    fs.rmSync(appHostRoot, { force: true, recursive: true });
  }
});

test("mac native adapters preserve non-dispatched native limitations as typed results", async () => {
  const limitation = {
    ok: false,
    dispatched: false,
    limitation: {
      code: "target-bound-action-unsupported",
      message: "AXConfirm is unavailable.",
    },
  };
  const directClient = createMacNativeComputerUseClientWithAdapters({
    executablePath: "/helper/Contents/MacOS/Root Worker Computer Use",
    async runNative() {
      return limitation;
    },
  });

  assert.deepEqual(
    await directClient.act({ type: "confirmText", query: "Search" }),
    limitation,
  );

  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-app-host-"));
  try {
    const executablePath = path.join(
      root,
      "Root Worker Computer Use.app",
      "Contents",
      "MacOS",
      "Root Worker Computer Use",
    );
    const result = await runNativeComputerUseAppHost(
      executablePath,
      "confirmText",
      { query: "Search" },
      {
        root,
        async launchAppHost({ responsePath }) {
          fs.writeFileSync(responsePath, JSON.stringify(limitation));
        },
      },
    );
    assert.deepEqual(result, limitation);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native service runner sends commands over Unix socket", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-service-"));
  const socketPath = path.join(root, "service.sock");
  const executablePath = path.join(
    root,
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  const requests = [];
  const server = await startFakeNativeService(socketPath, (request) => {
    requests.push(request);
    assert.equal(request.protocol, "morpheus-computer-use-service");
    assert.equal(request.protocolVersion, 1);
    assert.equal(
      request.expected.bundlePath,
      path.join(root, "Root Worker Computer Use.app"),
    );
    if (request.command === "status") {
      return {
        ok: true,
        status: "ready",
        identity: fakeServiceIdentity(root, executablePath),
      };
    }
    return {
      ok: true,
      accessibilityTrusted: true,
      targetVisibility: "frontmost",
    };
  });
  try {
    const result = await runNativeComputerUseService(
      executablePath,
      "observe",
      { includePerception: true },
      { socketPath },
    );

    assert.deepEqual(result, {
      accessibilityTrusted: true,
      targetVisibility: "frontmost",
    });
    assert.equal(requests.length, 2);
    assert.equal(requests[0].command, "status");
    assert.equal(requests[1].command, "observe");
    assert.deepEqual(requests[1].payload, { includePerception: true });
    assert.equal(requests[0].expected.payloadElectronPath, process.execPath);
  } finally {
    await closeServer(server);
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native service runner preserves non-dispatched native limitations", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-service-"));
  const socketPath = path.join(root, "service.sock");
  const executablePath = path.join(
    root,
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  const limitation = {
    ok: false,
    dispatched: false,
    limitation: {
      code: "target-bound-action-unsupported",
      message: "AXConfirm is unavailable.",
    },
  };
  const server = await startFakeNativeService(socketPath, (request) => {
    if (request.command === "status") {
      return {
        ok: true,
        status: "ready",
        identity: fakeServiceIdentity(root, executablePath),
      };
    }
    return limitation;
  });
  try {
    const result = await runNativeComputerUseService(
      executablePath,
      "confirmText",
      { query: "Search" },
      { socketPath },
    );
    assert.deepEqual(result, limitation);
  } finally {
    await closeServer(server);
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native service runner preserves typed non-dispatched match failures", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-service-"));
  const socketPath = path.join(root, "service.sock");
  const executablePath = path.join(
    root,
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  const typedFailure = {
    ok: false,
    method: "accessibility-set-value",
    query: "Search",
    matchStatus: "incomplete",
    candidates: [],
    dispatched: false,
    error: "Writable AX traversal was incomplete.",
  };
  const server = await startFakeNativeService(socketPath, (request) => {
    if (request.command === "status") {
      return {
        ok: true,
        status: "ready",
        identity: fakeServiceIdentity(root, executablePath),
      };
    }
    return typedFailure;
  });
  try {
    const result = await runNativeComputerUseService(
      executablePath,
      "setText",
      { query: "Search" },
      { socketPath },
    );
    assert.deepEqual(result, typedFailure);
  } finally {
    await closeServer(server);
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native service runner launches service when socket is missing", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-service-"));
  const socketPath = path.join(root, "service.sock");
  const executablePath = path.join(
    root,
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  const launches = [];
  let server = null;
  try {
    const result = await runNativeComputerUseService(
      executablePath,
      "observe",
      {},
      {
        socketPath,
        async launchService(args) {
          launches.push(args);
          server = await startFakeNativeService(socketPath, (request) => {
            if (request.command === "status") {
              return {
                ok: true,
                status: "ready",
                identity: fakeServiceIdentity(root, executablePath),
              };
            }
            return { ok: true, accessibilityTrusted: true };
          });
        },
      },
    );

    assert.deepEqual(result, { accessibilityTrusted: true });
    assert.deepEqual(launches, [
      {
        bundlePath: path.join(root, "Root Worker Computer Use.app"),
        socketPath,
      },
    ]);
  } finally {
    if (server) {
      await closeServer(server);
    }
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native service runner restarts stale service on identity mismatch", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-service-"));
  const socketPath = path.join(root, "service.sock");
  const executablePath = path.join(
    root,
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  let staleShutdown = false;
  let resolveStaleClosed;
  const staleClosed = new Promise((resolve) => {
    resolveStaleClosed = resolve;
  });
  let server = await startFakeNativeService(socketPath, (request) => {
    if (request.command === "shutdown") {
      staleShutdown = true;
      setImmediate(() => server.close(resolveStaleClosed));
      return { ok: true, status: "stopping" };
    }
    return {
      ok: false,
      code: "service_identity_mismatch",
      error: "old release",
    };
  });
  const launches = [];
  try {
    const result = await runNativeComputerUseService(
      executablePath,
      "click",
      { x: 1, y: 2 },
      {
        socketPath,
        async launchService(args) {
          launches.push(args);
          await staleClosed;
          await fs.promises.rm(socketPath, { force: true });
          server = await startFakeNativeService(socketPath, (request) => {
            if (request.command === "status") {
              return {
                ok: true,
                status: "ready",
                identity: fakeServiceIdentity(root, executablePath),
              };
            }
            return { ok: true, clicked: true };
          });
        },
      },
    );

    assert.equal(staleShutdown, true);
    assert.equal(launches.length, 1);
    assert.deepEqual(result, { clicked: true });
  } finally {
    if (server.listening) {
      await closeServer(server);
    }
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native service runner restarts service when payload identity is stale", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-service-"));
  const socketPath = path.join(root, "service.sock");
  const executablePath = path.join(
    root,
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  let staleShutdown = false;
  let resolveStaleClosed;
  const staleClosed = new Promise((resolve) => {
    resolveStaleClosed = resolve;
  });
  let server = await startFakeNativeService(socketPath, (request) => {
    if (request.command === "shutdown") {
      staleShutdown = true;
      setImmediate(() => server.close(resolveStaleClosed));
      return { ok: true, status: "stopping" };
    }
    assert.equal(
      request.expected.bundlePath,
      path.join(root, "Root Worker Computer Use.app"),
    );
    assert.equal(request.expected.executablePath, executablePath);
    assert.equal(request.expected.protocolVersion, 1);
    assert.equal(request.expected.payloadElectronPath, "/new/payload/Electron");
    assert.equal(request.command, "status");
    return {
      ok: true,
      status: "ready",
      identity: {
        bundlePath: request.expected.bundlePath,
        executablePath,
        protocolVersion: 1,
        payloadElectronPath: "/old/payload/Electron",
      },
    };
  });
  const launches = [];
  try {
    const result = await runNativeComputerUseService(
      executablePath,
      "observe",
      {},
      {
        socketPath,
        payloadElectronPath: "/new/payload/Electron",
        async launchService(args) {
          launches.push(args);
          await staleClosed;
          await fs.promises.rm(socketPath, { force: true });
          server = await startFakeNativeService(socketPath, (request) => {
            if (request.command === "status") {
              return {
                ok: true,
                status: "ready",
                identity: fakeServiceIdentity(
                  root,
                  executablePath,
                  "/new/payload/Electron",
                ),
              };
            }
            assert.equal(
              request.expected.payloadElectronPath,
              "/new/payload/Electron",
            );
            return { ok: true, accessibilityTrusted: true };
          });
        },
      },
    );

    assert.equal(staleShutdown, true);
    assert.equal(launches.length, 1);
    assert.deepEqual(result, { accessibilityTrusted: true });
  } finally {
    if (server.listening) {
      await closeServer(server);
    }
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native service runner propagates native service errors", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-service-"));
  const socketPath = path.join(root, "service.sock");
  const executablePath = path.join(
    root,
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  const server = await startFakeNativeService(socketPath, (request) => {
    if (request.command === "status") {
      return {
        ok: true,
        status: "ready",
        identity: fakeServiceIdentity(root, executablePath),
      };
    }
    return {
      ok: false,
      error: "blocked by service",
    };
  });
  try {
    await assert.rejects(
      () =>
        runNativeComputerUseService(
          executablePath,
          "click",
          { x: 1, y: 2 },
          { socketPath },
        ),
      /blocked by service/,
    );
  } finally {
    await closeServer(server);
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native service runner refuses to launch through broad-permission directory", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-service-"));
  const socketPath = path.join(root, "service.sock");
  const executablePath = path.join(
    root,
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  let launched = false;
  try {
    fs.chmodSync(root, 0o777);
    await assert.rejects(
      () =>
        runNativeComputerUseService(
          executablePath,
          "observe",
          {},
          {
            socketPath,
            async launchService() {
              launched = true;
            },
          },
        ),
      /must not be group\/world accessible/,
    );
    assert.equal(launched, false);
  } finally {
    fs.chmodSync(root, 0o700);
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac native service runner refuses existing socket in broad-permission directory", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-service-"));
  const socketPath = path.join(root, "service.sock");
  const executablePath = path.join(
    root,
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  let requestCount = 0;
  const server = await startFakeNativeService(socketPath, () => {
    requestCount += 1;
    return { ok: true, accessibilityTrusted: true };
  });
  try {
    fs.chmodSync(root, 0o777);
    await assert.rejects(
      () =>
        runNativeComputerUseService(
          executablePath,
          "observe",
          {},
          { socketPath },
        ),
      /must not be group\/world accessible/,
    );
    assert.equal(requestCount, 0);
  } finally {
    fs.chmodSync(root, 0o700);
    await closeServer(server);
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("computer use keeps legacy renderer IPC retired without adding a right panel view", () => {
  const electronDir = __dirname;
  const preload = fs.readFileSync(
    path.join(electronDir, "preload.cjs"),
    "utf8",
  );
  const main = fs.readFileSync(path.join(electronDir, "main.cjs"), "utf8");
  const rightPanel = fs.readFileSync(
    path.join(electronDir, "../src/components/RightPanel.tsx"),
    "utf8",
  );
  const nativeBridge = fs.readFileSync(
    path.join(electronDir, "computerUseMacNative.swift"),
    "utf8",
  );

  assert.doesNotMatch(preload, /startComputerUse/);
  assert.doesNotMatch(preload, /actComputerUse/);
  assert.doesNotMatch(main, /codex:computerUse:act/);
  assert.doesNotMatch(main, /destroyComputerUseManager\(window\)/);
  assert.doesNotMatch(main, /createComputerUseManager/);
  assert.match(main, /createComputerUseOverlayController/);
  assert.doesNotMatch(nativeBridge, /postMouse\(\.mouseMoved/);
  assert.doesNotMatch(rightPanel, /Computer Use/);
  assert.doesNotMatch(rightPanel, /computerUse/i);
});
