"use strict";

const fs = require("node:fs");
const crypto = require("node:crypto");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const { resolveCargoCommand } = require("../electron/environment.cjs");
const {
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  COMPUTER_USE_HELPER_RESOURCE_DIR_NAME,
  PAYLOAD_EXECUTABLE_RELATIVE_PATH,
  PAYLOAD_RELATIVE_PATH,
  GENERATED_SOURCE_DIR_NAMES,
  clearExtendedAttributes,
  normalizeRuntimeCapsuleTree,
  resolveCodesignIdentity,
  signBundle,
  signRuntimeBundleWithComputerUseHelper,
  stagePayloadResources,
} = require("../electron/installedArtifactUpdate.cjs");
const { createRuntimeCapsule } = require("../electron/runtimeCapsule.cjs");

const APP_NAME = "Root Worker Prototype";
const PAYLOAD_APP_NAME = "Root Worker Runtime";
const APP_PLATFORM_DIR = "Root Worker Prototype-darwin-arm64";
const LAUNCHER_BINARY_NAME = "runtime-capsule-launcher";
const LAUNCHER_EXECUTABLE_NAME = "MorpheusLauncher";
const DIST_DIR_NAME = "dist-app";
const RESOURCE_STAGING_DIR_NAME = "dist-package-resources";
const PAYLOAD_STAGING_DIR_NAME = "dist-capsule-payload";
const SEED_STAGING_DIR_NAME = "dist-seed-capsule";
const SEED_CAPSULE_DIR_NAME = "seed-capsule";
const OUTER_BUNDLE_IDENTIFIER = "com.openai.root-worker-prototype.dev";
const APP_ICON_BASE_PATH = "assets/morpheus-icon";
const APP_ICON_FILE_NAME = "morpheus-icon.icns";

function buildMacAppPackagePlan({
  cwd = process.cwd(),
  appName = APP_NAME,
  distDirName = DIST_DIR_NAME,
  resourceStagingDirName = RESOURCE_STAGING_DIR_NAME,
  appServerProfile = "release",
  diagnosticMalloc = false,
} = {}) {
  if (!["release", "profiling"].includes(appServerProfile)) {
    throw new Error("appServerProfile must be release or profiling");
  }
  if (typeof diagnosticMalloc !== "boolean") throw new Error("diagnosticMalloc must be boolean");
  const repoRoot = path.resolve(cwd, "..", "..");
  const codexRsDir = path.join(repoRoot, "codex-rs");
  const resourceStagingDir = path.join(cwd, resourceStagingDirName);
  const appBundlePath = path.join(
    cwd,
    distDirName,
    APP_PLATFORM_DIR,
    `${appName}.app`,
  );
  const payloadStagingDir = path.join(cwd, PAYLOAD_STAGING_DIR_NAME);
  const payloadBundlePath = path.join(
    payloadStagingDir,
    `${PAYLOAD_APP_NAME}-darwin-arm64`,
    `${PAYLOAD_APP_NAME}.app`,
  );
  const seedStagingDir = path.join(cwd, SEED_STAGING_DIR_NAME);
  const seedPayloadPath = path.join(
    seedStagingDir,
    ...PAYLOAD_RELATIVE_PATH.split(path.sep),
  );
  return {
    appServerProfile,
    diagnosticMalloc,
    appBundleInfoPlistPath: path.join(appBundlePath, "Contents", "Info.plist"),
    appBundlePath,
    appServerBinaryPath: path.join(
      codexRsDir,
      "target",
      appServerProfile,
      "app-server",
    ),
    binResourceDir: path.join(resourceStagingDir, "bin"),
    codexRsCargoManifestPath: path.join(codexRsDir, "Cargo.toml"),
    codexRsDir,
    defaultCompactPromptSourcePath: path.join(
      codexRsDir,
      "thread-service",
      "templates",
      "compact",
      "prompt.md",
    ),
    defaultConfigResourceDir: path.join(resourceStagingDir, "default-config"),
    computerUseHelperResourceDir: path.join(
      resourceStagingDir,
      COMPUTER_USE_HELPER_RESOURCE_DIR_NAME,
    ),
    distDir: path.join(cwd, distDirName),
    launcherBinaryPath: path.join(
      codexRsDir,
      "target",
      "release",
      LAUNCHER_BINARY_NAME,
    ),
    launcherExecutablePath: path.join(
      appBundlePath,
      "Contents",
      "MacOS",
      LAUNCHER_EXECUTABLE_NAME,
    ),
    appIconSourcePath: path.join(cwd, `${APP_ICON_BASE_PATH}.icns`),
    appIconResourcePath: path.join(
      appBundlePath,
      "Contents",
      "Resources",
      APP_ICON_FILE_NAME,
    ),
    outerInfoPlistSourcePath: path.join(cwd, "electron", "Info.plist"),
    payloadBundlePath,
    payloadIconResourcePath: path.join(
      payloadBundlePath,
      "Contents",
      "Resources",
      APP_ICON_FILE_NAME,
    ),
    payloadStagingDir,
    repoRoot,
    resourceStagingDir,
    seedCapsuleDir: path.join(
      appBundlePath,
      "Contents",
      "Resources",
      SEED_CAPSULE_DIR_NAME,
    ),
    seedPayloadPath,
    seedStagingDir,
    sourceAppDir: cwd,
  };
}

