const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { EventEmitter } = require("node:events");
const { AppServerClient } = require("./appServerClient.cjs");

const {
  createAppRelaunchAdapter,
  createClientRelaunchNotificationHandler,
  createClientRelaunchRequestHandler,
  createRuntimeRestartRequestController,
  createInstalledArtifactUpdateLifecycleAdapter,
  createRendererCrashRecoveryController,
  createRendererRecoveryBudget,
  rendererCrashRecoveryHtml,
} = require("./appLifecycle.cjs");

// Zero is reserved for normal quit; explicit updates ask supervision to restart.
const EXPECTED_CAPSULE_SWITCH_EXIT_CODE = 1;

test("full app relaunch cleans up owned children before relaunch and exit", async () => {
  const events = [];
  const timers = [];
  const adapter = createAppRelaunchAdapter({
    app: {
      relaunch() {
        events.push("relaunch");
      },
      exit(code) {
        events.push(`exit:${code}`);
      },
    },
    async beforeExit() {
      events.push("cleanup");
    },
    setTimeout(callback, delay) {
      timers.push({ callback, delay });
    },
  });

  const result = await adapter.requestRelaunch("test");

  assert.equal(result.ok, true);
  assert.deepEqual(events, ["cleanup", "relaunch"]);
  assert.equal(timers.length, 1);
  timers[0].callback();
  assert.deepEqual(events, ["cleanup", "relaunch", "exit:1"]);
});

test("full app relaunch stays blocked when owned child cleanup fails", async () => {
  const events = [];
  const adapter = createAppRelaunchAdapter({
    app: {
      relaunch() {
        events.push("relaunch");
      },
      exit() {
        events.push("exit");
      },
    },
    async beforeExit() {
      const error = new Error("helper still running");
      error.code = "computer-use-helper-exit-unproven";
      throw error;
    },
    setTimeout() {
      events.push("timer");
    },
    logger: { error() {} },
  });

  const result = await adapter.requestRelaunch("test");

  assert.deepEqual(result, {
    ok: false,
    relaunching: false,
    blocked: true,
    code: "computer-use-helper-exit-unproven",
    alreadyRequested: false,
    reason: "helper still running",
  });
  assert.deepEqual(events, []);
});

function rendererRecoveryBudget() {
  return createRendererRecoveryBudget({
    releaseId: "release-a",
    pid: 4100,
    startIdentity: 99,
  });
}

test("renderer fatal reloads once and accepts a mounted healthy acknowledgement", async () => {
  const timers = [];
  const reloads = [];
  const evidence = [];
  const exits = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: rendererRecoveryBudget(),
    setTimeoutFn(callback, delay) {
      const timer = { callback, delay, cleared: false };
      timers.push(timer);
      return timer;
    },
    clearTimeoutFn(timer) {
      timer.cleared = true;
    },
    reloadRenderer: async (request) => {
      reloads.push(request);
    },
    recordEvidence: async (record) => {
      evidence.push(record);
    },
    requestPayloadExit: (error) => exits.push(error),
  });

  const result = await controller.handleFatal({
    reason: "oom",
    exitCode: 5,
    threadId: "thread-large",
  });

  assert.equal(result.mode, "recovering");
  assert.equal(result.generation, 2);
  assert.deepEqual(reloads, [
    {
      generation: 2,
      safeMode: false,
      crashedThreadId: "thread-large",
    },
  ]);
  assert.equal(timers.length, 1);
  assert.equal(timers[0].delay, 10_000);
  assert.deepEqual(controller.reportHealthy(1), { ok: false, generation: 2 });
  assert.deepEqual(controller.reportHealthy(2), { ok: true, generation: 2 });
  assert.equal(timers[0].cleared, true);
  assert.equal(evidence.length, 1);
  assert.equal(exits.length, 0);
});

