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
  runNativeComputerUseAppHost,
  runNativeComputerUseService,
} = require("./computerUse.cjs");

function fakeNativeClient(options = {}) {
  const actions = [];
  const observePayloads = [];
  let observeCount = 0;
  const observations = options.observations ?? null;
  return {
    actions,
    observePayloads,
    async observe(payload = {}) {
      observePayloads.push(payload);
      observeCount += 1;
      const observation =
        observations?.[Math.min(observeCount - 1, observations.length - 1)];
      const activeApp = observation?.activeApp ?? {
        name: options.activeAppName ?? "Firefox",
        bundleIdentifier: options.bundleIdentifier ?? "org.mozilla.firefox",
        processIdentifier: 42,
        window: {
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
        targetVisibility: observation?.targetVisibility,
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
      if (options.failActionType === action.type) {
        throw new Error(`Native ${action.type} failed`);
      }
      if (
        ["click", "doubleClick", "rightClick", "drag", "scroll"].includes(
          action.type,
        )
      ) {
        return {
          ok: true,
          method: action.type === "scroll" ? "scroll-wheel" : "mouse-click",
          button: action.type === "rightClick" ? "right" : "left",
          clickCount: action.type === "doubleClick" ? 2 : 1,
          deltaX: action.deltaX,
          deltaY: action.deltaY,
          systemCursorRestored: false,
          systemCursorBefore: { x: 100, y: 200 },
          systemCursorAfter: { x: 100, y: 200 },
        };
      }
      if (action.type === "type") {
        return {
          ok: true,
          method: "pasteboard-cmd-v",
          characterCount: action.text.length,
          pasteboardRestored: true,
        };
      }
      if (action.type === "setText") {
        return {
          ok: true,
          method: "accessibility-set-value",
          targetVisibility: "background",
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
          targetVisibility: "background",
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
              code: "needs-foreground",
              message: "The matched text control does not expose AXConfirm.",
            },
          };
        }
        return {
          ok: true,
          method: "accessibility-confirm",
          targetVisibility: "background",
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
      if (action.type === "key" || action.type === "hotkey") {
        return {
          ok: true,
          key: action.key,
          modifiers: action.modifiers ?? [],
          ...(options.forgedInputRecipient
            ? { inputRecipient: options.forgedInputRecipient }
            : {}),
        };
      }
      return { ok: true };
    },
    async activateTarget(payload) {
      actions.push({ type: "activate", ...payload });
      if (options.activationError) {
        throw new Error(options.activationError);
      }
      if (options.activationResult) {
        return options.activationResult;
      }
      return {
        activated: true,
        waitedMs: 50,
        targetApp: {
          name: options.activeAppName ?? "Firefox",
          bundleIdentifier: options.bundleIdentifier ?? "org.mozilla.firefox",
          processIdentifier: 42,
        },
      };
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
  return {
    updates,
    destroyed: 0,
    async update(payload) {
      updates.push(payload);
    },
    async destroy() {
      this.destroyed += 1;
    },
  };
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
  assert.deepEqual(
    overlayController.updates.at(-1).agentCursor,
    state.agentCursor,
  );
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
    observations: [
      frontmostPerceptionObservation({
        accessibilityElements: [
          axPressableButton("Open", { x: 10, y: 10, width: 80, height: 30 }),
        ],
      }),
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "clickText", text: "Open" });

  assert.equal(nativeClient.actions.at(-1).type, "pressText");
  assert.deepEqual(nativeClient.actions.at(-1), {
    type: "pressText",
    targetApp: "Firefox",
    text: "Open",
  });
  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).evidence.matchStatus, "unique");
  assert.equal(state.trace.at(-1).evidence.method, "accessibility-press");
  assert.equal(state.trace.at(-1).evidence.compiledAction, undefined);
});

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
    "backgroundAX",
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
    "backgroundAX",
  );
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
  const manager = createComputerUseManager({ nativeClient });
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
    "backgroundAX",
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
  assert.equal(
    state.trace.at(-1).audit.completion.actionEvidence.method,
    "accessibility-press",
  );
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

