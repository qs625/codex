import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { PassThrough } from "node:stream";
import { createRequire } from "node:module";

import {
  createComputerUseMcpServer,
  enforceCompactBudget,
  runComputerUseMcpServer,
} from "./morpheus-computer-use-mcp.mjs";

const require = createRequire(import.meta.url);
const {
  createComputerUseManager,
} = require("../apps/root-worker-prototype/electron/computerUse.cjs");
const {
  createComputerUseOverlayBridgeClient,
  createComputerUseOverlayBridgeServer,
} = require("../apps/root-worker-prototype/electron/computerUseOverlayBridge.cjs");

function fakeNativeClient(options = {}) {
  let observeCount = 0;
  const bundleIdentifier = Object.hasOwn(options, "bundleIdentifier")
    ? options.bundleIdentifier
    : "com.apple.finder";
  const processIdentifier = Object.hasOwn(options, "processIdentifier")
    ? options.processIdentifier
    : 42;
  const observeCalls = [];
  const actPayloads = [];
  const captureTargetWindowCalls = [];
  const targetWindow =
    options.targetWindow === undefined
      ? {
          windowId: 123,
          title: `Window ${observeCount}`,
          position: { x: 10, y: 20 },
          size: { width: 640, height: 480 },
        }
      : options.targetWindow;
  return {
    actPayloads,
    captureTargetWindowCalls,
    observeCalls,
    async inventory(filters = {}) {
      if (options.inventoryResult) {
        return options.inventoryResult(filters);
      }
      return {
        apps: [
          {
            name: "Finder",
            bundleIdentifier: "com.apple.finder",
            processIdentifier: 42,
            windows: [targetWindow],
          },
        ],
        appCount: 1,
        windowCount: 1,
        accessibilityTrusted: true,
        resolution: {
          requested: Object.keys(filters).length > 0,
          status: "unique",
          matchCount: 1,
        },
      };
    },
    async permissionsStatus() {
      return {
        accessibilityTrusted: options.accessibilityTrusted ?? true,
        screenRecording:
          options.screenRecordingGranted === false ? "denied" : "granted",
      };
    },
    async observe(payload = {}) {
      observeCalls.push(payload);
      observeCount += 1;
      options.onObserve?.(observeCount, targetWindow);
      await options.observeGate?.(observeCount);
      const observedTargetWindow =
        options.targetWindowSequence?.[observeCount - 1] ?? targetWindow;
      const accessibilityTrusted =
        options.accessibilityTrustedSequence?.[observeCount - 1] ??
        options.accessibilityTrusted ??
        true;
      return {
        cursor: { x: 100 + observeCount, y: 200 + observeCount },
        systemCursor: { x: 100 + observeCount, y: 200 + observeCount },
        frontmostApp: {
          name: options.activeAppName ?? "Finder",
          bundleIdentifier,
          processIdentifier,
          frontmost: true,
          window: options.frontmostWindow ?? observedTargetWindow,
        },
        targetApp: {
          name: options.activeAppName ?? "Finder",
          bundleIdentifier,
          processIdentifier,
          frontmost: true,
          window: observedTargetWindow,
        },
        targetVisibility:
          options.targetVisibilitySequence?.[observeCount - 1] ??
          options.targetVisibility ??
          "frontmost",
        resolution: Object.hasOwn(options, "resolution")
          ? options.resolution
          : { status: "unique", matchCount: 1 },
        recipientProof: options.recipientProof ?? {
          kind: "keyboard-recipient",
          verified: true,
          source: "system-focused-application",
          application: {
            name: options.activeAppName ?? "Finder",
            identifier: bundleIdentifier,
          },
          window: observedTargetWindow
            ? {
                id: observedTargetWindow.windowId,
                bounds:
                  observedTargetWindow.position && observedTargetWindow.size
                    ? {
                        x: observedTargetWindow.position.x,
                        y: observedTargetWindow.position.y,
                        width: observedTargetWindow.size.width,
                        height: observedTargetWindow.size.height,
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
        accessibilityTrusted,
        screenRecordingGranted: options.screenRecordingGranted !== false,
        ...(payload.includeScreenshotData === true
          ? {
              screenshot: {
                path: `/tmp/screen-${observeCount}.png`,
                mimeType: "image/png",
                byteSize: 10,
                dataUrl: "data:image/png;base64,AAAA",
              },
            }
          : {}),
        perception: {
          accessibilityElements: options.accessibilityElements ?? [
            {
              role: "AXButton",
              title: "Continue",
              pressable: true,
              bounds: { x: 20, y: 40, width: 100, height: 30 },
              center: { x: 70, y: 55 },
              confidence: 0.85,
              source: "test",
            },
            {
              role: "AXTextField",
              title: "Search",
              writable: true,
              bounds: { x: 20, y: 90, width: 240, height: 30 },
              center: { x: 140, y: 105 },
              confidence: 0.85,
              source: "test",
            },
          ],
          limitations: options.perceptionLimitations ?? [],
        },
        limitations: options.limitations ?? [],
      };
    },
    async act(payload) {
      actPayloads.push(payload);
      if (typeof options.act === "function") {
        return options.act(payload, actPayloads.length - 1);
      }
      if (payload.type === "click") {
        if (options.clickResult !== undefined) {
          return options.clickResult;
        }
        return {
          ok: true,
          method: "accessibility-press",
          targetVisibility:
            options.targetVisibility ?? "frontmost",
          point: { x: payload.x, y: payload.y },
          matchStatus: "unique",
          matchedElement: {
            role: "AXButton",
            title: "Coordinate target",
            pressable: true,
            bounds: { x: payload.x - 20, y: payload.y - 10, width: 40, height: 20 },
            center: { x: payload.x, y: payload.y },
          },
          dispatchMode: "target-bound-background",
          dispatched: true,
        };
      }
      if (payload.type === "pressText") {
        if (options.pressTextResult !== undefined) {
          return options.pressTextResult;
        }
        return {
          ok: true,
          method: "accessibility-press",
          targetVisibility: "frontmost",
          query: payload.text,
          matchStatus: "unique",
          matchedElement: {
            role: "AXButton",
            title: payload.text,
            pressable: true,
            bounds: { x: 20, y: 40, width: 100, height: 30 },
            center: { x: 70, y: 55 },
          },
          dispatchMode: "target-bound-background",
          dispatched: true,
        };
      }
      if (payload.type === "setText") {
        return {
          ok: true,
          method: "accessibility-set-value",
          targetVisibility: "frontmost",
          query: payload.query,
          matchStatus: "unique",
          matchedElement: {
            role: "AXTextField",
            title: payload.query,
            writable: true,
            bounds: { x: 20, y: 90, width: 240, height: 30 },
            center: { x: 140, y: 105 },
          },
          characterCount: payload.text.length,
          valueType: "string",
          dispatchMode: "target-bound-background",
          dispatched: true,
        };
      }
      if (payload.type === "selectText") {
        return {
          ok: options.selectTextSupported !== false,
          method: "accessibility-set-selected-text-range",
          matchStatus: "unique",
          matchedElement: {
            role: "AXTextField",
            title: payload.query,
            writable: true,
            bounds: { x: 20, y: 90, width: 240, height: 30 },
            center: { x: 140, y: 105 },
          },
          dispatchMode:
            options.selectTextSupported !== false
              ? "target-bound-background"
              : "unsupported",
          dispatched: options.selectTextSupported !== false,
          selectionType: payload.selectionType,
          range: {
            location: payload.selectionType === "cursor_after" ? 12 : 7,
            length: payload.selectionType === "text" ? payload.text.length : 0,
          },
          ...(options.selectTextSupported === false
            ? {
                limitation: {
                  code: "ax-selected-text-range-unsupported",
                  message: "AXSelectedTextRange is not settable.",
                },
              }
            : {}),
        };
      }
      if (payload.type === "confirmText") {
        if (options.confirmUnsupported) {
          return {
            ok: false,
            matchStatus: "unique",
            matchedElement: {
              role: "AXTextField",
              title: payload.query,
              writable: true,
              bounds: { x: 20, y: 90, width: 240, height: 30 },
              center: { x: 140, y: 105 },
            },
            dispatchMode: "unsupported",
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
          targetVisibility: "frontmost",
          query: payload.query,
          matchStatus: "unique",
          matchedElement: {
            role: "AXTextField",
            title: payload.query,
            writable: true,
            bounds: { x: 20, y: 90, width: 240, height: 30 },
            center: { x: 140, y: 105 },
          },
          dispatchMode: "target-bound-background",
          dispatched: true,
        };
      }
      if (["doubleClick", "rightClick", "scroll", "drag"].includes(payload.type)) {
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
      if (payload.type === "paste") {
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
      if (["type", "typeText", "key", "pressKey", "hotkey"].includes(payload.type)) {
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
      return { ok: true, method: payload.type };
    },
    async captureTargetWindow(windowId) {
      captureTargetWindowCalls.push(windowId);
      if (options.captureTargetWindowError) {
        throw new Error(options.captureTargetWindowError);
      }
      return {
        path: `/tmp/post-action-${captureTargetWindowCalls.length}.png`,
        mimeType: "image/png",
        byteSize: 10,
        dataUrl: "data:image/png;base64,UE9TVA==",
      };
    },
    async cleanup() {
      await options.cleanup?.();
    },
  };
}

function writeHelperInfoPlist(
  helperBundlePath,
  executable = "Root Worker Computer Use",
) {
  fs.mkdirSync(path.join(helperBundlePath, "Contents"), { recursive: true });
  fs.writeFileSync(
    path.join(helperBundlePath, "Contents", "Info.plist"),
    `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>com.openai.root-worker-prototype.computer-use.dev</string>
  <key>CFBundleExecutable</key>
  <string>${executable}</string>
</dict>
</plist>
`,
  );
}

function managerFactoryWithNative(nativeClient) {
  return async (options = {}) =>
    createComputerUseManager({
      nativeClient,
      includePerception: options.includePerception,
      perceptionLimit: options.perceptionLimit,
      axDetail: options.axDetail,
      safety: {
        operationBoundary: "computer-use-mcp-session",
        confirmRisk: options.confirmRisk,
        planOnly: options.planOnly,
      },
    });
}

function managerFactoryWithNativeAndOverlay(nativeClient, overlayController) {
  return async (options = {}) =>
    createComputerUseManager({
      nativeClient,
      overlayController,
      includePerception: options.includePerception,
      perceptionLimit: options.perceptionLimit,
      axDetail: options.axDetail,
      safety: {
        operationBoundary: "computer-use-mcp-session",
        confirmRisk: options.confirmRisk,
        planOnly: options.planOnly,
      },
    });
}

function fakeOverlayController() {
  return {
    updates: [],
    destroys: [],
    destroyed: 0,
    async update(payload) {
      this.updates.push(payload);
      return { available: true, visible: true };
    },
    async destroy(payload) {
      this.destroys.push(payload);
      this.destroyed += 1;
      return { available: true, visible: false, destroyed: true };
    },
  };
}

function overlaySocketPath() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-overlay-"));
  return path.join(root, "overlay.sock");
}

function explicitDiagnostics(result) {
  return result.structuredContent.debug.fullResult.diagnostics;
}

test("computer use MCP lists typed tools", () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
  });
  const names = server.listTools().map((tool) => tool.name);
  assert.deepEqual(names, [
    "computer.inventory",
    "computer.start_session",
    "computer.bind_app",
    "computer.observe",
    "computer.find_text",
    "computer.act",
    "computer.stop",
    "computer.permissions_status",
  ]);
  const act = server.listTools().find((tool) => tool.name === "computer.act");
  assert.deepEqual(act.inputSchema.required, ["action"]);
  assert.equal(act.inputSchema.properties.action.type, "object");
  assert.match(act.inputSchema.properties.action.description, /pressText/);
  assert.match(act.inputSchema.properties.action.description, /confirmText/);
  assert.match(act.inputSchema.properties.action.description, /selectText/);
  assert.doesNotMatch(
    act.inputSchema.properties.action.description,
    /executionMode|foreground mode|background mode/,
  );
  assert.match(
    act.inputSchema.properties.action.description,
    /typed unsupported result/,
  );
  assert.deepEqual(act.inputSchema.properties.postActionVisual.enum, [
    "auto",
    "always",
    "never",
  ]);
  const bind = server
    .listTools()
    .find((tool) => tool.name === "computer.bind_app");
  const start = server
    .listTools()
    .find((tool) => tool.name === "computer.start_session");
  assert.equal(start.inputSchema.properties.bind.type, "boolean");
  assert.doesNotMatch(
    `${bind.description} ${JSON.stringify(bind.inputSchema)}`,
    /perform|javascript|eval/i,
  );
});

test("computer use MCP binds one exact app window and indexes one observation", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
  });
  const result = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });

  assert.equal(result.structuredContent.status, "completed");
  assert.match(result.structuredContent.binding.token, /^cua-app-/);
  assert.equal(result.structuredContent.binding.window.id, 123);
  assert.match(
    result.structuredContent.observationRef.observationId,
    /^cua-observation-/,
  );
  assert.equal(result.structuredContent.observationRef.generation, 1);
  assert.equal(
    result.structuredContent.observationRef.elementReferenceKind,
    "ax-property-selector-v1",
  );
  assert.deepEqual(
    result.structuredContent.observationRef.elements.map(
      (element) => element.index,
    ),
    [0, 1],
  );
  await server.close();
});

test("computer use MCP bind fails closed for every non-unique resolution", async () => {
  for (const status of [
    "ambiguous",
    "not-found",
    "window-not-found",
    "implicit-frontmost",
    "unknown",
    undefined,
  ]) {
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(
        fakeNativeClient({
          resolution:
            status === undefined
              ? undefined
              : { status, matchCount: status === "ambiguous" ? 2 : 0 },
        }),
      ),
    });
    const result = await server.callTool("computer.bind_app", {
      app: "Browser",
    });
    assert.equal(result.structuredContent.status, "failed");
    assert.match(
      result.structuredContent.error,
      status === "ambiguous" ? /ambiguous/ : /exact non-minimized/,
    );
    await server.close();
  }
});

test("computer use MCP bind preserves the legacy typed failure for a missing app", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
  });
  const result = await server.callTool("computer.bind_app", {});

  assert.equal(result.structuredContent.ok, false);
  assert.equal(result.structuredContent.tool, "computer.bind_app");
  assert.equal(result.structuredContent.status, "failed");
  assert.match(result.structuredContent.error, /app must be a non-empty string/);
  await server.close();
});

test("computer use MCP bind requires exact PID, bundle, and window identity", async () => {
  for (const options of [
    { processIdentifier: null },
    { bundleIdentifier: null },
  ]) {
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(fakeNativeClient(options)),
    });
    const result = await server.callTool("computer.bind_app", {
      app: "Finder",
      windowId: 123,
    });
    assert.equal(result.structuredContent.status, "failed");
    assert.match(result.structuredContent.error, /exact non-minimized/);
    await server.close();
  }
});

test("computer use MCP act resolves one indexed semantic element on an exact binding", async () => {
  const nativeClient = fakeNativeClient();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const bindingToken = bound.structuredContent.binding.token;
  const observationId =
    bound.structuredContent.observationRef.observationId;
  const result = await server.callTool("computer.act", {
    bindingToken,
    observationId,
    elementIndex: 1,
    action: { type: "setText", text: "draft" },
  });

  assert.equal(result.structuredContent.status, "completed");
  assert.equal(
    result.structuredContent.execution.dispatch,
    "target-bound-background",
  );
  assert.equal(nativeClient.actPayloads.length, 1);
  assert.equal(nativeClient.actPayloads[0].query, "Search");
  await server.close();
});

test("computer use MCP bound act preserves verified foreground dispatch results", async () => {
  const nativeClient = fakeNativeClient();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const result = await server.callTool("computer.act", {
    bindingToken: bound.structuredContent.binding.token,
    observationId: bound.structuredContent.observationRef.observationId,
    action: { type: "key", key: "Tab" },
  });

  assert.equal(result.structuredContent.status, "completed");
  assert.equal(
    result.structuredContent.execution.dispatch,
    "verified-foreground-fallback",
  );
  assert.equal(nativeClient.actPayloads.length, 1);
  await server.close();
});

