const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  CAPSULE_SWITCH_EXIT_CODE,
  createClientRelaunchNotificationHandler,
  createInstalledArtifactUpdateLifecycleAdapter,
  createRendererCrashRecoveryController,
  rendererCrashRecoveryHtml,
} = require("./appLifecycle.cjs");

test("renderer crash recovery auto-loads a safe generation once and stops after a repeated crash", async () => {
  let now = Date.parse("2026-10-13T04:14:00.000Z");
  const timers = [];
  const shells = [];
  const reloads = [];
  const evidence = [];
  const controller = createRendererCrashRecoveryController({
    now: () => now,
    setTimeoutFn(callback, delay) {
      const timer = { callback, delay, cleared: false };
      timers.push(timer);
      return timer;
    },
    clearTimeoutFn(timer) {
      timer.cleared = true;
    },
    showRecoveryShell: async (state) => {
      shells.push(state);
    },
    reloadRenderer: async (request) => {
      reloads.push(request);
    },
    recordEvidence: async (record) => {
      evidence.push(record);
    },
  });

  await controller.handleRenderProcessGone({
    reason: "oom",
    exitCode: 5,
    threadId: "thread-large",
  });

  assert.equal(shells[0].mode, "recovering");
  assert.equal(shells[0].generation, 1);
  assert.equal(shells[0].threadId, "thread-large");
  assert.equal(timers.length, 1);
  assert.equal(timers[0].delay, 750);
  await timers[0].callback();
  assert.deepEqual(reloads, [
    {
      generation: 2,
      safeMode: true,
      crashedThreadId: "thread-large",
    },
  ]);

  now += 1_000;
  await controller.handleRenderProcessGone({
    reason: "crashed",
    exitCode: 6,
    threadId: "thread-large",
  });

  assert.equal(shells.at(-1).mode, "safe");
  assert.equal(shells.at(-1).generation, 2);
  assert.equal(timers.length, 1);
  assert.equal(evidence.length, 2);

  await controller.retryCurrentThread();
  assert.deepEqual(reloads.at(-1), {
    generation: 3,
    safeMode: false,
    crashedThreadId: "thread-large",
  });
});

test("overlapping renderer crash handlers cannot schedule an obsolete automatic reload", async () => {
  const timers = [];
  const shells = [];
  let releaseRecoveringShell;
  let markRecoveringShellStarted;
  const recoveringShellLoaded = new Promise((resolve) => {
    releaseRecoveringShell = resolve;
  });
  const recoveringShellStarted = new Promise((resolve) => {
    markRecoveringShellStarted = resolve;
  });
  const controller = createRendererCrashRecoveryController({
    setTimeoutFn(callback, delay) {
      timers.push({ callback, delay });
      return timers.at(-1);
    },
    showRecoveryShell: async (state) => {
      shells.push(state);
      if (state.mode === "recovering") {
        markRecoveringShellStarted();
        await recoveringShellLoaded;
      }
    },
    reloadRenderer: async () => {
      throw new Error("obsolete handler must not reload");
    },
  });

  const firstCrash = controller.handleRenderProcessGone({
    reason: "oom",
    exitCode: 5,
    threadId: "thread-large",
  });
  await recoveringShellStarted;
  const secondCrash = controller.handleRenderProcessGone({
    reason: "crashed",
    exitCode: 6,
    threadId: "thread-large",
  });
  await secondCrash;
  releaseRecoveringShell();
  const firstResult = await firstCrash;

  assert.equal(firstResult.mode, "superseded");
  assert.deepEqual(
    shells.map((shell) => shell.mode),
    ["recovering", "safe"],
  );
  assert.equal(timers.length, 0);
});

test("renderer clean exit stays in the stable shell without automatic reload", async () => {
  const timers = [];
  const shells = [];
  const reloads = [];
  const controller = createRendererCrashRecoveryController({
    setTimeoutFn(callback, delay) {
      timers.push({ callback, delay });
      return timers.at(-1);
    },
    showRecoveryShell: async (state) => {
      shells.push(state);
    },
    reloadRenderer: async (request) => {
      reloads.push(request);
    },
  });

  await controller.handleRenderProcessGone({
    reason: "clean-exit",
    exitCode: 0,
    threadId: null,
  });

  assert.equal(shells[0].mode, "safe");
  assert.equal(timers.length, 0);
  assert.equal(reloads.length, 0);
  await controller.openSafeWorkspace();
  assert.deepEqual(reloads, [
    {
      generation: 2,
      safeMode: true,
      crashedThreadId: null,
    },
  ]);
});

