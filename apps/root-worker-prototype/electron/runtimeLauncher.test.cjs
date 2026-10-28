const assert = require("node:assert/strict");
const test = require("node:test");

const {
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
      if (
        args.includes("select-candidate") ||
        args.includes("arm-candidate") ||
        args.includes("candidate-ready")
      ) {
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
  const ready = launcher.candidateReady({
    activationId: "candidate-1",
    releaseId: `sha256:${"a".repeat(64)}`,
    launchInstanceId: "launch-1",
    spawnAttemptId: "attempt-1",
  });

  assert.equal(calls.length, 3);
  assert.ok(calls[0].includes("select-candidate"));
  assert.ok(calls[1].includes("arm-candidate"));
  assert.ok(calls[2].includes("candidate-ready"));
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
  assert.deepEqual(requests[2], {
    schemaVersion: 1,
    activationId: "candidate-1",
    releaseId: `sha256:${"a".repeat(64)}`,
    launchInstanceId: "launch-1",
    spawnAttemptId: "attempt-1",
  });
  assert.equal(result.releaseId, `sha256:${"a".repeat(64)}`);
  assert.equal(armed.releaseId, `sha256:${"a".repeat(64)}`);
  assert.equal(ready.releaseId, `sha256:${"a".repeat(64)}`);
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
