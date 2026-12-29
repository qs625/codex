"use strict";

const { errorMessage } = require("./errorMessage.cjs");
const { nullableTrimmed: normalizeString } = require("./textNormalize.cjs");

const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const {
  resolveRuntimeLauncherStateRoot,
} = require("./runtimeLauncher.cjs");

const APP_NAME = "Root Worker Runtime";
const PAYLOAD_RELATIVE_PATH = path.join("payload", `${APP_NAME}.app`);
const PAYLOAD_EXECUTABLE_RELATIVE_PATH = path.join(
  PAYLOAD_RELATIVE_PATH,
  "Contents",
  "MacOS",
  APP_NAME,
);
const COMPUTER_USE_NATIVE_SCRIPT_FILE = "computerUseMacNative.swift";
const COMPUTER_USE_HELPER_APP_NAME = "Root Worker Computer Use";
const COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER =
  "com.openai.root-worker-prototype.computer-use.dev";
const COMPUTER_USE_HELPER_IDENTIFIER_REQUIREMENT = `=identifier "${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"`;
const COMPUTER_USE_STABLE_HELPER_APP_PATH = path.join(
  "/Applications",
  `${COMPUTER_USE_HELPER_APP_NAME}.app`,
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
const CODESIGN_IDENTITY_ENV = "MORPHEUS_CODESIGN_IDENTITY";

function normalizeCodesignIdentity(identity) {
  if (typeof identity !== "string") {
    return "-";
  }
  const normalized = identity.trim();
  return normalized.length > 0 ? normalized : "-";
}

function resolveCodesignIdentity(env = process.env) {
  return normalizeCodesignIdentity(env?.[CODESIGN_IDENTITY_ENV]);
}

function assertNotAdhocSigned(codesignDvvOutput) {
  const output =
    typeof codesignDvvOutput === "string" ? codesignDvvOutput : "";
  if (
    /(?:^|\s)flags=[^\r\n]*\badhoc\b/i.test(output) ||
    /(?:^|\s)Signature=adhoc\b/i.test(output)
  ) {
    throw new Error(
      "Refusing adhoc-signed bundle: codesign -dvv reported an adhoc signature",
    );
  }
  if (!/(?:^|\r?\n)\s*Authority=\S+/m.test(output)) {
    throw new Error(
      "Refusing bundle without a signing Authority: codesign -dvv did not report Authority=",
    );
  }
  return output;
}

function codesignOutputText(result) {
  if (typeof result === "string") {
    return result;
  }
  if (result && typeof result === "object") {
    return `${result.stdout ?? ""}${result.stderr ?? ""}`;
  }
  return "";
}

function assertSignedBundle({
  appPath,
  cwd = path.dirname(appPath),
  runCommand,
}) {
  runCommand(
    "codesign",
    ["--verify", "--deep", "--strict", appPath],
    { cwd },
  );
  const dvvOutput = codesignOutputText(
    runCommand("codesign", ["-dvv", appPath], {
      cwd,
      capture: true,
      captureStderr: true,
    }),
  );
  assertNotAdhocSigned(dvvOutput);
  return dvvOutput;
}

function signBundle({
  appPath,
  identity = "-",
  cwd = path.dirname(appPath),
  deep = false,
  extraArgs = [],
  runCommand,
}) {
  const resolvedIdentity = normalizeCodesignIdentity(identity);
  runCommand(
    "codesign",
    [
      "--force",
      ...(deep ? ["--deep"] : []),
      "--sign",
      resolvedIdentity,
      ...extraArgs,
      appPath,
    ],
    { cwd },
  );
  if (resolvedIdentity !== "-") {
    assertSignedBundle({ appPath, cwd, runCommand });
  }
}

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
  identity = "-",
  runCommand,
}) {
  signBundle({
    appPath,
    cwd,
    identity,
    extraArgs: ["--identifier", COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER],
    runCommand,
  });
  verifyComputerUseHelperBundle({ appPath, cwd, runCommand });
}

function signRuntimeBundleWithComputerUseHelper({
  helperAppPath,
  outerAppPath,
  cwd = path.dirname(outerAppPath),
  identity = "-",
  runCommand,
}) {
  signComputerUseHelperBundle({
    appPath: helperAppPath,
    cwd,
    identity,
    runCommand,
  });
  signBundle({
    appPath: outerAppPath,
    cwd,
    identity,
    deep: true,
    runCommand,
  });
  verifySignedRuntimeBundle({ helperAppPath, outerAppPath, cwd, runCommand });
}

function verifyRuntimeBundleWithComputerUseHelper({
  helperAppPath,
  outerAppPath,
  cwd = path.dirname(outerAppPath),
  identity,
  requireSigned =
    identity !== undefined && normalizeCodesignIdentity(identity) !== "-",
  runCommand,
}) {
  return verifySignedRuntimeBundle({
    helperAppPath,
    outerAppPath,
    cwd,
    requireSigned,
    runCommand,
  });
}