test("a second fatal after the controlled reload requests payload exit once", async () => {
  const reloads = [];
  const exits = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: rendererRecoveryBudget(),
    reloadRenderer: async (request) => reloads.push(request),
    requestPayloadExit: (error) => exits.push(error),
  });

  await controller.handleFatal({
    reason: "oom",
    exitCode: 5,
  });
  const second = await controller.handleFatal({
    reason: "crashed",
    exitCode: 6,
  });
  await controller.handleFatal({ reason: "duplicate" });

  assert.equal(second.mode, "terminal");
  assert.equal(reloads.length, 1);
  assert.equal(exits.length, 1);
  assert.match(exits[0].message, /crashed/);
});

test("a duplicate fatal from the replaced renderer generation is stale", async () => {
  const exits = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: rendererRecoveryBudget(),
    reloadRenderer: async () => {},
    requestPayloadExit: (error) => exits.push(error),
  });

  await controller.handleFatal({
    reason: "initial load failed",
    reportedGeneration: 1,
  });
  const duplicate = await controller.handleFatal({
    reason: "same rejected load promise",
    reportedGeneration: 1,
  });

  assert.deepEqual(duplicate, { mode: "stale", generation: 2 });
  assert.equal(exits.length, 0);
  controller.reportHealthy(2);
});

test("overlapping fatals from one renderer generation coalesce before evidence settles", async () => {
  let finishEvidence;
  const evidenceBlocked = new Promise((resolve) => {
    finishEvidence = resolve;
  });
  const reloads = [];
  const exits = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: rendererRecoveryBudget(),
    recordEvidence: () => evidenceBlocked,
    reloadRenderer: async (request) => reloads.push(request),
    requestPayloadExit: (error) => exits.push(error),
  });

  const first = controller.handleFatal({
    reason: "did-fail-load",
    reportedGeneration: 1,
  });
  const duplicate = await controller.handleFatal({
    reason: "load promise rejected",
    reportedGeneration: 1,
  });
  finishEvidence();
  await first;

  assert.deepEqual(duplicate, { mode: "coalesced", generation: 1 });
  assert.equal(reloads.length, 1);
  assert.equal(exits.length, 0);
  controller.reportHealthy(2);
});

test("only an aborted load from a replaced generation is stale", async () => {
  const exits = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: rendererRecoveryBudget(),
    reloadRenderer: async () => {},
    requestPayloadExit: (error) => exits.push(error),
  });

  await controller.handleFatal({
    reason: "first fatal",
    reportedGeneration: 1,
  });
  const expectedAbort = await controller.handleFatal({
    reason: "ERR_ABORTED",
    reportedGeneration: 1,
  });
  const unexpectedAbort = await controller.handleFatal({
    reason: "ERR_ABORTED",
    reportedGeneration: 2,
  });

  assert.equal(expectedAbort.mode, "stale");
  assert.equal(unexpectedAbort.mode, "terminal");
  assert.equal(exits.length, 1);
});

test("renderer clean exit stays in the stable shell without consuming the reload attempt", async () => {
  const timers = [];
  const shells = [];
  const reloads = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: rendererRecoveryBudget(),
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
  assert.equal(controller.state().automaticRecoveryAttempted, false);
});

test("renderer controlled reload failure requests payload exit", async () => {
  const exits = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: rendererRecoveryBudget(),
    reloadRenderer: async () => {
      throw new Error("renderer entry failed");
    },
    requestPayloadExit: (error) => exits.push(error),
  });

  const result = await controller.handleFatal({
    reason: "killed",
    exitCode: 9,
    threadId: "thread-large",
  });

  assert.equal(result.mode, "terminal");
  assert.equal(exits.length, 1);
  assert.match(exits[0].message, /renderer entry failed/);
});

test("renderer readiness deadline requests payload exit unless healthy", async () => {
  let deadline;
  const exits = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: rendererRecoveryBudget(),
    setTimeoutFn(callback) {
      deadline = callback;
      return { callback };
    },
    reloadRenderer: async () => {},
    requestPayloadExit: (error) => exits.push(error),
  });

  await controller.handleFatal({ reason: "root boundary" });
  deadline();

  assert.equal(exits.length, 1);
  assert.match(exits[0].message, /did not report healthy/);
});

