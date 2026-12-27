const assert = require("node:assert/strict");
const test = require("node:test");

const {
  RUNTIME_LAUNCHER_MAX_BUFFER_BYTES,
  createRuntimeLauncher,
  invokeLauncher,
  resolveRuntimeLauncherPath,
  resolveRuntimeLauncherStateRoot,
} = require("./runtimeLauncher.cjs");

test("runtime launcher adapter returns typed status without projecting legacy phases", () => {
  const launcher = createRuntimeLauncher({
    env: { RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher" },
    spawnSync() {
      return {
        status: 0,
        stdout: JSON.stringify({
          ok: true,
          result: {
            control: {
              selected: { kind: "seed" },
            },
            lastDiagnostic: null,
          },
        }),
        stderr: "",
      };
    },
  });

  assert.deepEqual(launcher.status().control.selected, { kind: "seed" });
});

test("runtime launcher status reports unsupported when no launcher path is configured", () => {
  const launcher = createRuntimeLauncher({ env: {} });
  assert.equal(launcher.supported, false);
  assert.equal(launcher.launcherPath, null);
  assert.throws(() => launcher.status(), /Runtime Capsule launcher is unavailable/);
});

test("runtime launcher selects a candidate with explicit state root and request path", () => {
  let invocation = null;
  const launcher = createRuntimeLauncher({
    env: {
      RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher",
      RUNTIME_CAPSULE_LAUNCHER_HOME: "/tmp/launcher-state",
    },
    spawnSync(command, args, options) {
      invocation = { command, args, options };
      return {
        status: 0,
        stdout: JSON.stringify({
          ok: true,
          result: {
            activationId: "capsule-123-abc",
            releaseId: "sha256:release",
            control: { selected: { kind: "external" } },
          },
        }),
        stderr: "",
      };
    },
  });

  const result = launcher.selectCandidate("/tmp/select-candidate.json");

  assert.equal(invocation.command, "/tmp/MorpheusLauncher");
  assert.deepEqual(invocation.args, [
    "--state-root",
    "/tmp/launcher-state",
    "select-candidate",
    "--request",
    "/tmp/select-candidate.json",
  ]);
  assert.equal(result.activationId, "capsule-123-abc");
  assert.deepEqual(result.control.selected, { kind: "external" });
});

test("runtime launcher select-candidate rejects malformed typed results", () => {
  const launcher = createRuntimeLauncher({
    env: { RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher" },
    spawnSync() {
      return {
        status: 0,
        stdout: '{"ok":true,"result":{"activationId":"capsule-1"}}',
        stderr: "",
      };
    },
  });
  assert.throws(
    () => launcher.selectCandidate("/tmp/request.json"),
    /typed selection result/,
  );
});

test("runtime launcher select-candidate requires a request path", () => {
  const launcher = createRuntimeLauncher({
    env: { RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher" },
    spawnSync() {
      throw new Error("spawn must not run without a request path");
    },
  });
  assert.throws(
    () => launcher.selectCandidate("   "),
    /requires a request path/,
  );
});


test("runtime launcher path prefers explicit launcher env vars", () => {
  assert.equal(
    resolveRuntimeLauncherPath({ env: { RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/CapsuleLauncher" } }),
    "/tmp/CapsuleLauncher",
  );
  assert.equal(
    resolveRuntimeLauncherPath({ env: { MORPHEUS_LAUNCHER_PATH: "/tmp/MorpheusLauncher" } }),
    "/tmp/MorpheusLauncher",
  );
  assert.equal(resolveRuntimeLauncherPath({ env: {} }), null);
});

test("runtime launcher state root prefers configured homes over MORPHEUS_HOME", () => {
  assert.equal(
    resolveRuntimeLauncherStateRoot({ RUNTIME_CAPSULE_LAUNCHER_HOME: "/tmp/explicit" }),
    "/tmp/explicit",
  );
  assert.equal(
    resolveRuntimeLauncherStateRoot({ MORPHEUS_HOME: "/tmp/home" }),
    "/tmp/home/runtime-launcher",
  );
  assert.equal(
    resolveRuntimeLauncherStateRoot({ HOME: "/tmp/user" }),
    "/tmp/user/.morpheus/runtime-launcher",
  );
});

test("runtime launcher status rejects a malformed control payload", () => {
  const launcher = createRuntimeLauncher({
    env: { RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher" },
    spawnSync() {
      return { status: 0, stdout: '{"ok":true,"result":{}}', stderr: "" };
    },
  });
  assert.throws(() => launcher.status(), /typed control state/);
});

test("launcher invocation surfaces typed launcher failures", () => {
  assert.throws(
    () =>
      invokeLauncher("/tmp/MorpheusLauncher", ["status"], {
        spawnSync() {
          return {
            status: 1,
            stdout: '{"ok":false,"error":{"message":"selection failed"}}',
            stderr: "",
          };
        },
      }),
    /selection failed/,
  );
});

test("launcher invocation preserves typed JSON larger than the Node default buffer", () => {
  const payloadBytes = 2 * 1024 * 1024;
  const result = invokeLauncher(
    process.execPath,
    [
      "-e",
      [
        `const diagnostics = "x".repeat(${payloadBytes});`,
        "process.stdout.write(JSON.stringify({",
        "ok: true,",
        'result: { status: "ready", diagnostics },',
        "}));",
      ].join(""),
    ],
  );

  assert.equal(result.ok, true);
  assert.equal(result.result.status, "ready");
  assert.equal(result.result.diagnostics.length, payloadBytes);
});

test("launcher invocation configures the explicit bounded output limit", () => {
  let invocationOptions = null;
  invokeLauncher("/tmp/MorpheusLauncher", ["status"], {
    spawnSync(_command, _args, options) {
      invocationOptions = options;
      return {
        status: 0,
        stdout: '{"ok":true,"result":{"status":"ready"}}',
        stderr: "",
      };
    },
  });

  assert.equal(
    invocationOptions.maxBuffer,
    RUNTIME_LAUNCHER_MAX_BUFFER_BYTES,
  );
  assert.equal(invocationOptions.stdio, "pipe");
  assert.equal(invocationOptions.encoding, "utf8");
});