function buildElectronPackagerArgs({
  cwd = process.cwd(),
  payloadStagingDir = path.join(cwd, PAYLOAD_STAGING_DIR_NAME),
  binResourceDir,
  defaultConfigResourceDir,
  computerUseHelperResourceDir,
  appVersion,
} = {}) {
  return [
    ".",
    PAYLOAD_APP_NAME,
    "--platform=darwin",
    "--arch=arm64",
    `--out=${payloadStagingDir}`,
    "--overwrite",
    "--app-bundle-id=com.openai.root-worker-prototype.runtime.dev",
    "--app-category-type=public.app-category.developer-tools",
    "--extend-info=electron/PayloadInfo.plist",
    `--icon=${APP_ICON_BASE_PATH}`,
    ...(appVersion ? [`--app-version=${appVersion}`] : []),
    "--asar",
    ...GENERATED_SOURCE_DIR_NAMES.map(
      (name) => `--ignore=^/${name}($|/)`,
    ),
    "--no-prune",
    `--extra-resource=${path.relative(cwd, binResourceDir)}`,
    `--extra-resource=${path.relative(cwd, defaultConfigResourceDir)}`,
    `--extra-resource=${path.relative(cwd, computerUseHelperResourceDir)}`,
  ];
}

function prepareMacAppResources(
  plan,
  {
    compileNativeHelper,
    fsOps = fs,
    runCommand = run,
  } = {},
) {
  fsOps.rmSync(plan.resourceStagingDir, { force: true, recursive: true });
  stagePayloadResources(plan, plan.resourceStagingDir, {
    compileNativeHelper,
    fsOps,
    runCommand,
  });
}

