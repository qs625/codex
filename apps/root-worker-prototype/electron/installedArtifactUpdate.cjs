"use strict";

const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const { Worker } = require("node:worker_threads");
const { buildDesktopEnvironment } = require("./environment.cjs");
const { createRuntimeCapsule } = require("./runtimeCapsule.cjs");
const { isPackagedApp, resolveDefaultWorkspace } = require("./workspace.cjs");

const APP_NAME = "Root Worker Runtime";
const APP_ICON_BASE_PATH = "assets/morpheus-icon";
const APP_ICON_FILE_NAME = "morpheus-icon.icns";
const SOURCE_APP_RELATIVE_PATH = path.join("apps", "root-worker-prototype");
const PAYLOAD_RELATIVE_PATH = path.join("payload", `${APP_NAME}.app`);
const PAYLOAD_EXECUTABLE_RELATIVE_PATH = path.join(
  PAYLOAD_RELATIVE_PATH,
  "Contents",
  "MacOS",
  APP_NAME,
);
const COMPUTER_USE_NATIVE_SCRIPT_FILE = "computerUseMacNative.swift";
const COMPUTER_USE_ACTIVATION_NATIVE_SOURCE_FILE =
  "computerUseActivationNative.mm";
const COMPUTER_USE_ACTIVATION_NATIVE_MODULE_FILE =
  "computerUseActivationNative.node";
const COMPUTER_USE_NATIVE_RESOURCE_RELATIVE_PATH = path.join(
  "native",
  COMPUTER_USE_NATIVE_SCRIPT_FILE,
);
const COMPUTER_USE_HELPER_APP_NAME = "Root Worker Computer Use";
const COMPUTER_USE_NATIVE_HELPER_EXECUTABLE_FILE = COMPUTER_USE_HELPER_APP_NAME;
const COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER =
  "com.openai.root-worker-prototype.computer-use.dev";
const COMPUTER_USE_HELPER_IDENTIFIER_REQUIREMENT = `=identifier "${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"`;
const COMPUTER_USE_STABLE_HELPER_APP_PATH = path.join(
  "/Applications",
  `${COMPUTER_USE_HELPER_APP_NAME}.app`,
);
const COMPUTER_USE_SERVICE_SOCKET_PATH = path.join(
  os.tmpdir(),
  `morpheus-computer-use-service-${
    typeof process.getuid === "function" ? process.getuid() : "user"
  }`,
  "service.sock",
);
const COMPUTER_USE_HELPER_RESOURCE_DIR_NAME = "computer-use-helper";
const COMPUTER_USE_HELPER_APP_RELATIVE_PATH = path.join(
  COMPUTER_USE_HELPER_RESOURCE_DIR_NAME,
  `${COMPUTER_USE_HELPER_APP_NAME}.app`,
);
const COMPUTER_USE_HELPER_EXECUTABLE_RELATIVE_PATH = path.join(
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  "Contents",
  "MacOS",
  COMPUTER_USE_HELPER_APP_NAME,
);
const COMPUTER_USE_HELPER_EXECUTABLE_PATH_INSIDE_APP = path.join(
  "Contents",
  "MacOS",
  COMPUTER_USE_HELPER_APP_NAME,
);
const COMPUTER_USE_NATIVE_HELPER_EXECUTABLE_RELATIVE_PATH = path.join(
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  "Contents",
  "MacOS",
  COMPUTER_USE_NATIVE_HELPER_EXECUTABLE_FILE,
);
const COMPUTER_USE_HELPER_SERVER_RESOURCE_RELATIVE_PATH = path.join(
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  "Contents",
  "Resources",
  "server",
);
const COMPUTER_USE_HELPER_PAYLOAD_PATH_INSIDE_APP = path.join(
  "Contents",
  "Resources",
  "payload-electron-path",
);
const COMPUTER_USE_HELPER_CODE_SIGNATURE_DIR_INSIDE_APP = path.join(
  "Contents",
  "_CodeSignature",
);
const COMPUTER_USE_PACKAGED_MCP_CONFIG_RELATIVE_PATH = path.join(
  "default-config",
  "config.toml",
);
const GENERATED_SOURCE_DIR_NAMES = [
  "dist-app",
  "dist-package-resources",
  "dist-capsule-payload",
  "dist-seed-capsule",
];
const WORKER_FILES = [
  "environment.cjs",
  "installedArtifactUpdate.cjs",
  "installedArtifactUpdateWorker.cjs",
  "runtimeCapsule.cjs",
  "workspace.cjs",
];
let workerBundlePath = null;
let workerBundleSourceDirectory = null;

function verifyComputerUseHelperBundle({
  appPath,
  cwd = path.dirname(appPath),
  runCommand,
}) {
  runCommand(
    "codesign",
    [
      "--verify",
      "--deep",
      "--strict",
      "--test-requirement",
      COMPUTER_USE_HELPER_IDENTIFIER_REQUIREMENT,
      appPath,
    ],
    { cwd },
  );
}

function signComputerUseHelperBundle({
  appPath,
  cwd = path.dirname(appPath),
  runCommand,
}) {
  runCommand(
    "codesign",
    [
      "--force",
      "--sign",
      "-",
      "--identifier",
      COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
      appPath,
    ],
    { cwd },
  );
  verifyComputerUseHelperBundle({ appPath, cwd, runCommand });
}

function signRuntimeBundleWithComputerUseHelper({
  helperAppPath,
  outerAppPath,
  cwd = path.dirname(outerAppPath),
  runCommand,
}) {
  signComputerUseHelperBundle({
    appPath: helperAppPath,
    cwd,
    runCommand,
  });
  runCommand(
    "codesign",
    ["--force", "--deep", "--sign", "-", outerAppPath],
    { cwd },
  );
  verifyComputerUseHelperBundle({
    appPath: helperAppPath,
    cwd,
    runCommand,
  });
  runCommand(
    "codesign",
    ["--verify", "--deep", "--strict", outerAppPath],
    { cwd },
  );
}

function verifyRuntimeBundleWithComputerUseHelper({
  helperAppPath,
  outerAppPath,
  cwd = path.dirname(outerAppPath),
  runCommand,
}) {
  verifyComputerUseHelperBundle({
    appPath: helperAppPath,
    cwd,
    runCommand,
  });
  runCommand(
    "codesign",
    ["--verify", "--deep", "--strict", outerAppPath],
    { cwd },
  );
}

function resolveInstalledArtifactFileSystem(options = {}) {
  if (options.fsOps != null) {
    return options.fsOps;
  }
  const defaultFsOps = options.defaultFsOps ?? fs;
  const isElectron =
    options.isElectron ?? typeof process.versions?.electron === "string";
  if (!isElectron) {
    return defaultFsOps;
  }
  const loadOriginalFileSystem =
    options.loadOriginalFileSystem ?? (() => require("original-fs"));
  let originalFileSystem;
  try {
    originalFileSystem = loadOriginalFileSystem();
  } catch (error) {
    throw new Error(
      `Failed to load Electron original-fs for Runtime Capsule filesystem operations: ${error instanceof Error ? error.message : String(error)}`,
      { cause: error },
    );
  }
  if (!originalFileSystem || typeof originalFileSystem !== "object") {
    throw new Error(
      "Electron original-fs did not provide a Runtime Capsule filesystem implementation",
    );
  }
  return originalFileSystem;
}

