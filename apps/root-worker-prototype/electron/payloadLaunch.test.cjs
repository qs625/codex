"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");
const {
  createPayloadLaunchGuard,
  readLaunchCapsule,
  sameCapsule,
} = require("./payloadLaunch.cjs");

const capsuleEnvironment = {
  RUNTIME_CAPSULE_RELEASE_ID: "sha256:release",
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
    env: env ?? capsuleEnvironment,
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

test("packaged payload fails closed without a trusted Runtime Capsule", () => {
  const { guard, lockCalls } = createHarness({ env: {} });
  assert.deepEqual(guard.claimLaunch(), {
    ok: false,
    enabled: true,
    exitCode: 1,
    reason: "missing trusted Runtime Capsule environment",
  });
  assert.deepEqual(lockCalls, []);
});

test("managed payload acquires the single-instance lock with its capsule", () => {
  const { guard, lockCalls } = createHarness();
  assert.deepEqual(guard.claimLaunch(), {
    ok: true,
    enabled: true,
    capsule: { releaseId: "sha256:release" },
  });
  assert.deepEqual(lockCalls, [
    {
      releaseId: "sha256:release",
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
    readLaunchCapsule(capsuleEnvironment),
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

test("primary ignores a secondary process without the same managed capsule", async () => {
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
    capsule: null,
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

test("capsule proof contains only the release identity", () => {
  assert.deepEqual(readLaunchCapsule(capsuleEnvironment), {
    releaseId: "sha256:release",
  });
  assert.equal(
    readLaunchCapsule({
      ...capsuleEnvironment,
      RUNTIME_CAPSULE_RELEASE_ID: " ",
    }),
    null,
  );
  assert.equal(
    sameCapsule(
      readLaunchCapsule(capsuleEnvironment),
      readLaunchCapsule(capsuleEnvironment),
    ),
    true,
  );
  assert.equal(
    "RUNTIME_CAPSULE_ACTIVATION_SOCKET_PATH" in capsuleEnvironment,
    false,
  );
  assert.equal("RUNTIME_CAPSULE_ACTIVATION_TOKEN" in capsuleEnvironment, false);
});