test("computer use MCP adaptively returns one immediate exact-window crop after dispatch when AX is empty", async () => {
  const nativeClient = fakeNativeClient({ accessibilityElements: [] });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const result = await server.callTool("computer.act", {
    bindingToken: bound.structuredContent.binding.token,
    observationId: bound.structuredContent.observationRef.observationId,
    action: { type: "click", x: 70, y: 55 },
  });

  assert.equal(result.structuredContent.execution.executed, true);
  assert.deepEqual(nativeClient.captureTargetWindowCalls, [123]);
  assert.equal(
    result.structuredContent.result.postActionVisual.capturePhase,
    "post-action",
  );
  assert.equal(result.structuredContent.result.postActionVisual.status, "captured");
  assert.equal(result.structuredContent.result.postActionVisual.stability, "immediate");
  assert.equal(result.structuredContent.result.postActionVisual.settled, false);
  assert.equal(
    result.structuredContent.result.postActionVisual.target.window.id,
    123,
  );
  const images = result.content.filter((item) => item.type === "image");
  assert.equal(images.length, 1);
  assert.equal(images[0]._meta["computerUse/source"], "target-window");
  assert.equal(images[0]._meta["computerUse/capturePhase"], "post-action");
  assert.ok(
    nativeClient.observeCalls.every(
      (call) => call.includeScreenshotData === false,
    ),
  );
  await server.close();
});

test("computer use MCP post-action visual modes preserve AX-rich default and typed omissions", async () => {
  const nativeClient = fakeNativeClient();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const token = bound.structuredContent.binding.token;
  const observationId = bound.structuredContent.observationRef.observationId;
  const automatic = await server.callTool("computer.act", {
    bindingToken: token,
    observationId,
    action: { type: "key", key: "Tab" },
  });
  assert.equal(
    automatic.structuredContent.result.postActionVisual.omission.code,
    "accessibility-content-available",
  );
  assert.deepEqual(nativeClient.captureTargetWindowCalls, []);

  const explicit = await server.callTool("computer.act", {
    bindingToken: token,
    observationId,
    action: { type: "key", key: "Tab" },
    postActionVisual: "always",
  });
  assert.equal(explicit.structuredContent.result.postActionVisual.status, "captured");
  assert.deepEqual(nativeClient.captureTargetWindowCalls, [123]);

  const disabled = await server.callTool("computer.act", {
    bindingToken: token,
    observationId,
    action: { type: "key", key: "Tab" },
    postActionVisual: "never",
  });
  assert.equal(
    disabled.structuredContent.result.postActionVisual.omission.code,
    "post-action-visual-disabled",
  );
  assert.deepEqual(nativeClient.captureTargetWindowCalls, [123]);
  await server.close();
});

test("computer use MCP never emits a post-action crop for blocked dispatch or denied screen recording", async () => {
  const deniedClient = fakeNativeClient({
    accessibilityElements: [],
    screenRecordingGranted: false,
  });
  const deniedServer = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(deniedClient),
  });
  const bound = await deniedServer.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const denied = await deniedServer.callTool("computer.act", {
    bindingToken: bound.structuredContent.binding.token,
    observationId: bound.structuredContent.observationRef.observationId,
    action: { type: "key", key: "Tab" },
  });
  assert.equal(
    denied.structuredContent.result.postActionVisual.omission.code,
    "screen-recording-permission-required",
  );
  assert.deepEqual(deniedClient.captureTargetWindowCalls, []);
  await deniedServer.close();

  const blockedClient = fakeNativeClient({ accessibilityElements: [] });
  const blockedServer = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(blockedClient),
  });
  await blockedServer.callTool("computer.start_session", {
    app: "com.apple.finder",
    windowId: 123,
    planOnly: true,
  });
  const blocked = await blockedServer.callTool("computer.act", {
    action: { type: "click", x: 70, y: 55 },
  });
  assert.equal(blocked.structuredContent.execution.executed, false);
  assert.equal(
    blocked.structuredContent.result.postActionVisual.omission.code,
    "action-not-executed",
  );
  assert.deepEqual(blockedClient.captureTargetWindowCalls, []);
  await blockedServer.close();
});

test("computer use MCP preserves dispatch facts when exact-window post capture is stale or fails", async () => {
  const staleWindow = {
    windowId: 123,
    title: "Target",
    position: { x: 10, y: 20 },
    size: { width: 640, height: 480 },
  };
  const staleClient = fakeNativeClient({
    accessibilityElements: [],
    targetWindow: staleWindow,
    targetWindowSequence: [
      staleWindow,
      staleWindow,
      staleWindow,
      { ...staleWindow, windowId: 456 },
    ],
  });
  const staleServer = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(staleClient),
  });
  const staleBound = await staleServer.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const stale = await staleServer.callTool("computer.act", {
    bindingToken: staleBound.structuredContent.binding.token,
    observationId: staleBound.structuredContent.observationRef.observationId,
    action: { type: "key", key: "Tab" },
  });
  assert.equal(stale.structuredContent.execution.executed, true);
  assert.equal(
    stale.structuredContent.result.postActionVisual.omission?.code,
    "exact-target-window-changed",
  );
  assert.deepEqual(staleClient.captureTargetWindowCalls, []);
  await staleServer.close();

  const failedClient = fakeNativeClient({
    accessibilityElements: [],
    captureTargetWindowError: "capture exceeds bounded image limit",
  });
  const failedServer = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(failedClient),
  });
  const failedBound = await failedServer.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const failed = await failedServer.callTool("computer.act", {
    bindingToken: failedBound.structuredContent.binding.token,
    observationId: failedBound.structuredContent.observationRef.observationId,
    action: { type: "key", key: "Tab" },
  });
  assert.equal(failed.structuredContent.execution.executed, true);
  assert.equal(
    failed.structuredContent.result.postActionVisual.omission.code,
    "post-action-capture-failed",
  );
  assert.deepEqual(failedClient.captureTargetWindowCalls, [123]);
  await failedServer.close();
});

test("computer use MCP omits post-action capture when a newer observation supersedes ownership", async () => {
  let releasePostObservation;
  let enteredPostObservation;
  const postObservationEntered = new Promise((resolve) => {
    enteredPostObservation = resolve;
  });
  const postObservationGate = new Promise((resolve) => {
    releasePostObservation = resolve;
  });
  const nativeClient = fakeNativeClient({
    accessibilityElements: [],
    observeGate(count) {
      if (count === 4) {
        enteredPostObservation();
        return postObservationGate;
      }
      return undefined;
    },
  });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const actionPromise = server.callTool("computer.act", {
    bindingToken: bound.structuredContent.binding.token,
    observationId: bound.structuredContent.observationRef.observationId,
    action: { type: "key", key: "Tab" },
  });
  await postObservationEntered;
  const newerObservation = await server.callTool("computer.observe", {
    bindingToken: bound.structuredContent.binding.token,
  });
  assert.equal(newerObservation.structuredContent.status, "completed");
  releasePostObservation();
  const action = await actionPromise;

  assert.equal(action.structuredContent.execution.executed, true);
  assert.equal(
    action.structuredContent.result.postActionVisual.omission.code,
    "action-superseded",
  );
  assert.deepEqual(nativeClient.captureTargetWindowCalls, []);
  await server.close();
});

test("computer use MCP invalidates coordinate observations on geometry change but keeps semantic references", async () => {
  const targetWindow = {
    windowId: 123,
    title: "Target",
    position: { x: 10, y: 20 },
    size: { width: 640, height: 480 },
  };
  const field = {
    role: "AXTextField",
    title: "Search",
    writable: true,
    bounds: { x: 20, y: 40, width: 100, height: 30 },
    center: { x: 70, y: 55 },
  };
  const nativeClient = fakeNativeClient({
    targetWindow,
    accessibilityElements: [field],
  });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const bindingToken = bound.structuredContent.binding.token;
  const observationId =
    bound.structuredContent.observationRef.observationId;
  targetWindow.position.x = 40;
  field.bounds.x += 30;
  field.center.x += 30;

  const coordinate = await server.callTool("computer.act", {
    bindingToken,
    observationId,
    action: { type: "click", x: 70, y: 55 },
    includeDiagnostics: true,
  });
  assert.equal(coordinate.structuredContent.status, "failed");
  assert.match(
    coordinate.structuredContent.error,
    /geometry changed/,
  );
  assert.equal(nativeClient.actPayloads.length, 0);
  const failedTrace =
    coordinate.structuredContent.debug.fullResult.state.trace.at(-1);
  assert.equal(failedTrace.audit.before.observationSequence, 2);
  assert.notEqual(failedTrace.evidence?.dispatched, true);

  const semantic = await server.callTool("computer.act", {
    bindingToken,
    observationId,
    elementIndex: 0,
    action: { type: "setText", text: "draft" },
  });
  assert.equal(semantic.structuredContent.status, "completed");
  assert.equal(nativeClient.actPayloads.length, 1);
  await server.close();
});

test("computer use MCP revalidates coordinate geometry immediately before dispatch", async () => {
  const targetWindow = {
    windowId: 123,
    title: "Target",
    position: { x: 10, y: 20 },
    size: { width: 640, height: 480 },
  };
  const nativeClient = fakeNativeClient({
    targetWindow,
    onObserve(count, window) {
      if (count === 3) {
        window.position.x = 80;
      }
    },
  });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const result = await server.callTool("computer.act", {
    bindingToken: bound.structuredContent.binding.token,
    observationId: bound.structuredContent.observationRef.observationId,
    action: { type: "click", x: 70, y: 55 },
  });
  assert.equal(result.structuredContent.status, "failed");
  assert.match(result.structuredContent.error, /geometry changed/);
  assert.equal(nativeClient.actPayloads.length, 0);
  await server.close();
});

test("computer use MCP fails closed when an indexed element is replaced by a same-name control", async () => {
  const targetWindow = {
    windowId: 123,
    title: "Target",
    position: { x: 10, y: 20 },
    size: { width: 640, height: 480 },
  };
  const field = {
    role: "AXTextField",
    title: "Search",
    writable: true,
    bounds: { x: 20, y: 40, width: 100, height: 30 },
    center: { x: 70, y: 55 },
  };
  const nativeClient = fakeNativeClient({
    targetWindow,
    accessibilityElements: [field],
    onObserve(count) {
      if (count === 3) {
        field.bounds.x = 220;
        field.center.x = 270;
      }
    },
  });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const result = await server.callTool("computer.act", {
    bindingToken: bound.structuredContent.binding.token,
    observationId: bound.structuredContent.observationRef.observationId,
    elementIndex: 0,
    action: { type: "setText", text: "draft" },
  });
  assert.equal(result.structuredContent.status, "failed");
  assert.match(result.structuredContent.error, /element reference is stale/);
  assert.equal(nativeClient.actPayloads.length, 0);
  await server.close();
});

test("computer use MCP rejects coordinate references without complete geometry", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(
      fakeNativeClient({
        targetWindow: { windowId: 123, title: "Target" },
      }),
    ),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  await assert.rejects(
    server.callTool("computer.act", {
      bindingToken: bound.structuredContent.binding.token,
      observationId: bound.structuredContent.observationRef.observationId,
      action: { type: "click", x: 70, y: 55 },
    }),
    /complete target window geometry/,
  );
  await server.close();
});

test("computer use MCP requires fresh geometry-bound observations for keyboard actions", async () => {
  const targetWindow = {
    windowId: 123,
    title: "Target",
    position: { x: 10, y: 20 },
    size: { width: 640, height: 480 },
  };
  const nativeClient = fakeNativeClient({
    targetWindow,
    onObserve(count, window) {
      if (count === 6) {
        window.position.x = 80;
      }
    },
  });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const bindingToken = bound.structuredContent.binding.token;
  const observationId =
    bound.structuredContent.observationRef.observationId;

  await assert.rejects(
    server.callTool("computer.act", {
      bindingToken,
      action: { type: "typeText", text: "hello 世界" },
    }),
    /keyboard.*require observationId/i,
  );

  const completed = await server.callTool("computer.act", {
    bindingToken,
    observationId,
    action: { type: "typeText", text: "hello 世界" },
    includeDiagnostics: true,
  });
  assert.equal(completed.structuredContent.status, "completed");
  assert.equal(completed.structuredContent.execution.executed, true);
  const dispatched = nativeClient.actPayloads.at(-1);
  assert.equal(dispatched.dispatchGuard.requireGeometry, true);
  assert.deepEqual(dispatched.dispatchGuard.geometry, {
    x: 10,
    y: 20,
    width: 640,
    height: 480,
  });
  assert.equal(
    JSON.stringify(completed.structuredContent).includes("hello 世界"),
    false,
  );
  assert.deepEqual(
    completed.structuredContent.debug.fullResult.action,
    {
      type: "typeText",
      textOmitted: true,
      characterCount: 8,
    },
  );

  const rebound = await server.callTool("computer.observe", {
    bindingToken,
  });
  const stale = await server.callTool("computer.act", {
    bindingToken,
    observationId: rebound.structuredContent.observationRef.observationId,
    action: { type: "key", key: "Enter" },
  });
  assert.equal(stale.structuredContent.status, "failed");
  assert.match(stale.structuredContent.error, /geometry changed/);
  assert.equal(nativeClient.actPayloads.length, 1);
  await server.close();
});

test("coordinate typeText post-focus failures require top-level reconciliation", async () => {
  for (const failure of ["reobserve", "keyboard"]) {
    let focusDispatched = false;
    const nativeClient = fakeNativeClient({
      onObserve() {
        if (failure === "reobserve" && focusDispatched) {
          throw new Error("post-focus observation failed");
        }
      },
      act(payload) {
        if (payload.type === "click") {
          focusDispatched = true;
          return {
            ok: true,
            method: "accessibility-focus",
            dispatchMode: "target-bound-background",
            dispatched: true,
          };
        }
        if (failure === "keyboard" && payload.type === "typeText") {
          throw new Error("keyboard dispatch guard failed");
        }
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
      },
    });
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(nativeClient),
    });
    const bound = await server.callTool("computer.bind_app", {
      app: "com.apple.finder",
      windowId: 123,
    });
    const result = await server.callTool("computer.act", {
      bindingToken: bound.structuredContent.binding.token,
      observationId: bound.structuredContent.observationRef.observationId,
      action: {
        type: "typeText",
        x: 70,
        y: 105,
        text: "sensitive",
      },
    });

    assert.equal(
      focusDispatched,
      true,
      `${failure}: ${JSON.stringify(result.structuredContent)}`,
    );
    assert.equal(
      result.structuredContent.ok,
      false,
      `${failure}: ${JSON.stringify(result.structuredContent)}`,
    );
    assert.equal(
      result.structuredContent.status,
      "reconciliation-required",
      failure,
    );
    assert.equal(result.structuredContent.result.retrySafe, false, failure);
    assert.equal(
      result.structuredContent.result.reconciliationRequired,
      true,
      failure,
    );
    assert.equal(
      result.structuredContent.result.partialSideEffect.kind,
      "coordinate-focus-click",
      failure,
    );
    assert.match(result.structuredContent.error, /Do not retry automatically/);
    await server.close();
  }
});

test("computer use MCP invalidates bindings on exact-window replacement and stop", async () => {
  const targetWindow = {
    windowId: 123,
    title: "Target",
    position: { x: 10, y: 20 },
    size: { width: 640, height: 480 },
  };
  const nativeClient = fakeNativeClient({ targetWindow });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const bound = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  const bindingToken = bound.structuredContent.binding.token;
  targetWindow.windowId = 456;
  const replaced = await server.callTool("computer.act", {
    bindingToken,
    observationId: bound.structuredContent.observationRef.observationId,
    action: { type: "key", key: "Tab" },
  });
  assert.equal(replaced.structuredContent.status, "failed");
  assert.match(replaced.structuredContent.error, /binding is stale/);
  assert.equal(nativeClient.actPayloads.length, 0);

  await server.callTool("computer.stop", { bindingToken });
  await assert.rejects(
    server.callTool("computer.act", {
      bindingToken,
      action: { type: "key", key: "Tab" },
    }),
    /Unknown or expired/,
  );
  await server.close();
});

