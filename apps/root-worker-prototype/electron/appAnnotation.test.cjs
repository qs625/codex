const assert = require("node:assert/strict");
const test = require("node:test");

const {
  createAppAnnotationController,
  formatAppAnnotationPrompt,
  normalizeSubmission,
  windowGeometryMatches,
} = require("./appAnnotation.cjs");

const project = {
  id: "/self",
  path: "/self",
  workspace: "/workspace/morpheus",
};
const geometry = {
  contentBounds: { x: 20, y: 40, width: 1200, height: 800 },
  zoomFactor: 1,
  displayScaleFactor: 2,
};
const selection = {
  id: "selection-1",
  comment: "Keep this action visible.",
  rect: { x: 0.1, y: 0.2, width: 0.3, height: 0.25 },
};

function fakeWindow(id = 7) {
  return {
    id,
    isDestroyed: () => false,
  };
}

function fakeCapture() {
  return {
    getSize: () => ({ width: 2400, height: 1600 }),
    isEmpty: () => false,
  };
}

function flushAsyncWork() {
  return new Promise((resolve) => setImmediate(resolve));
}

function createHarness(overrides = {}) {
  let currentGeometry = structuredClone(geometry);
  let sendCount = 0;
  const sends = [];
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    now: () => new Date("2026-10-29T08:00:00.000Z"),
    nowMs: () => 1000,
    readWindowGeometry: () => currentGeometry,
    resolveSelfProject: async () => project,
    sendToSelf: async (payload) => {
      sendCount += 1;
      sends.push(payload);
      return {
        thread: { id: "self-thread" },
        turn: { id: "turn-ack-1" },
      };
    },
    ...overrides,
  });
  return {
    controller,
    getSendCount: () => sendCount,
    sends,
    setGeometry: (value) => {
      currentGeometry = value;
    },
  };
}