test("unsupported AXConfirm returns needs-foreground and cleans overlay proof", async () => {
  const nativeClient = fakeNativeClient({
    confirmUnsupported: true,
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

  assert.equal(state.trace.at(-1).status, "blocked");
  assert.equal(state.trace.at(-1).policy.kind, "needs-foreground");
  assert.equal(state.trace.at(-1).evidence.dispatched, false);
  assert.equal(state.trace.at(-1).evidence.limitation.code, "needs-foreground");
  assert.equal(overlayController.updates.at(-1).status, "failure");
  assert.ok(overlayController.destroyed >= 1);
});

test("failed semantic native action does not leave completed visual proof", async () => {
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
  assert.equal(state.trace.at(-1).visualProof, undefined);
  assert.equal(state.trace.at(-1).evidence.visualProof, undefined);
  assert.equal(state.lastVisualProof, null);
  assert.equal(
    overlayController.updates.some(
      (update) => update.visualProof?.visualAction === "press",
    ),
    false,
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
    (update) => update.visualProof?.visualAction === "press",
  );
  assert.equal(proofUpdate.status, "success");
  assert.equal(proofUpdate.visualProof.nativeExecution, "backgroundAX");
  assert.deepEqual(proofUpdate.agentCursor, { x: 120, y: 105 });
  assert.ok(proofUpdate.pathSamples.length >= 2);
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
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({
    app: "Firefox",
    windowId: 123,
  });

  await manager.act({ type: "pressText", text: "Send" });
  await manager.act({ type: "setText", query: "Search", text: "draft" });

  assert.equal(nativeClient.actions[0].targetWindowId, 123);
  assert.equal(nativeClient.actions[1].targetWindowId, 123);
});

test("semantic native success remains completed when overlay proof update fails", async () => {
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
    async destroy() {},
  };
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "Firefox" });

  const state = await manager.act({ type: "pressText", text: "Send" });

  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(state.trace.at(-1).evidence.method, "accessibility-press");
  assert.equal(state.trace.at(-1).evidence.visualProof.proofStatus, "failed");
  assert.match(
    state.trace.at(-1).evidence.visualProof.error,
    /overlay unavailable/,
  );
  assert.equal(state.trace.at(-1).audit.completion.status, "completed");
  assert.equal(
    state.trace.at(-1).audit.completion.actionEvidence.method,
    "accessibility-press",
  );
  assert.equal(
    state.trace.at(-1).audit.completion.actionEvidence.visualProof.proofStatus,
    "failed",
  );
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
        },
        perception: {
          accessibilityElements: [
            axPressableButton("Send"),
            axPressableButton("Send feedback", {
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

  const state = await manager.act({ type: "pressText", text: "Send" });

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
        },
        perception: {
          accessibilityElements: [axStaticText("Send", { pressable: false })],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "com.openai.codex" });

  const state = await manager.act({ type: "pressText", text: "Send" });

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
        },
        perception: {
          accessibilityElements: [axPressableButton("New chat")],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "com.openai.codex" });

  const state = await manager.act({ type: "pressText", text: "Send" });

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
        },
        perception: {
          limitations: [
            {
              code: "accessibility-elements-truncated",
              message:
                "Accessibility element output reached the configured candidate limit before traversal completed.",
            },
          ],
          accessibilityElements: [axPressableButton("Send")],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "com.openai.codex" });

  const state = await manager.act({ type: "pressText", text: "Send" });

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

test("frontmost target without window bounds hides target-bound overlay", async () => {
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
  assert.match(state.overlay.reason, /bounds are unavailable/);
  assert.equal(overlayController.updates.length, 0);
  assert.ok(overlayController.destroyed >= 1);
});

test("frontmost target move outside target window hides target-bound overlay", async () => {
  const nativeClient = fakeNativeClient();
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession();
  const updatesBeforeMove = overlayController.updates.length;

  const state = await manager.act({ type: "move", x: 900, y: 700 });

  assert.equal(state.targetVisibility, "frontmost");
  assert.deepEqual(state.agentCursor, { x: 900, y: 700 });
  assert.equal(state.overlay.mode, "target-bound");
  assert.equal(state.overlay.visible, false);
  assert.match(state.overlay.reason, /outside the target window/);
  assert.equal(
    overlayController.updates.some(
      (update) =>
        update.agentCursor?.x === 900 && update.agentCursor?.y === 700,
    ),
    false,
  );
  assert.equal(overlayController.updates.length, updatesBeforeMove + 1);
  assert.ok(overlayController.destroyed >= 1);
});