test("computer use MCP keeps app bindings bounded and expires the oldest token", async () => {
  const options = {};
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient(options)),
  });
  const tokens = [];
  const observationIds = [];
  for (let index = 0; index < 16; index += 1) {
    const bound = await server.callTool("computer.bind_app", {
      app: "com.apple.finder",
      windowId: 123,
    });
    tokens.push(bound.structuredContent.binding.token);
    observationIds.push(
      bound.structuredContent.observationRef.observationId,
    );
  }
  options.resolution = { status: "ambiguous", matchCount: 2 };
  const failed = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  assert.equal(failed.structuredContent.status, "failed");
  const oldestStillValid = await server.callTool("computer.act", {
    bindingToken: tokens[0],
    observationId: observationIds[0],
    action: { type: "key", key: "Tab" },
  });
  assert.equal(oldestStillValid.structuredContent.status, "completed");

  options.resolution = { status: "unique", matchCount: 1 };
  options.cleanup = async () => {
    throw new Error("cleanup failed");
  };
  const newestBinding = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  tokens.push(newestBinding.structuredContent.binding.token);
  observationIds.push(
    newestBinding.structuredContent.observationRef.observationId,
  );
  assert.equal(newestBinding.structuredContent.status, "completed");
  await assert.rejects(
    server.callTool("computer.act", {
      bindingToken: tokens[1],
      action: { type: "key", key: "Tab" },
    }),
    /Unknown or expired/,
  );
  const newest = await server.callTool("computer.act", {
    bindingToken: tokens.at(-1),
    observationId: observationIds.at(-1),
    action: { type: "key", key: "Tab" },
  });
  assert.equal(newest.structuredContent.status, "completed");
  await server.close();
});

test("computer use MCP preserves every binding when capacity is fully leased", async () => {
  const releases = [];
  const entered = [];
  let managerCount = 0;
  const server = createComputerUseMcpServer({
    managerFactory: async (options) => {
      managerCount += 1;
      const index = managerCount - 1;
      let enterAction;
      let releaseAction;
      if (index < 16) {
        entered[index] = new Promise((resolve) => {
          enterAction = resolve;
        });
        const gate = new Promise((resolve) => {
          releaseAction = resolve;
        });
        releases[index] = releaseAction;
        return managerFactoryWithNative(
          fakeNativeClient({
            observeGate(count) {
              if (count === 2) {
                enterAction();
                return gate;
              }
              return undefined;
            },
          }),
        )(options);
      }
      return managerFactoryWithNative(fakeNativeClient())(options);
    },
  });
  const bindings = [];
  for (let index = 0; index < 16; index += 1) {
    bindings.push(
      await server.callTool("computer.bind_app", {
        app: "com.apple.finder",
        windowId: 123,
      }),
    );
  }
  const actions = bindings.map((binding) =>
    server.callTool("computer.act", {
      bindingToken: binding.structuredContent.binding.token,
      observationId: binding.structuredContent.observationRef.observationId,
      action: { type: "key", key: "Tab" },
    }),
  );
  await Promise.all(entered);
  const rejected = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  assert.equal(rejected.structuredContent.status, "failed");
  assert.match(rejected.structuredContent.error, /capacity is busy/);
  releases.forEach((release) => release());
  await Promise.all(actions);
  for (const binding of bindings) {
    const stopped = await server.callTool("computer.stop", {
      bindingToken: binding.structuredContent.binding.token,
    });
    assert.equal(stopped.structuredContent.status, "completed");
  }
  await server.close();
});

test("computer use MCP evicts the oldest non-leased binding at capacity", async () => {
  let releaseOldest;
  let enterOldest;
  const oldestEntered = new Promise((resolve) => {
    enterOldest = resolve;
  });
  const oldestGate = new Promise((resolve) => {
    releaseOldest = resolve;
  });
  let managerCount = 0;
  const server = createComputerUseMcpServer({
    managerFactory: async (options) => {
      managerCount += 1;
      const currentManager = managerCount;
      return managerFactoryWithNative(
        fakeNativeClient({
          observeGate(count) {
            if (currentManager === 1 && count === 2) {
              enterOldest();
              return oldestGate;
            }
            return undefined;
          },
        }),
      )(options);
    },
  });
  const bindings = [];
  for (let index = 0; index < 16; index += 1) {
    bindings.push(
      await server.callTool("computer.bind_app", {
        app: "com.apple.finder",
        windowId: 123,
      }),
    );
  }
  const leased = server.callTool("computer.act", {
    bindingToken: bindings[0].structuredContent.binding.token,
    observationId: bindings[0].structuredContent.observationRef.observationId,
    action: { type: "key", key: "Tab" },
  });
  await oldestEntered;
  const newest = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  assert.equal(newest.structuredContent.status, "completed");
  releaseOldest();
  await leased;
  const leasedStillValid = await server.callTool("computer.stop", {
    bindingToken: bindings[0].structuredContent.binding.token,
  });
  assert.equal(leasedStillValid.structuredContent.status, "completed");
  await assert.rejects(
    server.callTool("computer.stop", {
      bindingToken: bindings[1].structuredContent.binding.token,
    }),
    /Unknown or expired/,
  );
  const thirdStillValid = await server.callTool("computer.stop", {
    bindingToken: bindings[2].structuredContent.binding.token,
  });
  assert.equal(thirdStillValid.structuredContent.status, "completed");
  await server.close();
});

test("computer use MCP replaces a named binding at capacity without evicting a third party", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: async (options) =>
      managerFactoryWithNative(fakeNativeClient())(options),
  });
  const named = await server.callTool("computer.start_session", {
    sessionId: "capacity-replacement",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  const thirdParties = [];
  for (let index = 0; index < 15; index += 1) {
    thirdParties.push(
      await server.callTool("computer.bind_app", {
        app: "com.apple.finder",
        windowId: 123,
      }),
    );
  }
  const replacement = await server.callTool("computer.start_session", {
    sessionId: "capacity-replacement",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  assert.equal(replacement.structuredContent.status, "completed");
  await assert.rejects(
    server.callTool("computer.stop", {
      bindingToken: named.structuredContent.binding.token,
    }),
    /Unknown or expired/,
  );
  for (const binding of thirdParties) {
    const stopped = await server.callTool("computer.stop", {
      bindingToken: binding.structuredContent.binding.token,
    });
    assert.equal(stopped.structuredContent.status, "completed");
  }
  const replacementStopped = await server.callTool("computer.stop", {
    bindingToken: replacement.structuredContent.binding.token,
  });
  assert.equal(replacementStopped.structuredContent.status, "completed");
  await server.close();
});

test("computer use MCP bounds eviction cleanup that never resolves", async () => {
  const options = {};
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient(options)),
  });
  const tokens = [];
  for (let index = 0; index < 16; index += 1) {
    const bound = await server.callTool("computer.bind_app", {
      app: "com.apple.finder",
      windowId: 123,
    });
    tokens.push(bound.structuredContent.binding.token);
  }
  options.cleanup = () => new Promise(() => {});
  const startedAt = Date.now();
  const newest = await server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  assert.equal(newest.structuredContent.status, "completed");
  assert.ok(Date.now() - startedAt < 2_000);
  await assert.rejects(
    server.callTool("computer.act", {
      bindingToken: tokens[0],
      action: { type: "key", key: "Tab" },
    }),
    /Unknown or expired/,
  );
  options.cleanup = async () => {};
  await server.close();
});

test("computer use MCP close blocks an in-flight bind from committing a live token", async () => {
  let releaseObserve;
  let observed;
  const enteredObserve = new Promise((resolve) => {
    observed = resolve;
  });
  const gatePromise = new Promise((resolve) => {
    releaseObserve = resolve;
  });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(
      fakeNativeClient({
        observeGate(count) {
          if (count === 1) {
            observed();
            return gatePromise;
          }
          return undefined;
        },
      }),
    ),
  });
  const bindingPromise = server.callTool("computer.bind_app", {
    app: "com.apple.finder",
    windowId: 123,
  });
  await enteredObserve;
  const closePromise = server.close();
  releaseObserve();
  const [binding] = await Promise.all([bindingPromise, closePromise]);
  assert.equal(binding.structuredContent.status, "failed");
  assert.match(binding.structuredContent.error, /server is closing/);
  await assert.rejects(
    server.callTool("computer.act", {
      bindingToken: "any",
      action: { type: "key", key: "Tab" },
    }),
    /server is closing/,
  );
});

test("computer use MCP inventory is sessionless and returns typed app/window resolution", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
  });
  const result = await server.callTool("computer.inventory", {
    bundle: "com.apple.finder",
    windowId: 123,
  });
  assert.equal(result.structuredContent.tool, "computer.inventory");
  assert.equal(result.structuredContent.inventory.appCount, 1);
  assert.equal(result.structuredContent.inventory.windowCount, 1);
  assert.equal(result.structuredContent.inventory.resolution.status, "unique");
  assert.equal(result.structuredContent.sessionId, undefined);
  await server.close();
});

test("computer use MCP inventory preserves ambiguous and not-found resolution evidence", async () => {
  for (const expectedStatus of ["ambiguous", "not-found"]) {
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(
        fakeNativeClient({
          inventoryResult(filters) {
            const apps =
              expectedStatus === "ambiguous"
                ? [
                    {
                      name: "Browser",
                      bundleIdentifier: "example.browser.one",
                      windows: [{ windowId: 11 }, { windowId: 12 }],
                    },
                    {
                      name: "Browser",
                      bundleIdentifier: "example.browser.two",
                      windows: [{ windowId: 21 }],
                    },
                  ]
                : [];
            return {
              apps,
              appCount: apps.length,
              windowCount: apps.reduce(
                (count, app) => count + app.windows.length,
                0,
              ),
              accessibilityTrusted: true,
              screenRecordingGranted: false,
              resolution: {
                requested: true,
                status: expectedStatus,
                matchCount: apps.length,
                app: filters.app,
              },
            };
          },
        }),
      ),
    });
    const result = await server.callTool("computer.inventory", {
      app: "Browser",
    });
    assert.equal(
      result.structuredContent.inventory.resolution.status,
      expectedStatus,
    );
    assert.equal(
      result.structuredContent.inventory.windowCount,
      expectedStatus === "ambiguous" ? 3 : 0,
    );
    assert.equal(
      result.structuredContent.permissions.accessibilityTrusted,
      true,
    );
    await server.close();
  }
});

test("computer use MCP selectText never reports execution when AX range dispatch is unsupported", async () => {
  const nativeClient = fakeNativeClient({ selectTextSupported: false });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  await server.callTool("computer.start_session", {});
  const result = await server.callTool("computer.act", {
    action: {
      type: "selectText",
      query: "Search",
      selectionType: "text",
      text: "draft",
      prefix: "before",
    },
  });
  assert.equal(result.structuredContent.result.ok, false);
  assert.equal(result.structuredContent.result.dispatched, false);
  assert.equal(result.structuredContent.execution.executed, false);
  assert.equal(
    result.structuredContent.result.limitation.code,
    "ax-selected-text-range-unsupported",
  );
  await server.close();
});

test("computer use MCP selectText preserves text and cursor range modes with context", async () => {
  const nativeClient = fakeNativeClient();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  await server.callTool("computer.start_session", {});

  for (const selectionType of ["text", "cursor_before", "cursor_after"]) {
    const result = await server.callTool("computer.act", {
      action: {
        type: "selectText",
        query: "Search",
        selectionType,
        text: "draft",
        prefix: "before ",
        suffix: " after",
      },
    });
    assert.equal(result.structuredContent.execution.executed, true);
    assert.equal(result.structuredContent.result.selectionType, selectionType);
    assert.equal(
      result.structuredContent.result.range.length,
      selectionType === "text" ? 5 : 0,
    );
  }
  assert.equal(nativeClient.actPayloads.length, 3);
  assert.equal(nativeClient.actPayloads[2].prefix, "before ");
  assert.equal(nativeClient.actPayloads[2].suffix, " after");
  await server.close();
});

test("computer use MCP rejects non-string setText AXValue", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
  });
  await server.callTool("computer.start_session", {});
  await assert.rejects(
    server.callTool("computer.act", {
      action: { type: "setText", query: "Search", text: 42 },
    }),
    /string AXValue/,
  );
  await server.close();
});

test("computer use MCP start returns resolved bind identity and typed ambiguity evidence", async () => {
  const resolution = {
    status: "ambiguous",
    matchCount: 2,
    requestedApp: "Browser",
  };
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(
      fakeNativeClient({ resolution }),
    ),
  });

  const result = await server.callTool("computer.start_session", {
    app: "Browser",
  });

  assert.deepEqual(result.structuredContent.resolution, resolution);
  assert.equal(result.structuredContent.binding, undefined);
  assert.equal(result.structuredContent.observationRef, undefined);
  await server.close();
});

test("computer use MCP start can atomically bind one named exact-window session", async () => {
  let cleanupCount = 0;
  const options = {
    cleanup: async () => {
      cleanupCount += 1;
    },
  };
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient(options)),
  });

  const first = await server.callTool("computer.start_session", {
    sessionId: "named-binding",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
    confirmRisk: "all",
  });
  assert.equal(first.structuredContent.status, "completed");
  assert.equal(first.structuredContent.sessionId, "named-binding");
  assert.match(first.structuredContent.binding.token, /^cua-app-/);
  assert.equal(first.structuredContent.binding.window.id, 123);
  assert.match(
    first.structuredContent.observationRef.observationId,
    /^cua-observation-/,
  );
  const firstToken = first.structuredContent.binding.token;
  const firstObservationId =
    first.structuredContent.observationRef.observationId;

  options.resolution = { status: "ambiguous", matchCount: 2 };
  const failedReplacement = await server.callTool("computer.start_session", {
    sessionId: "named-binding",
    app: "com.apple.finder",
    bind: true,
  });
  assert.equal(failedReplacement.structuredContent.status, "failed");
  assert.match(failedReplacement.structuredContent.error, /ambiguous/);
  const preserved = await server.callTool("computer.act", {
    bindingToken: firstToken,
    observationId: firstObservationId,
    action: { type: "key", key: "Tab" },
  });
  assert.equal(preserved.structuredContent.status, "completed");
  assert.equal(cleanupCount, 1);

  options.resolution = { status: "unique", matchCount: 1 };
  const replacement = await server.callTool("computer.start_session", {
    sessionId: "named-binding",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  assert.equal(replacement.structuredContent.status, "completed");
  assert.notEqual(replacement.structuredContent.binding.token, firstToken);
  await assert.rejects(
    server.callTool("computer.act", {
      bindingToken: firstToken,
      observationId: firstObservationId,
      action: { type: "key", key: "Tab" },
    }),
    /Unknown or expired/,
  );
  assert.equal(cleanupCount, 2);
  await server.close();
});