test("App annotation binds one exact window and acknowledges only /self", async () => {
  const harness = createHarness();
  const window = fakeWindow();
  assert.deepEqual(await harness.controller.probe(window), {
    ok: true,
    destinationPath: "/self",
    workspace: "/workspace/morpheus",
    windowId: 7,
  });
  assert.deepEqual(
    await harness.controller.start(window, {
      requestId: "request-1",
      generation: 1,
    }),
    {
      ok: true,
      requestId: "request-1",
      generation: 1,
      destinationPath: "/self",
      captureSize: { width: 2400, height: 1600 },
    },
  );
  const result = await harness.controller.submit(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  assert.deepEqual(result, {
    ok: true,
    acknowledgement: {
      type: "SEND_ACKNOWLEDGED",
      requestId: "request-1",
      destinationPath: "/self",
      threadId: "self-thread",
      ackId: "turn-ack-1",
      selectionCount: 1,
      acknowledgedAt: "2026-10-29T08:00:00.000Z",
    },
  });
  assert.equal(harness.getSendCount(), 1);
  assert.equal(harness.sends[0].project.path, "/self");
  assert.match(harness.sends[0].text, /Window identity: 7/);
  assert.match(harness.sends[0].text, /Session generation: 1/);
  assert.match(harness.sends[0].text, /Display scale factor: 2/);
  assert.match(harness.sends[0].text, /Keep this action visible/);
  assert.doesNotMatch(harness.sends[0].text, /screenshot attached/i);
});

test("missing or invalid /self blocks before capture and send", async () => {
  let captureCount = 0;
  let sendCount = 0;
  const controller = createAppAnnotationController({
    captureWindow: async () => {
      captureCount += 1;
      return fakeCapture();
    },
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => ({
      id: "/other",
      path: "/other",
      workspace: "/workspace/other",
    }),
    sendToSelf: async () => {
      sendCount += 1;
    },
  });
  const result = await controller.start(fakeWindow(), {
    requestId: "request-1",
    generation: 1,
  });
  assert.equal(result.ok, false);
  assert.equal(result.error.code, "SELF_THREAD_UNAVAILABLE");
  assert.equal(captureCount, 0);
  assert.equal(sendCount, 0);
});

test("geometry changes invalidate selections before any send", async () => {
  const harness = createHarness();
  const window = fakeWindow();
  await harness.controller.start(window, {
    requestId: "request-1",
    generation: 1,
  });
  harness.setGeometry({
    ...geometry,
    contentBounds: { ...geometry.contentBounds, width: 1100 },
  });
  const result = await harness.controller.submit(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  assert.equal(result.ok, false);
  assert.equal(result.error.code, "CAPTURE_STALE");
  assert.equal(harness.getSendCount(), 0);
});

test("same window request id shares in-flight send and reconciles late ack", async () => {
  let resolveSend;
  let sendCount = 0;
  const sendPromise = new Promise((resolve) => {
    resolveSend = resolve;
  });
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    now: () => new Date("2026-10-29T08:00:00.000Z"),
    nowMs: () => 1000,
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => project,
    sendToSelf: async () => {
      sendCount += 1;
      return sendPromise;
    },
  });
  const window = fakeWindow();
  await controller.start(window, {
    requestId: "request-1",
    generation: 1,
  });
  const first = controller.submit(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  const retry = controller.retry(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  await flushAsyncWork();
  assert.equal(sendCount, 1);
  resolveSend({
    thread: { id: "self-thread" },
    turn: { id: "turn-late" },
  });
  const [firstResult, retryResult] = await Promise.all([first, retry]);
  assert.deepEqual(retryResult, firstResult);
  const reconciled = await controller.retry(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  assert.deepEqual(reconciled, firstResult);
  assert.equal(sendCount, 1);
});

test("send failure keeps the session retryable with the same request id", async () => {
  let sendCount = 0;
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    now: () => new Date("2026-10-29T08:00:00.000Z"),
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => project,
    sendToSelf: async () => {
      sendCount += 1;
      if (sendCount === 1) {
        throw new Error("temporary turn/start failure");
      }
      return {
        thread: { id: "self-thread" },
        turn: { id: "turn-retry" },
      };
    },
  });
  const window = fakeWindow();
  await controller.start(window, {
    requestId: "request-retry",
    generation: 1,
  });
  const failed = await controller.submit(window, {
    requestId: "request-retry",
    generation: 1,
    selections: [selection],
  });
  assert.equal(failed.ok, false);
  assert.equal(failed.error.code, "SEND_TO_SELF_FAILED");
  assert.equal(failed.error.retryable, true);
  const retried = await controller.retry(window, {
    requestId: "request-retry",
    generation: 1,
    selections: [selection],
  });
  assert.equal(retried.ok, true);
  assert.equal(retried.acknowledgement.requestId, "request-retry");
  assert.equal(retried.acknowledgement.ackId, "turn-retry");
  assert.equal(sendCount, 2);
});

test("delivery revalidates geometry and session after deferred /self resolution", async () => {
  let resolveProject;
  let sendCount = 0;
  let currentGeometry = structuredClone(geometry);
  const projectPromise = new Promise((resolve) => {
    resolveProject = resolve;
  });
  let resolutionCount = 0;
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    readWindowGeometry: () => currentGeometry,
    resolveSelfProject: async () => {
      resolutionCount += 1;
      return resolutionCount === 1 ? project : projectPromise;
    },
    sendToSelf: async () => {
      sendCount += 1;
      return {
        thread: { id: "self-thread" },
        turn: { id: "turn-1" },
      };
    },
  });
  const window = fakeWindow();
  await controller.start(window, {
    requestId: "request-1",
    generation: 1,
  });
  const submission = controller.submit(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  currentGeometry = {
    ...geometry,
    displayScaleFactor: 1,
  };
  resolveProject(project);
  const result = await submission;
  assert.equal(result.ok, false);
  assert.equal(result.error.code, "CAPTURE_STALE");
  assert.equal(sendCount, 0);
});