test("renderer crash recovery settles in the safe shell when the bounded reload fails", async () => {
  const timers = [];
  const shells = [];
  const controller = createRendererCrashRecoveryController({
    setTimeoutFn(callback, delay) {
      timers.push({ callback, delay });
      return timers.at(-1);
    },
    showRecoveryShell: async (state) => {
      shells.push(state);
    },
    reloadRenderer: async () => {
      throw new Error("renderer entry failed");
    },
  });

  await controller.handleRenderProcessGone({
    reason: "killed",
    exitCode: 9,
    threadId: "thread-large",
  });
  await timers[0].callback();

  assert.equal(shells[0].mode, "recovering");
  assert.equal(shells.at(-1).mode, "safe");
  assert.equal(shells.at(-1).generation, 2);
  assert.equal(shells.at(-1).reason, "renderer entry failed");
});

test("renderer crash recovery does not touch a closed window after an in-flight reload fails", async () => {
  let rejectReload;
  const shells = [];
  const controller = createRendererCrashRecoveryController({
    showRecoveryShell: async (state) => {
      shells.push(state);
    },
    reloadRenderer: () =>
      new Promise((_resolve, reject) => {
        rejectReload = reject;
      }),
  });

  const reload = controller.retryCurrentThread();
  controller.dispose();
  rejectReload(new Error("window destroyed"));
  const result = await reload;

  assert.equal(result.ok, false);
  assert.equal(result.disposed, true);
  assert.equal(shells.length, 0);
});

test("manual renderer recovery failure returns to the stable shell", async () => {
  const shells = [];
  const controller = createRendererCrashRecoveryController({
    showRecoveryShell: async (state) => {
      shells.push(state);
    },
    reloadRenderer: async () => {
      throw new Error("manual reload failed");
    },
  });

  await controller.handleRenderProcessGone({
    reason: "clean-exit",
    exitCode: 0,
    threadId: "thread-large",
  });
  const result = await controller.retryCurrentThread();

  assert.equal(result.ok, false);
  assert.equal(shells.at(-1).mode, "safe");
  assert.equal(shells.at(-1).reason, "manual reload failed");
});

test("renderer crash recovery shell bounds evidence and exposes explicit controls", () => {
  const html = rendererCrashRecoveryHtml({
    mode: "safe",
    reason: "r".repeat(10_000),
    exitCode: 9,
    generation: 12,
    timestamp: "2026-10-13T04:14:00.000Z",
    threadId: `thread-${"x".repeat(10_000)}`,
  });

  assert.match(html, /Renderer stopped unexpectedly/);
  assert.match(html, /Open safe workspace/);
  assert.match(html, /Retry current thread/);
  assert.match(html, /Generation[\s\S]*12/);
  assert.ok(html.length < 30_000);
  assert.doesNotMatch(html, /r{1000}/);
  assert.doesNotMatch(html, /x{1000}/);
});

const COMPUTER_USE_HELPER_APP_NAME = "Root Worker Computer Use";
const COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER =
  "com.openai.root-worker-prototype.computer-use.dev";

function writeComputerUseHelperApp(appPath, marker = "helper") {
  const contentsDir = path.join(appPath, "Contents");
  const executable = path.join(
    contentsDir,
    "MacOS",
    COMPUTER_USE_HELPER_APP_NAME,
  );
  fs.mkdirSync(path.dirname(executable), { recursive: true });
  fs.writeFileSync(
    path.join(contentsDir, "Info.plist"),
    `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}</string>
  <key>CFBundleExecutable</key>
  <string>${COMPUTER_USE_HELPER_APP_NAME}</string>
</dict>
</plist>
`,
  );
  fs.writeFileSync(executable, marker, { mode: 0o755 });
}

function readComputerUseHelperExecutable(appPath) {
  return fs.readFileSync(
    path.join(appPath, "Contents", "MacOS", COMPUTER_USE_HELPER_APP_NAME),
    "utf8",
  );
}