test("computer use MCP rejects named binding replacement while its action is active", async () => {
  let releaseActionObserve;
  let enterActionObserve;
  const actionObserveEntered = new Promise((resolve) => {
    enterActionObserve = resolve;
  });
  const actionObserveGate = new Promise((resolve) => {
    releaseActionObserve = resolve;
  });
  let cleanupCount = 0;
  const nativeClient = fakeNativeClient({
    observeGate(count) {
      if (count === 2) {
        enterActionObserve();
        return actionObserveGate;
      }
      return undefined;
    },
    cleanup: async () => {
      cleanupCount += 1;
    },
  });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  const started = await server.callTool("computer.start_session", {
    sessionId: "active-binding",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  const token = started.structuredContent.binding.token;
  const observationId = started.structuredContent.observationRef.observationId;
  const actionPromise = server.callTool("computer.act", {
    bindingToken: token,
    observationId,
    action: { type: "key", key: "Tab" },
  });
  await actionObserveEntered;
  const replacement = await server.callTool("computer.start_session", {
    sessionId: "active-binding",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  assert.equal(replacement.structuredContent.status, "failed");
  assert.match(replacement.structuredContent.error, /busy with an active action/);
  assert.equal(cleanupCount, 1);
  releaseActionObserve();
  assert.equal((await actionPromise).structuredContent.status, "completed");
  const preserved = await server.callTool("computer.act", {
    bindingToken: token,
    observationId,
    action: { type: "key", key: "Tab" },
  });
  assert.equal(preserved.structuredContent.status, "completed");
  await server.close();
});

test("computer use MCP lets the latest named binding invocation win", async () => {
  let releaseFirstObserve;
  let enterFirstObserve;
  const firstObserveEntered = new Promise((resolve) => {
    enterFirstObserve = resolve;
  });
  const firstObserveGate = new Promise((resolve) => {
    releaseFirstObserve = resolve;
  });
  let managerCount = 0;
  const server = createComputerUseMcpServer({
    managerFactory: async (options) => {
      managerCount += 1;
      const currentManager = managerCount;
      const nativeClient = fakeNativeClient({
        observeGate(count) {
          if (currentManager === 1 && count === 1) {
            enterFirstObserve();
            return firstObserveGate;
          }
          return undefined;
        },
      });
      return managerFactoryWithNative(nativeClient)(options);
    },
  });
  const firstPromise = server.callTool("computer.start_session", {
    sessionId: "racing-binding",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  await firstObserveEntered;
  const second = await server.callTool("computer.start_session", {
    sessionId: "racing-binding",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  assert.equal(second.structuredContent.status, "completed");
  releaseFirstObserve();
  const first = await firstPromise;
  assert.equal(first.structuredContent.status, "failed");
  assert.match(first.structuredContent.error, /superseded or cancelled/);
  const current = await server.callTool("computer.act", {
    bindingToken: second.structuredContent.binding.token,
    observationId: second.structuredContent.observationRef.observationId,
    action: { type: "key", key: "Tab" },
  });
  assert.equal(current.structuredContent.status, "completed");
  await server.close();
});

test("computer use MCP stop cancels a staged named binding", async () => {
  let releaseObserve;
  let enterObserve;
  const observeEntered = new Promise((resolve) => {
    enterObserve = resolve;
  });
  const observeGate = new Promise((resolve) => {
    releaseObserve = resolve;
  });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(
      fakeNativeClient({
        observeGate(count) {
          if (count === 1) {
            enterObserve();
            return observeGate;
          }
          return undefined;
        },
      }),
    ),
  });
  const startPromise = server.callTool("computer.start_session", {
    sessionId: "staged-binding",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  await observeEntered;
  const stopped = await server.callTool("computer.stop", {
    sessionId: "staged-binding",
  });
  assert.equal(stopped.structuredContent.status, "skipped");
  releaseObserve();
  const started = await startPromise;
  assert.equal(started.structuredContent.status, "failed");
  assert.match(started.structuredContent.error, /superseded or cancelled/);
  const stoppedAgain = await server.callTool("computer.stop", {
    sessionId: "staged-binding",
  });
  assert.equal(stoppedAgain.structuredContent.status, "skipped");
  await server.close();
});

test("computer use MCP stop removes an existing binding and cancels its staged replacement", async () => {
  let releaseReplacementObserve;
  let enterReplacementObserve;
  const replacementObserveEntered = new Promise((resolve) => {
    enterReplacementObserve = resolve;
  });
  const replacementObserveGate = new Promise((resolve) => {
    releaseReplacementObserve = resolve;
  });
  let managerCount = 0;
  const server = createComputerUseMcpServer({
    managerFactory: async (options) => {
      managerCount += 1;
      const currentManager = managerCount;
      return managerFactoryWithNative(
        fakeNativeClient({
          observeGate(count) {
            if (currentManager === 2 && count === 1) {
              enterReplacementObserve();
              return replacementObserveGate;
            }
            return undefined;
          },
        }),
      )(options);
    },
  });
  const existing = await server.callTool("computer.start_session", {
    sessionId: "replace-then-stop",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  const replacementPromise = server.callTool("computer.start_session", {
    sessionId: "replace-then-stop",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  await replacementObserveEntered;
  const stopped = await server.callTool("computer.stop", {
    sessionId: "replace-then-stop",
  });
  assert.equal(stopped.structuredContent.status, "completed");
  releaseReplacementObserve();
  const replacement = await replacementPromise;
  assert.equal(replacement.structuredContent.status, "failed");
  assert.match(replacement.structuredContent.error, /superseded or cancelled/);
  await assert.rejects(
    server.callTool("computer.act", {
      bindingToken: existing.structuredContent.binding.token,
      observationId: existing.structuredContent.observationRef.observationId,
      action: { type: "key", key: "Tab" },
    }),
    /Unknown or expired/,
  );
  await server.close();
});

test("computer use MCP never lets a slow stop delete a newer named binding", async () => {
  let releaseCleanup;
  let enterCleanup;
  const cleanupEntered = new Promise((resolve) => {
    enterCleanup = resolve;
  });
  const cleanupGate = new Promise((resolve) => {
    releaseCleanup = resolve;
  });
  let managerCount = 0;
  const server = createComputerUseMcpServer({
    managerFactory: async (options) => {
      managerCount += 1;
      const currentManager = managerCount;
      return managerFactoryWithNative(
        fakeNativeClient({
          cleanup: async () => {
            if (currentManager === 1) {
              enterCleanup();
              await cleanupGate;
            }
          },
        }),
      )(options);
    },
  });
  await server.callTool("computer.start_session", {
    sessionId: "slow-stop",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  const stopPromise = server.callTool("computer.stop", {
    sessionId: "slow-stop",
  });
  await cleanupEntered;
  const newer = await server.callTool("computer.start_session", {
    sessionId: "slow-stop",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  releaseCleanup();
  assert.equal((await stopPromise).structuredContent.status, "completed");
  const current = await server.callTool("computer.act", {
    bindingToken: newer.structuredContent.binding.token,
    observationId: newer.structuredContent.observationRef.observationId,
    action: { type: "key", key: "Tab" },
  });
  assert.equal(current.structuredContent.status, "completed");
  await server.close();
});

test("computer use MCP does not publish a replacement stopped during prior cleanup", async () => {
  let releasePriorCleanup;
  let enterPriorCleanup;
  const priorCleanupEntered = new Promise((resolve) => {
    enterPriorCleanup = resolve;
  });
  const priorCleanupGate = new Promise((resolve) => {
    releasePriorCleanup = resolve;
  });
  let managerCount = 0;
  const server = createComputerUseMcpServer({
    managerFactory: async (options) => {
      managerCount += 1;
      const currentManager = managerCount;
      return managerFactoryWithNative(
        fakeNativeClient({
          cleanup: async () => {
            if (currentManager === 1) {
              enterPriorCleanup();
              await priorCleanupGate;
            }
          },
        }),
      )(options);
    },
  });
  await server.callTool("computer.start_session", {
    sessionId: "stop-during-prior-cleanup",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  const replacementPromise = server.callTool("computer.start_session", {
    sessionId: "stop-during-prior-cleanup",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  await priorCleanupEntered;
  const stopped = await server.callTool("computer.stop", {
    sessionId: "stop-during-prior-cleanup",
  });
  assert.equal(stopped.structuredContent.status, "completed");
  const replacement = await replacementPromise;
  assert.equal(replacement.structuredContent.status, "failed");
  assert.match(replacement.structuredContent.error, /superseded or cancelled/);
  releasePriorCleanup();
  const stoppedAgain = await server.callTool("computer.stop", {
    sessionId: "stop-during-prior-cleanup",
  });
  assert.equal(stoppedAgain.structuredContent.status, "skipped");
  await server.close();
});

test("computer use MCP removes a committed candidate when its newer replacement fails", async () => {
  let releasePriorCleanup;
  let enterPriorCleanup;
  const priorCleanupEntered = new Promise((resolve) => {
    enterPriorCleanup = resolve;
  });
  const priorCleanupGate = new Promise((resolve) => {
    releasePriorCleanup = resolve;
  });
  let releaseNewerObserve;
  let enterNewerObserve;
  const newerObserveEntered = new Promise((resolve) => {
    enterNewerObserve = resolve;
  });
  const newerObserveGate = new Promise((resolve) => {
    releaseNewerObserve = resolve;
  });
  let managerCount = 0;
  let newerPromise;
  let server;
  server = createComputerUseMcpServer({
    managerFactory: async (options) => {
      managerCount += 1;
      const currentManager = managerCount;
      return managerFactoryWithNative(
        fakeNativeClient({
          ...(currentManager === 3
            ? { resolution: { status: "ambiguous", matchCount: 2 } }
            : {}),
          observeGate(count) {
            if (currentManager === 3 && count === 1) {
              enterNewerObserve();
              return newerObserveGate;
            }
            return undefined;
          },
          cleanup: async () => {
            if (currentManager === 1) {
              newerPromise = server.callTool("computer.start_session", {
                sessionId: "failed-newer-replacement",
                app: "com.apple.finder",
                bind: true,
              });
              enterPriorCleanup();
              await priorCleanupGate;
            }
          },
        }),
      )(options);
    },
  });
  await server.callTool("computer.start_session", {
    sessionId: "failed-newer-replacement",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  const committedPromise = server.callTool("computer.start_session", {
    sessionId: "failed-newer-replacement",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  await priorCleanupEntered;
  await newerObserveEntered;
  const committed = await committedPromise;
  assert.equal(committed.structuredContent.status, "failed");
  assert.match(committed.structuredContent.error, /superseded or cancelled/);
  releaseNewerObserve();
  const newer = await newerPromise;
  assert.equal(newer.structuredContent.status, "failed");
  assert.match(newer.structuredContent.error, /ambiguous/);
  releasePriorCleanup();
  const stopped = await server.callTool("computer.stop", {
    sessionId: "failed-newer-replacement",
  });
  assert.equal(stopped.structuredContent.status, "skipped");
  await server.close();
});

test("computer use MCP never lets a slow legacy start replace a newer bound start", async () => {
  let releaseLegacyObserve;
  let enterLegacyObserve;
  const legacyObserveEntered = new Promise((resolve) => {
    enterLegacyObserve = resolve;
  });
  const legacyObserveGate = new Promise((resolve) => {
    releaseLegacyObserve = resolve;
  });
  let managerCount = 0;
  const server = createComputerUseMcpServer({
    managerFactory: async (options) => {
      managerCount += 1;
      const currentManager = managerCount;
      return managerFactoryWithNative(
        fakeNativeClient({
          observeGate(count) {
            if (currentManager === 1 && count === 1) {
              enterLegacyObserve();
              return legacyObserveGate;
            }
            return undefined;
          },
        }),
      )(options);
    },
  });
  const legacyPromise = server.callTool("computer.start_session", {
    sessionId: "slow-legacy-start",
    app: "com.apple.finder",
  });
  await legacyObserveEntered;
  const newer = await server.callTool("computer.start_session", {
    sessionId: "slow-legacy-start",
    app: "com.apple.finder",
    windowId: 123,
    bind: true,
  });
  releaseLegacyObserve();
  await assert.rejects(legacyPromise, /superseded or cancelled/);
  const current = await server.callTool("computer.act", {
    bindingToken: newer.structuredContent.binding.token,
    observationId: newer.structuredContent.observationRef.observationId,
    action: { type: "key", key: "Tab" },
  });
  assert.equal(current.structuredContent.status, "completed");
  await server.close();
});

test("computer use MCP observe returns typed evidence without screenshot data by default", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
  });
  const started = await server.callTool("computer.start_session", {
    app: "com.apple.finder",
  });
  assert.equal(started.isError, false);
  assert.equal(started.structuredContent.protocol, "computer-use-facts-v1");
  assert.equal(started.structuredContent.sessionId, "default");
  assert.equal(
    started.structuredContent.permissions.screenRecording,
    "granted",
  );
  assert.equal(
    started.structuredContent.permissions.accessibilityTrusted,
    true,
  );
  assert.equal(started.structuredContent.observation, undefined);
  assert.equal(started.structuredContent.image, undefined);
  assert.equal(started.structuredContent.state, undefined);
  assert.equal(started.structuredContent.audit, undefined);
  assert.equal(started.structuredContent.binding, undefined);
  assert.equal(started.structuredContent.observationRef, undefined);
  assert.equal(started.content.length, 1);
  assert.match(started.content[0].text, /computer.start_session/);
  await server.close();
});

test("computer use MCP returns screenshots as image content without duplicating base64", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
  });
  const started = await server.callTool("computer.start_session", {
    app: "com.apple.finder",
    includeScreenshotData: true,
  });

  assert.equal(started.content.length, 2);
  assert.deepEqual(started.content[1], {
    type: "image",
    data: "AAAA",
    mimeType: "image/png",
    _meta: {
      "computerUse/source": "desktop",
      "codex/imageDetail": "auto",
    },
  });
  const screenshot = started.structuredContent.image;
  assert.equal(screenshot.dataUrl, undefined);
  assert.equal(screenshot.dataOmitted, true);
  assert.equal(screenshot.imageContentIncluded, true);
  assert.equal(screenshot.source, "desktop");
  assert.doesNotMatch(JSON.stringify(started.structuredContent), /AAAA/);
  await server.close();
});

test("computer use MCP stop never replays old images unless explicitly requested", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
  });
  for (const [sessionId, stopArgs] of [
    ["stop-omitted", {}],
    ["stop-false", { includeScreenshotData: false }],
  ]) {
    const started = await server.callTool("computer.start_session", {
      sessionId,
      includeScreenshotData: true,
    });
    assert.equal(started.content[1].type, "image");

    const stopped = await server.callTool("computer.stop", {
      sessionId,
      ...stopArgs,
    });
    assert.equal(stopped.content.length, 1);
    assert.equal(stopped.structuredContent.image, undefined);
  }
  await server.close();
});

test("computer use MCP blocks find_text when Accessibility is not trusted", async () => {
  const nativeClient = fakeNativeClient({ accessibilityTrusted: false });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  await server.callTool("computer.start_session", {});
  const result = await server.callTool("computer.find_text", {
    text: "Continue",
  });
  assert.equal(result.isError, false);
  assert.equal(result.structuredContent.status, "blocked");
  assert.equal(result.structuredContent.result.ok, false);
  assert.equal(result.structuredContent.policy.kind, "needs-permission");
  assert.match(
    result.structuredContent.policy.reason,
    /Accessibility permission/,
  );
  assert.equal(nativeClient.actPayloads.length, 0);
  assert.ok(result.structuredContent.sequence > 0);
  assert.equal(result.structuredContent.audit, undefined);
  await server.close();
});

test("computer use MCP reports unsupported pointer routing and verified keyboard fallback", async () => {
  const pointerActions = [
    { type: "doubleClick", x: 70, y: 55 },
    { type: "rightClick", x: 70, y: 55 },
    { type: "scroll", x: 70, y: 55, deltaY: -120 },
    { type: "drag", from: { x: 10, y: 20 }, to: { x: 30, y: 40 } },
  ];
  const keyboardActions = [
    { type: "key", key: "Tab" },
    { type: "hotkey", key: "p", modifiers: ["cmd"] },
    { type: "type", text: "hello" },
  ];
  const pasteAction = { type: "paste", text: "unicode 😀" };
  for (const targetVisibility of ["frontmost", "background"]) {
    const nativeClient = fakeNativeClient({ targetVisibility });
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(nativeClient),
    });
    await server.callTool("computer.start_session", {});
    for (const action of pointerActions) {
      const result = await server.callTool("computer.act", { action });
      assert.equal(result.structuredContent.status, "blocked");
      assert.equal(
        result.structuredContent.policy.kind,
        "target-bound-action-unsupported",
      );
      assert.equal(result.structuredContent.execution.dispatch, "unsupported");
      assert.equal(result.structuredContent.execution.executed, false);
      assert.equal(result.structuredContent.result.dispatched, false);
      assert.equal(
        result.structuredContent.result.limitation.code,
        "background-exact-window-routing-unsupported",
      );
    }
    for (const action of keyboardActions) {
      const result = await server.callTool("computer.act", { action });
      if (targetVisibility === "frontmost") {
        assert.equal(result.structuredContent.status, "completed");
        assert.equal(result.structuredContent.execution.executed, true);
        assert.equal(
          result.structuredContent.result.dispatchMode,
          "verified-foreground-fallback",
        );
      } else {
        assert.equal(result.structuredContent.status, "blocked");
        assert.equal(result.structuredContent.execution.executed, false);
        assert.equal(result.structuredContent.execution.dispatch, "unsupported");
      }
    }
    const pasteResult = await server.callTool("computer.act", {
      action: pasteAction,
    });
    assert.equal(pasteResult.structuredContent.status, "blocked");
    assert.equal(
      pasteResult.structuredContent.result.dispatchMode,
      "unsupported",
    );
    assert.equal(
      nativeClient.actPayloads.length,
      pointerActions.length + keyboardActions.length + 1,
    );
    await server.close();
  }
});

test("computer use MCP dispatches coordinate click through exact-window Accessibility in frontmost and background states", async () => {
  for (const targetVisibility of ["frontmost", "background"]) {
    const nativeClient = fakeNativeClient({ targetVisibility });
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNativeAndOverlay(
        nativeClient,
        fakeOverlayController(),
      ),
    });
    await server.callTool("computer.start_session", {
      app: "com.apple.finder",
      windowId: 123,
    });

    const result = await server.callTool("computer.act", {
      action: { type: "click", x: 70, y: 55 },
      includeDiagnostics: true,
    });

    assert.equal(result.structuredContent.status, "completed");
    assert.equal(result.structuredContent.result.method, "accessibility-press");
    assert.equal(
      result.structuredContent.execution.dispatch,
      "target-bound-background",
    );
    assert.equal(
      result.structuredContent.debug.fullResult.state.trace.at(-1)
        .visualProof.systemCursorMoved,
      false,
    );
    assert.deepEqual(nativeClient.actPayloads, [
      {
        type: "click",
        targetApp: "com.apple.finder",
        targetPid: 42,
        targetWindowId: 123,
        x: 70,
        y: 55,
      },
    ]);
    await server.close();
  }
});

test("computer use MCP exposes coordinate rejection diagnostics only in full diagnostics", async () => {
  const nativeClient = fakeNativeClient({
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
      },
    },
  });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNativeAndOverlay(
      nativeClient,
      fakeOverlayController(),
    ),
  });
  await server.callTool("computer.start_session", {
    app: "com.apple.finder",
    windowId: 123,
  });

  const compact = await server.callTool("computer.act", {
    action: { type: "click", x: 70, y: 55 },
  });
  assert.equal(compact.structuredContent.status, "blocked");
  assert.equal(
    compact.structuredContent.policy.kind,
    "target-bound-action-unsupported",
  );
  assert.equal(
    compact.structuredContent.result.limitation.code,
    "target-bound-action-unsupported",
  );
  assert.equal(compact.structuredContent.debug, undefined);
  assert.doesNotMatch(
    JSON.stringify(compact.structuredContent),
    /coordinateHitTest|parent-exhausted|indistinguishable-window/,
  );

  const diagnostic = await server.callTool("computer.act", {
    action: { type: "click", x: 70, y: 55 },
    includeDiagnostics: true,
  });
  const trace =
    diagnostic.structuredContent.debug.fullResult.state.trace.at(-1);
  assert.equal(diagnostic.structuredContent.status, "blocked");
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
  });
  await server.close();
});

test("computer use MCP rejects legacy executionMode before dispatch", async () => {
  const nativeClient = fakeNativeClient();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });

  await assert.rejects(
    server.callTool("computer.act", {
      action: { type: "key", key: "Tab", executionMode: "foreground" },
    }),
    (error) => {
      assert.equal(error.code, -32602);
      assert.match(error.message, /executionMode is no longer supported/);
      return true;
    },
  );
  assert.deepEqual(nativeClient.actPayloads, []);
  assert.deepEqual(nativeClient.observeCalls, []);
  await server.close();
});

test("computer use MCP action supports pressText semantic AX press evidence", async () => {
  const nativeClient = fakeNativeClient();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNativeAndOverlay(
      nativeClient,
      fakeOverlayController(),
    ),
  });
  await server.callTool("computer.start_session", {});
  const result = await server.callTool("computer.act", {
    action: { type: "pressText", text: "Continue" },
  });

  assert.equal(result.structuredContent.status, "completed");
  assert.equal(result.structuredContent.policy, undefined);
  assert.equal(result.structuredContent.result.method, "accessibility-press");
  assert.equal(result.structuredContent.result.matchStatus, "unique");
  assert.equal(result.structuredContent.result.control.category, "button");
  assert.equal(result.structuredContent.result.control.pressable, true);
  assert.doesNotMatch(JSON.stringify(result.structuredContent), /AXButton/);
  assert.deepEqual(nativeClient.actPayloads, [
    {
      type: "pressText",
      targetApp: "com.apple.finder",
      targetWindowId: 123,
      text: "Continue",
    },
  ]);
  await server.close();
});

test("computer use MCP background semantic actions do not activate the target", async () => {
  const nativeClient = fakeNativeClient({ targetVisibility: "background" });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  await server.callTool("computer.start_session", { app: "com.apple.finder" });
  for (const action of [
    { type: "click", x: 70, y: 55 },
    { type: "pressText", text: "Continue" },
    { type: "clickText", text: "Continue" },
    { type: "setText", query: "Search", text: "draft" },
    { type: "confirmText", query: "Search" },
  ]) {
    const result = await server.callTool("computer.act", { action });
    assert.equal(result.structuredContent.status, "completed");
    assert.equal(result.structuredContent.execution.mode, undefined);
    assert.equal(
      result.structuredContent.execution.dispatch,
      "target-bound-background",
    );
  }
  assert.equal(nativeClient.actPayloads.length, 5);
  assert(
    nativeClient.actPayloads.every(
      (payload) => payload.targetWindowId === 123,
    ),
  );
  await server.close();
});

test("computer use MCP setText accepts one writable AXComboBox matched by description", async () => {
  const bounds = { x: 376.5, y: 36, width: 1077.5, height: 32 };
  const nativeClient = fakeNativeClient({
    targetVisibility: "background",
    bundleIdentifier: "example.browser",
    targetWindow: {
      windowId: 299068,
      title: "Background browser",
      position: { x: 300, y: 20 },
      size: { width: 1200, height: 800 },
    },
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
  });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
  });
  await server.callTool("computer.start_session", {
    app: "example.browser",
    windowId: 299068,
  });
  const result = await server.callTool("computer.act", {
    action: {
      type: "setText",
      query: "enter address",
      text: "https://example.com",
    },
  });

  assert.equal(result.structuredContent.status, "completed");
  assert.equal(
    result.structuredContent.execution.dispatch,
    "target-bound-background",
  );
  assert.equal(result.structuredContent.result.matchStatus, "unique");
  assert.equal(nativeClient.actPayloads.length, 1);
  assert.deepEqual(nativeClient.actPayloads[0], {
    type: "setText",
    targetApp: "example.browser",
    targetWindowId: 299068,
    query: "enter address",
    text: "https://example.com",
    selector: {
      version: "ax-candidate-selector-v1",
      role: "AXComboBox",
      description: "use search, or enter address",
      bounds,
    },
  });
  await server.close();
});