function resolveInstalledArtifactUpdatePlan(options = {}) {
  const {
    commandEnv,
    env = process.env,
    platform = process.platform,
    spawnSync: spawn = spawnSync,
    workspace,
  } = options;
  const resourcesPath =
    options.resourcesPath === undefined
      ? currentResourcesPath()
      : options.resourcesPath;
  const isPackaged =
    options.isPackaged === undefined
      ? isPackagedApp({ resourcesPath })
      : options.isPackaged;
  if (platform !== "darwin" || !isPackaged || !resourcesPath) {
    return null;
  }
  const resolvedWorkspace =
    workspace ??
    resolveDefaultWorkspace(env, {
      isPackagedApp: true,
      sourceOnly: true,
    });
  if (!resolvedWorkspace) {
    return {
      disabled: true,
      reason:
        "Runtime candidate production is unavailable because the Morpheus source workspace is absent",
    };
  }
  const resolvedCommandEnv = commandEnv ?? buildDesktopEnvironment(env);
  const codexRsDir = path.join(resolvedWorkspace, "codex-rs");
  const sourceAppDir = path.join(resolvedWorkspace, SOURCE_APP_RELATIVE_PATH);
  const cargoTargetDir = resolveCargoTargetDirectory({
    codexRsDir,
    env: resolvedCommandEnv,
    spawnSync: spawn,
  });
  return {
    appServerBinaryPath: path.join(cargoTargetDir, "release", "app-server"),
    codexRsDir,
    commandEnv: resolvedCommandEnv,
    defaultCompactPromptSourcePath: path.join(
      codexRsDir,
      "thread-service",
      "templates",
      "compact",
      "prompt.md",
    ),
    frontendDistPath: path.join(sourceAppDir, "dist"),
    sourceAppDir,
    stateRoot: resolveRuntimeLauncherStateRoot(env),
    workspace: resolvedWorkspace,
  };
}

function resolveCargoTargetDirectory({
  codexRsDir,
  env = buildDesktopEnvironment(),
  spawnSync: spawn = spawnSync,
} = {}) {
  const configured = normalizeString(env.CARGO_TARGET_DIR);
  if (configured) {
    return path.resolve(codexRsDir, configured);
  }
  const result = spawn(
    "cargo",
    ["metadata", "--format-version=1", "--no-deps"],
    {
      cwd: codexRsDir,
      encoding: "utf8",
      env,
      stdio: "pipe",
    },
  );
  assertSuccessfulSpawn(result, "cargo metadata");
  let metadata;
  try {
    metadata = JSON.parse(result.stdout);
  } catch (error) {
    throw new Error(`Failed to parse cargo metadata: ${error.message}`);
  }
  if (!normalizeString(metadata?.target_directory)) {
    throw new Error("Cargo metadata did not include target_directory");
  }
  return metadata.target_directory;
}

function updateInstalledArtifacts(plan, options = {}) {
  const fsOps = resolveInstalledArtifactFileSystem(options);
  assertPlan(plan, fsOps);
  const activationId =
    normalizeString(options.activationId) ?? crypto.randomUUID();
  validateActivationId(activationId);
  const incomingParent = path.join(plan.stateRoot, "incoming");
  const incomingRoot = path.join(incomingParent, activationId);
  const buildRoot = path.join(incomingRoot, ".build");
  const resourceRoot = path.join(incomingRoot, ".resources");
  const payloadPath = path.join(
    incomingRoot,
    ...PAYLOAD_RELATIVE_PATH.split(path.sep),
  );
  const runCommand =
    options.runCommand ??
    ((command, args, commandOptions) =>
      run(command, args, {
        ...commandOptions,
        env: plan.commandEnv,
        spawnSync: options.spawnSync,
      }));
  fsOps.mkdirSync(incomingParent, { recursive: true, mode: 0o755 });
  fsOps.mkdirSync(incomingRoot, { recursive: false, mode: 0o755 });
  try {
    buildRuntimeSources(plan, { runCommand });
    stagePayloadResources(plan, resourceRoot, {
      compileNativeActivationAddon: options.compileNativeActivationAddon,
      compileNativeHelper: options.compileNativeHelper,
      fsOps,
      runCommand,
    });
    runCommand(
      "pnpm",
      [
        "dlx",
        "@electron/packager",
        ".",
        APP_NAME,
        "--platform=darwin",
        "--arch=arm64",
        `--out=${buildRoot}`,
        "--overwrite",
        "--app-bundle-id=com.openai.root-worker-prototype.runtime.dev",
        "--app-category-type=public.app-category.developer-tools",
        "--extend-info=electron/PayloadInfo.plist",
        `--icon=${APP_ICON_BASE_PATH}`,
        "--asar",
        ...GENERATED_SOURCE_DIR_NAMES.map((name) => `--ignore=^/${name}($|/)`),
        "--no-prune",
        `--extra-resource=${path.join(resourceRoot, "bin")}`,
        `--extra-resource=${path.join(resourceRoot, "default-config")}`,
        `--extra-resource=${path.join(resourceRoot, "native")}`,
        `--extra-resource=${path.join(resourceRoot, COMPUTER_USE_HELPER_RESOURCE_DIR_NAME)}`,
      ],
      { cwd: plan.sourceAppDir },
    );
    const packagedPayload = path.join(
      buildRoot,
      `${APP_NAME}-darwin-arm64`,
      `${APP_NAME}.app`,
    );
    fsOps.mkdirSync(path.dirname(payloadPath), {
      recursive: true,
      mode: 0o755,
    });
    fsOps.renameSync(packagedPayload, payloadPath);
    fsOps.copyFileSync(
      path.join(plan.sourceAppDir, APP_ICON_BASE_PATH + ".icns"),
      path.join(payloadPath, "Contents", "Resources", APP_ICON_FILE_NAME),
    );
    fsOps.rmSync(buildRoot, { force: true, recursive: true });
    fsOps.rmSync(resourceRoot, { force: true, recursive: true });
    normalizeRuntimeCapsuleTree(incomingRoot, fsOps);
    clearExtendedAttributes(incomingRoot, { runCommand });
    const packagedComputerUseHelper = path.join(
      payloadPath,
      "Contents",
      "Resources",
      COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
    );
    signRuntimeBundleWithComputerUseHelper({
      helperAppPath: packagedComputerUseHelper,
      outerAppPath: payloadPath,
      cwd: plan.workspace,
      runCommand,
    });
    const sourceCommit =
      normalizeString(options.sourceCommit) ??
      capture("git", ["rev-parse", "HEAD"], {
        cwd: plan.workspace,
        env: plan.commandEnv,
        spawnSync: options.spawnSync,
      }).trim();
    const manifest = createRuntimeCapsule(incomingRoot, {
      arch: "arm64",
      executable: PAYLOAD_EXECUTABLE_RELATIVE_PATH.split(path.sep).join("/"),
      metadata: { sourceCommit },
      os: "darwin",
      fsOps,
    });
    const computerUseHelper = {
      status: "pending-selection",
      targetAppPath:
        options.stableComputerUseHelperAppPath ??
        plan.stableComputerUseHelperAppPath ??
        COMPUTER_USE_STABLE_HELPER_APP_PATH,
    };
    return {
      ok: true,
      activationId,
      incomingRoot,
      releaseId: manifest.releaseId,
      sourceCommit,
      manifest,
      computerUseHelper,
    };
  } catch (error) {
    let failure = error;
    try {
      fsOps.rmSync(incomingRoot, { force: true, recursive: true });
    } catch (cleanupError) {
      failure = attachCleanupFailure(error, cleanupError);
    }
    throw failure;
  }
}

