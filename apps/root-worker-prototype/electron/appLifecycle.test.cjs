const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { EventEmitter } = require("node:events");
const { AppServerClient } = require("./appServerClient.cjs");

const {
  createAppRelaunchAdapter,
  createRendererCrashRecoveryController,
  createRendererRecoveryBudget,
  rendererCrashRecoveryHtml,
} = require("./appLifecycle.cjs");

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