test("computer use MCP setText rejects normalized-empty queries without native dispatch", async () => {
  for (const query of ["\u200B", "\u0001"]) {
    const nativeClient = fakeNativeClient();
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(nativeClient),
    });
    await server.callTool("computer.start_session", {});
    const result = await server.callTool("computer.act", {
      action: { type: "setText", query, text: "draft" },
    });

    assert.equal(result.structuredContent.status, "failed");
    assert.equal(result.structuredContent.execution.executed, false);
    assert.equal(result.structuredContent.result.matchStatus, "none");
    assert.deepEqual(nativeClient.actPayloads, []);
    await server.close();
  }
});

test("computer use MCP reports unsupported AXConfirm as target-bound capability without dispatch", async () => {
  const nativeClient = fakeNativeClient({ confirmUnsupported: true });
  const overlayController = fakeOverlayController();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNativeAndOverlay(
      nativeClient,
      overlayController,
    ),
  });
  await server.callTool("computer.start_session", {});
  const result = await server.callTool("computer.act", {
    action: { type: "confirmText", query: "Search" },
  });

  assert.equal(result.structuredContent.status, "blocked");
  assert.equal(
    result.structuredContent.policy.kind,
    "target-bound-action-unsupported",
  );
  assert.equal(result.structuredContent.result.dispatched, false);
  assert.equal(
    result.structuredContent.result.limitation.code,
    "target-bound-action-unsupported",
  );
  assert.equal(nativeClient.actPayloads.length, 1);
  assert.equal(overlayController.updates.at(-1).status, "failure");
  assert.equal(
    overlayController.updates.at(-1).visualProof.proofStatus,
    "failed",
  );
  assert.equal(overlayController.destroyed, 0);
  assert.equal(
    result.structuredContent.result.visualProof.logicalMovement,
    "completed",
  );
  assert.equal(
    result.structuredContent.result.visualProof.nativeDispatch,
    "failed",
  );
  await server.close();
});

test("computer use MCP redacts setText text from returned trace state", async () => {
  const nativeClient = fakeNativeClient();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNativeAndOverlay(
      nativeClient,
      fakeOverlayController(),
    ),
  });
  await server.callTool("computer.start_session", {});
  const result = await server.callTool("computer.act", {
    action: { type: "setText", query: "Search", text: "draft phrase" },
    includeDiagnostics: true,
  });

  assert.equal(result.structuredContent.status, "completed");
  assert.equal(
    result.structuredContent.result.method,
    "accessibility-set-value",
  );
  assert.equal(result.structuredContent.action.type, "setText");
  assert.equal(
    result.structuredContent.result.characterCount,
    "draft phrase".length,
  );
  const trace = result.structuredContent.debug.fullResult.state.trace.at(-1);
  assert.equal(trace.action.type, "setText");
  assert.equal(trace.action.text, undefined);
  assert.equal(trace.action.textOmitted, true);
  assert.equal(trace.action.characterCount, "draft phrase".length);
  assert.equal(trace.evidence.characterCount, "draft phrase".length);
  assert.equal(trace.evidence.visualProof.nativeExecution, "targetBoundAX");
  assert.equal(trace.evidence.visualProof.logicalMovement, "completed");
  assert.equal(trace.evidence.visualProof.overlayPublication, "window-bound");
  assert.equal(trace.evidence.visualProof.nativeDispatch, "completed");
  assert.deepEqual(nativeClient.actPayloads.at(-1), {
    type: "setText",
    targetApp: "com.apple.finder",
    targetWindowId: 123,
    query: "Search",
    text: "draft phrase",
    selector: {
      version: "ax-candidate-selector-v1",
      role: "AXTextField",
      title: "search",
      bounds: { x: 20, y: 90, width: 240, height: 30 },
    },
  });
  await server.close();
});

test("computer use MCP move updates overlay through bridge and stop clears it", async () => {
  const overlayController = fakeOverlayController();
  const bridge = createComputerUseOverlayBridgeServer({
    socketPath: overlaySocketPath(),
    overlayControllerFactory: () => overlayController,
  });
  await bridge.start();
  const nativeClient = fakeNativeClient();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNativeAndOverlay(
      nativeClient,
      createComputerUseOverlayBridgeClient({ socketPath: bridge.socketPath }),
    ),
  });
  try {
    await server.callTool("computer.start_session", {});
    const result = await server.callTool("computer.act", {
      action: { type: "move", x: 70, y: 55 },
      includeDiagnostics: true,
    });

    assert.equal(result.structuredContent.status, "completed");
    assert.equal(
      result.structuredContent.debug.fullResult.state.overlay.visible,
      true,
    );
    assert.deepEqual(overlayController.updates.at(-1).agentCursor, {
      x: 70,
      y: 55,
    });
    assert.ok(overlayController.updates.at(-1).pathSamples.length > 0);
    assert.deepEqual(nativeClient.actPayloads, []);

    const stopped = await server.callTool("computer.stop", {
      includeDiagnostics: true,
    });
    assert.equal(
      stopped.structuredContent.debug.fullResult.state.overlay.visible,
      false,
    );
    assert.match(
      stopped.structuredContent.debug.fullResult.state.overlay.reason,
      /stopped/,
    );
    assert.ok(overlayController.destroyed >= 1);
    assert.equal(typeof overlayController.destroys.at(-1)?.ownerId, "string");
  } finally {
    await server.close();
    await bridge.close();
  }
});

test("computer use MCP keeps the exact-window cursor host published for background semantic actions", async () => {
  const overlayController = fakeOverlayController();
  const nativeClient = fakeNativeClient({ targetVisibility: "background" });
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNativeAndOverlay(
      nativeClient,
      overlayController,
    ),
  });

  const started = await server.callTool("computer.start_session", {
    app: "com.apple.finder",
    includeDiagnostics: true,
  });
  const startUpdateCount = overlayController.updates.length;
  assert.equal(
    started.structuredContent.debug.fullResult.state.cursorSource,
    "session-start",
  );
  const result = await server.callTool("computer.act", {
    action: { type: "pressText", text: "Continue" },
    includeDiagnostics: true,
  });

  assert.equal(result.structuredContent.status, "completed");
  assert.equal(result.structuredContent.result.method, "accessibility-press");
  assert.equal(
    result.structuredContent.debug.fullResult.state.overlay.visible,
    true,
  );
  assert.equal(overlayController.updates.length, startUpdateCount + 2);
  assert.equal(overlayController.destroyed, 0);
  assert.equal(overlayController.updates.at(-1).targetVisibility, "background");
  const state = result.structuredContent.debug.fullResult.state;
  assert.deepEqual(state.agentCursor, { x: 70, y: 55 });
  assert.equal(state.cursorEstablishedByAction, true);
  assert.equal(
    result.structuredContent.result.visualProof.logicalMovement,
    "completed",
  );
  assert.equal(
    result.structuredContent.result.visualProof.overlayPublication,
    "window-bound",
  );
  assert.equal(
    result.structuredContent.result.visualProof.nativeDispatch,
    "completed",
  );
  assert.equal(nativeClient.actPayloads.length, 1);
  await server.close();
});

test("newer background manager claims the shared bridge owner without hiding its exact-window host", async () => {
  const overlayController = {
    updates: [],
    ownerId: null,
    visible: false,
    async update(payload) {
      this.updates.push(payload);
      this.ownerId = payload.ownerId;
      this.visible = payload.targetVisibility !== "hidden";
      return {
        available: true,
        visible: this.visible,
      };
    },
    async destroy(payload = {}) {
      if (payload.force !== true && payload.ownerId !== this.ownerId) {
        return { available: true, visible: this.visible, ignored: true };
      }
      this.ownerId = null;
      this.visible = false;
      return { available: true, visible: false, destroyed: true };
    },
  };
  const bridge = createComputerUseOverlayBridgeServer({
    socketPath: overlaySocketPath(),
    overlayControllerFactory: () => overlayController,
  });
  await bridge.start();
  const foregroundManager = createComputerUseManager({
    nativeClient: fakeNativeClient({ targetVisibility: "frontmost" }),
    overlayController: createComputerUseOverlayBridgeClient({
      socketPath: bridge.socketPath,
    }),
  });
  const backgroundManager = createComputerUseManager({
    nativeClient: fakeNativeClient({ targetVisibility: "background" }),
    overlayController: createComputerUseOverlayBridgeClient({
      socketPath: bridge.socketPath,
    }),
  });

  try {
    await foregroundManager.startSession({ app: "com.apple.finder" });
    const foreground = await foregroundManager.act({
      type: "pressText",
      text: "Continue",
    });
    const foregroundOwner = foreground.id;
    assert.equal(overlayController.ownerId, foregroundOwner);
    assert.equal(overlayController.visible, true);

    await backgroundManager.startSession({ app: "com.apple.finder" });
    const background = await backgroundManager.act({
      type: "pressText",
      text: "Continue",
    });

    assert.notEqual(background.id, foregroundOwner);
    assert.equal(overlayController.ownerId, background.id);
    assert.equal(overlayController.visible, true);
    assert.equal(overlayController.updates.at(-1).targetVisibility, "background");
    assert.deepEqual(background.agentCursor, { x: 70, y: 55 });
  } finally {
    await foregroundManager.cleanup();
    await backgroundManager.cleanup();
    await bridge.close();
  }
});

test("foreground semantic action remains target-bound when overlay publication is unavailable", async () => {
  const nativeClient = fakeNativeClient({ targetVisibility: "frontmost" });
  const overlayController = {
    updates: [],
    async update(payload) {
      this.updates.push(payload);
      return {
        available: false,
        visible: false,
        reason: "overlay unavailable",
      };
    },
    async destroy() {
      return { available: true, visible: false, destroyed: true };
    },
  };
  const manager = createComputerUseManager({
    nativeClient,
    overlayController,
  });
  await manager.startSession({ app: "com.apple.finder" });

  const state = await manager.act({
    type: "pressText",
    text: "Continue",
  });
  const trace = state.trace.at(-1);

  assert.equal(trace.status, "completed");
  assert.equal(trace.evidence.dispatchAttempted, true);
  assert.equal(trace.evidence.dispatched, true);
  assert.equal(trace.visualProof.nativeDispatch, "completed");
  assert.equal(trace.visualProof.overlayPublication, "failed");
  assert.equal(nativeClient.actPayloads.length, 1);
});