test("healthy acknowledgement arriving before load promise settles does not arm a deadline", async () => {
  const timers = [];
  let finishLoad;
  let markReloadStarted;
  const reloadStarted = new Promise((resolve) => {
    markReloadStarted = resolve;
  });
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: rendererRecoveryBudget(),
    setTimeoutFn(callback) {
      timers.push(callback);
      return callback;
    },
    reloadRenderer: () =>
      new Promise((resolve) => {
        finishLoad = resolve;
        markReloadStarted();
      }),
  });

  const recovery = controller.handleFatal({ reason: "renderer crashed" });
  await reloadStarted;
  assert.deepEqual(controller.reportHealthy(2), { ok: true, generation: 2 });
  finishLoad();
  await recovery;

  assert.equal(timers.length, 0);
  assert.equal(controller.state().awaitingHealthy, false);
});

test("generationless fatal after an early healthy acknowledgement fails closed", async () => {
  let finishLoad;
  let markReloadStarted;
  const reloadStarted = new Promise((resolve) => {
    markReloadStarted = resolve;
  });
  const exits = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: rendererRecoveryBudget(),
    reloadRenderer: () =>
      new Promise((resolve) => {
        finishLoad = resolve;
        markReloadStarted();
      }),
    requestPayloadExit: (error) => exits.push(error),
  });

  const recovery = controller.handleFatal({
    reason: "old renderer fatal",
    reportedGeneration: 1,
  });
  await reloadStarted;
  assert.deepEqual(controller.reportHealthy(2), { ok: true, generation: 2 });
  const generationlessFatal = await controller.handleFatal({
    reason: "unattributed renderer fatal",
    reportedGeneration: null,
  });
  finishLoad();
  await recovery;

  assert.equal(generationlessFatal.mode, "terminal");
  assert.equal(exits.length, 1);
});

test("renderer recovery latch is shared by windows for one direct payload", async () => {
  const budget = rendererRecoveryBudget();
  const exits = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: budget,
    reloadRenderer: async () => {},
  });
  const reopenedWindowController = createRendererCrashRecoveryController({
    recoveryBudget: budget,
    requestPayloadExit: (error) => exits.push(error),
  });

  await controller.handleFatal({ reason: "first window crashed" });
  controller.reportHealthy(2);
  const reopenedResult = await reopenedWindowController.handleFatal({
    reason: "reopened window crashed",
  });

  assert.equal(reopenedResult.mode, "terminal");
  assert.equal(exits.length, 1);
  assert.equal(controller.state().payloadIdentity.pid, 4100);
});