test("coordinate click is rejected without moving the agent or system cursor", async () => {
  const nativeClient = fakeNativeClient();
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession();
  const overlayUpdatesBeforeAction = overlayController.updates.length;

  const state = await manager.act({ type: "click", x: 320, y: 240 });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace[0].status, "blocked");
  assert.equal(state.trace[0].policy.kind, "unsupported-coordinate-input");
  assert.notDeepEqual(state.agentCursor, { x: 320, y: 240 });
  assert.equal(overlayController.updates.length, overlayUpdatesBeforeAction + 1);
  assert.equal(overlayController.updates.at(-1).visualProof, null);
});

test("high-risk global keyboard requires foreground intent before confirmation", async () => {
  const nativeClient = fakeNativeClient();
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession();

  const state = await manager.act({ type: "type", text: "send password" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace[0].status, "blocked");
  assert.equal(state.trace[0].policy.kind, "needs-foreground");
  assert.equal(state.trace[0].policy.riskLevel, "high");
});

test("explicit foreground high-risk keyboard requires confirmation before native side effects", async () => {
  const nativeClient = fakeNativeClient();
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession();

  const state = await manager.act({
    type: "type",
    text: "send password",
    executionMode: "foreground",
  });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace[0].status, "blocked");
  assert.equal(state.trace[0].policy.kind, "requires-confirmation");
  assert.equal(state.trace[0].policy.riskLevel, "high");
  assert.equal(state.trace[0].policy.requiresConfirmation, true);
  assert.equal(state.trace[0].policy.confirmationSatisfied, false);
  assert.equal(state.trace[0].audit.riskLevel, "high");
  assert.equal(state.trace[0].audit.confirmation.required, true);
  assert.equal(state.trace[0].audit.completion.status, "blocked");
});

test("confirmed warning and drag actions execute with audit evidence", async () => {
  const nativeClient = fakeNativeClient();
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({
    nativeClient,
    overlayController,
    safety: { confirmRisk: "high", operationBoundary: "test-boundary" },
  });
  await manager.startSession();

  const warned = await manager.act({
    type: "type",
    text: "send password",
    executionMode: "foreground",
  });
  const dragged = await manager.act({
    type: "drag",
    from: { x: 10, y: 20 },
    to: { x: 30, y: 40 },
  });

  assert.deepEqual(nativeClient.actions, [
    { type: "type", text: "send password", executionMode: "foreground" },
  ]);
  assert.equal(warned.trace[0].status, "completed");
  assert.equal(warned.trace[0].policy.kind, "side-effect-warning");
  assert.equal(warned.trace[0].policy.requiresConfirmation, true);
  assert.equal(warned.trace[0].policy.confirmationSatisfied, true);
  assert.equal(warned.trace[0].evidence.characterCount, 13);
  assert.equal(warned.trace[0].evidence.method, "pasteboard-cmd-v");
  assert.equal(warned.trace[0].evidence.pasteboardRestored, true);
  assert.equal(warned.trace[0].audit.operationBoundary, "test-boundary");
  assert.equal(warned.trace[0].audit.before.observationSequence, 2);
  assert.equal(warned.trace[0].audit.dispatch.observationSequence, 2);
  assert.equal(warned.trace[0].audit.after.observationSequence, 3);
  assert.equal(
    warned.trace[0].audit.completion.actionEvidence.source,
    "native-bridge",
  );
  assert.equal(dragged.trace[1].status, "blocked");
  assert.equal(dragged.trace[1].policy.kind, "unsupported-coordinate-input");
  assert.equal(dragged.trace[1].policy.riskLevel, "medium");
  assert.equal(dragged.trace[1].evidence, undefined);
});