test("computer use MCP default result is compact and excludes raw platform evidence", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNativeAndOverlay(
      fakeNativeClient(),
      fakeOverlayController(),
    ),
  });
  await server.callTool("computer.start_session", {});
  const compact = await server.callTool("computer.act", {
    action: { type: "pressText", text: "Continue" },
  });
  const diagnostic = await server.callTool("computer.act", {
    action: { type: "pressText", text: "Continue" },
    includeDiagnostics: true,
  });

  const compactJson = JSON.stringify(compact.structuredContent);
  const diagnosticJson = JSON.stringify(diagnostic.structuredContent);
  assert.equal(compact.structuredContent.protocol, "computer-use-facts-v1");
  assert.equal(compact.structuredContent.state, undefined);
  assert.equal(compact.structuredContent.trace, undefined);
  assert.equal(compact.structuredContent.audit, undefined);
  assert.doesNotMatch(
    compactJson,
    /frontmostEvidence|accessibilityElements|AXButton|AXTextField/,
  );
  assert.equal(compact.structuredContent.execution.executed, true);
  assert.equal(compact.structuredContent.target.window.bounds, undefined);
  assert.equal(compact.structuredContent.result.control.bounds, undefined);
  assert.ok(compactJson.length < diagnosticJson.length / 2);
  await server.close();
});

test("computer use MCP reports ambiguous or missing action evidence as not executed", async () => {
  const ambiguousServer = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNativeAndOverlay(
      fakeNativeClient({
        pressTextResult: {
          ok: true,
          method: "accessibility-press",
          dispatched: null,
        },
      }),
      fakeOverlayController(),
    ),
  });
  await ambiguousServer.callTool("computer.start_session", {});
  const ambiguous = await ambiguousServer.callTool("computer.act", {
    action: { type: "pressText", text: "Continue" },
  });
  assert.equal(ambiguous.structuredContent.status, "completed");
  assert.equal(ambiguous.structuredContent.result.dispatched, undefined);
  assert.equal(ambiguous.structuredContent.execution.dispatch, "unsupported");
  assert.equal(ambiguous.structuredContent.execution.executed, false);
  assert.equal(
    ambiguous.structuredContent.result.visualProof.nativeDispatch,
    "failed",
  );
  await ambiguousServer.close();

  const stateWithoutEvidence = {
    sequence: 1,
    target: { app: "com.example.target", windowId: 7 },
    targetApp: {
      name: "Target",
      bundleIdentifier: "com.example.target",
      window: { windowId: 7, size: { width: 640, height: 480 } },
    },
    targetVisibility: "background",
    observation: {
      sequence: 1,
      accessibilityTrusted: true,
      screenshot: { mimeType: "image/png", byteSize: 10 },
    },
    trace: [],
  };
  const missingEvidenceServer = createComputerUseMcpServer({
    managerFactory: async () => ({
      configureObservation() {},
      state: () => stateWithoutEvidence,
      async startSession() {
        return stateWithoutEvidence;
      },
      async act(action) {
        return {
          ...stateWithoutEvidence,
          sequence: 2,
          trace: [
            {
              sequence: 2,
              action,
              status: "completed",
              policy: { allowed: true },
            },
          ],
        };
      },
      async cleanup() {},
    }),
  });
  await missingEvidenceServer.callTool("computer.start_session", {});
  const missingEvidence = await missingEvidenceServer.callTool("computer.act", {
    action: { type: "wait", ms: 1 },
  });
  assert.equal(missingEvidence.structuredContent.status, "completed");
  assert.equal(missingEvidence.structuredContent.execution.dispatch, "none");
  assert.equal(missingEvidence.structuredContent.execution.executed, false);
  await missingEvidenceServer.close();
});

test("computer use MCP reports completed manager actions as executed without native dispatch", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNativeAndOverlay(
      fakeNativeClient(),
      fakeOverlayController(),
    ),
  });
  await server.callTool("computer.start_session", {});
  const waited = await server.callTool("computer.act", {
    action: { type: "wait", ms: 1 },
  });

  assert.equal(waited.structuredContent.status, "completed");
  assert.equal(waited.structuredContent.result.ok, true);
  assert.equal(waited.structuredContent.result.method, "timer");
  assert.equal(waited.structuredContent.execution.dispatch, "none");
  assert.equal(waited.structuredContent.execution.executed, true);
  await server.close();
});

test("computer use MCP projects concise tool-specific facts without duplicated target evidence", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNativeAndOverlay(
      fakeNativeClient(),
      fakeOverlayController(),
    ),
  });
  const started = await server.callTool("computer.start_session", {});
  const observed = await server.callTool("computer.observe", {});
  const found = await server.callTool("computer.find_text", {
    text: "Continue",
    maxMatches: 20,
  });
  const acted = await server.callTool("computer.act", {
    action: { type: "pressText", text: "Continue" },
  });
  const stopped = await server.callTool("computer.stop", {});

  assert.deepEqual(Object.keys(started.structuredContent).sort(), [
    "ok",
    "overlay",
      "permissions",
      "protocol",
      "resolution",
      "sequence",
    "sessionId",
    "status",
    "target",
    "tool",
  ]);
  assert.equal(
    observed.structuredContent.target.application.identifier,
    "com.apple.finder",
  );
  assert.equal(observed.structuredContent.observation.target, undefined);
  assert.equal(
    observed.structuredContent.observation.recipient.application,
    undefined,
  );
  assert.equal(
    observed.structuredContent.observation.recipient.window,
    undefined,
  );
  assert.equal(observed.structuredContent.observation.recipient.verified, true);
  assert.equal(observed.structuredContent.observation.controls.length, 2);
  assert.equal(
    observed.structuredContent.observation.controls[0].bounds,
    undefined,
  );
  assert.equal(found.structuredContent.result.matches.length, 1);
  assert.equal(found.structuredContent.result.matchCount, 1);
  assert.equal(acted.structuredContent.execution.executed, true);
  assert.equal(acted.structuredContent.overlay, undefined);
  assert.equal(stopped.structuredContent.status, "completed");
  assert.equal(stopped.structuredContent.observation, undefined);

  for (const result of [started, observed, found, acted, stopped]) {
    const text = JSON.parse(result.content[0].text);
    assert.equal(text.tool, result.structuredContent.tool);
    assert.equal(text.status, result.structuredContent.status);
    assert.ok(Buffer.byteLength(result.content[0].text, "utf8") < 240);
  }
  await server.close();
});

test("computer use MCP observe bounds controls and reports truncation without identity duplication", async () => {
  const accessibilityElements = Array.from({ length: 20 }, (_, index) => ({
    role: "AXButton",
    title: `Control ${index}`,
    pressable: true,
    bounds: { x: index, y: index, width: 100, height: 30 },
    center: { x: index + 50, y: index + 15 },
  }));
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(
      fakeNativeClient({ accessibilityElements }),
    ),
  });
  await server.callTool("computer.start_session", {});
  const observed = await server.callTool("computer.observe", {});
  const found = await server.callTool("computer.find_text", {
    text: "Control",
    maxMatches: 20,
  });

  assert.equal(observed.structuredContent.observation.controlCount, 20);
  assert.equal(observed.structuredContent.observation.controlsTruncated, true);
  assert.ok(observed.structuredContent.observation.controls.length <= 8);
  assert.equal(
    observed.structuredContent.observation.foregroundApplication,
    undefined,
  );
  assert.doesNotMatch(
    JSON.stringify(observed.structuredContent.observation),
    /"bounds"|"application"|"window"/,
  );
  assert.equal(found.structuredContent.result.matchCount, 20);
  assert.ok(found.structuredContent.result.matches.length <= 8);
  await server.close();
});

test("computer use MCP default contract stays bounded and omits null fields", async () => {
  const nativeClient = fakeNativeClient();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(nativeClient),
    diagnosticsFactory: () => ({
      mcpServer: { pid: 42 },
      permissionSubject: {
        bundleIdentifier: "com.openai.root-worker-prototype.computer-use.dev",
        signingIdentifier: "com.openai.root-worker-prototype.computer-use.dev",
        effectiveHelperAppPath: "/Applications/Root Worker Computer Use.app",
        stablePermissionSubject: true,
        authorizationContinuity: "code-hash",
      },
    }),
  });
  const permissions = await server.callTool("computer.permissions_status", {});
  await server.callTool("computer.start_session", {});
  const find = await server.callTool("computer.find_text", {
    text: "Continue",
  });
  const act = await server.callTool("computer.act", {
    action: { type: "pressText", text: "Continue" },
  });
  const failure = await server.callTool("computer.act", {
    action: { type: "key", key: "Tab" },
  });

  for (const [name, result] of Object.entries({
    permissions,
    find,
    act,
    failure,
  })) {
    const json = JSON.stringify(result.structuredContent);
    assert.ok(
      Buffer.byteLength(json, "utf8") <= 1200,
      `${name} default result must stay within the 1200-byte production budget`,
    );
    assert.doesNotMatch(json, /:null/, `${name} default result must omit null`);
    assert.doesNotMatch(
      result.content[0].text,
      /:null/,
      `${name} text summary must omit null`,
    );
    assert.equal(result.structuredContent.debug, undefined);
  }
  assert.equal(permissions.structuredContent.observation, undefined);
  assert.equal(permissions.structuredContent.diagnostics, undefined);
  await server.close();
});

test("computer use MCP production compact budget bounds long matches and limitations", async () => {
  const longText = "界".repeat(2_000);
  const accessibilityElements = Array.from({ length: 20 }, (_, index) => ({
    role: "AXButton",
    title: `Continue ${index} ${longText}`,
    description: longText,
    pressable: true,
    bounds: { x: index, y: index, width: 100, height: 30 },
    center: { x: index + 50, y: index + 15 },
  }));
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(
      fakeNativeClient({
        accessibilityElements,
        limitations: Array.from({ length: 12 }, (_, index) => ({
          code: `long-${index}-${longText}`,
          message: longText,
        })),
      }),
    ),
  });
  await server.callTool("computer.start_session", {});
  const find = await server.callTool("computer.find_text", {
    text: "Continue",
  });
  const observe = await server.callTool("computer.observe", {});

  for (const result of [find, observe]) {
    const json = JSON.stringify(result.structuredContent);
    assert.ok(
      Buffer.byteLength(json, "utf8") <= 1200,
      "production compact result must stay within the 1200-byte budget",
    );
    assert.doesNotMatch(json, /:null/);
  }
  await server.close();
});

test("computer use compact budget fallback preserves actionable failure facts", () => {
  const longText = "界🙂".repeat(2_000);
  const compact = enforceCompactBudget({
    protocol: "computer-use-facts-v1",
    ok: false,
    tool: "computer.act",
    status: "blocked",
    action: {
      type: "click",
      ...Object.fromEntries(
        Array.from({ length: 100 }, (_, index) => [`field-${index}`, longText]),
      ),
    },
    permissions: {
      accessibilityTrusted: `blocked-${longText}`,
      screenRecording: `denied-${longText}`,
      extra: Object.fromEntries(
        Array.from({ length: 40 }, (_, index) => [
          `permission-${index}`,
          longText,
        ]),
      ),
    },
    target: {
      application: {
        identifier: `com.example.${longText}`,
        name: longText,
        extra: Object.fromEntries(
          Array.from({ length: 40 }, (_, index) => [`app-${index}`, longText]),
        ),
      },
      window: {
        id: 42,
        category: "standard",
        extra: Object.fromEntries(
          Array.from({ length: 40 }, (_, index) => [
            `window-${index}`,
            longText,
          ]),
        ),
      },
      visibility: "background",
    },
    result: {
      ok: false,
      dispatched: false,
      limitation: {
        code: `blocked-${longText}`,
        message: `无法执行-${longText}`,
      },
      message: longText,
    },
    policy: { kind: "target-bound-action-unsupported", reason: longText },
    error: longText,
    execution: { executed: false, dispatch: "unsupported" },
  });

  assert.equal(compact.tool, "computer.act");
  assert.equal(compact.status, "blocked");
  assert.equal(compact.action.type, "click");
  assert.equal(compact.policy.kind, "target-bound-action-unsupported");
  assert.match(compact.policy.reason, /界/);
  assert.match(compact.error, /界/);
  assert.match(compact.permissions.accessibilityTrusted, /blocked/);
  assert.match(compact.permissions.screenRecording, /denied/);
  assert.match(compact.target.application.identifier, /com\.example/);
  assert.equal(compact.target.window.id, 42);
  assert.match(compact.result.limitation.code, /blocked/);
  assert.match(compact.result.limitation.message, /无法/);
  assert.equal(compact.execution.executed, false);
  assert.ok(Buffer.byteLength(JSON.stringify(compact), "utf8") <= 1200);
  assert.doesNotMatch(JSON.stringify(compact), /:null/);
});

test("computer use final budget fallback preserves bounded three-stage safety evidence", () => {
  const longText = "proof🙂".repeat(2_000);
  const recipient = Object.fromEntries(
    ["initial", "before", "after"].map((stage) => [stage, {
      verified: true,
      processIdentifier: 42,
      applicationIdentifier: `com.example.target.${longText}`,
      windowId: 123,
      verifiedBy: [
        "workspace-frontmost-application",
        "system-focused-application",
        "system-focused-exact-window",
        `unknown-recipient-proof-${longText}`,
      ],
      visibility: {
        verified: true,
        source: "window-server-z-order",
        topmostCoveringPid: 42,
        topmostCoveringWindowId: 123,
        verifiedBy: [
          "window-server-onscreen-order",
          "topmost-point-coverage",
          `unknown-visibility-proof-a-${longText}`,
          `unknown-visibility-proof-b-${longText}`,
        ],
      },
    }]),
  );
  const compact = enforceCompactBudget({
    protocol: "computer-use-facts-v1",
    ok: true,
    tool: "computer.act",
    status: "completed",
    action: { type: "click", noise: longText },
    binding: {
      application: {
        processIdentifier: 42,
        identifier: "com.example.target",
      },
      window: { id: 123 },
    },
    observationRef: {
      observationId: "observation-final-safety",
      generation: 7,
      geometry: { x: 0, y: 0, width: 800, height: 600 },
      elementReferenceKind: "ax-property-selector-v1",
      elements: [
        { id: 1, label: longText },
        { id: 2, label: longText },
      ],
    },
    permissions: {
      accessibilityTrusted: longText,
      screenRecording: longText,
    },
    target: {
      application: { identifier: longText },
      window: { id: 123, category: longText },
      visibility: longText,
    },
    policy: {
      kind: longText,
      allowed: true,
      reason: longText,
    },
    result: {
      ok: true,
      dispatched: true,
      recipient,
      executionEvidence: {
        strength: "recipient-stable",
        consumptionAcknowledged: false,
        verifiedBy: [
          "post-dispatch-recipient-stability",
          "workspace-frontmost-application",
          "system-focused-application",
          "system-focused-exact-window",
        ],
      },
      limitation: { code: longText, message: longText },
      postActionVisual: {
        capturePhase: longText,
        mode: longText,
        status: longText,
        executed: true,
        dispatch: longText,
        observationSequence: 999,
        stability: longText,
        settled: true,
        source: longText,
        target: {
          application: { identifier: longText },
          window: {
            id: 123,
            bounds: { x: 0, y: 0, width: 800, height: 600 },
            geometryGeneration: 999,
          },
        },
        omission: { code: longText, message: longText },
      },
    },
    execution: { executed: true, dispatch: longText },
    error: longText,
  });

  assert.ok(compact.safetyEvidence);
  assert.equal(compact.observationRef.elements, undefined);
  assert.equal(compact.observationRef.elementsTruncated, true);
  for (const stage of ["initial", "before", "after"]) {
    const proof = compact.safetyEvidence.recipient[stage];
    assert.equal(proof.verified, true);
    assert.equal(proof.pid, 42);
    assert.equal(proof.windowId, 123);
    assert.equal(proof.proofMask & 7, 7);
    assert.equal(proof.visibility.verified, true);
    assert.equal(proof.visibility.source, "ws-z");
    assert.equal(proof.visibility.pid, 42);
    assert.equal(proof.visibility.windowId, 123);
    assert.equal(proof.visibility.proofMask & 24, 24);
  }
  assert.equal(compact.safetyEvidence.execution.consumptionAcknowledged, false);
  assert.equal(compact.safetyEvidence.execution.stable, true);
  assert.equal(compact.safetyEvidence.execution.proofMask & 39, 39);
  assert.ok(Buffer.byteLength(JSON.stringify(compact), "utf8") <= 1200);
  assert.doesNotMatch(JSON.stringify(compact), /:null/);
});