function readComputerUseHelperPayloadPath(appPath) {
  return fs.readFileSync(
    path.join(appPath, "Contents", "Resources", "payload-electron-path"),
    "utf8",
  );
}

test("complete candidate selection exits with the capsule switch code", async () => {
  const events = [];
  const exits = [];
  const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
    appExit(code) {
      events.push({ type: "exit", code });
      exits.push(code);
    },
    async resolvePlan() {
      return {};
    },
    runtimeLauncher: {
      supported: true,
      async selectCandidate(request) {
        events.push({ type: "select", request });
        return {
          activationId: request.activationId,
          releaseId: `sha256:${"a".repeat(64)}`,
          control: { selected: { kind: "external" } },
        };
      },
      async armCandidate(request) {
        events.push({ type: "arm", request });
        return {
          activationId: request.activationId,
          releaseId: `sha256:${"a".repeat(64)}`,
          control: {
            pendingSelection: {
              handoffReady: true,
            },
          },
        };
      },
    },
    async updateArtifacts() {
      return {
        ok: true,
        activationId: "candidate-1",
        incomingRoot: "/tmp/incoming/candidate-1",
        releaseId: `sha256:${"a".repeat(64)}`,
        manifest: { target: { os: "darwin", arch: "arm64" } },
      };
    },
    async gracefulShutdownAppServer(reason) {
      events.push({ type: "shutdown", reason });
    },
    broadcastStatus(status) {
      events.push({ type: "status", status });
    },
  });

  const result = await lifecycle.requestUpdateAndRelaunch(
    "update",
    "request-1",
    {
      async markExpectedRestartHandoffReady(expectation) {
        events.push({ type: "handoff-ready", expectation });
      },
    },
  );

  assert.equal(result.ok, true);
  assert.equal(result.relaunch.exitCode, CAPSULE_SWITCH_EXIT_CODE);
  assert.deepEqual(exits, [CAPSULE_SWITCH_EXIT_CODE]);
  assert.deepEqual(
    events.map((event) => event.type),
    [
      "status",
      "select",
      "status",
      "status",
      "shutdown",
      "arm",
      "handoff-ready",
      "exit",
      "status",
    ],
  );
  assert.deepEqual(events[0], {
    type: "status",
    status: {
      lifecycle: {
        type: "installedArtifactUpdate",
        phase: "preparing",
        requestId: "request-1",
        reason: "update",
      },
    },
  });
  assert.deepEqual(events[1], {
    type: "select",
    request: {
      activationId: "candidate-1",
      target: { os: "darwin", arch: "arm64" },
      reason: "update",
    },
  });
  assert.deepEqual(events[2], {
    type: "status",
    status: {
      lifecycle: {
        type: "installedArtifactUpdate",
        phase: "candidateStaged",
        activationId: "candidate-1",
        releaseId: `sha256:${"a".repeat(64)}`,
        requestId: "request-1",
        reason: "update",
      },
    },
  });
  assert.equal(events[3].status.lifecycle.phase, "shuttingDownAppServer");
  assert.deepEqual(events[4], { type: "shutdown", reason: "update" });
  assert.deepEqual(events[5], {
    type: "arm",
    request: { activationId: "candidate-1" },
  });
  assert.deepEqual(events[6], {
    type: "handoff-ready",
    expectation: {
      activationId: "candidate-1",
      releaseId: `sha256:${"a".repeat(64)}`,
      sourceGeneration: null,
    },
  });
});

test("candidate selection fails before handoff when app-server graceful shutdown fails", async () => {
  let handoffMarkers = 0;
  let exits = 0;
  const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
    appExit() {
      exits += 1;
    },
    async resolvePlan() {
      return {};
    },
    runtimeLauncher: {
      supported: true,
      async selectCandidate(request) {
        return {
          activationId: request.activationId,
          releaseId: "release-1",
        };
      },
    },
    async updateArtifacts() {
      return {
        ok: true,
        activationId: "candidate-1",
        releaseId: "release-1",
      };
    },
    async gracefulShutdownAppServer() {
      throw new Error("shutdown timed out");
    },
  });

  const result = await lifecycle.requestUpdateAndRelaunch("update", null, {
    async markExpectedRestartHandoffReady() {
      handoffMarkers += 1;
    },
  });

  assert.equal(result.ok, false);
  assert.match(result.reason, /shutdown timed out/);
  assert.equal(handoffMarkers, 0);
  assert.equal(exits, 0);
});