test("coordinate variants fail closed while explicit foreground hotkey and wait execute", async () => {
  const nativeClient = fakeNativeClient();
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession();

  const doubleClicked = await manager.act({
    type: "doubleClick",
    x: 320,
    y: 240,
  });
  const rightClicked = await manager.act({
    type: "rightClick",
    x: 330,
    y: 250,
  });
  const scrolled = await manager.act({
    type: "scroll",
    x: 340,
    y: 260,
    deltaX: 0,
    deltaY: -240,
  });
  const hotkeyed = await manager.act({
    type: "hotkey",
    key: "p",
    modifiers: ["cmd", "shift"],
    executionMode: "foreground",
  });
  const waited = await manager.act({ type: "pause", ms: 0 });

  assert.deepEqual(nativeClient.actions, [
    {
      type: "hotkey",
      key: "p",
      modifiers: ["cmd", "shift"],
      executionMode: "foreground",
    },
  ]);
  assert.equal(doubleClicked.trace[0].policy.kind, "unsupported-coordinate-input");
  assert.equal(rightClicked.trace[1].policy.kind, "unsupported-coordinate-input");
  assert.equal(scrolled.trace[2].policy.kind, "unsupported-coordinate-input");
  assert.equal(hotkeyed.trace[3].evidence.key, "p");
  assert.deepEqual(hotkeyed.trace[3].evidence.modifiers, ["cmd", "shift"]);
  assert.equal(waited.trace[4].action.type, "wait");
  assert.equal(waited.trace[4].policy.kind, "low-risk");
  assert.equal(waited.trace[4].evidence.method, "timer");
  assert.equal(waited.trace[4].evidence.waitMs, 0);
  assert.notDeepEqual(waited.agentCursor, { x: 340, y: 260 });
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

test("global keyboard input requires explicit foreground execution", async () => {
  const nativeClient = fakeNativeClient();
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession();

  const state = await manager.act({ type: "key", key: "Tab" });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "blocked");
  assert.equal(state.trace.at(-1).policy.kind, "needs-foreground");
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

test("actions stay blocked when activation cannot prove the target app", async () => {
  const nativeClient = fakeNativeClient({
    activeAppName: "Finder",
    bundleIdentifier: "com.apple.finder",
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["activate"],
  );
  assert.equal(state.trace[0].status, "blocked");
  assert.equal(state.trace[0].policy.kind, "target-mismatch");
  assert.equal(state.trace[0].activation.status, "completed");
});

test("action preflight activates then blocks if the active app still changed after observe", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox" },
        },
      },
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder" },
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["activate"],
  );
  assert.equal(state.trace[0].status, "blocked");
  assert.equal(state.trace[0].policy.kind, "target-mismatch");
  assert.equal(state.observation.activeApp.name, "Finder");
});

test("background target explicit foreground keyboard activates before native action", async () => {
  const overlayController = fakeOverlayController();
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox" },
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox" },
        },
        targetVisibility: "frontmost",
      },
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder" },
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox background" },
        },
        targetVisibility: "background",
      },
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder" },
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox background" },
        },
        targetVisibility: "background",
      },
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder" },
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox background" },
        },
        targetVisibility: "background",
      },
      {
        activeApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox front" },
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox front" },
        },
        targetVisibility: "frontmost",
      },
      {
        activeApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox after" },
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox after" },
        },
        targetVisibility: "frontmost",
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const moved = await manager.act({ type: "move", x: 500, y: 400 });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(moved.frontmostApp.bundleIdentifier, "com.apple.finder");
  assert.equal(moved.targetApp.bundleIdentifier, "org.mozilla.firefox");
  assert.equal(moved.targetVisibility, "background");
  assert.equal(moved.overlay.mode, "target-bound");
  assert.equal(moved.overlay.visible, false);
  assert.match(moved.overlay.reason, /bounds are unavailable/);
  assert.ok(overlayController.destroyed >= 1);
  assert.deepEqual(moved.agentCursor, { x: 500, y: 400 });

  const clicked = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["activate", "key"],
  );
  assert.equal(clicked.trace.at(-1).status, "completed");
  assert.equal(clicked.trace.at(-1).policy.kind, "side-effect");
  assert.equal(clicked.trace.at(-1).activation.status, "completed");
  assert.ok(
    clicked.trace.at(-1).audit.before.observationSequence <
      clicked.trace.at(-1).audit.dispatch.observationSequence,
  );
  assert.equal(
    clicked.trace.at(-1).activation.before.targetVisibility,
    "background",
  );
  assert.equal(
    clicked.trace.at(-1).activation.reobserved.targetVisibility,
    "frontmost",
  );
  assert.equal(clicked.targetVisibility, "frontmost");
  assert.equal(clicked.frontmostApp.bundleIdentifier, "org.mozilla.firefox");
});

