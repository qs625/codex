const assert = require("node:assert/strict");
const test = require("node:test");

const {
  RUNTIME_LAUNCHER_MAX_BUFFER_BYTES,
  createRuntimeLauncher,
  invokeLauncher,
} = require("./runtimeLauncher.cjs");

test("runtime launcher adapter selects a complete Capsule without status CAS", () => {
  const calls = [];
  const requests = [];
  const launcher = createRuntimeLauncher({
    env: {
      MORPHEUS_HOME: "/tmp/morpheus",
      RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher",
    },
    spawnSync(_command, args) {
      calls.push(args);
      if (args.includes("select-candidate") || args.includes("arm-candidate")) {
        const requestPath = args.at(-1);
        requests.push(
          JSON.parse(require("node:fs").readFileSync(requestPath, "utf8")),
        );
        return {
          status: 0,
          stdout: JSON.stringify({
            ok: true,
            result: {
              activationId: "candidate-1",
              releaseId: `sha256:${"a".repeat(64)}`,
              control: { selected: { kind: "external" } },
            },
          }),
          stderr: "",
        };
      }
      throw new Error(`unexpected launcher arguments: ${args.join(" ")}`);
    },
  });

  const result = launcher.selectCandidate({
    activationId: "candidate-1",
    target: { os: "darwin", arch: "arm64" },
    reason: "update",
  });
  const armed = launcher.armCandidate({ activationId: "candidate-1" });

  assert.equal(calls.length, 2);
  assert.ok(calls[0].includes("select-candidate"));
  assert.ok(calls[1].includes("arm-candidate"));
  assert.deepEqual(requests[0], {
    schemaVersion: 1,
    activationId: "candidate-1",
    target: { os: "darwin", arch: "arm64" },
    reason: "update",
  });
  assert.deepEqual(requests[1], {
    schemaVersion: 1,
    activationId: "candidate-1",
  });
  assert.equal(result.releaseId, `sha256:${"a".repeat(64)}`);
  assert.equal(armed.releaseId, `sha256:${"a".repeat(64)}`);
});

test("runtime launcher adapter normalizes historical blocked supervision as degraded", () => {
  const launcher = createRuntimeLauncher({
    env: { RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher" },
    spawnSync() {
      return {
        status: 0,
        stdout: JSON.stringify({
          ok: true,
          result: {
            control: {
              supervisionGate: {
                kind: "blocked",
                reason: "residual process",
                observedProcesses: [],
              },
            },
            failure: null,
          },
        }),
        stderr: "",
      };
    },
  });

  assert.deepEqual(launcher.status().control.supervision, {
    kind: "degraded",
    reason: "residual process",
    observedProcesses: [],
    warnings: [],
  });
});

test("runtime launcher adapter rejects an invalid selection response", () => {
  const launcher = createRuntimeLauncher({
    env: { RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher" },
    spawnSync() {
      return {
        status: 0,
        stdout:
          '{"ok":true,"result":{"activationId":"candidate-1","releaseId":"release-1"}}',
        stderr: "",
      };
    },
  });

  assert.throws(
    () =>
      launcher.selectCandidate({
        activationId: "candidate-1",
        target: { os: "darwin", arch: "arm64" },
      }),
    /selection result is incomplete/,
  );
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