test("missing or malformed launch identity fails closed", async () => {
  assert.equal(createRendererRecoveryBudget(null), null);
  assert.equal(
    createRendererRecoveryBudget({
      releaseId: "release-a",
    }),
    null,
  );
  const exits = [];
  const controller = createRendererCrashRecoveryController({
    recoveryBudget: null,
    requestPayloadExit: (error) => exits.push(error),
  });

  const result = await controller.handleFatal({ reason: "unowned fatal" });

  assert.equal(result.mode, "terminal");
  assert.equal(exits.length, 1);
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

function preparedRuntimeRestartShutdown() {
  return {
    ok: true,
    response: { runtimeRestart: { status: "prepared" } },
  };
}

test("installed update awaits async app exit after app-server shutdown", async () => {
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
    },
    async updateArtifacts() {
      events.push({ type: "build" });
      return {
        ok: true,
        activationId: "candidate-1",
        incomingRoot: "/tmp/incoming/candidate-1",
        releaseId: `sha256:${"a".repeat(64)}`,
        manifest: { target: { os: "darwin", arch: "arm64" } },
      };
    },
    async gracefulShutdownAppServer(reason, runtimeRestart) {
      events.push({
        type: "shutdown",
        reason,
        runtimeRestart,
      });
      return {
        ok: true,
        response: { runtimeRestart: { status: "prepared" } },
      };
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
  assert.equal(result.relaunch.exitCode, EXPECTED_CAPSULE_SWITCH_EXIT_CODE);
  assert.deepEqual(exits, [EXPECTED_CAPSULE_SWITCH_EXIT_CODE]);
  assert.deepEqual(
    events.map((event) => event.type),
    [
      "status",
      "build",
      "status",
      "shutdown",
      "select",
      "status",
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
  assert.equal(events[2].status.lifecycle.phase, "shuttingDownAppServer");
  assert.deepEqual(events[3], {
    type: "shutdown",
    reason: "update",
    runtimeRestart: {
      occurrenceId: "runtime-restart:request-1",
      activationId: "candidate-1",
      releaseId: `sha256:${"a".repeat(64)}`,
    },
  });
  assert.deepEqual(events[4], {
    type: "select",
    request: {
      activationId: "candidate-1",
      target: { os: "darwin", arch: "arm64" },
      reason: "update",
    },
  });
  assert.deepEqual(events[5], {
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
  assert.deepEqual(events[6], {
    type: "handoff-ready",
    expectation: {
      activationId: "candidate-1",
      releaseId: `sha256:${"a".repeat(64)}`,
    },
  });
});

test("blocked runtime restart leaves selection and Host untouched", async () => {
  let handoffMarkers = 0;
  let exits = 0;
  let selections = 0;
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
        selections += 1;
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
    async gracefulShutdownAppServer(reason, runtimeRestart) {
      assert.equal(reason, "update");
      assert.deepEqual(runtimeRestart, {
        occurrenceId: "runtime-restart:candidate-1",
        activationId: "candidate-1",
        releaseId: "release-1",
      });
      return {
        ok: false,
        reason: "app-server runtime restart preparation did not complete",
        response: { runtimeRestart: { status: "blocked" } },
      };
    },
  });

  const result = await lifecycle.requestUpdateAndRelaunch("update", null, {
    async markExpectedRestartHandoffReady() {
      handoffMarkers += 1;
    },
  });

  assert.equal(result.ok, false);
  assert.equal(result.relaunching, false);
  assert.match(result.reason, /preparation did not complete/);
  assert.equal(selections, 0);
  assert.equal(handoffMarkers, 0);
  assert.equal(exits, 0);
});

test("selected candidate does not report supervised relaunch when Host exit keeps failing", async () => {
  let exitAttempts = 0;
  const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
    appExit() {
      exitAttempts += 1;
      throw new Error("Host exit unavailable");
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
      return preparedRuntimeRestartShutdown();
    },
    logger: { error() {}, warn() {} },
  });

  const result = await lifecycle.requestUpdateAndRelaunch("update");

  assert.equal(result.ok, false);
  assert.equal(result.relaunching, false);
  assert.match(result.reason, /Host exit unavailable/);
  assert.equal(exitAttempts, 2);
});

test("selection result mismatch exits after the app-server has stopped", async () => {
  const exits = [];
  let handoffMarkers = 0;
  let shutdownCalls = 0;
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
          releaseId: "release-other",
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
      shutdownCalls += 1;
      return preparedRuntimeRestartShutdown();
    },
  });

  const result = await lifecycle.requestUpdateAndRelaunch("update", null, {
    async markExpectedRestartHandoffReady() {
      handoffMarkers += 1;
    },
  });

  assert.equal(result.ok, false);
  assert.match(result.reason, /does not match/);
  assert.equal(handoffMarkers, 0);
  assert.equal(shutdownCalls, 1);
  assert.deepEqual(exits, [EXPECTED_CAPSULE_SWITCH_EXIT_CODE]);
});

test("handoff marker failure exits after immediate selection ownership", async () => {
  const exits = [];
  let shutdownCalls = 0;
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
    },
    async updateArtifacts() {
      return {
        ok: true,
        activationId: "candidate-1",
        releaseId: "release-1",
      };
    },
    async gracefulShutdownAppServer() {
      shutdownCalls += 1;
      return preparedRuntimeRestartShutdown();
    },
  });

  const result = await lifecycle.requestUpdateAndRelaunch("update", null, {
    async markExpectedRestartHandoffReady() {
      throw new Error("marker failed");
    },
  });

  assert.equal(result.ok, true);
  assert.equal(result.relaunching, true);
  assert.match(result.reason, /marker failed/);
  assert.equal(shutdownCalls, 1);
  assert.deepEqual(exits, [EXPECTED_CAPSULE_SWITCH_EXIT_CODE]);
});

