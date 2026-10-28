const assert = require("node:assert/strict");
const test = require("node:test");

const {
  REQUIRED_LAUNCHER_PROTOCOL_VERSION,
  REQUIRED_RENDERER_READINESS_CAPABILITY,
  createLauncherCapabilityPreflight,
  createRuntimeLauncher,
  invokeLauncher,
} = require("./runtimeLauncher.cjs");
const fs = require("node:fs");
const path = require("node:path");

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

test("runtime launcher adapter accepts the renderer readiness capability", () => {
  let calls = 0;
  const launcher = createRuntimeLauncher({
    env: { RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher" },
    spawnSync(_command, args) {
      calls += 1;
      assert.ok(args.includes("capabilities"));
      return {
        status: 0,
        stdout: JSON.stringify({
          ok: true,
          result: {
            protocolVersion: REQUIRED_LAUNCHER_PROTOCOL_VERSION,
            capabilities: [REQUIRED_RENDERER_READINESS_CAPABILITY],
          },
        }),
        stderr: "",
      };
    },
  });

  assert.deepEqual(launcher.capabilities(), {
    protocolVersion: REQUIRED_LAUNCHER_PROTOCOL_VERSION,
    capabilities: [REQUIRED_RENDERER_READINESS_CAPABILITY],
  });
  assert.equal(calls, 1);
});

for (const [name, response] of [
  [
    "old launcher without the subcommand",
    {
      status: 2,
      stdout: "",
      stderr: "error: unrecognized subcommand 'capabilities'",
    },
  ],
  [
    "nonzero launcher exit",
    {
      status: 1,
      stdout: '{"ok":false,"error":{"message":"launcher failed"}}',
      stderr: "",
    },
  ],
  [
    "invalid JSON",
    { status: 0, stdout: "not-json", stderr: "" },
  ],
  [
    "missing capability",
    {
      status: 0,
      stdout: '{"ok":true,"result":{"protocolVersion":1,"capabilities":[]}}',
      stderr: "",
    },
  ],
  [
    "protocol version mismatch",
    {
      status: 0,
      stdout:
        '{"ok":true,"result":{"protocolVersion":2,"capabilities":["renderer_readiness_candidate_commit_v1"]}}',
      stderr: "",
    },
  ],
]) {
  test(`runtime launcher capabilities fail closed for ${name}`, () => {
    const launcher = createRuntimeLauncher({
      env: { RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher" },
      spawnSync() {
        return response;
      },
    });
    assert.throws(
      () => launcher.capabilities(),
      (error) =>
        error?.code === "launcher_protocol_incompatible" &&
        error?.name === "RuntimeLauncherIncompatibleError",
    );
  });
}

test("runtime launcher capabilities fail closed when launcher is unavailable", () => {
  const launcher = createRuntimeLauncher({ env: {} });
  assert.throws(
    () => launcher.capabilities(),
    (error) =>
      error?.code === "launcher_protocol_incompatible" &&
      error?.details?.reason === "capability_negotiation_failed",
  );
});

test("runtime launcher capabilities fail closed on spawn errors", () => {
  const launcher = createRuntimeLauncher({
    env: { RUNTIME_CAPSULE_LAUNCHER_PATH: "/tmp/MorpheusLauncher" },
    spawnSync() {
      return { error: new Error("ENOENT") };
    },
  });
  assert.throws(
    () => launcher.capabilities(),
    (error) => error?.code === "launcher_protocol_incompatible",
  );
});

test("managed Launcher capability preflight caches success and failure", () => {
  let successes = 0;
  const ensureSuccess = createLauncherCapabilityPreflight({
    managedGeneration: { releaseId: "release-a" },
    readCapabilities() {
      successes += 1;
      return { protocolVersion: 1 };
    },
  });
  assert.deepEqual(ensureSuccess(), { protocolVersion: 1 });
  assert.deepEqual(ensureSuccess(), { protocolVersion: 1 });
  assert.equal(successes, 1);

  let failures = 0;
  const expected = new Error("incompatible");
  const ensureFailure = createLauncherCapabilityPreflight({
    managedGeneration: { releaseId: "release-a" },
    readCapabilities() {
      failures += 1;
      throw expected;
    },
  });
  assert.throws(() => ensureFailure(), (error) => error === expected);
  assert.throws(() => ensureFailure(), (error) => error === expected);
  assert.equal(failures, 1);
});

test("generationless Launcher capability preflight skips the launcher", () => {
  let calls = 0;
  const ensureCapabilities = createLauncherCapabilityPreflight({
    managedGeneration: null,
    readCapabilities() {
      calls += 1;
      throw new Error("must not run");
    },
  });
  assert.equal(ensureCapabilities(), null);
  assert.equal(ensureCapabilities(), null);
  assert.equal(calls, 0);
});

test("Main preflights capabilities before renderer bootstrap", () => {
  const mainSource = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const whenReadyStart = mainSource.indexOf("app\n    .whenReady()");
  const preflight = mainSource.indexOf(
    "ensureRuntimeLauncherCapabilities();",
    whenReadyStart,
  );
  const rendererBootstrap = mainSource.indexOf(
    "registerLocalFilePreviewProtocol();",
    whenReadyStart,
  );
  assert.ok(whenReadyStart >= 0);
  assert.ok(preflight > whenReadyStart);
  assert.ok(rendererBootstrap > preflight);
  assert.match(
    mainSource,
    /createLauncherCapabilityPreflight\(\{[\s\S]*managedGeneration: payloadLaunchClaim\.generation,[\s\S]*readCapabilities: \(\) => runtimeLauncher\.capabilities\(\)/,
  );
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

test("shared launcher invocation keeps non-capability parse errors generic", () => {
  assert.throws(
    () =>
      invokeLauncher("/tmp/MorpheusLauncher", ["status"], {
        spawnSync() {
          return { status: 0, stdout: "not-json", stderr: "" };
        },
      }),
    (error) =>
      error?.code === undefined &&
      /returned invalid JSON/.test(error?.message ?? ""),
  );
});