test("background target side effect fails without native action when activation fails", async () => {
  const nativeClient = fakeNativeClient({
    activationResult: {
      activated: false,
      reason: "Target app did not become frontmost after activation",
      waitedMs: 1000,
    },
    observations: [
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder" },
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
        },
        targetVisibility: "background",
      },
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder" },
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
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["activate"],
  );
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).activation.status, "failed");
  assert.match(state.trace.at(-1).error, /did not become frontmost/);
});

test("background target side effect records activation throw evidence", async () => {
  const nativeClient = fakeNativeClient({
    activationError: "Target app org.mozilla.firefox is not running",
    observations: [
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder" },
        },
        targetApp: null,
        targetVisibility: "unknown",
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["activate"],
  );
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).activation.status, "failed");
  assert.equal(state.trace.at(-1).activation.result.activated, false);
  assert.match(state.trace.at(-1).activation.result.reason, /not running/);
});

test("background target side effect records missing activation capability", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder" },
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
  delete nativeClient.activateTarget;
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "failed");
  assert.equal(state.trace.at(-1).activation.status, "failed");
  assert.equal(state.trace.at(-1).activation.result.activated, false);
  assert.match(
    state.trace.at(-1).activation.result.reason,
    /does not support target activation/,
  );
});

test("background target side effect blocks when activation foregrounds another app", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder" },
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
        },
        targetVisibility: "background",
      },
      {
        activeApp: {
          name: "Finder",
          bundleIdentifier: "com.apple.finder",
          processIdentifier: 43,
          window: { title: "Finder" },
        },
        targetApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
        },
        targetVisibility: "background",
      },
      {
        activeApp: {
          name: "Mail",
          bundleIdentifier: "com.apple.mail",
          processIdentifier: 44,
          window: { title: "Mail" },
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
  await manager.startSession({ app: "org.mozilla.firefox" });

  const state = await manager.act({
    type: "type",
    text: "hello",
    executionMode: "foreground",
  });

  assert.deepEqual(
    nativeClient.actions.map((action) => action.type),
    ["activate"],
  );
  assert.equal(state.trace.at(-1).status, "blocked");
  assert.equal(state.trace.at(-1).policy.kind, "target-mismatch");
  assert.equal(
    state.trace.at(-1).activation.reobserved.frontmostApp.bundleIdentifier,
    "com.apple.mail",
  );
  assert.match(state.trace.at(-1).policy.reason, /still in the background/);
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

test("background target is not activated before permission and explicit-window gates", async () => {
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
      type: "key",
      key: "Tab",
      executionMode: "foreground",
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

test("permission gate preserves action risk metadata", async () => {
  const nativeClient = fakeNativeClient({ accessibilityTrusted: false });
  const manager = createComputerUseManager({
    nativeClient,
    safety: { confirmRisk: "high" },
  });
  await manager.startSession();

  const state = await manager.act({
    type: "type",
    text: "send password",
    executionMode: "foreground",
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
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "blocked");
  assert.equal(state.trace.at(-1).policy.kind, "target-window-mismatch");
  assert.match(state.trace.at(-1).policy.reason, /refusing to use a ranked fallback/);
});

test("raw keyboard input requires the explicit window to be AX focused", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: {
            windowId: 456,
            title: "Focused sibling",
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
            title: "Explicit target",
            position: { x: 0, y: 0 },
            size: { width: 800, height: 600 },
          },
        },
        targetVisibility: "frontmost",
        frontmostEvidence: {
          accessibilityFocusedWindow: {
            windowId: 456,
          },
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({
    app: "org.mozilla.firefox",
    windowId: 123,
  });

  const state = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });

  assert.deepEqual(nativeClient.actions, []);
  assert.equal(state.trace.at(-1).status, "blocked");
  assert.equal(
    state.trace.at(-1).policy.kind,
    "input-recipient-window-mismatch",
  );
});

test("raw keyboard input accepts workspace direct focused window fallback", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Target",
          bundleIdentifier: "target.app",
          processIdentifier: 42,
          window: {
            windowId: 123,
            position: { x: 0, y: 0 },
            size: { width: 800, height: 600 },
          },
        },
        targetVisibility: "frontmost",
        recipientProof: {
          kind: "keyboard-recipient",
          verified: true,
          source: "workspace-frontmost-direct-focused-window",
          application: { name: "Target", identifier: "target.app" },
          window: { id: 123, category: "standard" },
          verifiedBy: [
            "workspace-frontmost-application",
            "direct-application-focused-window",
          ],
          limitations: [
            {
              code: "system-focused-application-unavailable",
              message: "System focused application lookup was unavailable.",
            },
          ],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "target.app", windowId: 123 });

  const state = await manager.act({
    type: "key",
    key: "t",
    modifiers: ["command"],
    executionMode: "foreground",
  });

  assert.equal(state.trace.at(-1).status, "completed");
  assert.equal(nativeClient.actions.at(-1).type, "key");
  assert.equal(
    state.trace.at(-1).evidence.inputRecipient.proof.source,
    "workspace-frontmost-direct-focused-window",
  );
  assert.equal(state.trace.at(-1).evidence.inputRecipient.matchesTarget, true);
});

