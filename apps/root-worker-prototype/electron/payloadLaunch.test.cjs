"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");
const {
  createPayloadLaunchGuard,
  readLaunchGeneration,
  sameGeneration,
} = require("./payloadLaunch.cjs");

const generationEnvironment = {
  RUNTIME_CAPSULE_RELEASE_ID: "sha256:release",
  RUNTIME_CAPSULE_LAUNCH_INSTANCE_ID: "launch-1",
  RUNTIME_CAPSULE_SPAWN_ATTEMPT_ID: "spawn-1",
};

function createHarness({ packaged = true, lock = true, env } = {}) {
  const appEvents = new Map();
  const lockCalls = [];
  const activationCalls = [];
  const app = {
    isPackaged: packaged,
    on(event, handler) {
      appEvents.set(event, handler);
    },
    requestSingleInstanceLock(data) {
      lockCalls.push(data);
      return lock;
    },
    whenReady() {
      return Promise.resolve();
    },
  };
  const guard = createPayloadLaunchGuard({
    app,
    env: env ?? generationEnvironment,
    onActivate() {
      activationCalls.push("activate");
    },
    logger: {
      error() {},
      warn() {},
    },
  });
  return { activationCalls, appEvents, guard, lockCalls };
}

test("packaged payload fails closed before acquiring a lock without complete Launcher generation", () => {
  const { guard, lockCalls } = createHarness({ env: {} });
  assert.deepEqual(guard.claimLaunch(), {
    ok: false,
    enabled: true,
    exitCode: 1,
    reason: "missing trusted Runtime Launcher generation environment",
  });
  assert.deepEqual(lockCalls, []);
});

test("managed payload acquires the single-instance lock with its Launcher generation", () => {
  const { guard, lockCalls } = createHarness();
  assert.deepEqual(guard.claimLaunch(), {
    ok: true,
    enabled: true,
    generation: {
      releaseId: "sha256:release",
      launchInstanceId: "launch-1",
      spawnAttemptId: "spawn-1",
    },
  });
  assert.deepEqual(lockCalls, [
    {
      releaseId: "sha256:release",
      launchInstanceId: "launch-1",
      spawnAttemptId: "spawn-1",
    },
  ]);
});

test("secondary managed payload exits while the matching primary activates", async () => {
  const primary = createHarness();
  assert.equal(primary.guard.claimLaunch().ok, true);
  primary.appEvents.get("second-instance")(
    {},
    [],
    "/tmp",
    readLaunchGeneration(generationEnvironment),
  );
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(primary.activationCalls, ["activate"]);

  const secondary = createHarness({ lock: false });
  assert.deepEqual(secondary.guard.claimLaunch(), {
    ok: false,
    enabled: true,
    exitCode: 0,
    reason: "another payload instance owns the Electron single-instance lock",
  });
});

test("primary ignores a secondary process without the same managed generation", async () => {
  const { activationCalls, appEvents, guard } = createHarness();
  assert.equal(guard.claimLaunch().ok, true);
  appEvents.get("second-instance")({}, [], "/tmp", {});
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(activationCalls, []);
});

test("development payload remains runnable and uses the same single-instance defense", () => {
  const { activationCalls, appEvents, guard, lockCalls } = createHarness({
    packaged: false,
    env: {},
  });
  assert.deepEqual(guard.claimLaunch(), {
    ok: true,
    enabled: true,
    generation: null,
  });
  assert.deepEqual(lockCalls, [{ development: true }]);
  appEvents.get("second-instance")({}, [], "/tmp", {});
  return new Promise((resolve) => {
    setImmediate(() => {
      assert.deepEqual(activationCalls, ["activate"]);
      resolve();
    });
  });
});

test("generation proof has no activation broker capability fields", () => {
  assert.deepEqual(readLaunchGeneration(generationEnvironment), {
    releaseId: "sha256:release",
    launchInstanceId: "launch-1",
    spawnAttemptId: "spawn-1",
  });
  assert.equal(
    readLaunchGeneration({
      ...generationEnvironment,
      RUNTIME_CAPSULE_SPAWN_ATTEMPT_ID: " ",
    }),
    null,
  );
  assert.equal(
    sameGeneration(
      readLaunchGeneration(generationEnvironment),
      readLaunchGeneration(generationEnvironment),
    ),
    true,
  );
  assert.equal(
    "RUNTIME_CAPSULE_ACTIVATION_SOCKET_PATH" in generationEnvironment,
    false,
  );
  assert.equal("RUNTIME_CAPSULE_ACTIVATION_TOKEN" in generationEnvironment, false);
});