function verifySignedRuntimeBundle({
  helperAppPath,
  outerAppPath,
  cwd = path.dirname(outerAppPath),
  requireSigned = false,
  runCommand,
}) {
  verifyComputerUseHelperBundle({
    appPath: helperAppPath,
    cwd,
    runCommand,
  });
  if (requireSigned) {
    const helperDvvOutput = codesignOutputText(
      runCommand("codesign", ["-dvv", helperAppPath], {
        cwd,
        capture: true,
        captureStderr: true,
      }),
    );
    assertNotAdhocSigned(helperDvvOutput);
    // Return the codesign -dvv outputs so callers that need the signing
    // authorities do not have to run codesign a second time.
    const outerDvvOutput = assertSignedBundle({
      appPath: outerAppPath,
      cwd,
      runCommand,
    });
    return { helperDvvOutput, outerDvvOutput };
  }
  runCommand(
    "codesign",
    ["--verify", "--deep", "--strict", outerAppPath],
    { cwd },
  );
  return { helperDvvOutput: "", outerDvvOutput: "" };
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
      `Failed to load Electron original-fs for Runtime Capsule filesystem operations: ${errorMessage(error)}`,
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

function stagePayloadResources(plan, resourceRoot, options = {}) {
  const stageOptions = normalizeStagePayloadResourcesOptions(options);
  const {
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
  fsOps.mkdirSync(path.dirname(defaultConfigTarget), {
    recursive: true,
    mode: 0o755,
  });
  fsOps.copyFileSync(plan.appServerBinaryPath, appServerTarget);
  fsOps.chmodSync(appServerTarget, 0o755);
  fsOps.copyFileSync(plan.defaultCompactPromptSourcePath, compactTarget);
  fsOps.chmodSync(compactTarget, 0o644);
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
      fsOps: options,
      runCommand: null,
    };
  }
  return {
    compileNativeHelper:
      options.compileNativeHelper ?? compileComputerUseNativeHelper,
    fsOps: options.fsOps ?? resolveInstalledArtifactFileSystem(),
    runCommand: options.runCommand ?? null,
  };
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
  const nativeBridgeSource =
    nativeSource ??
    plan.computerUseNativeScriptSourcePath ??
    path.join(plan.sourceAppDir, "electron", COMPUTER_USE_NATIVE_SCRIPT_FILE);

  fsOps.mkdirSync(path.dirname(helperExecutable), {
    recursive: true,
    mode: 0o755,
  });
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
    runSyncCommand("swiftc", args, { env });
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
url = "http://127.0.0.1:1/mcp"
bearer_token_env_var = "MORPHEUS_COMPUTER_USE_HTTP_BEARER_TOKEN"
startup_timeout_sec = 5
tool_timeout_sec = 30
default_tools_approval_mode = "prompt"
`;
}

function materializeStableComputerUseHelperApp({
  fsOps = resolveInstalledArtifactFileSystem(),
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
      "Updating or validating the stable Computer Use helper requires a command runner so its signature can be checked before replacement.",
    );
  }
  if (
    targetExists &&
    computerUseHelperAppsEquivalent(sourceAppPath, targetAppPath, fsOps) &&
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
    normalizeRuntimeCapsuleTree(stagedPath, fsOps);
    if (runCommand) {
      signComputerUseHelperBundle({
        appPath: stagedPath,
        cwd: path.dirname(targetAppPath),
        runCommand,
      });
    }
    if (fsOps.existsSync(targetAppPath)) {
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
            `${label}: ${errorMessage(rollbackError)}`,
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
        errorMessage(error);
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

function runSyncCommand(command, args, options = {}) {
  const result = (options.spawnSync ?? spawnSync)(command, args, {
    cwd: options.cwd,
    encoding: "utf8",
    env: options.env,
    stdio: options.stdio ?? "pipe",
  });
  assertSuccessfulSpawn(result, `${command} ${args.join(" ")}`);
  const stdout = result.stdout ?? "";
  if (options.captureStderr) {
    return `${stdout}${result.stderr ?? ""}`;
  }
  return stdout;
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

module.exports = {
  CODESIGN_IDENTITY_ENV,
  COMPUTER_USE_HELPER_APP_NAME,
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
  COMPUTER_USE_HELPER_EXECUTABLE_RELATIVE_PATH,
  COMPUTER_USE_HELPER_RESOURCE_DIR_NAME,
  COMPUTER_USE_STABLE_HELPER_APP_PATH,
  GENERATED_SOURCE_DIR_NAMES,
  PAYLOAD_EXECUTABLE_RELATIVE_PATH,
  PAYLOAD_RELATIVE_PATH,
  assertNotAdhocSigned,
  assertSignedBundle,
  clearExtendedAttributes,
  isComputerUseHelperBundle,
  materializeStableComputerUseHelperApp,
  normalizeRuntimeCapsuleTree,
  resolveCodesignIdentity,
  resolveRuntimeLauncherStateRoot,
  runSyncCommand,
  signBundle,
  stagePayloadResources,
  signRuntimeBundleWithComputerUseHelper,
  verifyRuntimeBundleWithComputerUseHelper,
};

module.exports.__test = {
  COMPUTER_USE_NATIVE_SCRIPT_FILE,
  COMPUTER_USE_PACKAGED_MCP_CONFIG_RELATIVE_PATH,
  resolveInstalledArtifactFileSystem,
};