test("selection failure removes the candidate and exits after app-server stop", async () => {
  const cleaned = [];
  const exits = [];
  let handoffMarkers = 0;
  let shutdownCalls = 0;
  const lifecycle = createInstalledArtifactUpdateLifecycleAdapter({
    appExit(code) {
      exits.push(code);
    },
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
    async gracefulShutdownAppServer() {
      shutdownCalls += 1;
      return preparedRuntimeRestartShutdown();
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
  assert.equal(shutdownCalls, 1);
  assert.deepEqual(exits, [EXPECTED_CAPSULE_SWITCH_EXIT_CODE]);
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
      appExit() {},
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
      async gracefulShutdownAppServer() {
        return preparedRuntimeRestartShutdown();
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
              selected: {
                kind: "external",
                capsule: {
                  releaseId: `sha256:${"a".repeat(64)}`,
                  root: selectedRoot,
                },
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
      async gracefulShutdownAppServer() {
        return preparedRuntimeRestartShutdown();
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
      { type: "exit", code: EXPECTED_CAPSULE_SWITCH_EXIT_CODE },
    ]);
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
    installedArtifactUpdate: {
      async requestUpdateAndRelaunch() {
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

test("client relaunch request acknowledges only the durable Host handoff", async () => {
  const responses = [];
  const handler = createClientRelaunchRequestHandler({
    getController: () => ({
      async handle() {
        return {
          handoff: Promise.resolve({
            ok: true,
            restarting: true,
          }),
        };
      },
    }),
    respond: async (id, result) => responses.push({ id, result }),
    reject: async () => assert.fail("durable handoff should not reject"),
  });

  await handler({ id: 17, method: "client/relaunch/requested", params: {} });

  assert.deepEqual(responses, [
    {
      id: 17,
      result: {
        accepted: true,
        restarting: true,
        unsupported: false,
        message:
          "Runtime Capsule restart handoff is accepted by the Host executor.",
      },
    },
  ]);
});

test("client relaunch owns delivery after real client shutdown clears its child", async () => {
  const child = new EventEmitter();
  child.pid = 11;
  child.exitCode = null;
  let stops = 0;
  child.kill = () => {
    stops++;
    child.exitCode = 0;
    queueMicrotask(() => child.emit("exit", 0, null));
    return true;
  };
  const client = new AppServerClient({ autoStart: false });
  client.child = child;
  client.readyResolve();
  client.request = async () => ({
    shutdown: true, runtimeRestart: { status: "prepared" },
  });
  let executions = 0;
  let rejects = 0;
  const diagnostics = [];
  const controller = createRuntimeRestartRequestController({
    execute: async (_request, hooks) => {
      executions++;
      assert.equal((await client.gracefulShutdown("capsule switch", {
        runtimeRestart: {},
      })).ok, true);
      assert.equal(client.child, null);
      await hooks.markExpectedRestartHandoffReady();
      return { ok: true, relaunching: true };
    },
  });
  await createClientRelaunchRequestHandler({
    getController: () => controller,
    respond: (id, result) => client.respondToServerRequest(id, result),
    reject: (...args) => { rejects++; return client.rejectServerRequest(...args); },
    logger: { error: (_message, details) => diagnostics.push(details) },
  })({ id: 22 });
  assert.equal(executions, 1);
  assert.equal(stops, 1);
  assert.equal(rejects, 0);
  assert.equal(diagnostics.length, 1);
  assert.equal(diagnostics[0].requestId, 22);
  assert.deepEqual(diagnostics[0].handoff, { ok: true, restarting: true });
  assert.equal(diagnostics[0].phase, "respond");
  assert.match(diagnostics[0].deliveryError.message, /process is not running/);
  await assert.rejects(() => client.respondToServerRequest(23, {}), /process is not running/);
  await assert.rejects(() => client.rejectServerRequest(23, "failed"), /process is not running/);
});

test("client relaunch reply failures preserve outcomes without a second reply", async () => {
  for (const outcome of [
    { ok: true, restarting: true },
    { ok: false, unsupported: true, reason: "unsupported" },
    { ok: false, restarting: false, reason: "execute failed" },
  ]) {
    const deliveryError = new Error("app-server process is not running");
    const diagnostics = [];
    let responses = 0;
    const handler = createClientRelaunchRequestHandler({
      getController: () => ({ handle: async () => ({ handoff: outcome }) }),
      respond: async (_id, response) => {
        responses++;
        assert.equal(response.accepted, outcome.ok);
        throw deliveryError;
      },
      reject: () => assert.fail("response failure must not trigger reject"),
      logger: { error: (_message, details) => diagnostics.push(details) },
    });
    await handler({ id: 19 });
    assert.equal(responses, 1);
    assert.deepEqual(diagnostics, [{
      requestId: 19, phase: "respond", handoff: outcome, deliveryError,
    }]);
  }
});

test("client relaunch owns reject and diagnostic failures with the primary error", async () => {
  for (const asyncLogger of [false, true]) {
    const primaryError = new Error("controller failed");
    const deliveryError = new Error("transport failed");
    const diagnosticError = new Error("logger failed");
    const fallback = [];
    const originalError = console.error;
    console.error = (_message, details) => fallback.push(details);
    try {
      const handler = createClientRelaunchRequestHandler({
        getController: () => ({
          handle: async () => ({ handoff: Promise.reject(primaryError) }),
        }),
        respond: () => assert.fail("rejected handoff must not respond"),
        reject: async (_id, message, code) => {
          assert.equal(message, primaryError.message);
          assert.equal(code, -32603);
          throw deliveryError;
        },
        logger: { error: () => {
          if (asyncLogger) return Promise.reject(diagnosticError);
          throw diagnosticError;
        } },
      });
      await handler({ id: 20 });
      assert.deepEqual(fallback, [{
        requestId: 20, phase: "reject", primaryError, deliveryError, diagnosticError,
      }]);
    } finally {
      console.error = originalError;
    }
  }
});

test("client relaunch real execute failure remains a negative response", async () => {
  const controller = createRuntimeRestartRequestController({
    execute: async () => { throw new Error("prepare failed"); },
  });
  const responses = [];
  await createClientRelaunchRequestHandler({
    getController: () => controller,
    respond: (_id, response) => responses.push(response),
    reject: () => assert.fail("execute failure is a resolved handoff"),
  })({ id: 21 });
  assert.equal(responses[0].accepted, false);
  assert.equal(responses[0].message, "prepare failed");
});

test("client relaunch waits for handoff and preserves RPC rejection mapping", async () => {
  let settle;
  const handoff = new Promise((resolve) => { settle = resolve; });
  const responses = [];
  const pending = createClientRelaunchRequestHandler({
    getController: () => ({ handle: () => ({ handoff }) }),
    respond: (_id, response) => responses.push(response),
    reject: () => assert.fail("pending handoff must not reject"),
  })({ id: 24 });
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(responses.length, 0);
  settle({ ok: true, restarting: true });
  await pending;
  assert.equal(responses.length, 1);
  const rejected = [];
  await createClientRelaunchRequestHandler({
    getController: () => { throw new Error("admission failed"); },
    respond: () => assert.fail("admission failure must not respond"),
    reject: (...args) => rejected.push(args),
  })({ id: 25 });
  assert.deepEqual(rejected, [[25, "admission failed", -32603]]);
});

test("client relaunch owns failure of both diagnostic sinks", async () => {
  const originalError = console.error;
  try {
    for (const asynchronous of [false, true]) {
      let fallbackCalls = 0;
      console.error = () => {
        fallbackCalls++;
        if (asynchronous) return Promise.reject(new Error("fallback failed"));
        throw new Error("fallback failed");
      };
      await createClientRelaunchRequestHandler({
        getController: () => ({ handle: () => ({ ok: true }) }),
        respond: () => { throw new Error("delivery failed"); },
        reject: () => assert.fail("must not reject response failure"),
        logger: { error: async () => { throw new Error("diagnostic failed"); } },
      })({ id: 26 });
      assert.equal(fallbackCalls, 1);
    }
  } finally {
    console.error = originalError;
  }
});

test("client relaunch request returns typed unsupported without acceptance", async () => {
  const responses = [];
  const handler = createClientRelaunchRequestHandler({
    getController: () => ({
      async handle() {
        return {
          handoff: Promise.resolve({
            ok: false,
            unsupported: true,
            restarting: false,
            reason: "source workspace unavailable",
          }),
        };
      },
    }),
    respond: async (id, result) => responses.push({ id, result }),
    reject: async () => assert.fail("typed unsupported should not reject"),
  });

  await handler({ id: 18, method: "client/relaunch/requested", params: {} });

  assert.deepEqual(responses, [
    {
      id: 18,
      result: {
        accepted: false,
        restarting: false,
        unsupported: true,
        message: "source workspace unavailable",
      },
    },
  ]);
});

test("runtime restart controller acknowledges only the in-memory Host handoff", async () => {
  let markReady;
  const controller = createRuntimeRestartRequestController({
    execute: async (_request, handoff) => {
      markReady = handoff.markExpectedRestartHandoffReady;
      await new Promise(() => {});
    },
  });

  const admission = await controller.handle({
    params: { requestId: "restart-1" },
  });
  let settled = false;
  void admission.handoff.then(() => {
    settled = true;
  });
  await Promise.resolve();
  assert.equal(settled, false);

  await markReady();
  assert.deepEqual(await admission.handoff, {
    ok: true,
    restarting: true,
  });
});

test("runtime restart controller preserves blocked and unsupported results", async () => {
  const blocked = createRuntimeRestartRequestController({
    execute: async () => ({
      ok: false,
      relaunching: false,
      reason: "selection blocked",
    }),
  });
  assert.deepEqual(await (await blocked.handle({})).handoff, {
    ok: false,
    restarting: false,
    unsupported: false,
    reason: "selection blocked",
  });

  const unsupported = createRuntimeRestartRequestController({
    execute: async () => ({
      ok: false,
      unsupported: true,
      relaunching: false,
      reason: "source unavailable",
    }),
  });
  assert.deepEqual(await (await unsupported.handle({})).handoff, {
    ok: false,
    restarting: false,
    unsupported: true,
    reason: "source unavailable",
  });
});

test("runtime restart controller returns execution rejection before handoff", async () => {
  const controller = createRuntimeRestartRequestController({
    execute: async () => {
      throw new Error("candidate preparation failed");
    },
  });

  assert.deepEqual(await (await controller.handle({})).handoff, {
    ok: false,
    restarting: false,
    reason: "candidate preparation failed",
  });
});

test("runtime restart handoff stays accepted after the marker even if exit later fails", async () => {
  const controller = createRuntimeRestartRequestController({
    execute: async (_request, handoff) => {
      await handoff.markExpectedRestartHandoffReady();
      throw new Error("exit failed after selection");
    },
  });

  assert.deepEqual(await (await controller.handle({})).handoff, {
    ok: true,
    restarting: true,
  });
});

test("client relaunch without mode uses the current relaunch path", async () => {
  const reasons = [];
  const handler = createClientRelaunchNotificationHandler({
    installedArtifactUpdate: {
      async requestUpdateAndRelaunch(reason, requestId) {
        reasons.push(reason);
        return { ok: true, relaunching: true, reason, requestId };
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

test("client relaunch reports unsupported without falling back to app relaunch", async () => {
  let markerCalls = 0;
  let fullRelaunches = 0;
  const handler = createClientRelaunchNotificationHandler({
    installedArtifactUpdate: {
      async requestUpdateAndRelaunch() {
        return { ok: false, unsupported: true };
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

  assert.equal(result.ok, false);
  assert.equal(result.unsupported, true);
  assert.equal(fullRelaunches, 0);
  assert.equal(markerCalls, 0);
});