test("candidate selection fails before handoff when app-server graceful shutdown returns not ok", async () => {
  let handoffMarkers = 0;
  let exits = 0;
  const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
    appExit() {
      exits += 1;
    },
    async resolvePlan() {
      return {};
    },
    runtimeLauncher: {
      supported: true,
      async selectCandidate(request) {
        return {
          activationId: request.activationId,
          releaseId: "release-1",
        };
      },
    },
    async updateArtifacts() {
      return {
        ok: true,
        activationId: "candidate-1",
        releaseId: "release-1",
      };
    },
    async gracefulShutdownAppServer() {
      return { ok: false, reason: "shutdown rejected" };
    },
  });

  const result = await lifecycle.requestUpdateAndRelaunch("update", null, {
    async markExpectedRestartHandoffReady() {
      handoffMarkers += 1;
    },
  });

  assert.equal(result.ok, false);
  assert.match(result.reason, /shutdown rejected/);
  assert.equal(handoffMarkers, 0);
  assert.equal(exits, 0);
});

test("arm failure after app-server stop exits so the launcher can restore the current Runtime", async () => {
  const exits = [];
  let handoffMarkers = 0;
  const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
    appExit(code) {
      exits.push(code);
    },
    async resolvePlan() {
      return {};
    },
    runtimeLauncher: {
      supported: true,
      async selectCandidate(request) {
        return {
          activationId: request.activationId,
          releaseId: "release-1",
          control: {
            pendingSelection: {
              handoffReady: false,
            },
          },
        };
      },
      async armCandidate() {
        throw new Error("arm failed");
      },
    },
    async updateArtifacts() {
      return {
        ok: true,
        activationId: "candidate-1",
        releaseId: "release-1",
      };
    },
    async gracefulShutdownAppServer() {
      return { ok: true };
    },
  });

  const result = await lifecycle.requestUpdateAndRelaunch("update", null, {
    async markExpectedRestartHandoffReady() {
      handoffMarkers += 1;
    },
  });

  assert.equal(result.ok, false);
  assert.match(result.reason, /arm failed/);
  assert.equal(handoffMarkers, 0);
  assert.deepEqual(exits, [CAPSULE_SWITCH_EXIT_CODE]);
});

test("handoff marker failure after app-server stop exits after arming the candidate", async () => {
  const exits = [];
  let armCalls = 0;
  const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
    appExit(code) {
      exits.push(code);
    },
    async resolvePlan() {
      return {};
    },
    runtimeLauncher: {
      supported: true,
      async selectCandidate(request) {
        return {
          activationId: request.activationId,
          releaseId: "release-1",
        };
      },
      async armCandidate(request) {
        armCalls += 1;
        return {
          activationId: request.activationId,
          releaseId: "release-1",
          control: {
            pendingSelection: {
              handoffReady: true,
            },
          },
        };
      },
    },
    async updateArtifacts() {
      return {
        ok: true,
        activationId: "candidate-1",
        releaseId: "release-1",
      };
    },
    async gracefulShutdownAppServer() {
      return { ok: true };
    },
  });

  const result = await lifecycle.requestUpdateAndRelaunch("update", null, {
    async markExpectedRestartHandoffReady() {
      throw new Error("marker failed");
    },
  });

  assert.equal(result.ok, false);
  assert.match(result.reason, /marker failed/);
  assert.equal(armCalls, 1);
  assert.deepEqual(exits, [CAPSULE_SWITCH_EXIT_CODE]);
});