test("delivery revalidates cancellation after deferred /self resolution", async () => {
  let resolveProject;
  let sendCount = 0;
  const projectPromise = new Promise((resolve) => {
    resolveProject = resolve;
  });
  let resolutionCount = 0;
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => {
      resolutionCount += 1;
      return resolutionCount === 1 ? project : projectPromise;
    },
    sendToSelf: async () => {
      sendCount += 1;
    },
  });
  const window = fakeWindow();
  await controller.start(window, {
    requestId: "request-1",
    generation: 1,
  });
  const submission = controller.submit(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  assert.deepEqual(
    controller.cancel(window, {
      requestId: "request-1",
      generation: 1,
    }),
    { ok: true, cancelled: true },
  );
  resolveProject(project);
  const result = await submission;
  assert.equal(result.ok, false);
  assert.equal(result.error.code, "SESSION_CANCELLED");
  assert.equal(sendCount, 0);
});

test("window teardown during deferred /self resolution prevents delivery", async () => {
  let resolveProject;
  let sendCount = 0;
  const projectPromise = new Promise((resolve) => {
    resolveProject = resolve;
  });
  let resolutionCount = 0;
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => {
      resolutionCount += 1;
      return resolutionCount === 1 ? project : projectPromise;
    },
    sendToSelf: async () => {
      sendCount += 1;
    },
  });
  const window = fakeWindow(13);
  await controller.start(window, {
    requestId: "request-1",
    generation: 1,
  });
  const submission = controller.submit(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  controller.teardownWindow(13);
  resolveProject(project);
  const result = await submission;
  assert.equal(result.ok, false);
  assert.equal(result.error.code, "SESSION_CANCELLED");
  assert.equal(sendCount, 0);
});

test("request id dedupe is window scoped and teardown releases completed state", async () => {
  let sendCount = 0;
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    nowMs: () => 1000,
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => project,
    sendToSelf: async () => ({
      thread: { id: `self-thread-${++sendCount}` },
      turn: { id: `turn-${sendCount}` },
    }),
  });
  const firstWindow = fakeWindow(1);
  const secondWindow = fakeWindow(2);
  for (const window of [firstWindow, secondWindow]) {
    await controller.start(window, {
      requestId: "same-request",
      generation: 1,
    });
    await controller.submit(window, {
      requestId: "same-request",
      generation: 1,
      selections: [selection],
    });
  }
  assert.equal(sendCount, 2);
  controller.teardownWindow(1);
  assert.equal(
    (
      await controller.retry(firstWindow, {
        requestId: "same-request",
        generation: 1,
        selections: [selection],
      })
    ).error.code,
    "SESSION_UNAVAILABLE",
  );
});

test("cancel is idempotent and stale generations cannot replace newer sessions", async () => {
  const { controller } = createHarness();
  const window = fakeWindow();
  await controller.start(window, { requestId: "new", generation: 2 });
  const stale = await controller.start(window, {
    requestId: "old",
    generation: 1,
  });
  assert.equal(stale.ok, false);
  assert.equal(stale.error.code, "STALE_GENERATION");
  assert.deepEqual(
    controller.cancel(window, { requestId: "old", generation: 1 }),
    { ok: true, cancelled: false },
  );
  assert.deepEqual(
    controller.cancel(window, { requestId: "new", generation: 2 }),
    { ok: true, cancelled: true },
  );
  assert.deepEqual(
    controller.cancel(window, { requestId: "new", generation: 2 }),
    { ok: true, cancelled: false },
  );
});