test("computer use app-interface safety fallback preserves typed blocked causes", () => {
  const longText = "blocked🙂".repeat(2_000);
  const exactBinding = {
    token: "cua-app-12345678-1234-1234-1234-123456789abc",
    application: {
      processIdentifier: 4242,
      identifier: "com.openai.codex",
    },
    window: { id: 416674 },
  };
  const oversizedRecipientProof = {
    verified: false,
    processIdentifier: 4242,
    applicationIdentifier: "com.openai.codex",
    windowId: 416674,
    verifiedBy: Array.from(
      { length: 100 },
      (_, index) => `recipient-proof-${index}-${longText}`,
    ),
    noise: Object.fromEntries(
      Array.from({ length: 100 }, (_, index) => [
        `recipient-${index}`,
        longText,
      ]),
    ),
  };
  const cases = [
    {
      name: "background AXWindow-only coordinate click",
      policy: {
        kind: "target-bound-action-unsupported",
        allowed: false,
        reason: "The exact window exposes no actionable AX content node.",
      },
      limitation: {
        code: "background-exact-window-routing-unsupported",
        message:
          "Coordinate fallback is unavailable for a background exact window.",
      },
    },
    {
      name: "permission denied",
      policy: {
        kind: "needs-permission",
        allowed: false,
        reason: "Accessibility permission is required.",
      },
      limitation: {
        code: "accessibility-permission-required",
        message: "Accessibility permission is not trusted.",
      },
    },
    {
      name: "confirmation blocked",
      policy: {
        kind: "needs-confirmation",
        allowed: false,
        reason: "Explicit confirmation is required.",
        riskLevel: "high",
        requiresConfirmation: true,
        confirmationSatisfied: false,
      },
      limitation: {
        code: "confirmation-required",
        message: "The action was blocked pending confirmation.",
      },
    },
    {
      name: "unsupported",
      policy: {
        kind: "target-bound-action-unsupported",
        allowed: false,
        reason: "No safe target-bound implementation is available.",
      },
      limitation: {
        code: "target-bound-action-unsupported",
        message: "The requested action is unsupported.",
      },
    },
  ];

  for (const blockedCase of cases) {
    const input = {
      protocol: "computer-use-facts-v1",
      ok: false,
      tool: "computer.act",
      status: "blocked",
      binding: exactBinding,
      observationRef: {
        observationId: "cua-observation-installed-shape",
        generation: 17,
        geometry: { x: 0, y: 0, width: 1200, height: 900 },
        elementReferenceKind: "ax-property-selector-v1",
        elements: [{ id: 1, role: "AXWindow", label: longText }],
      },
      action: { type: "click", x: 780, y: 680 },
      policy: blockedCase.policy,
      result: {
        ok: false,
        dispatched: false,
        limitation: blockedCase.limitation,
        recipient: {
          initial: oversizedRecipientProof,
          before: oversizedRecipientProof,
          after: oversizedRecipientProof,
        },
        executionEvidence: {
          strength: "not-dispatched",
          consumptionAcknowledged: false,
          verifiedBy: Array.from(
            { length: 100 },
            (_, index) => `execution-proof-${index}-${longText}`,
          ),
        },
      },
      execution: { executed: false, dispatch: "none" },
      noise: Object.fromEntries(
        Array.from({ length: 100 }, (_, index) => [
          `field-${index}`,
          longText,
        ]),
      ),
    };
    const compact = enforceCompactBudget(input);

    assert.equal(compact.status, "blocked", blockedCase.name);
    assert.deepEqual(compact.action, { type: "click" }, blockedCase.name);
    assert.deepEqual(compact.binding, exactBinding, blockedCase.name);
    assert.equal(compact.execution.executed, false, blockedCase.name);
    assert.ok(compact.safetyEvidence?.recipient, blockedCase.name);
    assert.equal(
      compact.safetyEvidence.execution?.consumptionAcknowledged,
      false,
      blockedCase.name,
    );
    assert.equal(compact.policy.kind, blockedCase.policy.kind, blockedCase.name);
    assert.equal(
      compact.policy.allowed,
      blockedCase.policy.allowed,
      blockedCase.name,
    );
    assert.ok(compact.policy.reason, blockedCase.name);
    assert.equal(
      compact.policy.requiresConfirmation,
      blockedCase.policy.requiresConfirmation,
      blockedCase.name,
    );
    assert.equal(
      compact.result.limitation.code,
      blockedCase.limitation.code,
      blockedCase.name,
    );
    assert.ok(compact.result.limitation.message, blockedCase.name);
    assert.ok(
      Buffer.byteLength(JSON.stringify(compact), "utf8") <= 1200,
      blockedCase.name,
    );
    const smallBudgetCompact = enforceCompactBudget(input, 800);
    assert.ok(
      Buffer.byteLength(JSON.stringify(smallBudgetCompact), "utf8") <= 800,
      `${blockedCase.name} small budget`,
    );
    assert.deepEqual(
      smallBudgetCompact.binding,
      exactBinding,
      `${blockedCase.name} small budget`,
    );
    assert.equal(
      smallBudgetCompact.policy.kind,
      blockedCase.policy.kind,
      `${blockedCase.name} small budget`,
    );
    assert.equal(
      smallBudgetCompact.result.limitation.code,
      blockedCase.limitation.code,
      `${blockedCase.name} small budget`,
    );
    assert.equal(
      smallBudgetCompact.execution.executed,
      false,
      `${blockedCase.name} small budget`,
    );
  }
});

test("computer use app-interface budget never truncates exact binding identity", () => {
  const exactToken = `token-${"t".repeat(120)}`;
  const exactIdentifier = `com.example.${"i".repeat(100)}`;
  const exactObservationId = `observation-${"o".repeat(100)}`;
  const compact = enforceCompactBudget({
    protocol: "computer-use-facts-v1",
    ok: true,
    tool: "computer.act",
    status: "completed",
    binding: {
      token: exactToken,
      application: {
        processIdentifier: 42,
        identifier: exactIdentifier,
      },
      window: { id: 123 },
    },
    observationRef: {
      observationId: exactObservationId,
      generation: 7,
      geometry: { x: 0, y: 0, width: 800, height: 600 },
      elementReferenceKind: "ax-property-selector-v1",
    },
    result: { ok: true, dispatched: true },
  });

  assert.equal(compact.binding.token, exactToken);
  assert.equal(compact.binding.application.identifier, exactIdentifier);
  assert.equal(compact.observationRef.observationId, exactObservationId);
  assert.equal(compact.observationRef.elementsTruncated, undefined);

  const impossible = enforceCompactBudget({
    protocol: "computer-use-facts-v1",
    ok: true,
    tool: "computer.act",
    status: "completed",
    binding: {
      token: "t".repeat(2_000),
      application: {
        processIdentifier: 42,
        identifier: "i".repeat(2_000),
      },
      window: { id: 123 },
    },
    observationRef: {
      observationId: "o".repeat(2_000),
      generation: 7,
    },
  });
  assert.equal(impossible.status, "failed");
  assert.equal(
    impossible.error.code,
    "app-interface-identity-exceeds-compact-budget",
  );
});

test("computer use app-interface safety fallback preserves named session identity", () => {
  const base = {
    protocol: "computer-use-facts-v1",
    ok: true,
    status: "completed",
    binding: {
      token: "cua-app-token",
      application: {
        processIdentifier: 42,
        identifier: "com.example.target",
      },
      window: { id: 123 },
    },
    observationRef: {
      observationId: "cua-observation-id",
      generation: 7,
      geometry: { x: 0, y: 0, width: 800, height: 600 },
      elementReferenceKind: "ax-property-selector-v1",
    },
    action: {
      type: "key",
      noise: Object.fromEntries(
        Array.from({ length: 100 }, (_, index) => [
          `field-${index}`,
          "noise".repeat(100),
        ]),
      ),
    },
  };
  const named = enforceCompactBudget({
    ...base,
    tool: "computer.start_session",
    sessionId: "named-session",
  });
  assert.equal(named.sessionId, "named-session");
  assert.equal(named.binding.token, "cua-app-token");

  const legacyBind = enforceCompactBudget({
    ...base,
    tool: "computer.bind_app",
  });
  assert.equal(legacyBind.sessionId, undefined);
  assert.equal(legacyBind.binding.token, "cua-app-token");
});

test("computer use compact fallback preserves post-action visual planning facts", () => {
  const longText = "视觉🙂".repeat(2_000);
  const compact = enforceCompactBudget({
    protocol: "computer-use-facts-v1",
    ok: true,
    tool: "computer.act",
    status: "completed",
    action: {
      type: "click",
      noise: Object.fromEntries(
        Array.from({ length: 100 }, (_, index) => [
          `field-${index}`,
          longText,
        ]),
      ),
    },
    result: {
      ok: true,
      dispatched: true,
      postActionVisual: {
        capturePhase: "post-action",
        mode: "auto",
        status: "captured",
        executed: true,
        dispatch: "target-bound-background",
        observationSequence: 7,
        stability: "immediate",
        settled: false,
        source: "exact-target-window",
        target: {
          application: {
            processIdentifier: 42,
            identifier: "com.example.target",
          },
          window: {
            id: 123,
            bounds: { x: 10, y: 20, width: 640, height: 480 },
            geometryGeneration: 7,
          },
        },
      },
      noise: longText,
    },
    execution: {
      executed: true,
      dispatch: "target-bound-background",
    },
    error: longText,
  });

  const visual = compact.result.postActionVisual;
  assert.equal(visual.capturePhase, "post-action");
  assert.equal(visual.status, "captured");
  assert.equal(visual.executed, true);
  assert.equal(visual.observationSequence, 7);
  assert.equal(visual.stability, "immediate");
  assert.equal(visual.settled, false);
  assert.equal(visual.source, "exact-target-window");
  assert.equal(visual.target.window.id, 123);
  assert.equal(visual.target.window.geometryGeneration, 7);
  assert.ok(Buffer.byteLength(JSON.stringify(compact), "utf8") <= 1200);
});

test("computer use compact fallback preserves opaque binding and observation references", () => {
  const token = "cua-app-12345678-1234-1234-1234-123456789abc";
  const observationId =
    "cua-observation-12345678-1234-1234-1234-123456789abc";
  const compact = enforceCompactBudget(
    {
      protocol: "computer-use-facts-v1",
      ok: true,
      tool: "computer.bind_app",
      status: "completed",
      binding: {
        token,
        application: {
          processIdentifier: 42,
          identifier: "com.example.target",
        },
        window: { id: 123 },
      },
      observationRef: {
        observationId,
        generation: 7,
        geometry: { x: 10, y: 20, width: 640, height: 480 },
        elements: Array.from({ length: 80 }, (_, index) => ({
          index,
          role: "button",
          name: `Very long control name ${index} ${"x".repeat(100)}`,
        })),
      },
    },
    500,
  );
  assert.equal(compact.binding.token, token);
  assert.equal(compact.observationRef.observationId, observationId);
  assert.equal(compact.observationRef.generation, 7);
  assert.ok((compact.observationRef.elements?.length ?? 0) < 80);
});

test("computer use MCP permissions_status reports helper subject diagnostics", async () => {
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
    diagnosticsFactory: () => ({
      contract: "helper-as-mcp-server",
      mcpServer: {
        entrypoint: "/repo/scripts/morpheus-computer-use-mcp.mjs",
        execPath: "/usr/local/bin/node",
        cwd: "/repo",
      },
      permissionSubject: {
        bundleIdentifier: "com.openai.root-worker-prototype.runtime.dev",
        bundlePath: "/Applications/Root Worker Runtime.app",
        executablePath: "/usr/local/bin/node",
      },
    }),
  });
  const result = await server.callTool("computer.permissions_status", {
    includeDiagnostics: true,
    includeObservation: true,
  });
  assert.equal(result.structuredContent.permissions.screenRecording, "granted");
  assert.equal(
    explicitDiagnostics(result).permissionSubject.bundleIdentifier,
    "com.openai.root-worker-prototype.runtime.dev",
  );
  assert.match(
    result.structuredContent.limitations[0].message,
    /Launcher supervises Runtime Capsule/,
  );
  await server.close();
});

test("computer use MCP permissions_status reports packaged helper app identity", async () => {
  const previous = {
    mode: process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE,
    bundleId: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID,
    bundlePath: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH,
    executable: process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE,
    nativeExecutable:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE,
    nativeInvocationMode:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE,
    stableHelperAppPath:
      process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH,
  };
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-helper-"));
  const helperBundlePath = path.join(root, "Root Worker Computer Use.app");
  const helperExecutable = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  const nativeHelperExecutable = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  fs.mkdirSync(path.dirname(nativeHelperExecutable), { recursive: true });
  writeHelperInfoPlist(helperBundlePath);
  fs.writeFileSync(helperExecutable, "#!/bin/sh\n", { mode: 0o755 });
  fs.writeFileSync(nativeHelperExecutable, "native", { mode: 0o755 });
  process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE = "packaged-helper-app";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID =
    "com.openai.root-worker-prototype.computer-use.dev";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH = helperBundlePath;
  process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE = helperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE =
    nativeHelperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE =
    "launchservices-service-socket";
  process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH = helperBundlePath;
  try {
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(fakeNativeClient()),
    });
    const result = await server.callTool("computer.permissions_status", {
      includeObservation: false,
      includeDiagnostics: true,
    });
    const diagnostics = explicitDiagnostics(result);
    assert.equal(diagnostics.helperMode, "packaged-helper-app");
    assert.equal(
      diagnostics.permissionSubject.bundleIdentifier,
      "com.openai.root-worker-prototype.computer-use.dev",
    );
    assert.equal(diagnostics.permissionSubject.packagedHelperBundle, true);
    assert.equal(diagnostics.permissionSubject.stablePermissionSubject, true);
    assert.equal(
      diagnostics.permissionSubject.nativeControlSubject,
      "stable-launchservices-service-socket",
    );
    assert.equal(
      diagnostics.permissionSubject.nativeHelperIsBundleExecutable,
      true,
    );
    assert.equal(
      diagnostics.permissionSubject.nativeInvocationMode,
      "launchservices-service-socket",
    );
    assert.equal(
      diagnostics.permissionSubject.executablePath,
      nativeHelperExecutable,
    );
    assert.equal(
      diagnostics.permissionSubject.helperExecutablePath,
      helperExecutable,
    );
    assert.equal(
      diagnostics.permissionSubject.nativeHelperExecutablePath,
      nativeHelperExecutable,
    );
    assert.ok(
      !result.structuredContent.limitations.some(
        (limitation) =>
          limitation.code === "native-permission-subject-not-contained",
      ),
    );
    await server.close();
  } finally {
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_MODE", previous.mode);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID", previous.bundleId);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH", previous.bundlePath);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE", previous.executable);
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE",
      previous.nativeExecutable,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE",
      previous.nativeInvocationMode,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH",
      previous.stableHelperAppPath,
    );
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("computer use MCP permissions_status keeps delegated limitation without native helper executable", async () => {
  const previous = {
    mode: process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE,
    bundleId: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID,
    bundlePath: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH,
    executable: process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE,
    nativeExecutable:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE,
    stableHelperAppPath:
      process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH,
  };
  process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE = "packaged-helper-app";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID =
    "com.openai.root-worker-prototype.computer-use.dev";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH =
    "/Applications/Morpheus.app/Contents/Resources/computer-use-helper/Root Worker Computer Use.app";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE =
    "/Applications/Morpheus.app/Contents/Resources/computer-use-helper/Root Worker Computer Use.app/Contents/MacOS/Root Worker Computer Use";
  process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE =
    "/missing/morpheus-computer-use-native";
  try {
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(fakeNativeClient()),
    });
    const result = await server.callTool("computer.permissions_status", {
      includeObservation: false,
      includeDiagnostics: true,
    });
    const diagnostics = explicitDiagnostics(result);
    assert.equal(diagnostics.permissionSubject.stablePermissionSubject, false);
    assert.equal(
      diagnostics.permissionSubject.nativeControlSubject,
      "delegated-swift-script-and-screencapture",
    );
    assert.ok(
      result.structuredContent.limitations.some(
        (limitation) =>
          limitation.code === "native-permission-subject-not-contained" &&
          /no packaged native helper executable/.test(limitation.message),
      ),
    );
    await server.close();
  } finally {
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_MODE", previous.mode);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID", previous.bundleId);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH", previous.bundlePath);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE", previous.executable);
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE",
      previous.nativeExecutable,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH",
      previous.stableHelperAppPath,
    );
  }
});

