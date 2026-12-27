"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const test = require("node:test");
const {
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
} = require("../electron/installedArtifactUpdate.cjs");
const {
  createRuntimeCapsule,
} = require("../electron/runtimeCapsule.cjs");
const {
  buildMacAppPackagePlan,
  prepareSeedCapsule,
} = require("./package-mac-app.cjs");
const {
  defaultActivationId,
  normalizeActivationId,
  packageMacCapsule,
} = require("./package-mac-capsule.cjs");

function runChecked(command, args, options = {}) {
  const result = spawnSync(command, args, {
    cwd: options.cwd,
    encoding: "utf8",
    stdio: "pipe",
  });
  assert.equal(
    result.status,
    0,
    `${command} ${args.join(" ")} failed:\n${result.stdout}${result.stderr}`,
  );
  return result;
}

function writeSyntheticRuntimeBundle(plan) {
  const executable = path.join(
    plan.payloadBundlePath,
    "Contents",
    "MacOS",
    "Root Worker Runtime",
  );
  fs.mkdirSync(path.dirname(executable), { recursive: true });
  fs.copyFileSync("/usr/bin/true", executable);
  fs.chmodSync(executable, 0o755);
  fs.writeFileSync(
    path.join(plan.payloadBundlePath, "Contents", "Info.plist"),
    `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>com.openai.root-worker-prototype.runtime.dev</string>
  <key>CFBundleExecutable</key>
  <string>Root Worker Runtime</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
</dict>
</plist>
`,
  );
  const helper = path.join(
    plan.payloadBundlePath,
    "Contents",
    "Resources",
    COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  );
  const helperExecutable = path.join(
    helper,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  fs.mkdirSync(path.dirname(helperExecutable), { recursive: true });
  fs.copyFileSync("/usr/bin/true", helperExecutable);
  fs.chmodSync(helperExecutable, 0o755);
  fs.writeFileSync(
    path.join(helper, "Contents", "Info.plist"),
    `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}</string>
  <key>CFBundleExecutable</key>
  <string>Root Worker Computer Use</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
</dict>
</plist>
`,
  );
  const resource = path.join(
    helper,
    "Contents",
    "Resources",
    "server",
    "computerUseMacNative.swift",
  );
  fs.mkdirSync(path.dirname(resource), { recursive: true });
  fs.writeFileSync(resource, "// helper resource\n");
}

test("mac capsule-only package stages a complete Capsule under launcher incoming", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "mac-capsule-only-"));
  try {
    const cwd = path.join(root, "apps", "root-worker-prototype");
    const stateRoot = path.join(root, "runtime-launcher");
    fs.mkdirSync(cwd, { recursive: true });
    const result = packageMacCapsule({
      activationId: "activation-test",
      cwd,
      fsOps: fs,
      packageRuntimeCapsule(plan) {
        const executable = path.join(
          plan.seedStagingDir,
          "payload",
          "Root Worker Runtime.app",
          "runtime",
        );
        fs.mkdirSync(path.dirname(executable), {
          recursive: true,
        });
        fs.writeFileSync(
          executable,
          "#!/bin/sh\n",
          { mode: 0o755 },
        );
        const manifest = createRuntimeCapsule(plan.seedStagingDir, {
          arch: "arm64",
          executable:
            "payload/Root Worker Runtime.app/runtime",
          metadata: { sourceCommit: "deadbeef" },
          os: "darwin",
        });
        return {
          manifest,
          sourceCommit: "deadbeef",
        };
      },
      platform: "darwin",
      runCommand() {},
      stateRoot,
    });

    assert.equal(result.activationId, "activation-test");
    assert.match(result.releaseId, /^sha256:[0-9a-f]{64}$/);
    assert.equal(result.sourceCommit, "deadbeef");
    assert.equal(
      result.incomingRoot,
      path.join(stateRoot, "incoming", "activation-test"),
    );
    assert.equal(
      fs.readFileSync(path.join(result.incomingRoot, "capsule.json"), "utf8"),
      `${JSON.stringify(result.manifest, null, 2)}\n`,
    );
    assert.equal(
      fs
        .statSync(
          path.join(
            result.incomingRoot,
            "payload",
            "Root Worker Runtime.app",
            "runtime",
          ),
        )
        .isFile(),
      true,
    );
    assert.equal(fs.existsSync(result.plan.launcherExecutablePath), false);
    assert.equal(fs.existsSync(result.plan.appBundlePath), false);
    assert.equal(fs.existsSync(result.plan.payloadStagingDir), false);
    assert.equal(fs.existsSync(result.plan.resourceStagingDir), false);
    assert.equal(fs.existsSync(result.plan.seedStagingDir), false);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test(
  "mac capsule-only package preserves strict signatures and manifest hashes in incoming",
  { skip: process.platform !== "darwin" },
  () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "mac-capsule-signed-"));
    try {
      const cwd = path.join(root, "apps", "root-worker-prototype");
      const stateRoot = path.join(root, "runtime-launcher");
      fs.mkdirSync(cwd, { recursive: true });
      const result = packageMacCapsule({
        activationId: "activation-signed",
        cwd,
        packageRuntimeCapsule(plan) {
          writeSyntheticRuntimeBundle(plan);
          const manifest = prepareSeedCapsule(plan, {
            sourceCommit: "deadbeef",
            runCommand: runChecked,
          });
          return { manifest, sourceCommit: "deadbeef" };
        },
        platform: "darwin",
        runCommand: runChecked,
        stateRoot,
      });
      const outer = path.join(
        result.incomingRoot,
        "payload",
        "Root Worker Runtime.app",
      );
      const helper = path.join(
        outer,
        "Contents",
        "Resources",
        COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
      );
      runChecked("codesign", [
        "--verify",
        "--deep",
        "--strict",
        "--test-requirement",
        `=identifier "${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"`,
        helper,
      ]);
      runChecked("codesign", ["--verify", "--deep", "--strict", outer]);
      assert.equal(result.manifest.metadata.sourceCommit, "deadbeef");
    } finally {
      fs.rmSync(root, { force: true, recursive: true });
    }
  },
);

