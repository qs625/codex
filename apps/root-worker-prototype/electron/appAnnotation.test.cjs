const assert = require("node:assert/strict");
const test = require("node:test");

const {
  createAppAnnotationController: createAppAnnotationControllerImpl,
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
    toPNG: () => Buffer.from("fake-png"),
  };
}

function createAppAnnotationController(options) {
  const deliveries = new Map();
  const completed = [];
  const deliveryStore = {
    async prepare(input) {
      const existing = deliveries.get(input.requestId);
      if (existing) {
        return { record: structuredClone(existing), cleanupErrors: [] };
      }
      const record = {
        ...structuredClone(input),
        version: 1,
        screenshot: { sha256: "a".repeat(64), mimeType: "image/png", size: 8 },
        state: "prepared",
        createdAt: "2026-10-29T08:00:00.000Z",
        updatedAt: "2026-10-29T08:00:00.000Z",
        lastError: null,
      };
      deliveries.set(input.requestId, record);
      return { record: structuredClone(record), cleanupErrors: [] };
    },
    async update(requestId, state, fields = {}) {
      const record = deliveries.get(requestId);
      if (!record) {
        const error = new Error("missing delivery");
        error.code = "DELIVERY_NOT_FOUND";
        throw error;
      }
      Object.assign(record, fields, { state });
      return { record: structuredClone(record), cleanupErrors: [] };
    },
    async acknowledge(requestId, acknowledgement) {
      deliveries.delete(requestId);
      completed.push(structuredClone(acknowledgement));
      return { acknowledgement, cleanupErrors: [] };
    },
    async destroy(requestId) {
      return { destroyed: deliveries.delete(requestId), cleanupErrors: [] };
    },
    async snapshot() {
      return {
        deliveries: [...deliveries.values()].map((value) => structuredClone(value)),
        completed: completed.map((value) => structuredClone(value)),
        cleanupErrors: [],
      };
    },
  };
  return createAppAnnotationControllerImpl({
    deliveryStore,
    findAcknowledgement: async () => null,
    resolveSelfThread: async () => ({ id: "self-thread" }),
    ...options,
  });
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
        turn: { id: "turn-ack-1", status: "completed" },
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
  assert.equal(harness.sends[0].thread.id, "self-thread");
  assert.match(harness.sends[0].appAnnotation.prompt, /Window identity: 7/);
  assert.match(harness.sends[0].appAnnotation.prompt, /Session generation: 1/);
  assert.match(harness.sends[0].appAnnotation.prompt, /Display scale factor: 2/);
  assert.match(harness.sends[0].appAnnotation.prompt, /Keep this action visible/);
  assert.doesNotMatch(
    harness.sends[0].appAnnotation.prompt,
    /screenshot attached/i,
  );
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
  const retry = controller.submit(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  await flushAsyncWork();
  assert.equal(sendCount, 1);
  resolveSend({
    thread: { id: "self-thread" },
    turn: { id: "turn-late", status: "completed" },
  });
  const [firstResult, retryResult] = await Promise.all([first, retry]);
  assert.deepEqual(retryResult, firstResult);
  const reconciled = await controller.submit(window, {
    requestId: "request-1",
    generation: 1,
    selections: [selection],
  });
  assert.deepEqual(reconciled, firstResult);
  assert.equal(sendCount, 1);
});

test("send failure becomes durable unresolved and never retries ambiguously", async () => {
  let sendCount = 0;
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    now: () => new Date("2026-10-29T08:00:00.000Z"),
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => project,
    sendToSelf: async () => {
      sendCount += 1;
      throw new Error("ambiguous turn/start transport failure");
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
  assert.equal(failed.error.code, "DELIVERY_UNCERTAIN");
  assert.equal(failed.error.retryable, false);
  const reconciled = await controller.reconcile();
  assert.equal(reconciled.deliveries[0].requestId, "request-retry");
  assert.equal(reconciled.deliveries[0].state, "delivery_uncertain");
  assert.equal(sendCount, 1);
});

test("post-dispatch stop waiting retains payload and late ack settles the request", async () => {
  let resolveSend;
  const sendPromise = new Promise((resolve) => {
    resolveSend = resolve;
  });
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    now: () => new Date("2026-10-29T08:00:00.000Z"),
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => project,
    sendToSelf: async () => sendPromise,
  });
  const window = fakeWindow();
  await controller.start(window, {
    requestId: "request-stop",
    generation: 1,
  });
  const submission = controller.submit(window, {
    requestId: "request-stop",
    generation: 1,
    selections: [selection],
  });
  await flushAsyncWork();
  const stopped = await controller.stopWaiting(window, {
    requestId: "request-stop",
    generation: 1,
  });
  assert.equal(stopped.ok, true);
  assert.equal(stopped.delivery.state, "delivery_uncertain");
  assert.equal(stopped.delivery.payload.selections.length, 1);
  resolveSend({
    thread: { id: "self-thread" },
    turn: { id: "turn-late", status: "completed" },
  });
  const result = await submission;
  assert.equal(result.ok, true);
  const reconciled = await controller.reconcile();
  assert.equal(reconciled.deliveries.length, 0);
  assert.equal(reconciled.acknowledgements[0].ackId, "turn-late");
});

