"use strict";

const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const test = require("node:test");
const {
  createPayloadActivation,
  readGenerationEnvironment,
} = require("./payloadActivation.cjs");

const generationEnvironment = {
  RUNTIME_CAPSULE_RELEASE_ID: "sha256:release",
  RUNTIME_CAPSULE_LAUNCH_INSTANCE_ID: "launch-1",
  RUNTIME_CAPSULE_SPAWN_ATTEMPT_ID: "spawn-1",
  RUNTIME_CAPSULE_ACTIVATION_SOCKET_PATH: "/tmp/activation.sock",
  RUNTIME_CAPSULE_ACTIVATION_TOKEN: "secret-token",
};

class FakeSocket extends EventEmitter {
  constructor() {
    super();
    this.writes = [];
    this.destroyed = false;
  }

  setEncoding(encoding) {
    this.encoding = encoding;
  }

  write(value) {
    this.writes.push(value);
    return true;
  }

  destroy() {
    this.destroyed = true;
  }
}

function createHarness({ packaged = true, lock = true, env } = {}) {
  const socket = new FakeSocket();
  const appEvents = new Map();
  const lockCalls = [];
  const exitCalls = [];
  const app = {
    isPackaged: packaged,
    exit(code) {
      exitCalls.push(code);
    },
    on(event, handler) {
      appEvents.set(event, handler);
    },
    requestSingleInstanceLock(data) {
      lockCalls.push(data);
      return lock;
    },
  };
  const controller = createPayloadActivation({
    app,
    env: env ?? generationEnvironment,
    netModule: {
      createConnection(socketPath) {
        assert.equal(socketPath, "/tmp/activation.sock");
        return socket;
      },
    },
    pid: 42,
    logger: {
      error() {},
      warn() {},
    },
    authenticationTimeoutMs: 1_000,
  });
  return { appEvents, controller, exitCalls, lockCalls, socket };
}

test("packaged payload fails closed before acquiring a lock when Launcher proof is incomplete", () => {
  const { controller, lockCalls } = createHarness({ env: {} });
  assert.deepEqual(controller.claimLaunch(), {
    ok: false,
    enabled: true,
    reason: "missing trusted Runtime Launcher activation environment",
  });
  assert.deepEqual(lockCalls, []);
});

test("development payload remains runnable without Launcher activation environment", async () => {
  const { controller, lockCalls } = createHarness({
    packaged: false,
    env: {},
  });
  assert.deepEqual(controller.claimLaunch(), { ok: true, enabled: false });
  assert.deepEqual(lockCalls, []);
  await controller.authenticate();
});

test("secondary packaged payload cannot authorize focus through Electron single-instance events", () => {
  const { controller } = createHarness({ lock: false });
  assert.deepEqual(controller.claimLaunch(), {
    ok: false,
    enabled: true,
    reason: "another payload instance owns the Electron single-instance lock",
  });
});

test("authenticated Launcher activation is generation-bound and latched until ready", async () => {
  const { appEvents, controller, lockCalls, socket } = createHarness();
  assert.deepEqual(controller.claimLaunch(), { ok: true, enabled: true });
  assert.deepEqual(lockCalls, [
    {
      releaseId: "sha256:release",
      launchInstanceId: "launch-1",
    },
  ]);

  let activations = 0;
  controller.setActivationHandler(() => {
    activations += 1;
  });
  const authenticated = controller.authenticate();
  socket.emit("connect");
  assert.deepEqual(JSON.parse(socket.writes[0]), {
    type: "hello",
    version: 1,
    releaseId: "sha256:release",
    launchInstanceId: "launch-1",
    spawnAttemptId: "spawn-1",
    pid: 42,
    token: "secret-token",
  });
  socket.emit("data", '{"type":"accepted","version":1}\n');
  await authenticated;

  socket.emit(
    "data",
    `${JSON.stringify({
      type: "activate",
      sequence: 1,
      releaseId: "sha256:release",
      launchInstanceId: "launch-1",
      spawnAttemptId: "spawn-1",
    })}\n`,
  );
  assert.equal(activations, 0);
  controller.markReady();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(activations, 1);
  assert.deepEqual(
    socket.writes.slice(-2).map((message) => JSON.parse(message)),
    [
      { type: "ready" },
      { type: "activated", sequence: 1 },
    ],
  );

  appEvents.get("second-instance")();
  await Promise.resolve();
  assert.equal(activations, 1);
});

test("payload acknowledges activation only after focus completes", async () => {
  const { controller, socket } = createHarness();
  assert.equal(controller.claimLaunch().ok, true);
  let resolveFocus;
  controller.setActivationHandler(
    () =>
      new Promise((resolve) => {
        resolveFocus = resolve;
      }),
  );
  const authenticated = controller.authenticate();
  socket.emit("connect");
  socket.emit("data", '{"type":"accepted","version":1}\n');
  await authenticated;
  controller.markReady();
  socket.emit(
    "data",
    `${JSON.stringify({
      type: "activate",
      sequence: 7,
      releaseId: "sha256:release",
      launchInstanceId: "launch-1",
      spawnAttemptId: "spawn-1",
    })}\n`,
  );
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(
    socket.writes.map((message) => JSON.parse(message).type),
    ["hello", "ready"],
  );
  resolveFocus();
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(JSON.parse(socket.writes.at(-1)), {
    type: "activated",
    sequence: 7,
  });
});

test("failed focus is not acknowledged and terminates the managed payload", async () => {
  const { controller, exitCalls, socket } = createHarness();
  assert.equal(controller.claimLaunch().ok, true);
  controller.setActivationHandler(() =>
    Promise.reject(new Error("focus failed")),
  );
  const authenticated = controller.authenticate();
  socket.emit("connect");
  socket.emit("data", '{"type":"accepted","version":1}\n');
  await authenticated;
  controller.markReady();
  socket.emit(
    "data",
    `${JSON.stringify({
      type: "activate",
      sequence: 9,
      releaseId: "sha256:release",
      launchInstanceId: "launch-1",
      spawnAttemptId: "spawn-1",
    })}\n`,
  );
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(
    socket.writes.some(
      (message) => JSON.parse(message).type === "activated",
    ),
    false,
  );
  assert.deepEqual(exitCalls, [1]);
});

test("generation environment requires every live capability field", () => {
  assert.deepEqual(readGenerationEnvironment(generationEnvironment), {
    releaseId: "sha256:release",
    launchInstanceId: "launch-1",
    spawnAttemptId: "spawn-1",
    socketPath: "/tmp/activation.sock",
    token: "secret-token",
  });
  assert.equal(
    readGenerationEnvironment({
      ...generationEnvironment,
      RUNTIME_CAPSULE_ACTIVATION_TOKEN: " ",
    }),
    null,
  );
});
