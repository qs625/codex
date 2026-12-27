"use strict";

const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const {
  buildMacAppPackagePlan,
  packageMacRuntimeCapsule,
  requireLocalMacPackager,
  offlineElectronArgs,
} = require("./package-mac-app.cjs");
const {
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  PAYLOAD_RELATIVE_PATH,
  resolveCodesignIdentity,
  resolveRuntimeLauncherStateRoot,
  verifyRuntimeBundleWithComputerUseHelper,
} = require("../electron/installedArtifactUpdate.cjs");
const {
  collectRuntimeCapsuleEntries,
  computeRuntimeCapsuleReleaseId,
  validateRuntimeCapsuleManifest,
} = require("../electron/runtimeCapsule.cjs");

function packageMacCapsule({
  activationId,
  cwd = process.cwd(),
  env = process.env,
  fsOps = fs,
  now = () => Date.now(),
  packageRuntimeCapsule = packageMacRuntimeCapsule,
  platform = process.platform,
  runCommand = run,
  stateRoot = resolveRuntimeLauncherStateRoot(env),
} = {}) {
  if (platform !== "darwin") {
    throw new Error("macOS Runtime Capsule packaging requires codesign and must run on macOS.");
  }
  const plan = buildMacAppPackagePlan({ cwd });
  const electronZipDir = env.MORPHEUS_ELECTRON_ZIP_DIR;
  if (packageRuntimeCapsule === packageMacRuntimeCapsule) requireLocalMacPackager(plan, fsOps);
  offlineElectronArgs(plan, electronZipDir, fsOps);
  for (const target of [
    plan.payloadStagingDir,
    plan.seedStagingDir,
    plan.resourceStagingDir,
  ]) {
    fsOps.rmSync(target, { force: true, recursive: true });
  }
  const normalizedActivationId = normalizeActivationId(
    activationId ?? env.MORPHEUS_RUNTIME_CAPSULE_ACTIVATION_ID,
  );
  const identity = resolveCodesignIdentity(env);
  try {
    const { manifest, sourceCommit } = packageRuntimeCapsule(plan, {
      electronZipDir,
      env,
      runCommand,
    });
    const resolvedActivationId =
      normalizedActivationId ?? defaultActivationId(manifest.releaseId, now());
    const incomingRoot = path.join(stateRoot, "incoming", resolvedActivationId);
    fsOps.mkdirSync(path.dirname(incomingRoot), { recursive: true, mode: 0o755 });
    fsOps.mkdirSync(incomingRoot, { recursive: false, mode: 0o755 });
    try {
      fsOps.cpSync(plan.seedStagingDir, incomingRoot, {
        recursive: true,
        dereference: false,
        verbatimSymlinks: true,
      });
      const incomingPayloadPath = path.join(
        incomingRoot,
        ...PAYLOAD_RELATIVE_PATH.split(path.sep),
      );
      verifyRuntimeBundleWithComputerUseHelper({
        helperAppPath: path.join(
          incomingPayloadPath,
          "Contents",
          "Resources",
          COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
        ),
        outerAppPath: incomingPayloadPath,
        cwd: plan.sourceAppDir,
        identity,
        runCommand,
      });
      assertCopiedRuntimeCapsule(incomingRoot, manifest, fsOps);
    } catch (error) {
      try {
        fsOps.rmSync(incomingRoot, { force: true, recursive: true });
      } catch {}
      throw error;
    }
    const result = {
      activationId: resolvedActivationId,
      incomingRoot,
      releaseId: manifest.releaseId,
      sourceCommit,
      stateRoot,
    };
    printCapsuleResult(result);
    return { ...result, manifest, plan };
  } finally {
    fsOps.rmSync(plan.payloadStagingDir, { force: true, recursive: true });
    fsOps.rmSync(plan.resourceStagingDir, { force: true, recursive: true });
    // The seed staging directory has already been copied and verified under
    // incomingRoot; keeping it would retain a full copy of the Runtime app on
    // every capsule build.
    fsOps.rmSync(plan.seedStagingDir, { force: true, recursive: true });
  }
}

function assertCopiedRuntimeCapsule(incomingRoot, expectedManifest, fsOps = fs) {
  const manifestPath = path.join(incomingRoot, "capsule.json");
  const manifest = JSON.parse(fsOps.readFileSync(manifestPath, "utf8"));
  validateRuntimeCapsuleManifest(manifest);
  if (JSON.stringify(manifest) !== JSON.stringify(expectedManifest)) {
    throw new Error("Copied Runtime Capsule manifest changed during staging");
  }
  if (computeRuntimeCapsuleReleaseId(manifest) !== manifest.releaseId) {
    throw new Error("Copied Runtime Capsule releaseId does not match manifest");
  }
  const entries = collectRuntimeCapsuleEntries(incomingRoot, { fsOps });
  if (JSON.stringify(entries) !== JSON.stringify(manifest.entries)) {
    throw new Error(
      "Copied Runtime Capsule files do not match manifest hashes and metadata",
    );
  }
  return manifest;
}

function defaultActivationId(releaseId, timestamp) {
  const digest = crypto
    .createHash("sha256")
    .update(`${releaseId}\0${String(timestamp)}`)
    .digest("hex")
    .slice(0, 16);
  return `capsule-${timestamp}-${digest}`;
}

function normalizeActivationId(value) {
  if (value === undefined || value === null || value === "") {
    return null;
  }
  if (typeof value !== "string") {
    throw new Error(`Invalid Runtime Capsule activation id: ${String(value)}`);
  }
  const normalized = value.trim();
  if (
    normalized.length === 0 ||
    normalized.length > 96 ||
    normalized === "." ||
    normalized === ".." ||
    !/^[A-Za-z0-9_.-]+$/.test(normalized)
  ) {
    throw new Error(`Invalid Runtime Capsule activation id: ${String(value)}`);
  }
  return normalized;
}

function printCapsuleResult(result) {
  console.log("Runtime Capsule ready for launcher selection:");
  console.log(`  activationId: ${result.activationId}`);
  console.log(`  releaseId: ${result.releaseId}`);
  console.log(`  sourceCommit: ${result.sourceCommit}`);
  console.log(`  stateRoot: ${result.stateRoot}`);
  console.log(`  incomingRoot: ${result.incomingRoot}`);
}

function run(command, args, options = {}) {
  const captureOutput = options.capture === true;
  const result = (options.spawnSync ?? spawnSync)(command, args, {
    cwd: options.cwd,
    encoding: "utf8",
    env: options.env ?? process.env,
    stdio: captureOutput ? "pipe" : "inherit",
  });
  if (result.error) {
    throw result.error;
  }
  if (result.status !== 0) {
    throw new Error(`${command} ${args.join(" ")} exited with ${result.status}`);
  }
  if (!captureOutput) {
    return "";
  }
  const stdout = result.stdout ?? "";
  return options.captureStderr ? `${stdout}${result.stderr ?? ""}` : stdout;
}

if (require.main === module) {
  packageMacCapsule();
}

module.exports = {
  defaultActivationId,
  normalizeActivationId,
  packageMacCapsule,
};