test("cancel during start prevents a late capture from reviving the session", async () => {
  let resolveCapture;
  const capturePromise = new Promise((resolve) => {
    resolveCapture = resolve;
  });
  const controller = createAppAnnotationController({
    captureWindow: async () => capturePromise,
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => project,
    sendToSelf: async () => {
      throw new Error("cancelled start must not send");
    },
  });
  const window = fakeWindow();
  const start = controller.start(window, {
    requestId: "request-1",
    generation: 1,
  });
  await Promise.resolve();
  assert.deepEqual(
    controller.cancel(window, { requestId: "request-1", generation: 1 }),
    { ok: true, cancelled: true },
  );
  resolveCapture(fakeCapture());
  const result = await start;
  assert.equal(result.ok, false);
  assert.equal(result.error.code, "SESSION_CANCELLED");
  const submit = await controller.submit(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  assert.equal(submit.ok, false);
  assert.equal(submit.error.code, "SESSION_UNAVAILABLE");
});

test("duplicate start shares capture while newer generation supersedes pending work", async () => {
  const captureResolvers = [];
  let captureCount = 0;
  const controller = createAppAnnotationController({
    captureWindow: async () => {
      captureCount += 1;
      return new Promise((resolve) => captureResolvers.push(resolve));
    },
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => project,
    sendToSelf: async () => {
      throw new Error("pending start test must not send");
    },
  });
  const window = fakeWindow();
  const first = controller.start(window, {
    requestId: "request-1",
    generation: 1,
  });
  await flushAsyncWork();
  const duplicate = controller.start(window, {
    requestId: "request-1",
    generation: 1,
  });
  assert.equal(duplicate, first);
  assert.equal(captureCount, 1);
  const newer = controller.start(window, {
    requestId: "request-2",
    generation: 2,
  });
  await flushAsyncWork();
  assert.equal(captureCount, 2);
  captureResolvers[0](fakeCapture());
  assert.equal((await first).error.code, "SESSION_CANCELLED");
  captureResolvers[1](fakeCapture());
  assert.equal((await newer).ok, true);
});

test("window teardown during start prevents late session creation", async () => {
  let resolveCapture;
  const controller = createAppAnnotationController({
    captureWindow: async () =>
      new Promise((resolve) => {
        resolveCapture = resolve;
      }),
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => project,
    sendToSelf: async () => {
      throw new Error("torn down window must not send");
    },
  });
  const window = fakeWindow(11);
  const start = controller.start(window, {
    requestId: "request-1",
    generation: 1,
  });
  await flushAsyncWork();
  controller.teardownWindow(11);
  resolveCapture(fakeCapture());
  assert.equal((await start).error.code, "SESSION_CANCELLED");
  assert.equal(
    (
      await controller.submit(window, {
        requestId: "request-1",
        generation: 1,
        selections: [selection],
      })
    ).error.code,
    "SESSION_UNAVAILABLE",
  );
});

test("main-process normalization bounds coordinates, comments, and total payload", () => {
  assert.equal(
    normalizeSubmission({
      requestId: "request-1",
      generation: 1,
      selections: Array.from({ length: 21 }, (_, index) => ({
        ...selection,
        id: `selection-${index}`,
      })),
    }).error.code,
    "TOO_MANY_SELECTIONS",
  );
  assert.equal(
    normalizeSubmission({
      requestId: "request-1",
      generation: 1,
      selections: [{ ...selection, rect: { ...selection.rect, x: -1 } }],
    }).error.code,
    "INVALID_SELECTION",
  );
  assert.equal(
    normalizeSubmission({
      requestId: "request-1",
      generation: 1,
      selections: Array.from({ length: 20 }, (_, index) => ({
        ...selection,
        id: `selection-${index}`,
        comment: "x".repeat(700),
      })),
    }).error.code,
    "PAYLOAD_TOO_LARGE",
  );
});

test("prompt records geometry without claiming an image input", () => {
  const prompt = formatAppAnnotationPrompt({
    captureSize: { width: 2400, height: 1600 },
    generation: 3,
    geometry,
    requestId: "request-3",
    selections: [selection],
    windowId: 9,
  });
  assert.match(prompt, /Capture pixels: 2400x1600/);
  assert.match(prompt, /Content bounds: x=20, y=40, width=1200, height=800/);
  assert.doesNotMatch(prompt, /attached|image input/i);
  assert.equal(windowGeometryMatches(geometry, structuredClone(geometry)), true);
});