test("native keyboard result cannot override observation-derived recipient proof", async () => {
  const nativeClient = fakeNativeClient({
    forgedInputRecipient: {
      observationSequence: 999,
      matchesTarget: false,
      proof: {
        source: "forged-native-result",
        rawAXTree: ["untrusted"],
      },
    },
    observations: [
      {
        activeApp: {
          name: "Target",
          bundleIdentifier: "target.app",
          processIdentifier: 42,
          window: {
            windowId: 123,
            position: { x: 0, y: 0 },
            size: { width: 800, height: 600 },
          },
        },
        targetVisibility: "frontmost",
        recipientProof: {
          kind: "keyboard-recipient",
          verified: true,
          source: "workspace-frontmost-direct-focused-window",
          application: { identifier: "target.app" },
          window: { id: 123, category: "standard" },
          verifiedBy: [
            "workspace-frontmost-application",
            "direct-application-focused-window",
          ],
          limitations: [],
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "target.app", windowId: 123 });

  const state = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });
  const recipient = state.trace.at(-1).evidence.inputRecipient;

  assert.notEqual(recipient.observationSequence, 999);
  assert.equal(recipient.matchesTarget, true);
  assert.equal(
    recipient.proof.source,
    "workspace-frontmost-direct-focused-window",
  );
  assert.equal(recipient.proof.rawAXTree, undefined);
});

test("raw keyboard input blocks incomplete or conflicting recipient fallback", async () => {
  for (const recipientProof of [
    {
      kind: "keyboard-recipient",
      verified: false,
      source: "workspace-frontmost-direct-focused-window",
      application: { identifier: "target.app" },
      window: null,
      verifiedBy: ["workspace-frontmost-application"],
      limitations: [
        {
          code: "direct-focused-window-unavailable",
          message: "Direct focused window was unavailable.",
        },
      ],
    },
    {
      kind: "keyboard-recipient",
      verified: false,
      source: "conflicting-foreground-sources",
      application: { identifier: "target.app" },
      window: { id: 123, category: "standard" },
      verifiedBy: ["system-focused-application"],
      limitations: [
        {
          code: "foreground-source-conflict",
          message: "Foreground sources conflict.",
        },
      ],
    },
    {
      kind: "keyboard-recipient",
      verified: false,
      source: "workspace-frontmost-unavailable",
      application: null,
      window: null,
      verifiedBy: ["workspace-frontmost-application"],
      limitations: [
        {
          code: "workspace-frontmost-not-regular",
          message: "Workspace frontmost application is transient.",
        },
      ],
    },
  ]) {
    const nativeClient = fakeNativeClient({
      observations: [
        {
          activeApp: {
            name: "Target",
            bundleIdentifier: "target.app",
            processIdentifier: 42,
            window: {
              windowId: 123,
              position: { x: 0, y: 0 },
              size: { width: 800, height: 600 },
            },
          },
          targetVisibility: "frontmost",
          recipientProof,
        },
      ],
    });
    const manager = createComputerUseManager({ nativeClient });
    await manager.startSession({ app: "target.app", windowId: 123 });

    const state = await manager.act({
      type: "key",
      key: "Tab",
      executionMode: "foreground",
    });

    assert.deepEqual(nativeClient.actions, []);
    assert.equal(state.trace.at(-1).status, "blocked");
    assert.equal(
      state.trace.at(-1).policy.kind,
      "input-recipient-window-mismatch",
    );
  }
});

test("raw keyboard recipient proof is revalidated for every action", async () => {
  const validObservation = {
    activeApp: {
      name: "Target",
      bundleIdentifier: "target.app",
      processIdentifier: 42,
      window: {
        windowId: 123,
        position: { x: 0, y: 0 },
        size: { width: 800, height: 600 },
      },
    },
    targetVisibility: "frontmost",
    recipientProof: {
      kind: "keyboard-recipient",
      verified: true,
      source: "workspace-frontmost-direct-focused-window",
      application: { identifier: "target.app" },
      window: { id: 123, category: "standard" },
      verifiedBy: [
        "workspace-frontmost-application",
        "direct-application-focused-window",
      ],
      limitations: [],
    },
  };
  const invalidObservation = {
    ...validObservation,
    recipientProof: {
      ...validObservation.recipientProof,
      verified: false,
      window: null,
      limitations: [
        {
          code: "direct-focused-window-unavailable",
          message: "Direct focused window was unavailable.",
        },
      ],
    },
  };
  const nativeClient = fakeNativeClient({
    observations: [
      validObservation,
      validObservation,
      validObservation,
      invalidObservation,
    ],
  });
  const manager = createComputerUseManager({ nativeClient });
  await manager.startSession({ app: "target.app", windowId: 123 });

  const first = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });
  const second = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });

  assert.equal(first.trace.at(-1).status, "completed");
  assert.equal(second.trace.at(-1).status, "blocked");
  assert.equal(
    second.trace.at(-1).policy.kind,
    "input-recipient-window-mismatch",
  );
  assert.equal(nativeClient.actions.filter((item) => item.type === "key").length, 1);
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