test("mac capsule-only package removes incomplete incoming when final signature verification fails", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "mac-capsule-failure-"));
  try {
    const cwd = path.join(root, "apps", "root-worker-prototype");
    const stateRoot = path.join(root, "runtime-launcher");
    fs.mkdirSync(cwd, { recursive: true });
    assert.throws(
      () =>
        packageMacCapsule({
          activationId: "activation-failure",
          cwd,
          packageRuntimeCapsule(plan) {
            const executable = path.join(
              plan.seedStagingDir,
              "payload",
              "Root Worker Runtime.app",
              "runtime",
            );
            fs.mkdirSync(path.dirname(executable), { recursive: true });
            fs.writeFileSync(executable, "#!/bin/sh\n", { mode: 0o755 });
            return {
              manifest: createRuntimeCapsule(plan.seedStagingDir, {
                arch: "arm64",
                executable: "payload/Root Worker Runtime.app/runtime",
                metadata: { sourceCommit: "deadbeef" },
                os: "darwin",
              }),
              sourceCommit: "deadbeef",
            };
          },
          platform: "darwin",
          runCommand() {
            throw new Error("nested strict verification failed");
          },
          stateRoot,
        }),
      /nested strict verification failed/,
    );
    assert.equal(
      fs.existsSync(
        path.join(stateRoot, "incoming", "activation-failure"),
      ),
      false,
    );
    const plan = buildMacAppPackagePlan({ cwd });
    assert.equal(fs.existsSync(plan.seedStagingDir), false);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("mac capsule-only package rejects non-mac platforms before building", () => {
  assert.throws(
    () =>
      packageMacCapsule({
        packageRuntimeCapsule() {
          throw new Error("should not build");
        },
        platform: "linux",
      }),
    /requires codesign/,
  );
});

test("mac capsule-only package forwards env and validates non-adhoc signatures", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "mac-capsule-identity-"));
  try {
    const cwd = path.join(root, "apps", "root-worker-prototype");
    const stateRoot = path.join(root, "runtime-launcher");
    fs.mkdirSync(cwd, { recursive: true });
    const receivedOptions = [];
    const prepareOptions = [];
    const commands = [];
    const result = packageMacCapsule({
      activationId: "activation-identity",
      cwd,
      env: { MORPHEUS_CODESIGN_IDENTITY: "Codex Dev Local Signer" },
      packageRuntimeCapsule(plan, options) {
        receivedOptions.push(options);
        writeSyntheticRuntimeBundle(plan);
        const manifest = prepareSeedCapsule(plan, {
          env: options.env,
          runCommand(command, args, runOptions) {
            prepareOptions.push({ command, args, runOptions });
            if (args[0] === "-dvv") {
              return "Authority=Codex Dev Local Signer\nflags=0x10000(runtime)";
            }
            return "";
          },
          sourceCommit: "deadbeef",
        });
        return {
          manifest,
          sourceCommit: "deadbeef",
        };
      },
      platform: "darwin",
      runCommand(command, args, options) {
        commands.push({ command, args, options });
        if (args[0] === "-dvv") {
          return "Authority=Codex Dev Local Signer\nflags=0x10000(runtime)";
        }
        return "";
      },
      stateRoot,
    });

    assert.equal(receivedOptions.length, 1);
    assert.equal(
      receivedOptions[0].env.MORPHEUS_CODESIGN_IDENTITY,
      "Codex Dev Local Signer",
    );
    assert.equal(typeof receivedOptions[0].runCommand, "function");
    assert.ok(commands.some(({ args }) => args[0] === "-dvv"));
    assert.ok(
      prepareOptions.some(
        ({ args }) =>
          args[0] === "--force" &&
          args[args.indexOf("--sign") + 1] === "Codex Dev Local Signer",
      ),
    );
    assert.equal(result.activationId, "activation-identity");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("capsule-only activation ids are stable and bounded", () => {
  const releaseId = `sha256:${"a".repeat(64)}`;
  assert.match(
    defaultActivationId(releaseId, 123),
    /^capsule-123-[0-9a-f]{16}$/,
  );
  assert.equal(normalizeActivationId(" capsule_123.ok "), "capsule_123.ok");
  assert.equal(normalizeActivationId(""), null);
  assert.throws(
    () => normalizeActivationId("."),
    /Invalid Runtime Capsule activation id/,
  );
  assert.throws(
    () => normalizeActivationId(".."),
    /Invalid Runtime Capsule activation id/,
  );
  assert.throws(
    () => normalizeActivationId("bad/id"),
    /Invalid Runtime Capsule activation id/,
  );
});