function buildRuntimeSources(plan, { runCommand }) {
  runCommand("pnpm", ["build"], { cwd: plan.sourceAppDir });
  runCommand(
    "cargo",
    [
      "build",
      "--manifest-path",
      path.join(plan.codexRsDir, "Cargo.toml"),
      "-p",
      "app-server",
      "--bin",
      "app-server",
      "--release",
    ],
    { cwd: plan.workspace },
  );
}

function stagePayloadResources(plan, resourceRoot, options = {}) {
  const stageOptions = normalizeStagePayloadResourcesOptions(options);
  const {
    compileNativeActivationAddon,
    compileNativeHelper,
    fsOps,
    runCommand,
  } = stageOptions;
  const appServerTarget = path.join(resourceRoot, "bin", "app-server");
  const compactTarget = path.join(
    resourceRoot,
    "default-config",
    "compact",
    "COMPACT.md",
  );
  const nativeSource =
    plan.computerUseNativeScriptSourcePath ??
    path.join(plan.sourceAppDir, "electron", COMPUTER_USE_NATIVE_SCRIPT_FILE);
  const nativeTarget = path.join(
    resourceRoot,
    COMPUTER_USE_NATIVE_RESOURCE_RELATIVE_PATH,
  );
  const defaultConfigTarget = path.join(
    resourceRoot,
    COMPUTER_USE_PACKAGED_MCP_CONFIG_RELATIVE_PATH,
  );
  fsOps.mkdirSync(path.dirname(appServerTarget), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.mkdirSync(path.dirname(compactTarget), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.mkdirSync(path.dirname(nativeTarget), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.mkdirSync(path.dirname(defaultConfigTarget), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.copyFileSync(plan.appServerBinaryPath, appServerTarget);
  fsOps.chmodSync(appServerTarget, 0o755);
  fsOps.copyFileSync(plan.defaultCompactPromptSourcePath, compactTarget);
  fsOps.chmodSync(compactTarget, 0o644);
  fsOps.copyFileSync(nativeSource, nativeTarget);
  fsOps.chmodSync(nativeTarget, 0o644);
  compileNativeActivationAddon({
    env: plan.commandEnv,
    fsOps,
    runCommand,
    sourcePath: path.join(
      plan.sourceAppDir,
      "electron",
      COMPUTER_USE_ACTIVATION_NATIVE_SOURCE_FILE,
    ),
    targetPath: path.join(
      resourceRoot,
      "native",
      COMPUTER_USE_ACTIVATION_NATIVE_MODULE_FILE,
    ),
  });
  fsOps.writeFileSync(defaultConfigTarget, packagedComputerUseMcpConfigToml(), {
    encoding: "utf8",
    mode: 0o644,
  });
  stageComputerUseHelperApp(plan, resourceRoot, {
    compileNativeHelper,
    fsOps,
    nativeSource,
    runCommand,
  });
}

function normalizeStagePayloadResourcesOptions(options) {
  if (
    options &&
    typeof options.copyFileSync === "function" &&
    typeof options.writeFileSync === "function"
  ) {
    return {
      compileNativeHelper: compileComputerUseNativeHelper,
      compileNativeActivationAddon:
        compileComputerUseActivationNativeAddon,
      fsOps: options,
      runCommand: null,
    };
  }
  return {
    compileNativeActivationAddon:
      options.compileNativeActivationAddon ??
      compileComputerUseActivationNativeAddon,
    compileNativeHelper:
      options.compileNativeHelper ?? compileComputerUseNativeHelper,
    fsOps: options.fsOps ?? resolveInstalledArtifactFileSystem(),
    runCommand: options.runCommand ?? null,
  };
}

function resolveNodeHeaderDirectory({
  env = process.env,
  execPath = process.execPath,
  fsOps = resolveInstalledArtifactFileSystem(),
} = {}) {
  const candidates = [
    normalizeString(env.MORPHEUS_NODE_HEADER_DIR),
    normalizeString(env.npm_config_nodedir)
      ? path.join(env.npm_config_nodedir, "include", "node")
      : null,
    path.resolve(path.dirname(execPath), "..", "include", "node"),
  ].filter(Boolean);
  const found = candidates.find((candidate) =>
    fsOps.existsSync(path.join(candidate, "node_api.h")),
  );
  if (!found) {
    throw new Error(
      "Unable to locate node_api.h for the Computer Use activation addon",
    );
  }
  return found;
}

function compileComputerUseActivationNativeAddon({
  env,
  fsOps = resolveInstalledArtifactFileSystem(),
  runCommand,
  sourcePath,
  targetPath,
}) {
  fsOps.mkdirSync(path.dirname(targetPath), { recursive: true, mode: 0o755 });
  const nodeHeaderDir = resolveNodeHeaderDirectory({ env, fsOps });
  const args = [
    "-x",
    "objective-c++",
    "-std=c++17",
    "-bundle",
    "-undefined",
    "dynamic_lookup",
    "-framework",
    "AppKit",
    "-framework",
    "ApplicationServices",
    "-I",
    nodeHeaderDir,
    "-DNODE_GYP_MODULE_NAME=computer_use_activation",
    sourcePath,
    "-o",
    targetPath,
  ];
  if (runCommand) {
    runCommand("clang++", args, { env });
  } else {
    run("clang++", args, { env });
  }
  fsOps.chmodSync(targetPath, 0o755);
}

function stageComputerUseHelperApp(
  plan,
  resourceRoot,
  {
    compileNativeHelper = compileComputerUseNativeHelper,
    fsOps = resolveInstalledArtifactFileSystem(),
    nativeSource,
    runCommand,
  } = {},
) {
  const helperAppRoot = path.join(
    resourceRoot,
    ...COMPUTER_USE_HELPER_APP_RELATIVE_PATH.split(path.sep),
  );
  const helperExecutable = path.join(
    resourceRoot,
    ...COMPUTER_USE_HELPER_EXECUTABLE_RELATIVE_PATH.split(path.sep),
  );
  const nativeHelperExecutable = path.join(
    resourceRoot,
    ...COMPUTER_USE_NATIVE_HELPER_EXECUTABLE_RELATIVE_PATH.split(path.sep),
  );
  const serverResourceDir = path.join(
    resourceRoot,
    ...COMPUTER_USE_HELPER_SERVER_RESOURCE_RELATIVE_PATH.split(path.sep),
  );
  const nativeBridgeSource =
    nativeSource ??
    plan.computerUseNativeScriptSourcePath ??
    path.join(plan.sourceAppDir, "electron", COMPUTER_USE_NATIVE_SCRIPT_FILE);

  fsOps.mkdirSync(path.dirname(helperExecutable), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.mkdirSync(serverResourceDir, { recursive: true, mode: 0o755 });
  fsOps.writeFileSync(
    path.join(helperAppRoot, "Contents", "Info.plist"),
    computerUseHelperInfoPlist(),
    { encoding: "utf8", mode: 0o644 },
  );
  fsOps.writeFileSync(
    path.join(helperAppRoot, "Contents", "PkgInfo"),
    "APPL????",
    { encoding: "ascii", mode: 0o644 },
  );
  compileNativeHelper({
    env: plan.commandEnv,
    fsOps,
    runCommand,
    sourcePath: nativeBridgeSource,
    targetPath: helperExecutable,
  });
  fsOps.copyFileSync(
    nativeBridgeSource,
    path.join(serverResourceDir, COMPUTER_USE_NATIVE_SCRIPT_FILE),
  );
  fsOps.chmodSync(
    path.join(serverResourceDir, COMPUTER_USE_NATIVE_SCRIPT_FILE),
    0o644,
  );
}

function compileComputerUseNativeHelper({
  env,
  fsOps = resolveInstalledArtifactFileSystem(),
  runCommand,
  sourcePath,
  targetPath,
}) {
  fsOps.mkdirSync(path.dirname(targetPath), { recursive: true, mode: 0o755 });
  const args = [
    sourcePath,
    "-O",
    "-framework",
    "AppKit",
    "-framework",
    "ApplicationServices",
    "-framework",
    "ScreenCaptureKit",
    "-framework",
    "Security",
    "-o",
    targetPath,
  ];
  if (runCommand) {
    runCommand("swiftc", args, { env });
  } else {
    run("swiftc", args, { env });
  }
  fsOps.chmodSync(targetPath, 0o755);
}

function computerUseHelperInfoPlist() {
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN"
  "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}</string>
  <key>CFBundleDisplayName</key>
  <string>${COMPUTER_USE_HELPER_APP_NAME}</string>
  <key>CFBundleExecutable</key>
  <string>${COMPUTER_USE_HELPER_APP_NAME}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>LSUIElement</key>
  <true/>
  <key>CFBundleShortVersionString</key>
  <string>0.0.0</string>
  <key>CFBundleVersion</key>
  <string>1</string>
  <key>NSScreenCaptureUsageDescription</key>
  <string>Morpheus Computer Use inspects the screen only when you ask a configured local tool to observe the desktop.</string>
  <key>NSAppleEventsUsageDescription</key>
  <string>Morpheus Computer Use may activate or inspect target applications at your request.</string>
</dict>
</plist>
`;
}

function packagedComputerUseMcpConfigToml() {
  return `[mcp_servers.computer_use]
command = "sh"
args = ["-c", "exec \\"$MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE\\" mcp-server"]
env_vars = ["MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE", "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH", "MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH"]
startup_timeout_sec = 5
tool_timeout_sec = 30
default_tools_approval_mode = "prompt"
`;
}

function materializeStableComputerUseHelperApp({
  fsOps = resolveInstalledArtifactFileSystem(),
  payloadElectronPath,
  runCommand,
  sourceAppPath,
  targetAppPath = COMPUTER_USE_STABLE_HELPER_APP_PATH,
} = {}) {
  if (!sourceAppPath || !targetAppPath) {
    return {
      status: "skipped",
      reason: "stable Computer Use helper source or target path is unavailable",
      sourceAppPath: sourceAppPath ?? null,
      targetAppPath: targetAppPath ?? null,
    };
  }
  if (!isComputerUseHelperBundle(sourceAppPath, fsOps)) {
    return {
      status: "skipped",
      reason: "source app is not the packaged Computer Use helper",
      sourceAppPath,
      targetAppPath,
    };
  }
  if (
    fsOps.existsSync(targetAppPath) &&
    !isComputerUseHelperBundle(targetAppPath, fsOps)
  ) {
    return {
      status: "skipped",
      reason: "target path already contains a different app bundle",
      sourceAppPath,
      targetAppPath,
    };
  }
  const targetExists = fsOps.existsSync(targetAppPath);
  if (targetExists && typeof runCommand !== "function") {
    throw new Error(
      "Updating or validating the stable Computer Use helper requires a command runner so its signature can be checked and the existing helper service can be stopped before replacement.",
    );
  }
  if (
    targetExists &&
    computerUseHelperAppsEquivalent(sourceAppPath, targetAppPath, fsOps) &&
    computerUseHelperPayloadMatches(
      targetAppPath,
      payloadElectronPath,
      fsOps,
    ) &&
    isStrictValidComputerUseHelperBundle(targetAppPath, runCommand)
  ) {
    return {
      status: "unchanged",
      reason: "stable Computer Use helper already matches packaged helper",
      sourceAppPath,
      targetAppPath,
    };
  }

  const targetParent = path.dirname(targetAppPath);
  fsOps.mkdirSync(targetParent, { recursive: true, mode: 0o755 });
  const operation = fsOps.existsSync(targetAppPath) ? "updated" : "installed";
  const suffix = `${process.pid}-${Date.now()}-${crypto.randomUUID()}`;
  const stagedPath = path.join(
    targetParent,
    `.${path.basename(targetAppPath)}.${suffix}.staged`,
  );
  const backupPath = path.join(
    targetParent,
    `.${path.basename(targetAppPath)}.${suffix}.previous`,
  );
  let installedStagedTarget = false;
  let backupCreated = false;
  try {
    fsOps.rmSync(stagedPath, { force: true, recursive: true });
    fsOps.rmSync(backupPath, { force: true, recursive: true });
    copyDirectorySync(sourceAppPath, stagedPath, fsOps);
    if (payloadElectronPath) {
      const stagedPayloadPath = path.join(
        stagedPath,
        COMPUTER_USE_HELPER_PAYLOAD_PATH_INSIDE_APP,
      );
      fsOps.mkdirSync(path.dirname(stagedPayloadPath), {
        recursive: true,
        mode: 0o755,
      });
      fsOps.writeFileSync(stagedPayloadPath, `${payloadElectronPath}\n`, {
        encoding: "utf8",
        mode: 0o644,
      });
    }
    normalizeRuntimeCapsuleTree(stagedPath, fsOps);
    if (runCommand) {
      signComputerUseHelperBundle({
        appPath: stagedPath,
        cwd: path.dirname(targetAppPath),
        runCommand,
      });
    }
    if (fsOps.existsSync(targetAppPath)) {
      runCommand(
        path.join(
          stagedPath,
          COMPUTER_USE_HELPER_EXECUTABLE_PATH_INSIDE_APP,
        ),
        ["service-shutdown", COMPUTER_USE_SERVICE_SOCKET_PATH],
        { cwd: path.dirname(targetAppPath) },
      );
      fsOps.renameSync(targetAppPath, backupPath);
      backupCreated = true;
    }
    fsOps.renameSync(stagedPath, targetAppPath);
    installedStagedTarget = true;
    if (runCommand) {
      verifyComputerUseHelperBundle({
        appPath: targetAppPath,
        cwd: path.dirname(targetAppPath),
        runCommand,
      });
    }
    try {
      fsOps.rmSync(backupPath, { force: true, recursive: true });
      backupCreated = false;
    } catch {
      // The replacement is already strict-valid. Preserve any remaining
      // backup instead of risking removal of the verified target.
    }
    return {
      status: operation,
      sourceAppPath,
      targetAppPath,
    };
  } catch (error) {
    const rollbackErrors = [];
    const attemptRollback = (label, operation) => {
      try {
        operation();
      } catch (rollbackError) {
        rollbackErrors.push(
          new Error(
            `${label}: ${
              rollbackError instanceof Error
                ? rollbackError.message
                : String(rollbackError)
            }`,
            { cause: rollbackError },
          ),
        );
      }
    };
    if (installedStagedTarget) {
      attemptRollback("failed to remove invalid replacement helper", () => {
        fsOps.rmSync(targetAppPath, { force: true, recursive: true });
      });
    }
    attemptRollback("failed to clean staged helper", () => {
      fsOps.rmSync(stagedPath, { force: true, recursive: true });
    });
    if (backupCreated && !fsOps.existsSync(targetAppPath)) {
      attemptRollback("failed to restore previous helper", () => {
        fsOps.renameSync(backupPath, targetAppPath);
        backupCreated = false;
      });
    }
    if (rollbackErrors.length > 0) {
      const primaryMessage =
        error instanceof Error ? error.message : String(error);
      const rollbackMessage = rollbackErrors
        .map((rollbackError) => rollbackError.message)
        .join("; ");
      const combinedError = new Error(
        `${primaryMessage}; rollback incomplete: ${rollbackMessage}`,
        { cause: error },
      );
      combinedError.rollbackErrors = rollbackErrors;
      throw combinedError;
    }
    throw error;
  }
}

function computerUseHelperPayloadMatches(
  targetAppPath,
  payloadElectronPath,
  fsOps,
) {
  if (!payloadElectronPath) {
    return true;
  }
  try {
    return (
      fsOps
        .readFileSync(
          path.join(
            targetAppPath,
            COMPUTER_USE_HELPER_PAYLOAD_PATH_INSIDE_APP,
          ),
          "utf8",
        )
        .trim() === payloadElectronPath
    );
  } catch {
    return false;
  }
}

function isStrictValidComputerUseHelperBundle(appPath, runCommand) {
  try {
    verifyComputerUseHelperBundle({
      appPath,
      cwd: path.dirname(appPath),
      runCommand,
    });
    return true;
  } catch {
    return false;
  }
}

function copyDirectorySync(source, target, fsOps) {
  if (typeof fsOps.cpSync === "function") {
    fsOps.cpSync(source, target, {
      recursive: true,
      force: false,
      errorOnExist: true,
    });
    return;
  }
  fsOps.mkdirSync(target, { recursive: true, mode: 0o755 });
  for (const child of fsOps.readdirSync(source, { withFileTypes: true })) {
    const sourceChild = path.join(source, child.name);
    const targetChild = path.join(target, child.name);
    if (child.isDirectory()) {
      copyDirectorySync(sourceChild, targetChild, fsOps);
      continue;
    }
    if (child.isSymbolicLink()) {
      fsOps.symlinkSync(fsOps.readlinkSync(sourceChild), targetChild);
      continue;
    }
    fsOps.copyFileSync(sourceChild, targetChild);
    fsOps.chmodSync(targetChild, fsOps.statSync(sourceChild).mode & 0o777);
  }
}

function isComputerUseHelperBundle(
  appPath,
  fsOps = resolveInstalledArtifactFileSystem(),
) {
  try {
    const plist = fsOps.readFileSync(
      path.join(appPath, "Contents", "Info.plist"),
      "utf8",
    );
    return plist.includes(
      `<string>${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}</string>`,
    );
  } catch {
    return false;
  }
}

function computerUseHelperAppsEquivalent(sourceAppPath, targetAppPath, fsOps) {
  const sourceManifest = computerUseHelperEquivalenceManifest(
    sourceAppPath,
    fsOps,
  );
  if (!sourceManifest) {
    return false;
  }
  const targetManifest = computerUseHelperEquivalenceManifest(
    targetAppPath,
    fsOps,
  );
  if (!targetManifest) {
    return false;
  }
  return JSON.stringify(sourceManifest) === JSON.stringify(targetManifest);
}

function computerUseHelperEquivalenceManifest(appPath, fsOps) {
  try {
    const entries = [];
    collectComputerUseHelperEquivalenceEntries(appPath, "", entries, fsOps);
    entries.sort((left, right) => left.path.localeCompare(right.path));
    return entries;
  } catch {
    return null;
  }
}

function collectComputerUseHelperEquivalenceEntries(
  absolutePath,
  relativePath,
  entries,
  fsOps,
) {
  if (
    relativePath &&
    shouldIgnoreComputerUseHelperEquivalencePath(relativePath)
  ) {
    return;
  }
  const metadata = fsOps.lstatSync(absolutePath);
  if (metadata.isDirectory()) {
    if (relativePath) {
      entries.push({
        path: normalizeManifestPath(relativePath),
        type: "directory",
      });
    }
    for (const child of fsOps.readdirSync(absolutePath, {
      withFileTypes: true,
    })) {
      const childRelativePath = relativePath
        ? path.join(relativePath, child.name)
        : child.name;
      collectComputerUseHelperEquivalenceEntries(
        path.join(absolutePath, child.name),
        childRelativePath,
        entries,
        fsOps,
      );
    }
    return;
  }
  if (metadata.isSymbolicLink()) {
    entries.push({
      path: normalizeManifestPath(relativePath),
      target: fsOps.readlinkSync(absolutePath),
      type: "symlink",
    });
    return;
  }
  if (!metadata.isFile()) {
    throw new Error(
      `Unsupported Computer Use helper bundle entry: ${absolutePath}`,
    );
  }
  entries.push({
    executable: (metadata.mode & 0o111) !== 0,
    hash: computerUseHelperEquivalenceFileHash(
      absolutePath,
      relativePath,
      fsOps,
    ),
    path: normalizeManifestPath(relativePath),
    type: "file",
  });
}

function computerUseHelperEquivalenceFileHash(
  absolutePath,
  relativePath,
  fsOps,
) {
  const content = fsOps.readFileSync(absolutePath);
  const normalizedContent =
    relativePath === COMPUTER_USE_HELPER_EXECUTABLE_PATH_INSIDE_APP
      ? normalizeMachOCodeSignatureForHash(content)
      : null;
  return crypto
    .createHash("sha256")
    .update(normalizedContent ?? content)
    .digest("hex");
}

function normalizeMachOCodeSignatureForHash(content) {
  if (!Buffer.isBuffer(content) || content.length < 4) {
    return null;
  }
  const slices = parseMachOSlices(content);
  if (!slices) {
    return null;
  }
  const ignoredRanges = [];
  const normalized = Buffer.from(content);
  let normalizedAnySlice = false;
  for (const slice of slices) {
    if (!normalizeMachOSliceCodeSignature(normalized, slice, ignoredRanges)) {
      continue;
    }
    normalizedAnySlice = true;
  }
  if (!normalizedAnySlice) {
    return null;
  }
  ignoredRanges.sort((left, right) => left.start - right.start);
  if (slices.some((slice) => slice.fatArchIdentity)) {
    return canonicalFatMachOContentForHash(normalized, slices, ignoredRanges);
  }
  return contentWithoutIgnoredRanges(normalized, ignoredRanges);
}

function canonicalFatMachOContentForHash(content, slices, ignoredRanges) {
  const canonicalChunks = [Buffer.from("morpheus-fat-macho-v1\0")];
  for (const slice of slices) {
    const sliceContent = contentWithoutIgnoredRanges(
      content.subarray(slice.offset, slice.offset + slice.size),
      ignoredRanges
        .filter(
          (range) =>
            range.start >= slice.offset &&
            range.end <= slice.offset + slice.size,
        )
        .map((range) => ({
          start: range.start - slice.offset,
          end: range.end - slice.offset,
        })),
    );
    const sliceHash = crypto.createHash("sha256").update(sliceContent).digest();
    const sliceHeader = Buffer.alloc(8);
    sliceHeader.writeUInt32BE(slice.fatArchIdentity.length, 0);
    sliceHeader.writeUInt32BE(sliceContent.length, 4);
    canonicalChunks.push(sliceHeader, slice.fatArchIdentity, sliceHash);
  }
  return Buffer.concat(canonicalChunks);
}

function contentWithoutIgnoredRanges(content, ignoredRanges) {
  const hashChunks = [];
  let cursor = 0;
  for (const range of ignoredRanges) {
    const start = Math.max(cursor, Math.min(range.start, content.length));
    const end = Math.max(start, Math.min(range.end, content.length));
    if (cursor < start) {
      hashChunks.push(content.subarray(cursor, start));
    }
    cursor = end;
  }
  if (cursor < content.length) {
    hashChunks.push(content.subarray(cursor));
  }
  return Buffer.concat(hashChunks);
}

function parseMachOSlices(content) {
  const magic = content.readUInt32BE(0);
  if (magic === 0xcafebabe || magic === 0xcafebabf) {
    return parseFatMachOSlices(content, magic === 0xcafebabf);
  }
  const header = parseMachOHeader(content, 0, content.length);
  return header ? [{ offset: 0, size: content.length, header }] : null;
}

function parseFatMachOSlices(content, isFat64) {
  if (content.length < 8) {
    return null;
  }
  const sliceCount = content.readUInt32BE(4);
  const archSize = isFat64 ? 32 : 20;
  const headerSize = 8 + sliceCount * archSize;
  if (sliceCount === 0 || sliceCount > 128 || headerSize > content.length) {
    return null;
  }
  const slices = [];
  for (let index = 0; index < sliceCount; index += 1) {
    const archOffset = 8 + index * archSize;
    const sliceOffset = readMachOUnsignedBigEndian(
      content,
      archOffset + 8,
      isFat64,
    );
    const sliceSize = readMachOUnsignedBigEndian(
      content,
      archOffset + (isFat64 ? 16 : 12),
      isFat64,
    );
    if (
      !Number.isSafeInteger(sliceOffset) ||
      !Number.isSafeInteger(sliceSize) ||
      sliceOffset < headerSize ||
      sliceSize <= 0 ||
      sliceOffset + sliceSize > content.length
    ) {
      return null;
    }
    const header = parseMachOHeader(content, sliceOffset, sliceSize);
    if (!header) {
      return null;
    }
    slices.push({
      fatArchIdentity: fatMachOArchIdentity(content, archOffset, isFat64),
      offset: sliceOffset,
      size: sliceSize,
      header,
    });
  }
  return slices;
}

function fatMachOArchIdentity(content, archOffset, isFat64) {
  const cputype = content.subarray(archOffset, archOffset + 4);
  const cpusubtype = content.subarray(archOffset + 4, archOffset + 8);
  const align = content.subarray(
    archOffset + (isFat64 ? 24 : 16),
    archOffset + (isFat64 ? 28 : 20),
  );
  const reserved = isFat64
    ? content.subarray(archOffset + 28, archOffset + 32)
    : Buffer.alloc(0);
  return Buffer.concat([cputype, cpusubtype, align, reserved]);
}

function readMachOUnsignedBigEndian(content, offset, is64Bit) {
  if (!is64Bit) {
    return content.readUInt32BE(offset);
  }
  const value = content.readBigUInt64BE(offset);
  return value <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(value) : Infinity;
}

function parseMachOHeader(content, offset, size) {
  if (offset < 0 || size < 32 || offset + size > content.length) {
    return null;
  }
  const magic = content.readUInt32LE(offset);
  const bigEndianMagic = content.readUInt32BE(offset);
  let littleEndian = true;
  let is64Bit = false;
  if (magic === 0xfeedface) {
    is64Bit = false;
  } else if (magic === 0xfeedfacf) {
    is64Bit = true;
  } else if (bigEndianMagic === 0xfeedface) {
    littleEndian = false;
    is64Bit = false;
  } else if (bigEndianMagic === 0xfeedfacf) {
    littleEndian = false;
    is64Bit = true;
  } else {
    return null;
  }
  const headerSize = is64Bit ? 32 : 28;
  if (size < headerSize) {
    return null;
  }
  const readUInt32 = littleEndian
    ? Buffer.prototype.readUInt32LE
    : Buffer.prototype.readUInt32BE;
  const commandCount = readUInt32.call(content, offset + 16);
  const commandsSize = readUInt32.call(content, offset + 20);
  if (
    commandCount > 2048 ||
    commandsSize > size - headerSize ||
    headerSize + commandsSize > size
  ) {
    return null;
  }
  return {
    commandCount,
    commandsOffset: offset + headerSize,
    commandsEnd: offset + headerSize + commandsSize,
    littleEndian,
    offset,
    size,
  };
}

function normalizeMachOSliceCodeSignature(content, slice, ignoredRanges) {
  const readUInt32 = slice.header.littleEndian
    ? Buffer.prototype.readUInt32LE
    : Buffer.prototype.readUInt32BE;
  const writeUInt32 = slice.header.littleEndian
    ? Buffer.prototype.writeUInt32LE
    : Buffer.prototype.writeUInt32BE;
  const linkeditSegments = [];
  const codeSignatureRanges = [];
  let commandOffset = slice.header.commandsOffset;
  let normalized = false;
  for (let index = 0; index < slice.header.commandCount; index += 1) {
    if (commandOffset + 8 > slice.header.commandsEnd) {
      return normalized;
    }
    const command = readUInt32.call(content, commandOffset);
    const commandSize = readUInt32.call(content, commandOffset + 4);
    if (
      commandSize < 8 ||
      commandOffset + commandSize > slice.header.commandsEnd
    ) {
      return normalized;
    }
    if ((command === 0x1 || command === 0x19) && commandSize >= 56) {
      const segment = parseMachOLinkeditSegment(
        content,
        commandOffset,
        command,
        slice.header.littleEndian,
      );
      if (segment) {
        linkeditSegments.push(segment);
      }
    } else if (command === 0x1d && commandSize >= 16) {
      const dataOffset = readUInt32.call(content, commandOffset + 8);
      const dataSize = readUInt32.call(content, commandOffset + 12);
      const absoluteDataOffset = slice.offset + dataOffset;
      if (
        dataSize > 0 &&
        dataOffset >= 0 &&
        dataOffset + dataSize <= slice.size &&
        absoluteDataOffset >= slice.offset &&
        absoluteDataOffset + dataSize <= slice.offset + slice.size
      ) {
        ignoredRanges.push({
          start: absoluteDataOffset,
          end: absoluteDataOffset + dataSize,
        });
        codeSignatureRanges.push({
          dataOffset,
          dataSize,
        });
        writeUInt32.call(content, 0, commandOffset + 8);
        writeUInt32.call(content, 0, commandOffset + 12);
        normalized = true;
      }
    }
    commandOffset += commandSize;
  }
  for (const segment of linkeditSegments) {
    normalizeMachOLinkeditSegmentForCodeSignature(
      content,
      segment,
      codeSignatureRanges,
    );
  }
  return normalized;
}

function parseMachOLinkeditSegment(
  content,
  commandOffset,
  command,
  littleEndian,
) {
  const segmentName = content
    .subarray(commandOffset + 8, commandOffset + 24)
    .toString("ascii")
    .replace(/\0.*$/u, "");
  if (segmentName !== "__LINKEDIT") {
    return null;
  }
  const is64Bit = command === 0x19;
  const readUInt32 = littleEndian
    ? Buffer.prototype.readUInt32LE
    : Buffer.prototype.readUInt32BE;
  const readBigUInt64 = littleEndian
    ? Buffer.prototype.readBigUInt64LE
    : Buffer.prototype.readBigUInt64BE;
  if (!is64Bit) {
    return {
      fileOffset: readUInt32.call(content, commandOffset + 32),
      fileSizeOffset: commandOffset + 36,
      fileSize: readUInt32.call(content, commandOffset + 36),
      is64Bit,
      littleEndian,
      vmSizeOffset: commandOffset + 28,
    };
  }
  const fileOffset = readBigUInt64.call(content, commandOffset + 40);
  const fileSize = readBigUInt64.call(content, commandOffset + 48);
  if (
    fileOffset > BigInt(Number.MAX_SAFE_INTEGER) ||
    fileSize > BigInt(Number.MAX_SAFE_INTEGER)
  ) {
    return null;
  }
  return {
    fileOffset: Number(fileOffset),
    fileSizeOffset: commandOffset + 48,
    fileSize: Number(fileSize),
    is64Bit,
    littleEndian,
    vmSizeOffset: commandOffset + 32,
  };
}

function normalizeMachOLinkeditSegmentForCodeSignature(
  content,
  segment,
  codeSignatureRanges,
) {
  let normalizedSize = segment.fileSize;
  for (const range of codeSignatureRanges) {
    if (
      range.dataOffset >= segment.fileOffset &&
      range.dataOffset + range.dataSize === segment.fileOffset + normalizedSize
    ) {
      normalizedSize = range.dataOffset - segment.fileOffset;
    }
  }
  if (normalizedSize === segment.fileSize || normalizedSize < 0) {
    return;
  }
  if (segment.is64Bit) {
    const value = BigInt(normalizedSize);
    if (segment.littleEndian) {
      content.writeBigUInt64LE(value, segment.fileSizeOffset);
      content.writeBigUInt64LE(value, segment.vmSizeOffset);
    } else {
      content.writeBigUInt64BE(value, segment.fileSizeOffset);
      content.writeBigUInt64BE(value, segment.vmSizeOffset);
    }
    return;
  }
  if (segment.littleEndian) {
    content.writeUInt32LE(normalizedSize, segment.fileSizeOffset);
    content.writeUInt32LE(normalizedSize, segment.vmSizeOffset);
  } else {
    content.writeUInt32BE(normalizedSize, segment.fileSizeOffset);
    content.writeUInt32BE(normalizedSize, segment.vmSizeOffset);
  }
}

function shouldIgnoreComputerUseHelperEquivalencePath(relativePath) {
  return (
    relativePath === COMPUTER_USE_HELPER_PAYLOAD_PATH_INSIDE_APP ||
    relativePath === COMPUTER_USE_HELPER_CODE_SIGNATURE_DIR_INSIDE_APP ||
    relativePath.startsWith(
      `${COMPUTER_USE_HELPER_CODE_SIGNATURE_DIR_INSIDE_APP}${path.sep}`,
    )
  );
}

function normalizeManifestPath(relativePath) {
  return relativePath.split(path.sep).join("/");
}

function normalizeRuntimeCapsuleTree(
  root,
  fsOps = resolveInstalledArtifactFileSystem(),
) {
  const metadata = fsOps.lstatSync(root);
  if (!metadata.isDirectory()) {
    throw new Error(`Runtime Capsule root is not a directory: ${root}`);
  }
  fsOps.chmodSync(root, 0o755);
  for (const child of fsOps.readdirSync(root, { withFileTypes: true })) {
    const childPath = path.join(root, child.name);
    const childMetadata = fsOps.lstatSync(childPath);
    if (childMetadata.isSymbolicLink()) {
      continue;
    }
    if (childMetadata.isDirectory()) {
      normalizeRuntimeCapsuleTree(childPath, fsOps);
      continue;
    }
    if (!childMetadata.isFile()) {
      throw new Error(`Unsupported Runtime Capsule entry: ${childPath}`);
    }
    if (childMetadata.nlink !== 1) {
      throw new Error(
        `Runtime Capsule file must not be a hard link: ${childPath}`,
      );
    }
    fsOps.chmodSync(
      childPath,
      (childMetadata.mode & 0o111) !== 0 ? 0o755 : 0o644,
    );
  }
}

function clearExtendedAttributes(root, { runCommand }) {
  runCommand("xattr", ["-cr", root], { cwd: path.dirname(root) });
}

function assertPlan(plan, fsOps = resolveInstalledArtifactFileSystem()) {
  for (const [label, targetPath, type] of [
    ["source app", plan?.sourceAppDir, "directory"],
    ["codex-rs", plan?.codexRsDir, "directory"],
    ["runtime launcher state root", plan?.stateRoot, "path"],
  ]) {
    if (typeof targetPath !== "string" || !targetPath) {
      throw new Error(`Missing ${label} path`);
    }
    if (type === "path") {
      continue;
    }
    const metadata = fsOps.statSync(targetPath);
    if (type === "directory" && !metadata.isDirectory()) {
      throw new Error(`Expected ${label} to be a directory: ${targetPath}`);
    }
  }
}

function resolveRuntimeLauncherStateRoot(env = process.env) {
  const configured =
    normalizeString(env.RUNTIME_CAPSULE_LAUNCHER_HOME) ??
    normalizeString(env.MORPHEUS_RUNTIME_LAUNCHER_HOME);
  if (configured) {
    return path.resolve(configured);
  }
  const morpheusHome =
    normalizeString(env.MORPHEUS_HOME) ??
    (normalizeString(env.HOME)
      ? path.join(path.resolve(env.HOME), ".morpheus")
      : null);
  return morpheusHome
    ? path.join(morpheusHome, "runtime-launcher")
    : path.join(os.tmpdir(), "morpheus-runtime-launcher");
}

function resolveInstalledArtifactUpdatePlanInWorker(options = {}) {
  const env = options.env ?? { ...process.env };
  const commandEnv = {
    ...(options.commandEnv ??
      buildDesktopEnvironment(env, options.desktopEnvironmentOptions)),
  };
  return runInstalledArtifactWorker(
    "resolvePlan",
    {
      commandEnv,
      env,
      platform: options.platform ?? process.platform,
      resourcesPath: options.resourcesPath ?? currentResourcesPath(),
      workspace: options.workspace,
      ...(Object.hasOwn(options, "isPackaged")
        ? { isPackaged: options.isPackaged }
        : {}),
    },
    options.workerOptions,
  );
}

function updateInstalledArtifactsInWorker(plan, options = {}) {
  const workerOptions = {
    ...(options.workerOptions ?? {}),
  };
  if (!workerOptions.workerSourceDirectory) {
    const sourceWorkerDirectory = resolveSourceWorkerDirectoryForUpdate(
      plan,
      workerOptions,
    );
    if (sourceWorkerDirectory) {
      workerOptions.workerSourceDirectory = sourceWorkerDirectory;
    }
  }
  return runInstalledArtifactWorker("update", { plan }, workerOptions);
}

function resolveSourceWorkerDirectoryForUpdate(plan, options = {}) {
  const sourceAppDir = normalizeString(plan?.sourceAppDir);
  if (!sourceAppDir) {
    return null;
  }
  const sourceDirectory = path.join(sourceAppDir, "electron");
  const sourceFsOps = options.sourceFsOps ?? fs;
  for (const fileName of WORKER_FILES) {
    try {
      if (
        !sourceFsOps.statSync(path.join(sourceDirectory, fileName)).isFile()
      ) {
        return null;
      }
    } catch {
      return null;
    }
  }
  return sourceDirectory;
}

function runInstalledArtifactWorker(operation, payload, options = {}) {
  const WorkerClass = options.Worker ?? Worker;
  const workerPath =
    options.workerPath ??
    path.join(
      materializeInstalledArtifactWorkerBundle(options),
      "installedArtifactUpdateWorker.cjs",
    );
  return new Promise((resolve, reject) => {
    const worker = new WorkerClass(workerPath, {
      workerData: { operation, payload },
    });
    let settled = false;
    const settle = (callback, value) => {
      if (!settled) {
        settled = true;
        callback(value);
      }
    };
    worker.once("message", (message) => {
      if (message?.ok) {
        settle(resolve, message.result);
      } else {
        settle(
          reject,
          new Error(message?.error?.message ?? "Artifact worker failed"),
        );
      }
    });
    worker.once("error", (error) => settle(reject, error));
    worker.once("exit", (code) => {
      if (code !== 0) {
        settle(reject, new Error(`Artifact worker exited with code ${code}`));
      } else if (!settled) {
        settle(reject, new Error("Artifact worker exited without a result"));
      }
    });
  });
}

function materializeInstalledArtifactWorkerBundle(options = {}) {
  const sourceDirectory = options.workerSourceDirectory ?? __dirname;
  if (workerBundlePath && workerBundleSourceDirectory === sourceDirectory) {
    return workerBundlePath;
  }
  const sourceFsOps = options.sourceFsOps ?? fs;
  const destinationFsOps =
    options.destinationFsOps ?? resolveInstalledArtifactFileSystem(options);
  const bundlePath = destinationFsOps.mkdtempSync(
    path.join(os.tmpdir(), "morpheus-artifact-worker-"),
  );
  try {
    for (const fileName of WORKER_FILES) {
      const contents = sourceFsOps.readFileSync(
        path.join(sourceDirectory, fileName),
      );
      destinationFsOps.writeFileSync(
        path.join(bundlePath, fileName),
        contents,
        { mode: 0o600 },
      );
    }
  } catch (error) {
    let failure = error;
    try {
      destinationFsOps.rmSync(bundlePath, {
        force: true,
        recursive: true,
      });
    } catch (cleanupError) {
      failure = attachCleanupFailure(error, cleanupError);
    }
    throw failure;
  }
  workerBundlePath = bundlePath;
  workerBundleSourceDirectory = sourceDirectory;
  process.once("exit", () => {
    try {
      destinationFsOps.rmSync(bundlePath, { force: true, recursive: true });
    } catch {}
  });
  return bundlePath;
}

async function removeInstalledArtifactTree(targetPath, options = {}) {
  const fsOps = resolveInstalledArtifactFileSystem(options);
  const removeOptions = { force: true, recursive: true };
  if (typeof fsOps.promises?.rm === "function") {
    await fsOps.promises.rm(targetPath, removeOptions);
    return;
  }
  if (typeof fsOps.rm === "function") {
    await new Promise((resolve, reject) => {
      fsOps.rm(targetPath, removeOptions, (error) => {
        if (error) {
          reject(error);
        } else {
          resolve();
        }
      });
    });
    return;
  }
  fsOps.rmSync(targetPath, removeOptions);
}

function attachCleanupFailure(error, cleanupError) {
  const primaryError =
    error instanceof Error ? error : new Error(String(error));
  const cleanupMessage =
    cleanupError instanceof Error ? cleanupError.message : String(cleanupError);
  primaryError.message = `${primaryError.message}; Runtime Capsule cleanup also failed: ${cleanupMessage}`;
  Object.defineProperty(primaryError, "cleanupError", {
    configurable: true,
    enumerable: false,
    value: cleanupError,
  });
  return primaryError;
}

function run(command, args, options = {}) {
  const result = (options.spawnSync ?? spawnSync)(command, args, {
    cwd: options.cwd,
    encoding: "utf8",
    env: options.env,
    stdio: options.stdio ?? "pipe",
  });
  assertSuccessfulSpawn(result, `${command} ${args.join(" ")}`);
  return result.stdout ?? "";
}

function capture(command, args, options = {}) {
  return run(command, args, { ...options, stdio: "pipe" });
}

function assertSuccessfulSpawn(result, label) {
  if (result?.error) {
    throw result.error;
  }
  if (result?.status !== 0) {
    const stderr = normalizeString(result?.stderr);
    throw new Error(
      `${label} exited with ${String(result?.status)}${stderr ? `: ${stderr}` : ""}`,
    );
  }
}

function validateActivationId(value) {
  if (
    typeof value !== "string" ||
    value.length === 0 ||
    value.length > 96 ||
    !/^[A-Za-z0-9_.-]+$/.test(value)
  ) {
    throw new Error(`Invalid Runtime Capsule activation id: ${String(value)}`);
  }
}

function normalizeString(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function currentResourcesPath() {
  return typeof process.resourcesPath === "string"
    ? process.resourcesPath
    : null;
}

module.exports = {
  APP_NAME,
  COMPUTER_USE_NATIVE_RESOURCE_RELATIVE_PATH,
  COMPUTER_USE_ACTIVATION_NATIVE_MODULE_FILE,
  COMPUTER_USE_ACTIVATION_NATIVE_SOURCE_FILE,
  COMPUTER_USE_NATIVE_HELPER_EXECUTABLE_RELATIVE_PATH,
  COMPUTER_USE_NATIVE_SCRIPT_FILE,
  COMPUTER_USE_HELPER_APP_NAME,
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
  COMPUTER_USE_HELPER_EXECUTABLE_RELATIVE_PATH,
  COMPUTER_USE_HELPER_RESOURCE_DIR_NAME,
  COMPUTER_USE_STABLE_HELPER_APP_PATH,
  COMPUTER_USE_PACKAGED_MCP_CONFIG_RELATIVE_PATH,
  GENERATED_SOURCE_DIR_NAMES,
  PAYLOAD_EXECUTABLE_RELATIVE_PATH,
  PAYLOAD_RELATIVE_PATH,
  clearExtendedAttributes,
  compileComputerUseActivationNativeAddon,
  materializeInstalledArtifactWorkerBundle,
  materializeStableComputerUseHelperApp,
  normalizeRuntimeCapsuleTree,
  removeInstalledArtifactTree,
  resolveCargoTargetDirectory,
  resolveInstalledArtifactFileSystem,
  resolveInstalledArtifactUpdatePlan,
  resolveInstalledArtifactUpdatePlanInWorker,
  resolveNodeHeaderDirectory,
  resolveRuntimeLauncherStateRoot,
  runInstalledArtifactWorker,
  stageComputerUseHelperApp,
  stagePayloadResources,
  signComputerUseHelperBundle,
  signRuntimeBundleWithComputerUseHelper,
  updateInstalledArtifacts,
  updateInstalledArtifactsInWorker,
  verifyComputerUseHelperBundle,
  verifyRuntimeBundleWithComputerUseHelper,
};