function installPayloadAppIcon(plan, { fsOps = fs } = {}) {
  fsOps.mkdirSync(path.dirname(plan.payloadIconResourcePath), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.copyFileSync(plan.appIconSourcePath, plan.payloadIconResourcePath);
}

function prepareSeedCapsule(
  plan,
  {
    env = process.env,
    fsOps = fs,
    runCommand = run,
    sourceCommit,
  } = {},
) {
  const identity = resolveCodesignIdentity(env);
  fsOps.rmSync(plan.seedStagingDir, { force: true, recursive: true });
  fsOps.mkdirSync(path.dirname(plan.seedPayloadPath), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.renameSync(plan.payloadBundlePath, plan.seedPayloadPath);
  normalizeRuntimeCapsuleTree(plan.seedStagingDir, fsOps);
  clearExtendedAttributes(plan.seedStagingDir, { runCommand });
  const computerUseHelperAppPath = path.join(
    plan.seedPayloadPath,
    "Contents",
    "Resources",
    COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  );
  signRuntimeBundleWithComputerUseHelper({
    helperAppPath: computerUseHelperAppPath,
    outerAppPath: plan.seedPayloadPath,
    cwd: plan.sourceAppDir,
    identity,
    runCommand,
  });
  if (plan.diagnosticMalloc) {
    // Deep-sign every nested executable first. Then hash the final app-server,
    // seal the pin with a shallow outer signature, and never re-sign its binary.
    const resources = path.join(plan.seedPayloadPath, "Contents", "Resources");
    const binary = path.join(resources, "bin", "app-server");
    const digest = hashDiagnosticBinary(binary, fsOps);
    fsOps.writeFileSync(path.join(resources, "morpheus-diagnostic-malloc.json"),
      `${JSON.stringify({ binary: "bin/app-server", sha256: digest })}\n`,
      { flag: "wx", mode: 0o644 });
    fsOps.chmodSync(path.join(resources, "morpheus-diagnostic-malloc.json"), 0o644);
    signBundle({
      appPath: plan.seedPayloadPath,
      identity,
      cwd: plan.sourceAppDir,
      runCommand,
    });
    if (identity === "-") {
      runCommand("codesign", ["--verify", "--deep", "--strict", plan.seedPayloadPath],
        { cwd: plan.sourceAppDir });
    }
    if (hashDiagnosticBinary(binary, fsOps) !== digest) {
      throw new Error("Diagnostic app-server changed after pin signing");
    }
  } else if (fsOps.existsSync(path.join(plan.seedPayloadPath, "Contents", "Resources",
    "morpheus-diagnostic-malloc.json"))) {
    throw new Error("Ordinary Capsule must not contain a diagnostic pin");
  }
  return createRuntimeCapsule(plan.seedStagingDir, {
    arch: "arm64",
    executable: PAYLOAD_EXECUTABLE_RELATIVE_PATH.split(path.sep).join("/"),
    metadata: { sourceCommit },
    os: "darwin",
    fsOps,
  });
}

function hashDiagnosticBinary(file, fsOps = fs) {
  if (fsOps.realpathSync(file) !== file || !fsOps.statSync(file).isFile()) {
    throw new Error("Diagnostic binary must be a regular native resource");
  }
  return hashFile(file, fsOps, (buffer, count) => {
    if (count < 32 || buffer.readUInt32LE(0) !== 0xfeedfacf ||
        buffer.readUInt32LE(12) !== 2) throw new Error("Diagnostic binary is not native Mach-O");
  });
}

function hashFile(file, fsOps, validateFirstBlock = () => {}) {
  const fd = fsOps.openSync(file, "r");
  const hash = crypto.createHash("sha256");
  const buffer = Buffer.alloc(64 * 1024);
  try {
    let count = fsOps.readSync(fd, buffer, 0, buffer.length, null);
    validateFirstBlock(buffer, count);
    do {
      hash.update(buffer.subarray(0, count));
      count = fsOps.readSync(fd, buffer, 0, buffer.length, null);
    } while (count);
  } finally { fsOps.closeSync(fd); }
  return hash.digest("hex");
}

function buildLauncher(plan, seedReleaseId, { runCommand = run } = {}) {
  runCommand(
    resolveCargoCommand(),
    [
      "build",
      "--manifest-path",
      plan.codexRsCargoManifestPath,
      "-p",
      "runtime-launcher",
      "--bin",
      LAUNCHER_BINARY_NAME,
      "--release",
    ],
    {
      cwd: plan.repoRoot,
      env: {
        ...process.env,
        RUNTIME_CAPSULE_SEED_RELEASE_ID: seedReleaseId,
        RUNTIME_CAPSULE_BUNDLE_ID: OUTER_BUNDLE_IDENTIFIER,
      },
    },
  );
}

function assembleOuterApp(plan, { fsOps = fs, appVersion } = {}) {
  fsOps.rmSync(plan.appBundlePath, { force: true, recursive: true });
  fsOps.mkdirSync(path.dirname(plan.launcherExecutablePath), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.mkdirSync(path.dirname(plan.seedCapsuleDir), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.mkdirSync(path.dirname(plan.appIconResourcePath), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.copyFileSync(
    plan.outerInfoPlistSourcePath,
    plan.appBundleInfoPlistPath,
  );
  if (appVersion) {
    fsOps.writeFileSync(
      plan.appBundleInfoPlistPath,
      withInfoPlistVersion(
        fsOps.readFileSync(plan.appBundleInfoPlistPath, "utf8"),
        appVersion,
      ),
    );
  }
  fsOps.copyFileSync(plan.appIconSourcePath, plan.appIconResourcePath);
  fsOps.writeFileSync(
    path.join(plan.appBundlePath, "Contents", "PkgInfo"),
    "APPL????",
    { encoding: "ascii", mode: 0o644 },
  );
  fsOps.copyFileSync(plan.launcherBinaryPath, plan.launcherExecutablePath);
  fsOps.chmodSync(plan.launcherExecutablePath, 0o755);
  fsOps.cpSync(plan.seedStagingDir, plan.seedCapsuleDir, {
    recursive: true,
    dereference: false,
    verbatimSymlinks: true,
  });
}

/// The outer Launcher bundle's Info.plist is checked into the repo with a
/// placeholder version. Write the packaged client version into the copy so
/// Finder and `mdls` report the same version the update feed compares.
function withInfoPlistVersion(text, appVersion) {
  if (/<key>CFBundleShortVersionString<\/key>\s*<string>[^<]*<\/string>/.test(text)) {
    return text.replace(
      /(<key>CFBundleShortVersionString<\/key>\s*<string>)[^<]*(<\/string>)/,
      `$1${appVersion}$2`,
    );
  }
  const entry = `<key>CFBundleShortVersionString</key>\n  <string>${appVersion}</string>`;
  if (/<\/dict>\s*<\/plist>/.test(text)) {
    return text.replace(/<\/dict>\s*<\/plist>/, `  ${entry}\n</dict>\n</plist>`);
  }
  if (/<plist[^>]*\/>/.test(text)) {
    return text.replace(
      /<plist([^>]*)\/>/,
      `<plist$1>\n<dict>\n  ${entry}\n</dict>\n</plist>`,
    );
  }
  throw new Error("Outer Info.plist has no plist root to write CFBundleShortVersionString");
}

function assertMacRuntimeLayout(plan, manifest, fsOps = fs) {
  for (const targetPath of [
    plan.launcherExecutablePath,
    plan.appBundleInfoPlistPath,
    plan.appIconResourcePath,
    path.join(plan.seedCapsuleDir, "capsule.json"),
    path.join(
      plan.seedCapsuleDir,
      ...PAYLOAD_EXECUTABLE_RELATIVE_PATH.split(path.sep),
    ),
  ]) {
    if (!fsOps.lstatSync(targetPath).isFile()) {
      throw new Error(`Required packaged artifact is missing: ${targetPath}`);
    }
  }
  if (!/^sha256:[0-9a-f]{64}$/.test(manifest.releaseId)) {
    throw new Error("Seed Capsule releaseId is invalid");
  }
  for (const forbidden of ["Frameworks", "app.asar", "bin", "default-config"]) {
    if (
      fsOps.existsSync(
        path.join(plan.appBundlePath, "Contents", "Resources", forbidden),
      ) ||
      fsOps.existsSync(path.join(plan.appBundlePath, "Contents", forbidden))
    ) {
      throw new Error(
        `Electron payload escaped the Seed Capsule: ${forbidden}`,
      );
    }
  }
}

function finalizeMacRuntimeBundle(
  plan,
  manifest,
  { env = process.env, fsOps = fs, runCommand = run } = {},
) {
  const identity = resolveCodesignIdentity(env);
  assertMacRuntimeLayout(plan, manifest, fsOps);
  signBundle({
    appPath: plan.appBundlePath,
    identity,
    cwd: plan.sourceAppDir,
    runCommand,
  });
  if (identity === "-") {
    runCommand(
      "codesign",
      ["--verify", "--deep", "--strict", plan.appBundlePath],
      { cwd: plan.sourceAppDir },
    );
  }
  return manifest;
}

function requireLocalMacPackager(plan, fsOps = fs) {
  const packagerCli = path.join(plan.repoRoot, "tools", "macos-packager", "node_modules",
    "@electron", "packager", "bin", "electron-packager.mjs");
  if (!fsOps.statSync(packagerCli, { throwIfNoEntry: false })?.isFile()) {
    throw new Error("Local macOS Packager is missing. From the repo root, run: pnpm --dir tools/macos-packager --ignore-workspace install --frozen-lockfile --ignore-scripts");
  }
  return packagerCli;
}

function offlineElectronArgs(plan, zipDir, fsOps = fs) {
  if (zipDir === undefined) return [];
  if (typeof zipDir !== "string" || !path.isAbsolute(zipDir)) {
    throw new Error("MORPHEUS_ELECTRON_ZIP_DIR must be an absolute directory path");
  }
  const directory = fsOps.realpathSync(zipDir);
  const directoryStat = fsOps.lstatSync(directory);
  const uid = process.getuid();
  if (!directoryStat.isDirectory() || directoryStat.uid !== uid || (directoryStat.mode & 0o022) !== 0) {
    throw new Error("Offline Electron ZIP directory must be owned and not group- or world-writable");
  }
  const relative = path.relative(fsOps.realpathSync(plan.sourceAppDir), directory);
  if (relative === "" || (!path.isAbsolute(relative) && relative !== ".." && !relative.startsWith(`..${path.sep}`))) {
    throw new Error("Offline Electron ZIP directory must be outside the packaged app");
  }
  const metadata = path.dirname(require.resolve("electron/package.json", { paths: [plan.sourceAppDir] }));
  const metadataRelative = path.relative(fsOps.realpathSync(plan.repoRoot), fsOps.realpathSync(metadata));
  if (path.isAbsolute(metadataRelative) || metadataRelative === ".." || metadataRelative.startsWith(`..${path.sep}`)) {
    throw new Error("Offline Electron metadata must come from the workspace");
  }
  const version = JSON.parse(fsOps.readFileSync(path.join(metadata, "package.json"), "utf8")).version;
  // Offline mode uses the workspace-locked Electron release. Re-pin with the lock.
  if (version !== "37.10.3") throw new Error("Offline Electron requires workspace-locked version 37.10.3");
  const filename = `electron-v${version}-darwin-arm64.zip`;
  const checksums = JSON.parse(fsOps.readFileSync(path.join(metadata, "checksums.json"), "utf8"));
  const expected = checksums[filename];
  const archive = path.join(directory, filename);
  const archiveStat = fsOps.lstatSync(archive);
  if (!/^[a-f0-9]{64}$/.test(expected) || !archiveStat.isFile() ||
      archiveStat.uid !== uid || (archiveStat.mode & 0o022) !== 0 || archiveStat.nlink !== 1 ||
      hashFile(archive, fsOps) !== expected) {
    throw new Error(`Invalid offline Electron ZIP: ${archive}`);
  }
  return [`--electron-version=${version}`, `--electron-zip-dir=${directory}`];
}

function packageMacRuntimeCapsule(
  plan,
  {
    captureCommand = capture,
    env = process.env,
    fsOps = fs,
    runCommand = run,
    electronZipDir,
  } = {},
) {
  const packagerCli = requireLocalMacPackager(plan, fsOps);
  const appVersion = resolveClientVersion(plan, env, fsOps);
  runCommand("pnpm", ["build"], { cwd: plan.sourceAppDir });
  runCommand(
    resolveCargoCommand(),
    [
      "build",
      "--manifest-path",
      plan.codexRsCargoManifestPath,
      "-p",
      "app-server",
      "--bin",
      "app-server",
      ...(plan.appServerProfile === "profiling" ? ["--profile", "profiling"] : ["--release"]),
    ],
    { cwd: plan.repoRoot },
  );
  prepareMacAppResources(plan, { fsOps, runCommand });
  runCommand(
    process.execPath,
    [
      packagerCli,
      ...buildElectronPackagerArgs({
        cwd: plan.sourceAppDir,
        payloadStagingDir: plan.payloadStagingDir,
        binResourceDir: plan.binResourceDir,
        defaultConfigResourceDir: plan.defaultConfigResourceDir,
        computerUseHelperResourceDir: plan.computerUseHelperResourceDir,
        appVersion,
      }),
      ...offlineElectronArgs(plan, electronZipDir, fsOps),
    ],
    { cwd: plan.sourceAppDir },
  );
  installPayloadAppIcon(plan, { fsOps });
  const sourceCommit = captureCommand("git", ["rev-parse", "HEAD"], {
    cwd: plan.repoRoot,
  }).trim();
  const manifest = prepareSeedCapsule(plan, {
    env,
    fsOps,
    runCommand,
    sourceCommit,
  });
  return { manifest, sourceCommit };
}

function normalizeAppVersion(value) {
  if (typeof value !== "string") {
    return null;
  }
  const normalized = value.trim().replace(/^v/, "");
  if (!normalized) {
    return null;
  }
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z.-]+)?$/.test(normalized)) {
    throw new Error(
      `MORPHEUS_CLIENT_VERSION must be a semantic version, received ${value}`,
    );
  }
  return normalized;
}

/// Resolve the client version for a packaged app. `MORPHEUS_CLIENT_VERSION`
/// overrides; otherwise use the checked-in `package.json` version so local
/// capsule builds report the same version as the release feed instead of the
/// packager's 0.0.0 fallback.
function resolveClientVersion(plan, env = process.env, fsOps = fs) {
  const override = normalizeAppVersion(env.MORPHEUS_CLIENT_VERSION);
  if (override) return override;
  let packageJsonText;
  try {
    packageJsonText = fsOps.readFileSync(
      path.join(plan.sourceAppDir, "package.json"),
      "utf8",
    );
  } catch {
    return null;
  }
  return normalizeAppVersion(JSON.parse(packageJsonText).version);
}

function packageMacApp({ cwd = process.cwd(), platform = process.platform, appServerProfile = "release",
  diagnosticMalloc = false, env = process.env, fsOps = fs,
  packageRuntimeCapsule = packageMacRuntimeCapsule,
  requirePackager = requireLocalMacPackager } = {}) {
  if (platform !== "darwin") {
    throw new Error("macOS app packaging requires codesign and must run on macOS.");
  }
  const plan = buildMacAppPackagePlan({ cwd, appServerProfile, diagnosticMalloc });
  const appVersion = resolveClientVersion(plan, env, fsOps);
  requirePackager(plan);
  // Reuse the Electron ZIP cached by electron's postinstall (see
  // capsule.yaml) instead of letting Packager re-download it from the
  // internal mirror, which 403s on its private bucket when hit directly.
  const electronZipDir = env.MORPHEUS_ELECTRON_ZIP_DIR;
  offlineElectronArgs(plan, electronZipDir, fsOps);
  for (const target of [
    plan.distDir,
    plan.payloadStagingDir,
    plan.seedStagingDir,
  ]) {
    fsOps.rmSync(target, { force: true, recursive: true });
  }
  try {
    const { manifest } = packageRuntimeCapsule(plan, { electronZipDir, env });
    buildLauncher(plan, manifest.releaseId);
    assembleOuterApp(plan, { fsOps, appVersion });
    finalizeMacRuntimeBundle(plan, manifest, { env, fsOps });
    return { manifest, plan };
  } finally {
    fsOps.rmSync(plan.payloadStagingDir, { force: true, recursive: true });
    fsOps.rmSync(plan.seedStagingDir, { force: true, recursive: true });
    fsOps.rmSync(plan.resourceStagingDir, { force: true, recursive: true });
  }
}

function capture(command, args, options) {
  return run(command, args, { ...options, capture: true });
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
    return result.stdout ?? "";
  }
  const stdout = result.stdout ?? "";
  return options.captureStderr ? `${stdout}${result.stderr ?? ""}` : stdout;
}

if (require.main === module) {
  const args = process.argv.slice(2);
  if (new Set(args).size !== args.length ||
      args.some((arg) => !["--diagnostic-profiling", "--diagnostic-malloc"].includes(arg))) {
    throw new Error("Only --diagnostic-profiling and --diagnostic-malloc are supported");
  }
  packageMacApp({
    appServerProfile: args.includes("--diagnostic-profiling") ? "profiling" : "release",
    diagnosticMalloc: args.includes("--diagnostic-malloc"),
  });
}

module.exports = {
  APP_NAME,
  COMPUTER_USE_HELPER_RESOURCE_DIR_NAME,
  LAUNCHER_BINARY_NAME,
  assembleOuterApp,
  assertMacRuntimeLayout,
  buildElectronPackagerArgs,
  buildLauncher,
  buildMacAppPackagePlan,
  finalizeMacRuntimeBundle,
  packageMacApp,
  packageMacRuntimeCapsule,
  prepareSeedCapsule,
  requireLocalMacPackager,
  offlineElectronArgs,
};