test("computer use MCP permissions_status does not overclaim direct-exec bundle main", async () => {
  const previous = {
    mode: process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE,
    bundleId: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID,
    bundlePath: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH,
    executable: process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE,
    nativeExecutable:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE,
    nativeInvocationMode:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE,
    stableHelperAppPath:
      process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH,
  };
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-helper-"));
  const helperBundlePath = path.join(root, "Root Worker Computer Use.app");
  const helperExecutable = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  fs.mkdirSync(path.dirname(helperExecutable), { recursive: true });
  writeHelperInfoPlist(helperBundlePath);
  fs.writeFileSync(helperExecutable, "native", { mode: 0o755 });
  process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE = "packaged-helper-app";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID =
    "com.openai.root-worker-prototype.computer-use.dev";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH = helperBundlePath;
  process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE = helperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE = helperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE = "direct-exec";
  process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH = helperBundlePath;
  try {
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(fakeNativeClient()),
    });
    const result = await server.callTool("computer.permissions_status", {
      includeObservation: false,
      includeDiagnostics: true,
    });
    const subject = explicitDiagnostics(result).permissionSubject;
    assert.equal(subject.usesStableHelperApp, true);
    assert.equal(subject.nativeHelperIsBundleExecutable, true);
    assert.equal(subject.nativeInvocationMode, "direct-exec");
    assert.equal(subject.stablePermissionSubject, false);
    assert.equal(
      subject.nativeControlSubject,
      "stable-direct-exec-native-helper-executable",
    );
    assert.ok(
      result.structuredContent.limitations.some(
        (limitation) =>
          limitation.code === "native-permission-subject-not-contained" &&
          /direct exec/.test(limitation.message),
      ),
    );
    await server.close();
  } finally {
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_MODE", previous.mode);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID", previous.bundleId);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH", previous.bundlePath);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE", previous.executable);
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE",
      previous.nativeExecutable,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE",
      previous.nativeInvocationMode,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH",
      previous.stableHelperAppPath,
    );
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("computer use MCP permissions_status does not overclaim per-call app-host file IPC", async () => {
  const previous = {
    mode: process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE,
    bundleId: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID,
    bundlePath: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH,
    executable: process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE,
    nativeExecutable:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE,
    nativeInvocationMode:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE,
    stableHelperAppPath:
      process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH,
  };
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-helper-"));
  const helperBundlePath = path.join(root, "Root Worker Computer Use.app");
  const helperExecutable = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  fs.mkdirSync(path.dirname(helperExecutable), { recursive: true });
  writeHelperInfoPlist(helperBundlePath);
  fs.writeFileSync(helperExecutable, "native", { mode: 0o755 });
  process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE = "packaged-helper-app";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID =
    "com.openai.root-worker-prototype.computer-use.dev";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH = helperBundlePath;
  process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE = helperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE = helperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE =
    "launchservices-app-host";
  process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH = helperBundlePath;
  try {
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(fakeNativeClient()),
    });
    const result = await server.callTool("computer.permissions_status", {
      includeObservation: false,
      includeDiagnostics: true,
    });
    const subject = explicitDiagnostics(result).permissionSubject;
    assert.equal(subject.usesStableHelperApp, true);
    assert.equal(subject.nativeHelperIsBundleExecutable, true);
    assert.equal(subject.nativeInvocationMode, "launchservices-app-host");
    assert.equal(subject.stablePermissionSubject, false);
    assert.equal(
      subject.nativeControlSubject,
      "stable-launchservices-app-host-file-ipc",
    );
    assert.ok(
      result.structuredContent.limitations.some(
        (limitation) =>
          limitation.code === "native-permission-subject-not-contained" &&
          /per-call LaunchServices file IPC/.test(limitation.message),
      ),
    );
    await server.close();
  } finally {
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_MODE", previous.mode);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID", previous.bundleId);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH", previous.bundlePath);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE", previous.executable);
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE",
      previous.nativeExecutable,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE",
      previous.nativeInvocationMode,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH",
      previous.stableHelperAppPath,
    );
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("computer use MCP permissions_status does not treat stable nested native helper as AX-stable", async () => {
  const previous = {
    mode: process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE,
    bundleId: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID,
    bundlePath: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH,
    executable: process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE,
    nativeExecutable:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE,
    stableHelperAppPath:
      process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH,
  };
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-helper-"));
  const helperBundlePath = path.join(root, "Root Worker Computer Use.app");
  const helperExecutable = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  const nestedNativeHelperExecutable = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "morpheus-computer-use-native",
  );
  fs.mkdirSync(path.dirname(nestedNativeHelperExecutable), { recursive: true });
  writeHelperInfoPlist(helperBundlePath);
  fs.writeFileSync(helperExecutable, "#!/bin/sh\n", { mode: 0o755 });
  fs.writeFileSync(nestedNativeHelperExecutable, "native", { mode: 0o755 });
  process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE = "packaged-helper-app";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID =
    "com.openai.root-worker-prototype.computer-use.dev";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH = helperBundlePath;
  process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE = helperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE =
    nestedNativeHelperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH = helperBundlePath;
  try {
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(fakeNativeClient()),
    });
    const result = await server.callTool("computer.permissions_status", {
      includeObservation: false,
      includeDiagnostics: true,
    });
    const diagnostics = explicitDiagnostics(result);
    assert.equal(diagnostics.permissionSubject.usesStableHelperApp, true);
    assert.equal(
      diagnostics.permissionSubject.nativeHelperIsBundleExecutable,
      false,
    );
    assert.equal(diagnostics.permissionSubject.stablePermissionSubject, false);
    assert.equal(
      diagnostics.permissionSubject.nativeControlSubject,
      "stable-nested-native-helper-executable",
    );
    assert.ok(
      result.structuredContent.limitations.some(
        (limitation) =>
          limitation.code === "native-permission-subject-not-contained" &&
          /not executed by the app bundle executable/.test(limitation.message),
      ),
    );
    await server.close();
  } finally {
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_MODE", previous.mode);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID", previous.bundleId);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH", previous.bundlePath);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE", previous.executable);
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE",
      previous.nativeExecutable,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH",
      previous.stableHelperAppPath,
    );
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("computer use MCP permissions_status reports release-local packaged helper limitation", async () => {
  const previous = {
    mode: process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE,
    bundleId: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID,
    bundlePath: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH,
    executable: process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE,
    nativeExecutable:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE,
    stableHelperAppPath:
      process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH,
  };
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-helper-"));
  const helperBundlePath = path.join(
    root,
    "release-local",
    "Root Worker Computer Use.app",
  );
  const helperExecutable = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  const nativeHelperExecutable = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  fs.mkdirSync(path.dirname(nativeHelperExecutable), { recursive: true });
  writeHelperInfoPlist(helperBundlePath);
  fs.writeFileSync(helperExecutable, "#!/bin/sh\n", { mode: 0o755 });
  fs.writeFileSync(nativeHelperExecutable, "native", { mode: 0o755 });
  process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE = "packaged-helper-app";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID =
    "com.openai.root-worker-prototype.computer-use.dev";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH = helperBundlePath;
  process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE = helperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE =
    nativeHelperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH = path.join(
    root,
    "Applications",
    "Root Worker Computer Use.app",
  );
  try {
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(fakeNativeClient()),
    });
    const result = await server.callTool("computer.permissions_status", {
      includeObservation: false,
      includeDiagnostics: true,
    });
    const diagnostics = explicitDiagnostics(result);
    assert.equal(
      diagnostics.permissionSubject.packagedNativeHelperExecutable,
      true,
    );
    assert.equal(diagnostics.permissionSubject.usesStableHelperApp, false);
    assert.equal(diagnostics.permissionSubject.stablePermissionSubject, false);
    assert.equal(
      diagnostics.permissionSubject.nativeControlSubject,
      "release-local-packaged-native-helper-executable",
    );
    assert.ok(
      result.structuredContent.limitations.some(
        (limitation) =>
          limitation.code === "native-permission-subject-not-contained" &&
          /release-local/.test(limitation.message),
      ),
    );
    await server.close();
  } finally {
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_MODE", previous.mode);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID", previous.bundleId);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH", previous.bundlePath);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE", previous.executable);
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE",
      previous.nativeExecutable,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH",
      previous.stableHelperAppPath,
    );
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("computer use MCP permissions_status resolves native helper executable from bundle", async () => {
  const previous = {
    mode: process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE,
    bundleId: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID,
    bundlePath: process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH,
    executable: process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE,
    nativeExecutable:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE,
    nativeInvocationMode:
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE,
    stableHelperAppPath:
      process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH,
  };
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-helper-"));
  const helperBundlePath = path.join(root, "Root Worker Computer Use.app");
  const helperExecutable = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  const nativeHelperExecutable = path.join(
    helperBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  fs.mkdirSync(path.dirname(nativeHelperExecutable), { recursive: true });
  writeHelperInfoPlist(helperBundlePath);
  fs.writeFileSync(helperExecutable, "#!/bin/sh\n", { mode: 0o755 });
  fs.writeFileSync(nativeHelperExecutable, "native", { mode: 0o755 });
  process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE = "packaged-helper-app";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID =
    "com.openai.root-worker-prototype.computer-use.dev";
  process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH = helperBundlePath;
  process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE = helperExecutable;
  process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH = helperBundlePath;
  process.env.MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE =
    "launchservices-service-socket";
  delete process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE;
  try {
    const server = createComputerUseMcpServer({
      managerFactory: managerFactoryWithNative(fakeNativeClient()),
    });
    const result = await server.callTool("computer.permissions_status", {
      includeObservation: false,
      includeDiagnostics: true,
    });
    const diagnostics = explicitDiagnostics(result);
    assert.equal(diagnostics.permissionSubject.stablePermissionSubject, true);
    assert.equal(
      diagnostics.permissionSubject.nativeHelperIsBundleExecutable,
      true,
    );
    assert.equal(
      diagnostics.permissionSubject.executablePath,
      nativeHelperExecutable,
    );
    assert.equal(
      diagnostics.permissionSubject.nativeControlSubject,
      "stable-launchservices-service-socket",
    );
    await server.close();
  } finally {
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_MODE", previous.mode);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID", previous.bundleId);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH", previous.bundlePath);
    restoreEnv("MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE", previous.executable);
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE",
      previous.nativeExecutable,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE",
      previous.nativeInvocationMode,
    );
    restoreEnv(
      "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH",
      previous.stableHelperAppPath,
    );
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("computer use MCP stdio defaults to RMCP line JSON initialize, tools/list, and tools/call", async () => {
  const input = new PassThrough();
  const output = new PassThrough();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
    diagnosticsFactory: () => ({
      contract: "helper-as-mcp-server",
      mcpServer: { entrypoint: "/helper/server.mjs" },
      permissionSubject: {
        bundleIdentifier: "com.openai.root-worker.computer-use",
        bundlePath:
          "/Applications/Morpheus.app/Contents/Resources/computer-use-helper/Root Worker Computer Use.app",
        executablePath:
          "/Applications/Morpheus.app/Contents/Resources/computer-use-helper/Root Worker Computer Use.app/Contents/MacOS/Root Worker Computer Use",
        packagedHelperBundle: true,
        packagedNativeHelperExecutable: true,
        nativeHelperIsBundleExecutable: true,
        nativeInvocationMode: "launchservices-service-socket",
        stablePermissionSubject: true,
        nativeControlSubject: "stable-launchservices-service-socket",
      },
    }),
  });
  const done = runComputerUseMcpServer({ input, output, server });
  const lines = collectLineJsonMessages(output);

  writeLineJson(input, {
    jsonrpc: "2.0",
    id: 1,
    method: "initialize",
    params: {},
  });
  writeLineJson(input, {
    jsonrpc: "2.0",
    id: 2,
    method: "tools/list",
    params: {},
  });
  writeLineJson(input, {
    jsonrpc: "2.0",
    id: 3,
    method: "tools/call",
    params: {
      name: "computer.permissions_status",
      arguments: { includeObservation: false, includeDiagnostics: true },
    },
  });

  await waitFor(() => lines.length >= 3);
  input.end();
  await done;

  const responses = lines.map((line) => JSON.parse(line));
  assert.equal(responses[0].result.serverInfo.name, "morpheus-computer-use");
  assert.equal(responses[1].result.tools.length, 8);
  assert.equal(
    responses[2].result.structuredContent.debug.fullResult.diagnostics
      .permissionSubject.packagedNativeHelperExecutable,
    true,
  );
  assert.equal(
    responses[2].result.structuredContent.debug.fullResult.diagnostics
      .permissionSubject.stablePermissionSubject,
    true,
  );
  assert.equal(
    responses[2].result.structuredContent.debug.fullResult.diagnostics
      .permissionSubject.nativeControlSubject,
    "stable-launchservices-service-socket",
  );
});

test("computer use MCP stdio keeps explicit content-length compatibility mode", async () => {
  await runFramedCompatibilityMode("content-length");
  await runFramedCompatibilityMode("framed");
});

async function runFramedCompatibilityMode(transportMode) {
  const input = new PassThrough();
  const output = new PassThrough();
  const server = createComputerUseMcpServer({
    managerFactory: managerFactoryWithNative(fakeNativeClient()),
  });
  const done = runComputerUseMcpServer({
    input,
    output,
    server,
    transportMode,
  });
  const responses = collectFramedMessages(output);

  writeFrame(input, {
    jsonrpc: "2.0",
    id: 1,
    method: "initialize",
    params: {},
  });
  writeFrame(input, {
    jsonrpc: "2.0",
    id: 2,
    method: "tools/list",
    params: {},
  });
  writeFrame(input, {
    jsonrpc: "2.0",
    id: 3,
    method: "tools/call",
    params: { name: "computer.observe", arguments: {} },
  });

  await waitFor(() => responses.length >= 3);
  input.end();
  await done;

  assert.equal(responses[0].result.serverInfo.name, "morpheus-computer-use");
  assert.equal(responses[1].result.tools.length, 8);
  assert.equal(responses[2].result.structuredContent.tool, "computer.observe");
}

function writeLineJson(input, message) {
  input.write(`${JSON.stringify(message)}\n`);
}

function collectLineJsonMessages(output) {
  const lines = [];
  output.setEncoding("utf8");
  output.on("data", (chunk) => {
    lines.push(...chunk.split("\n").filter(Boolean));
  });
  return lines;
}

function writeFrame(input, message) {
  const body = JSON.stringify(message);
  input.write(
    `Content-Length: ${Buffer.byteLength(body, "utf8")}\r\n\r\n${body}`,
  );
}

function collectFramedMessages(output) {
  const messages = [];
  let buffer = Buffer.alloc(0);
  output.on("data", (chunk) => {
    buffer = Buffer.concat([
      buffer,
      Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk),
    ]);
    while (true) {
      const headerEnd = buffer.indexOf("\r\n\r\n");
      if (headerEnd === -1) {
        return;
      }
      const header = buffer.subarray(0, headerEnd).toString("ascii");
      const lengthMatch = /^Content-Length:\s*(\d+)\s*$/im.exec(header);
      assert.ok(lengthMatch, `missing Content-Length header: ${header}`);
      const bodyStart = headerEnd + 4;
      const bodyEnd = bodyStart + Number(lengthMatch[1]);
      if (buffer.length < bodyEnd) {
        return;
      }
      const body = buffer.subarray(bodyStart, bodyEnd).toString("utf8");
      buffer = buffer.subarray(bodyEnd);
      messages.push(JSON.parse(body));
    }
  });
  return messages;
}

async function waitFor(predicate) {
  const started = Date.now();
  while (!predicate()) {
    if (Date.now() - started > 1000) {
      throw new Error("timed out waiting for condition");
    }
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
}

function restoreEnv(name, value) {
  if (value === undefined) {
    delete process.env[name];
  } else {
    process.env[name] = value;
  }
}