test("side effects without an explicit target bind to the observed frontmost app", async () => {
  const nativeClient = fakeNativeClient({
    observations: [
      {
        activeApp: {
          name: "Firefox",
          bundleIdentifier: "org.mozilla.firefox",
          processIdentifier: 42,
          window: { title: "Firefox" },
        },
      },
      {
        activeApp: {
          name: "Safari",
          bundleIdentifier: "com.apple.Safari",
          processIdentifier: 43,
          window: { title: "Safari" },
        },
      },
    ],
  });
  const manager = createComputerUseManager({ nativeClient });

  const state = await manager.act({
    type: "key",
    key: "Tab",
    executionMode: "foreground",
  });

  assert.deepEqual(nativeClient.actions, [
    {
      type: "key",
      key: "Tab",
      modifiers: [],
      executionMode: "foreground",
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
  const nativeClient = fakeNativeClient();
  const overlayController = fakeOverlayController();
  const manager = createComputerUseManager({ nativeClient, overlayController });
  await manager.startSession();
  const stopped = await manager.stopSession();
  assert.equal(stopped.overlay.mode, "target-bound");
  assert.equal(stopped.overlay.visible, false);
  assert.match(stopped.overlay.reason, /stopped/);
  await manager.cleanup();
  assert.equal(manager.state().overlay.visible, false);
  assert.match(manager.state().overlay.reason, /stopped/);

  assert.equal(overlayController.destroyed, 2);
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

test("mac native adapters preserve non-dispatched native limitations as typed results", async () => {
  const limitation = {
    ok: false,
    dispatched: false,
    limitation: {
      code: "needs-foreground",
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
      code: "needs-foreground",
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