test("selection failure removes only the unselected incoming candidate", async () => {
  const cleaned = [];
  let handoffMarkers = 0;
  const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
    async resolvePlan() {
      return {};
    },
    runtimeLauncher: {
      supported: true,
      async selectCandidate() {
        throw new Error("invalid Capsule");
      },
    },
    async updateArtifacts() {
      return {
        ok: true,
        activationId: "candidate-1",
        incomingRoot: "/tmp/incoming/candidate-1",
        releaseId: "release-1",
        manifest: { target: { os: "darwin", arch: "arm64" } },
      };
    },
    async cleanupPreparedArtifact(target) {
      cleaned.push(target);
    },
  });

  const result = await lifecycle.requestUpdateAndRelaunch("update", null, {
    async markExpectedRestartHandoffReady() {
      handoffMarkers += 1;
    },
  });

  assert.equal(result.ok, false);
  assert.match(result.reason, /invalid Capsule/);
  assert.deepEqual(cleaned, ["/tmp/incoming/candidate-1"]);
  assert.equal(handoffMarkers, 0);
});

test("selection failure does not replace the stable Computer Use helper", async () => {
  const root = fs.mkdtempSync(
    path.join(os.tmpdir(), "lifecycle-stable-helper-"),
  );
  try {
    const cleaned = [];
    const stableHelperPath = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeComputerUseHelperApp(stableHelperPath, "old");
    const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
      async resolvePlan() {
        return {};
      },
      runtimeLauncher: {
        supported: true,
        async selectCandidate() {
          throw new Error("launcher unavailable");
        },
      },
      async updateArtifacts() {
        return {
          ok: true,
          activationId: "candidate-1",
          incomingRoot: path.join(root, "incoming", "candidate-1"),
          releaseId: "release-1",
          computerUseHelper: {
            status: "pending-selection",
            targetAppPath: stableHelperPath,
          },
          manifest: { target: { os: "darwin", arch: "arm64" } },
        };
      },
      async cleanupPreparedArtifact(target) {
        cleaned.push(target);
      },
    });

    const result = await lifecycle.requestUpdateAndRelaunch("update");

    assert.equal(result.ok, false);
    assert.match(result.reason, /launcher unavailable/);
    assert.deepEqual(cleaned, [path.join(root, "incoming", "candidate-1")]);
    assert.equal(readComputerUseHelperExecutable(stableHelperPath), "old");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("selected candidate installs stable Computer Use helper from selected artifact", async () => {
  const root = fs.mkdtempSync(
    path.join(os.tmpdir(), "lifecycle-stable-helper-"),
  );
  try {
    const events = [];
    const commands = [];
    const stableHelperPath = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    const selectedRoot = path.join(
      root,
      "runtime-launcher",
      "artifacts",
      "digest",
    );
    const payloadAppPath = path.join(
      selectedRoot,
      "payload",
      "Root Worker Runtime.app",
    );
    const selectedHelperPath = path.join(
      payloadAppPath,
      "Contents",
      "Resources",
      "computer-use-helper",
      "Root Worker Computer Use.app",
    );
    fs.mkdirSync(path.join(payloadAppPath, "Contents", "MacOS"), {
      recursive: true,
    });
    fs.writeFileSync(
      path.join(payloadAppPath, "Contents", "MacOS", "Root Worker Runtime"),
      "#!/bin/sh\n",
      { mode: 0o755 },
    );
    writeComputerUseHelperApp(selectedHelperPath, "new");
    const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
      appExit(code) {
        events.push({ type: "exit", code });
      },
      async resolvePlan() {
        return {};
      },
      runtimeLauncher: {
        supported: true,
        async selectCandidate(request) {
          return {
            activationId: request.activationId,
            releaseId: `sha256:${"a".repeat(64)}`,
            control: {
              pendingSelection: {
                candidate: { root: selectedRoot },
              },
            },
          };
        },
        async armCandidate(request) {
          return {
            activationId: request.activationId,
            releaseId: `sha256:${"a".repeat(64)}`,
            control: {
              pendingSelection: {
                candidate: { root: selectedRoot },
                handoffReady: true,
              },
            },
          };
        },
      },
      async updateArtifacts() {
        return {
          ok: true,
          activationId: "candidate-1",
          incomingRoot: path.join(root, "incoming", "candidate-1"),
          releaseId: `sha256:${"a".repeat(64)}`,
          computerUseHelper: {
            status: "pending-selection",
            targetAppPath: stableHelperPath,
          },
          manifest: { target: { os: "darwin", arch: "arm64" } },
        };
      },
      runCommand(command, args, options) {
        commands.push({ args, command, options });
      },
    });

    const result = await lifecycle.requestUpdateAndRelaunch("update");

    assert.equal(result.ok, true);
    assert.equal(result.computerUseHelper.status, "installed");
    assert.ok(
      commands.some(
        ({ args, command }) =>
          command === "codesign" &&
          args.length === 6 &&
          args.slice(0, 5).join(" ") ===
            "--force --sign - --identifier com.openai.root-worker-prototype.computer-use.dev" &&
          args[5].endsWith(".staged"),
      ),
    );
    assert.deepEqual(events, [
      { type: "exit", code: CAPSULE_SWITCH_EXIT_CODE },
    ]);
    assert.ok(
      readComputerUseHelperPayloadPath(stableHelperPath).includes(
        path.join(selectedRoot, "payload"),
      ),
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("disabled installed update does not mark expected restart handoff", async () => {
  let handoffMarkers = 0;
  const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
    async resolvePlan() {
      return { disabled: true, reason: "source workspace missing" };
    },
  });

  const result = await lifecycle.requestUpdateAndRelaunch("update", null, {
    async markExpectedRestartHandoffReady() {
      handoffMarkers += 1;
    },
  });

  assert.equal(result.disabled, true);
  assert.equal(handoffMarkers, 0);
});

test("client relaunch maps legacy full to the complete restart and rejects other modes", async () => {
  let relaunches = 0;
  const handler = createClientRelaunchNotificationHandler({
    fullRelaunch: {
      async requestRelaunch() {
        relaunches += 1;
        return { ok: true, relaunching: true };
      },
    },
  });

  const full = await handler({
    method: "client/relaunch/requested",
    params: { requestId: "legacy-full", mode: "full" },
  });
  assert.equal(full.ok, true);
  assert.equal(relaunches, 1);

  for (const mode of [undefined, null, "hot", "other"]) {
    const result = await handler({
      method: "client/relaunch/requested",
      params: { requestId: `obsolete-${String(mode)}`, mode },
    });
    assert.equal(result.ok, false);
    assert.match(result.reason, /unsupported/i);
  }
  assert.equal(relaunches, 1);
});

test("client relaunch without mode uses the current relaunch path", async () => {
  const reasons = [];
  const handler = createClientRelaunchNotificationHandler({
    fullRelaunch: {
      async requestRelaunch(reason) {
        reasons.push(reason);
        return { ok: true, relaunching: true, reason };
      },
    },
  });

  const result = await handler({
    method: "client/relaunch/requested",
    params: { requestId: "current-shape", reason: "更新 Runtime" },
  });

  assert.equal(result.ok, true);
  assert.equal(result.requestId, "current-shape");
  assert.deepEqual(reasons, ["更新 Runtime"]);
});

test("client relaunch forwards expected restart handoff marker to installed update", async () => {
  let marker = null;
  const expectedMarker = async () => {};
  const handler = createClientRelaunchNotificationHandler({
    installedArtifactUpdate: {
      async requestUpdateAndRelaunch(_reason, _requestId, options) {
        marker = options?.markExpectedRestartHandoffReady;
        return { ok: true, relaunching: true };
      },
    },
  });

  const result = await handler({
    method: "client/relaunch/requested",
    params: {
      requestId: "current-shape",
      runtimeRestartHandoff: {
        markExpectedRestartHandoffReady: expectedMarker,
      },
    },
  });

  assert.equal(result.ok, true);
  assert.equal(marker, expectedMarker);
});

test("client relaunch fallback does not mark expected restart handoff", async () => {
  let markerCalls = 0;
  let fullRelaunches = 0;
  const handler = createClientRelaunchNotificationHandler({
    installedArtifactUpdate: {
      async requestUpdateAndRelaunch() {
        return { ok: false, unsupported: true };
      },
    },
    fullRelaunch: {
      async requestRelaunch() {
        fullRelaunches += 1;
        return { ok: true, relaunching: true };
      },
    },
  });

  const result = await handler({
    method: "client/relaunch/requested",
    params: {
      requestId: "fallback",
      runtimeRestartHandoff: {
        async markExpectedRestartHandoffReady() {
          markerCalls += 1;
        },
      },
    },
  });

  assert.equal(result.ok, true);
  assert.equal(fullRelaunches, 1);
  assert.equal(markerCalls, 0);
});