test("stop waiting before prepare prevents dispatch and confirms unsubmitted", async () => {
  let resolveThread;
  let sendCount = 0;
  let currentGeometry = geometry;
  const threadPromise = new Promise((resolve) => {
    resolveThread = resolve;
  });
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    now: () => new Date("2026-10-29T08:00:00.000Z"),
    readWindowGeometry: () => currentGeometry,
    resolveSelfProject: async () => project,
    resolveSelfThread: async () => threadPromise,
    sendToSelf: async () => {
      sendCount += 1;
      throw new Error("must not dispatch");
    },
  });
  const window = fakeWindow();
  await controller.start(window, {
    requestId: "request-stop-early",
    generation: 1,
  });
  const submission = controller.submit(window, {
    requestId: "request-stop-early",
    generation: 1,
    selections: [selection],
  });
  const stopped = controller.stopWaiting(window, {
    requestId: "request-stop-early",
    generation: 1,
  });
  currentGeometry = null;
  controller.teardownWindow(window.id);
  resolveThread({ id: "self-thread" });
  const [submissionResult, stoppedResult] = await Promise.all([
    submission,
    stopped,
  ]);
  assert.equal(submissionResult.ok, false);
  assert.equal(submissionResult.error.code, "SESSION_CANCELLED");
  assert.equal(stoppedResult.ok, true);
  assert.equal(stoppedResult.delivery.state, "confirmed_unsubmitted");
  assert.equal(sendCount, 0);
});

test("completed acknowledgement wins a later stop-waiting race", async () => {
  const { controller } = createHarness();
  const window = fakeWindow();
  await controller.start(window, {
    requestId: "request-settled",
    generation: 1,
  });
  const submitted = await controller.submit(window, {
    requestId: "request-settled",
    generation: 1,
    selections: [selection],
  });
  const stopped = await controller.stopWaiting(window, {
    requestId: "request-settled",
    generation: 1,
  });
  assert.equal(submitted.ok, true);
  assert.equal(stopped.ok, true);
  assert.deepEqual(stopped.acknowledgement, submitted.acknowledgement);
});

test("typed history positive match settles while history absence remains unresolved", async () => {
  let matched = false;
  const controller = createAppAnnotationController({
    captureWindow: async () => fakeCapture(),
    now: () => new Date("2026-10-29T08:00:00.000Z"),
    readWindowGeometry: () => geometry,
    resolveSelfProject: async () => project,
    findAcknowledgement: async (record) =>
      matched
        ? {
            type: "SEND_ACKNOWLEDGED",
            requestId: record.requestId,
            destinationPath: "/self",
            threadId: "self-thread",
            ackId: "turn-from-history",
            selectionCount: 1,
            acknowledgedAt: "2026-10-29T08:01:00.000Z",
          }
        : null,
    sendToSelf: async () => {
      throw new Error("connection lost");
    },
  });
  const window = fakeWindow();
  await controller.start(window, { requestId: "request-history", generation: 1 });
  await controller.submit(window, {
    requestId: "request-history",
    generation: 1,
    selections: [selection],
  });
  const absent = await controller.reconcile();
  assert.equal(absent.deliveries[0].state, "delivery_uncertain");
  matched = true;
  const accepted = await controller.reconcile();
  assert.equal(accepted.deliveries.length, 0);
  assert.equal(accepted.acknowledgements[0].ackId, "turn-from-history");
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
        turn: { id: "turn-1", status: "completed" },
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
      turn: { id: `turn-${sendCount}`, status: "completed" },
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
      await controller.submit(firstWindow, {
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
