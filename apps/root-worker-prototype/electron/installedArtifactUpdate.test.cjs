"use strict";

const assert = require("node:assert/strict");
const { spawn, spawnSync } = require("node:child_process");
const { EventEmitter } = require("node:events");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const {
  APP_NAME,
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
  COMPUTER_USE_HELPER_EXECUTABLE_RELATIVE_PATH,
  COMPUTER_USE_HELPER_APP_NAME,
  COMPUTER_USE_NATIVE_HELPER_EXECUTABLE_RELATIVE_PATH,
  COMPUTER_USE_PACKAGED_MCP_CONFIG_RELATIVE_PATH,
  COMPUTER_USE_NATIVE_RESOURCE_RELATIVE_PATH,
  COMPUTER_USE_NATIVE_SCRIPT_FILE,
  GENERATED_SOURCE_DIR_NAMES,
  PAYLOAD_EXECUTABLE_RELATIVE_PATH,
  materializeStableComputerUseHelperApp,
  materializeInstalledArtifactWorkerBundle,
  normalizeRuntimeCapsuleTree,
  removeInstalledArtifactTree,
  resolveInstalledArtifactUpdatePlan,
  resolveInstalledArtifactFileSystem,
  resolveRuntimeLauncherStateRoot,
  runInstalledArtifactWorker,
  stageComputerUseHelperApp,
  stagePayloadResources,
  updateInstalledArtifacts,
  updateInstalledArtifactsInWorker,
} = require("./installedArtifactUpdate.cjs");

function writeComputerUseHelperSources(workspace, sourceAppDir) {
  const scriptsDir = path.join(workspace, "scripts");
  const assetsDir = path.join(sourceAppDir, "assets");
  const electronDir = path.join(sourceAppDir, "electron");
  fs.mkdirSync(scriptsDir, { recursive: true });
  fs.mkdirSync(assetsDir, { recursive: true });
  fs.mkdirSync(electronDir, { recursive: true });
  fs.writeFileSync(path.join(assetsDir, "morpheus-icon.icns"), "icon");
  fs.writeFileSync(path.join(scriptsDir, ".keep"), "");
  fs.writeFileSync(
    path.join(electronDir, "computerUseMacNative.swift"),
    "// native bridge",
  );
  fs.writeFileSync(
    path.join(electronDir, "computerUseActivationNative.mm"),
    "// activation addon",
  );
}

function compileFakeActivationAddon({ fsOps = fs, sourcePath, targetPath }) {
  assert.match(sourcePath, /computerUseActivationNative\.mm$/);
  fsOps.mkdirSync(path.dirname(targetPath), { recursive: true });
  fsOps.writeFileSync(targetPath, "activation-addon", { mode: 0o755 });
}

function compileFakeNativeHelper({ fsOps = fs, sourcePath, targetPath }) {
  assert.match(sourcePath, /computerUseMacNative\.swift$/);
  fsOps.mkdirSync(path.dirname(targetPath), { recursive: true });
  fsOps.writeFileSync(
    targetPath,
    `#!/bin/sh
set -eu
HELPER_CONTENTS_DIR="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
HELPER_BUNDLE_DIR="$(CDPATH= cd -- "$HELPER_CONTENTS_DIR/.." && pwd)"
SERVER_DIR="$HELPER_CONTENTS_DIR/Resources/server"
PAYLOAD_FILE="$HELPER_CONTENTS_DIR/Resources/payload-electron-path"
export MORPHEUS_COMPUTER_USE_HELPER_MODE="packaged-helper-app"
export MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID="${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"
export MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH="$HELPER_BUNDLE_DIR"
export MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE="$HELPER_CONTENTS_DIR/MacOS/${COMPUTER_USE_HELPER_APP_NAME}"
export MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE="$HELPER_CONTENTS_DIR/MacOS/${COMPUTER_USE_HELPER_APP_NAME}"
export MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE="swift-native-mcp-server"
export MORPHEUS_COMPUTER_USE_NATIVE_SCRIPT="$SERVER_DIR/${COMPUTER_USE_NATIVE_SCRIPT_FILE}"
if [ "$#" -eq 0 ] || [ "$1" = "mcp-server" ]; then
  while IFS= read -r line; do
    case "$line" in
      *'"method":"initialize"'*|*'"method": "initialize"'*)
        printf '%s\\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","serverInfo":{"name":"morpheus-computer-use","version":"0.1.0"},"capabilities":{"tools":{}}}}'
        ;;
      *'"method":"tools/list"'*|*'"method": "tools/list"'*)
        printf '%s\\n' '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"computer.start_session"},{"name":"computer.observe"},{"name":"computer.find_text"},{"name":"computer.act"},{"name":"computer.stop"},{"name":"computer.permissions_status"}]}}'
        ;;
    esac
  done
  exit 0
fi
printf '%s\\n' native-helper
`,
    { mode: 0o755 },
  );
  fsOps.chmodSync(targetPath, 0o755);
}

function writeHelperApp(
  appPath,
  {
    bundleIdentifier = COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
    marker = "helper",
    serverMarker = null,
  } = {},
) {
  const contentsDir = path.join(appPath, "Contents");
  const executable = path.join(
    contentsDir,
    "MacOS",
    COMPUTER_USE_HELPER_APP_NAME,
  );
  fs.mkdirSync(path.dirname(executable), { recursive: true });
  fs.writeFileSync(
    path.join(contentsDir, "Info.plist"),
    `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>${bundleIdentifier}</string>
  <key>CFBundleExecutable</key>
  <string>${COMPUTER_USE_HELPER_APP_NAME}</string>
</dict>
</plist>
`,
  );
  fs.writeFileSync(executable, marker, { mode: 0o755 });
  if (serverMarker != null) {
    const serverDir = path.join(contentsDir, "Resources", "server");
    fs.mkdirSync(serverDir, { recursive: true });
    fs.writeFileSync(
      path.join(serverDir, COMPUTER_USE_NATIVE_SCRIPT_FILE),
      `native ${serverMarker}\n`,
    );
  }
}

function fakeSignedMachO({
  code = "helper-code",
  includeLinkedit = false,
  signature = "signature",
} = {}) {
  const codeContent = Buffer.isBuffer(code) ? code : Buffer.from(String(code));
  const signatureContent = Buffer.isBuffer(signature)
    ? signature
    : Buffer.from(String(signature));
  const headerSize = 32;
  const segmentCommandSize = includeLinkedit ? 72 : 0;
  const signatureCommandSize = 16;
  const commandsSize = segmentCommandSize + signatureCommandSize;
  const signatureOffset = headerSize + commandsSize + codeContent.length;
  const content = Buffer.alloc(signatureOffset + signatureContent.length);
  content.writeUInt32LE(0xfeedfacf, 0);
  content.writeUInt32LE(0x01000007, 4);
  content.writeUInt32LE(3, 8);
  content.writeUInt32LE(2, 12);
  content.writeUInt32LE(includeLinkedit ? 2 : 1, 16);
  content.writeUInt32LE(commandsSize, 20);
  content.writeUInt32LE(0, 24);
  content.writeUInt32LE(0, 28);
  let commandOffset = headerSize;
  if (includeLinkedit) {
    content.writeUInt32LE(0x19, commandOffset);
    content.writeUInt32LE(segmentCommandSize, commandOffset + 4);
    content.write("__LINKEDIT", commandOffset + 8, "ascii");
    content.writeBigUInt64LE(0n, commandOffset + 24);
    content.writeBigUInt64LE(
      BigInt(codeContent.length + signatureContent.length),
      commandOffset + 32,
    );
    content.writeBigUInt64LE(
      BigInt(headerSize + commandsSize),
      commandOffset + 40,
    );
    content.writeBigUInt64LE(
      BigInt(codeContent.length + signatureContent.length),
      commandOffset + 48,
    );
    commandOffset += segmentCommandSize;
  }
  content.writeUInt32LE(0x1d, commandOffset);
  content.writeUInt32LE(signatureCommandSize, commandOffset + 4);
  content.writeUInt32LE(signatureOffset, commandOffset + 8);
  content.writeUInt32LE(signatureContent.length, commandOffset + 12);
  codeContent.copy(content, headerSize + commandsSize);
  signatureContent.copy(content, signatureOffset);
  return content;
}

function fakeFatSignedMachO({ isFat64 = false, slices }) {
  const archSize = isFat64 ? 32 : 20;
  const headerSize = 8 + slices.length * archSize;
  const sliceBuffers = slices.map((slice) => fakeSignedMachO(slice));
  const offsets = [];
  let cursor = headerSize;
  for (const sliceContent of sliceBuffers) {
    offsets.push(cursor);
    cursor += sliceContent.length;
  }
  const content = Buffer.alloc(cursor);
  content.writeUInt32BE(isFat64 ? 0xcafebabf : 0xcafebabe, 0);
  content.writeUInt32BE(slices.length, 4);
  for (let index = 0; index < slices.length; index += 1) {
    const archOffset = 8 + index * archSize;
    content.writeUInt32BE(0x01000007 + index, archOffset);
    content.writeUInt32BE(3, archOffset + 4);
    if (isFat64) {
      content.writeBigUInt64BE(BigInt(offsets[index]), archOffset + 8);
      content.writeBigUInt64BE(
        BigInt(sliceBuffers[index].length),
        archOffset + 16,
      );
      content.writeUInt32BE(0, archOffset + 24);
      content.writeUInt32BE(0, archOffset + 28);
    } else {
      content.writeUInt32BE(offsets[index], archOffset + 8);
      content.writeUInt32BE(sliceBuffers[index].length, archOffset + 12);
      content.writeUInt32BE(0, archOffset + 16);
    }
    sliceBuffers[index].copy(content, offsets[index]);
  }
  return content;
}

function readHelperExecutable(appPath) {
  return fs.readFileSync(
    path.join(appPath, "Contents", "MacOS", COMPUTER_USE_HELPER_APP_NAME),
    "utf8",
  );
}

function readHelperPayloadPath(appPath) {
  return fs.readFileSync(
    path.join(appPath, "Contents", "Resources", "payload-electron-path"),
    "utf8",
  );
}

function writeLineJson(input, message) {
  input.write(`${JSON.stringify(message)}\n`);
}

async function waitForLineJsonResponses(child, count) {
  const responses = [];
  let stdoutBuffer = "";
  let stderr = "";
  child.stdout.setEncoding("utf8");
  child.stderr.setEncoding("utf8");
  child.stdout.on("data", (chunk) => {
    stdoutBuffer += chunk;
    while (stdoutBuffer.includes("\n")) {
      const newline = stdoutBuffer.indexOf("\n");
      const line = stdoutBuffer.slice(0, newline);
      stdoutBuffer = stdoutBuffer.slice(newline + 1);
      if (line.trim()) {
        responses.push(JSON.parse(line));
      }
    }
  });
  child.stderr.on("data", (chunk) => {
    stderr += chunk;
  });

  const startedAt = Date.now();
  while (responses.length < count) {
    if (child.exitCode !== null) {
      throw new Error(
        `helper exited before ${count} responses; exit=${child.exitCode}; stderr=${stderr}`,
      );
    }
    if (Date.now() - startedAt > 5000) {
      throw new Error(
        `timed out waiting for ${count} helper responses; received=${responses.length}; stderr=${stderr}`,
      );
    }
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  return responses;
}

async function waitForChildExit(child) {
  if (child.exitCode !== null) {
    return;
  }
  await new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      reject(new Error("timed out waiting for helper process to exit"));
    }, 5000);
    child.once("exit", () => {
      clearTimeout(timeout);
      resolve();
    });
    child.once("error", (error) => {
      clearTimeout(timeout);
      reject(error);
    });
  });
}

function handleFakeSwiftc(command, args) {
  if (command === "clang++") {
    assert.ok(
      args.some((arg) => arg.endsWith("computerUseActivationNative.mm")),
    );
    const outputIndex = args.indexOf("-o");
    assert.notEqual(outputIndex, -1);
    const targetPath = args[outputIndex + 1];
    fs.mkdirSync(path.dirname(targetPath), { recursive: true });
    fs.writeFileSync(targetPath, "activation-addon", { mode: 0o755 });
    return true;
  }
  if (command !== "swiftc") {
    return false;
  }
  assert.ok(args.some((arg) => arg.endsWith("computerUseMacNative.swift")));
  assert.ok(args.includes("-framework"));
  assert.ok(args.includes("AppKit"));
  assert.ok(args.includes("ApplicationServices"));
  assert.ok(args.includes("ScreenCaptureKit"));
  assert.ok(args.includes("Security"));
  const outputIndex = args.indexOf("-o");
  assert.notEqual(outputIndex, -1);
  const targetPath = args[outputIndex + 1];
  fs.mkdirSync(path.dirname(targetPath), { recursive: true });
  fs.writeFileSync(targetPath, "native-helper", { mode: 0o755 });
  return true;
}

function copyFakePackagerExtraResources(args, payload) {
  const resourcesDir = path.join(payload, "Contents", "Resources");
  fs.mkdirSync(resourcesDir, { recursive: true });
  for (const arg of args) {
    if (!arg.startsWith("--extra-resource=")) {
      continue;
    }
    const source = arg.slice("--extra-resource=".length);
    fs.cpSync(source, path.join(resourcesDir, path.basename(source)), {
      recursive: true,
      dereference: false,
      verbatimSymlinks: true,
    });
  }
}

function capsulePath(...segments) {
  return segments.join("/");
}

function assertStrictHelperIdentityVerification(command, args, target) {
  assert.equal(command, "codesign");
  assert.deepEqual(args, [
    "--verify",
    "--deep",
    "--strict",
    "--test-requirement",
    `=identifier "${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"`,
    target,
  ]);
}

test("candidate packager excludes every generated packaging directory", () => {
  assert.deepEqual(GENERATED_SOURCE_DIR_NAMES, [
    "dist-app",
    "dist-package-resources",
    "dist-capsule-payload",
    "dist-seed-capsule",
  ]);
});

test("packaged plan is typed unavailable without a source workspace", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "capsule-plan-"));
  try {
    const plan = resolveInstalledArtifactUpdatePlan({
      env: { MORPHEUS_HOME: root },
      isPackaged: true,
      platform: "darwin",
      resourcesPath: "/Applications/Test.app/Contents/Resources",
    });
    assert.equal(plan.disabled, true);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("launcher state root uses Morpheus home by default", () => {
  assert.equal(
    resolveRuntimeLauncherStateRoot({ MORPHEUS_HOME: "/tmp/morpheus" }),
    "/tmp/morpheus/runtime-launcher",
  );
});

test("launcher state root prefers the generic Capsule home override", () => {
  assert.equal(
    resolveRuntimeLauncherStateRoot({
      RUNTIME_CAPSULE_LAUNCHER_HOME: "/tmp/runtime-capsule-launcher",
      MORPHEUS_RUNTIME_LAUNCHER_HOME: "/tmp/legacy-launcher",
    }),
    "/tmp/runtime-capsule-launcher",
  );
});

test("Electron Runtime Capsule operations use original-fs while Node falls back", () => {
  const patchedFs = { patched: true };
  const originalFs = { original: true };
  assert.equal(
    resolveInstalledArtifactFileSystem({
      defaultFsOps: patchedFs,
      isElectron: true,
      loadOriginalFileSystem: () => originalFs,
    }),
    originalFs,
  );
  assert.equal(
    resolveInstalledArtifactFileSystem({
      defaultFsOps: patchedFs,
      isElectron: false,
    }),
    patchedFs,
  );
  assert.equal(
    resolveInstalledArtifactFileSystem({
      fsOps: patchedFs,
      isElectron: true,
      loadOriginalFileSystem() {
        throw new Error("explicit fsOps must win");
      },
    }),
    patchedFs,
  );
});

test("worker bundle preserves a source read failure and cleans the raw destination", () => {
  const bundleRoots = [];
  const removedRoots = [];
  const readFailure = new Error("packaged worker source read failed");
  const sourceFs = {
    readFileSync(sourcePath) {
      if (sourcePath.endsWith("installedArtifactUpdate.cjs")) {
        throw readFailure;
      }
      return fs.readFileSync(path.join(__dirname, path.basename(sourcePath)));
    },
  };
  const destinationFs = new Proxy(fs, {
    get(target, property) {
      if (property === "mkdtempSync") {
        return (prefix) => {
          const bundleRoot = target.mkdtempSync(prefix);
          bundleRoots.push(bundleRoot);
          return bundleRoot;
        };
      }
      if (property === "rmSync") {
        return (targetPath, options) => {
          removedRoots.push(targetPath);
          return target.rmSync(targetPath, options);
        };
      }
      return target[property];
    },
  });

  assert.throws(
    () =>
      materializeInstalledArtifactWorkerBundle({
        destinationFsOps: destinationFs,
        sourceFsOps: sourceFs,
        workerSourceDirectory:
          "/Applications/Morpheus.app/Contents/Resources/app.asar/electron",
      }),
    (error) => error === readFailure,
  );
  assert.equal(bundleRoots.length, 1);
  assert.deepEqual(removedRoots, bundleRoots);
  assert.equal(fs.existsSync(bundleRoots[0]), false);
});

test("worker bundle keeps a destination write failure when raw cleanup also fails", () => {
  const writeFailure = new Error("raw worker destination write failed");
  const cleanupFailure = new Error("raw worker destination cleanup failed");
  let writeCount = 0;
  let bundleRoot = null;
  const destinationFs = new Proxy(fs, {
    get(target, property) {
      if (property === "mkdtempSync") {
        return (prefix) => {
          bundleRoot = target.mkdtempSync(prefix);
          return bundleRoot;
        };
      }
      if (property === "writeFileSync") {
        return (...args) => {
          writeCount += 1;
          if (writeCount === 2) {
            throw writeFailure;
          }
          return target.writeFileSync(...args);
        };
      }
      if (property === "rmSync") {
        return () => {
          throw cleanupFailure;
        };
      }
      return target[property];
    },
  });

  try {
    assert.throws(
      () =>
        materializeInstalledArtifactWorkerBundle({
          destinationFsOps: destinationFs,
          sourceFsOps: fs,
        }),
      (error) => {
        assert.equal(error, writeFailure);
        assert.match(error.message, /^raw worker destination write failed;/);
        assert.match(error.message, /raw worker destination cleanup failed/);
        assert.equal(error.cleanupError, cleanupFailure);
        return true;
      },
    );
    assert.equal(writeCount, 2);
    assert.ok(bundleRoot);
    assert.equal(fs.readdirSync(bundleRoot).length, 1);
  } finally {
    if (bundleRoot) {
      fs.rmSync(bundleRoot, { force: true, recursive: true });
    }
  }
});

test("worker bundle defaults work from an ordinary Node source tree", () => {
  const modulePath = path.join(__dirname, "installedArtifactUpdate.cjs");
  const script = `
    const path = require("node:path");
    const {
      materializeInstalledArtifactWorkerBundle,
      runInstalledArtifactWorker,
    } = require(${JSON.stringify(modulePath)});
    const bundlePath = materializeInstalledArtifactWorkerBundle();
    runInstalledArtifactWorker(
      "resolvePlan",
      {
        env: {},
        isPackaged: false,
        platform: "linux",
        resourcesPath: null,
      },
      {
        workerPath: path.join(
          bundlePath,
          "installedArtifactUpdateWorker.cjs",
        ),
      },
    ).then(
      (result) => {
        if (result !== null) {
          throw new Error("unexpected worker result");
        }
      },
      (error) => {
        console.error(error);
        process.exitCode = 1;
      },
    );
  `;
  const result = spawnSync(process.execPath, ["-e", script], {
    encoding: "utf8",
  });
  assert.equal(result.status, 0, result.stderr);
});

test("current source worker remains bootstrap-loadable from the previous worker file set", async () => {
  const bundlePath = fs.mkdtempSync(
    path.join(os.tmpdir(), "legacy-artifact-worker-"),
  );
  try {
    for (const fileName of [
      "environment.cjs",
      "installedArtifactUpdate.cjs",
      "installedArtifactUpdateWorker.cjs",
      "runtimeCapsule.cjs",
      "workspace.cjs",
    ]) {
      fs.copyFileSync(
        path.join(__dirname, fileName),
        path.join(bundlePath, fileName),
      );
    }
    const workerPath = path.join(
      bundlePath,
      "installedArtifactUpdateWorker.cjs",
    );

    assert.equal(
      await runInstalledArtifactWorker(
        "resolvePlan",
        {
          env: {},
          isPackaged: false,
          platform: "linux",
          resourcesPath: null,
        },
        { workerPath },
      ),
      null,
    );
    await assert.rejects(
      runInstalledArtifactWorker("update", { plan: null }, { workerPath }),
      (error) => {
        assert.doesNotMatch(error.message, /MODULE_NOT_FOUND|Cannot find module/);
        assert.match(error.message, /Missing source app path/);
        return true;
      },
    );
  } finally {
    fs.rmSync(bundlePath, { force: true, recursive: true });
  }
});

test("Electron worker bundle reads packaged sources and writes a raw loadable bundle", async () => {
  const packagedSourceDirectory =
    "/Applications/Morpheus.app/Contents/Resources/app.asar/electron";
  const sourceReads = [];
  const destinationCalls = [];
  const sourceFs = {
    readFileSync(sourcePath) {
      assert.ok(sourcePath.startsWith(`${packagedSourceDirectory}${path.sep}`));
      sourceReads.push(sourcePath);
      return fs.readFileSync(path.join(__dirname, path.basename(sourcePath)));
    },
  };
  const destinationFs = new Proxy(fs, {
    get(target, property) {
      if (property === "readFileSync") {
        return (targetPath, ...args) => {
          if (targetPath.includes(`${path.sep}app.asar${path.sep}`)) {
            const error = new Error(`not a directory, open '${targetPath}'`);
            error.code = "ENOTDIR";
            throw error;
          }
          return target.readFileSync(targetPath, ...args);
        };
      }
      if (
        property === "mkdtempSync" ||
        property === "writeFileSync" ||
        property === "rmSync"
      ) {
        return (...args) => {
          destinationCalls.push([property, args[0]]);
          return target[property](...args);
        };
      }
      return target[property];
    },
  });
  const bundlePath = materializeInstalledArtifactWorkerBundle({
    sourceFsOps: sourceFs,
    isElectron: true,
    loadOriginalFileSystem: () => destinationFs,
    workerSourceDirectory: packagedSourceDirectory,
  });

  assert.equal(sourceReads.length, 5);
  assert.equal(
    destinationCalls.filter(([operation]) => operation === "writeFileSync")
      .length,
    5,
  );
  assert.ok(
    destinationCalls.every(
      ([operation, targetPath]) =>
        operation === "mkdtempSync" ||
        operation === "rmSync" ||
        targetPath.startsWith(`${bundlePath}${path.sep}`),
    ),
  );
  for (const sourcePath of sourceReads) {
    const fileName = path.basename(sourcePath);
    assert.deepEqual(
      fs.readFileSync(path.join(bundlePath, fileName)),
      fs.readFileSync(path.join(__dirname, fileName)),
    );
    assert.equal(
      fs.statSync(path.join(bundlePath, fileName)).mode & 0o777,
      0o600,
    );
  }
  assert.equal(
    await runInstalledArtifactWorker(
      "resolvePlan",
      {
        env: {},
        isPackaged: false,
        platform: "linux",
        resourcesPath: null,
      },
      {
        workerPath: path.join(bundlePath, "installedArtifactUpdateWorker.cjs"),
      },
    ),
    null,
  );
});

test("artifact update worker uses source workspace producer for update", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "capsule-worker-source-"));
  try {
    const packagedWorkerDir = path.join(root, "packaged", "electron");
    const sourceAppDir = path.join(
      root,
      "source",
      "apps",
      "root-worker-prototype",
    );
    const sourceWorkerDir = path.join(sourceAppDir, "electron");
    fs.mkdirSync(packagedWorkerDir, { recursive: true });
    fs.mkdirSync(sourceWorkerDir, { recursive: true });
    for (const fileName of [
      "environment.cjs",
      "installedArtifactUpdate.cjs",
      "installedArtifactUpdateWorker.cjs",
      "runtimeCapsule.cjs",
      "workspace.cjs",
    ]) {
      const contents = fs.readFileSync(path.join(__dirname, fileName), "utf8");
      fs.writeFileSync(path.join(packagedWorkerDir, fileName), contents);
      fs.writeFileSync(
        path.join(sourceWorkerDir, fileName),
        fileName === "installedArtifactUpdate.cjs"
          ? `${contents}\n// source workspace producer marker\n`
          : contents,
      );
    }
    materializeInstalledArtifactWorkerBundle({
      workerSourceDirectory: packagedWorkerDir,
    });

    class FakeWorker extends EventEmitter {
      constructor(workerPath, options) {
        super();
        const bundleDir = path.dirname(workerPath);
        const producer = fs.readFileSync(
          path.join(bundleDir, "installedArtifactUpdate.cjs"),
          "utf8",
        );
        process.nextTick(() => {
          this.emit("message", {
            ok: true,
            result: {
              operation: options.workerData.operation,
              sourceProducer: producer.includes(
                "source workspace producer marker",
              ),
            },
          });
          this.emit("exit", 0);
        });
      }
    }

    const result = await updateInstalledArtifactsInWorker(
      { sourceAppDir },
      { workerOptions: { Worker: FakeWorker } },
    );
    assert.deepEqual(result, {
      operation: "update",
      sourceProducer: true,
    });
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("stagePayloadResources installs app-server, defaults, native bridge, and Computer Use helper", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "capsule-resources-"));
  try {
    const workspace = path.join(root, "source");
    const sourceAppDir = path.join(workspace, "apps", "root-worker-prototype");
    const appServer = path.join(root, "source-app-server");
    const compact = path.join(root, "source-compact.md");
    const native = path.join(
      sourceAppDir,
      "electron",
      "computerUseMacNative.swift",
    );
    fs.writeFileSync(appServer, "binary", { mode: 0o755 });
    fs.writeFileSync(compact, "prompt");
    writeComputerUseHelperSources(workspace, sourceAppDir);
    const target = path.join(root, "resources");
    stagePayloadResources(
      {
        appServerBinaryPath: appServer,
        computerUseNativeScriptSourcePath: native,
        defaultCompactPromptSourcePath: compact,
        sourceAppDir,
        workspace,
      },
      target,
      {
        compileNativeActivationAddon: compileFakeActivationAddon,
        compileNativeHelper: compileFakeNativeHelper,
        fsOps: fs,
      },
    );
    assert.equal(
      fs.readFileSync(path.join(target, "bin", "app-server"), "utf8"),
      "binary",
    );
    assert.equal(
      fs.readFileSync(
        path.join(target, "default-config", "compact", "COMPACT.md"),
        "utf8",
      ),
      "prompt",
    );
    assert.equal(
      fs.readFileSync(
        path.join(
          target,
          ...COMPUTER_USE_NATIVE_RESOURCE_RELATIVE_PATH.split(path.sep),
        ),
        "utf8",
      ),
      "// native bridge",
    );
    const config = fs.readFileSync(
      path.join(
        target,
        ...COMPUTER_USE_PACKAGED_MCP_CONFIG_RELATIVE_PATH.split(path.sep),
      ),
      "utf8",
    );
    assert.match(config, /\[mcp_servers\.computer_use\]/);
    assert.ok(
      config.includes(
        'args = ["-c", "exec \\"$MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE\\" mcp-server"]',
      ),
    );
    assert.ok(
      config.includes(
        'env_vars = ["MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE", "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH", "MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH"]',
      ),
    );
    assert.doesNotMatch(config, /computerUseMacNative\.swift/);
    const helperExecutable = path.join(
      target,
      ...COMPUTER_USE_HELPER_EXECUTABLE_RELATIVE_PATH.split(path.sep),
    );
    const nativeHelperExecutable = path.join(
      target,
      ...COMPUTER_USE_NATIVE_HELPER_EXECUTABLE_RELATIVE_PATH.split(path.sep),
    );
    assert.ok(fs.statSync(helperExecutable).isFile());
    assert.equal(fs.statSync(helperExecutable).mode & 0o111, 0o111);
    assert.ok(fs.statSync(nativeHelperExecutable).isFile());
    assert.equal(fs.statSync(nativeHelperExecutable).mode & 0o111, 0o111);
    assert.equal(helperExecutable, nativeHelperExecutable);
    assert.doesNotMatch(
      fs.readFileSync(nativeHelperExecutable, "utf8"),
      /morpheus-computer-use-native/,
    );
    assert.match(
      fs.readFileSync(
        path.join(
          target,
          ...COMPUTER_USE_HELPER_APP_RELATIVE_PATH.split(path.sep),
          "Contents",
          "Info.plist",
        ),
        "utf8",
      ),
      new RegExp(COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER),
    );
    const serverResourceDir = path.join(
      target,
      ...COMPUTER_USE_HELPER_APP_RELATIVE_PATH.split(path.sep),
      "Contents",
      "Resources",
      "server",
    );
    assert.equal(
      fs.existsSync(
        path.join(serverResourceDir, "morpheus-computer-use-mcp.mjs"),
      ),
      false,
    );
    assert.equal(
      fs.existsSync(path.join(serverResourceDir, "computerUse.cjs")),
      false,
    );
    assert.equal(
      fs.existsSync(
        path.join(serverResourceDir, "computerUseOverlayBridge.cjs"),
      ),
      false,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp installs helper into stable path", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "first" });

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      fsOps: fs,
      runCommand() {},
    });

    assert.deepEqual(result, {
      status: "installed",
      sourceAppPath: source,
      targetAppPath: target,
    });
    assert.equal(readHelperExecutable(target), "first");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp updates existing product helper", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "new" });
    writeHelperApp(target, { marker: "old" });

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      fsOps: fs,
      runCommand() {},
    });

    assert.deepEqual(result, {
      status: "updated",
      sourceAppPath: source,
      targetAppPath: target,
    });
    assert.equal(readHelperExecutable(target), "new");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp refuses to replace a running-capable helper without a command runner", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "new" });
    writeHelperApp(target, { marker: "old" });

    assert.throws(
      () =>
        materializeStableComputerUseHelperApp({
          sourceAppPath: source,
          targetAppPath: target,
          fsOps: fs,
        }),
      /requires a command runner/,
    );
    assert.equal(readHelperExecutable(target), "old");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp stops an existing helper service before replacement", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "new" });
    writeHelperApp(target, { marker: "old" });
    const commands = [];

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      fsOps: fs,
      runCommand(command, args) {
        commands.push({ command, args });
      },
    });

    assert.equal(result.status, "updated");
    assert.equal(commands[0].command, "codesign");
    assert.equal(commands[1].command, "codesign");
    assert.match(commands[2].command, /\.staged\/Contents\/MacOS\/Root Worker Computer Use$/);
    assert.equal(commands[2].args[0], "service-shutdown");
    assert.match(commands[2].args[1], /morpheus-computer-use-service-.+\/service\.sock$/);
    assert.equal(commands[3].command, "codesign");
    assertStrictHelperIdentityVerification(
      commands[3].command,
      commands[3].args,
      target,
    );
    assert.equal(readHelperExecutable(target), "new");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp keeps the old helper when service shutdown fails", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "new" });
    writeHelperApp(target, { marker: "old" });

    assert.throws(
      () =>
        materializeStableComputerUseHelperApp({
          sourceAppPath: source,
          targetAppPath: target,
          fsOps: fs,
          runCommand(command) {
            if (command !== "codesign") {
              throw new Error("service shutdown failed");
            }
          },
        }),
      /service shutdown failed/,
    );
    assert.equal(readHelperExecutable(target), "old");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp restores the old helper when final signature verification fails", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "new" });
    writeHelperApp(target, { marker: "old" });
    let codesignCalls = 0;

    assert.throws(
      () =>
        materializeStableComputerUseHelperApp({
          sourceAppPath: source,
          targetAppPath: target,
          fsOps: fs,
          runCommand(command) {
            if (command === "codesign") {
              codesignCalls += 1;
              if (codesignCalls === 3) {
                throw new Error("final signature verification failed");
              }
            }
          },
        }),
      /final signature verification failed/,
    );
    assert.equal(codesignCalls, 3);
    assert.equal(readHelperExecutable(target), "old");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp preserves the previous helper backup when invalid target cleanup fails", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const targetParent = path.join(root, "Applications");
    const target = path.join(targetParent, "Root Worker Computer Use.app");
    writeHelperApp(source, { marker: "new" });
    writeHelperApp(target, { marker: "old" });
    let codesignCalls = 0;
    const fsOps = new Proxy(fs, {
      get(targetFs, property) {
        if (property === "rmSync") {
          return (targetPath, options) => {
            if (targetPath === target) {
              throw new Error("cannot remove invalid replacement");
            }
            return targetFs.rmSync(targetPath, options);
          };
        }
        return targetFs[property];
      },
    });

    assert.throws(
      () =>
        materializeStableComputerUseHelperApp({
          sourceAppPath: source,
          targetAppPath: target,
          fsOps,
          runCommand(command) {
            if (command === "codesign") {
              codesignCalls += 1;
              if (codesignCalls === 3) {
                throw new Error("final signature verification failed");
              }
            }
          },
        }),
      /rollback incomplete: failed to remove invalid replacement helper/,
    );
    assert.equal(readHelperExecutable(target), "new");
    const backup = fs
      .readdirSync(targetParent)
      .find((entry) => entry.endsWith(".previous"));
    assert.ok(backup);
    assert.equal(readHelperExecutable(path.join(targetParent, backup)), "old");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp preserves the previous helper backup when restore fails", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const targetParent = path.join(root, "Applications");
    const target = path.join(targetParent, "Root Worker Computer Use.app");
    writeHelperApp(source, { marker: "new" });
    writeHelperApp(target, { marker: "old" });
    let codesignCalls = 0;
    const fsOps = new Proxy(fs, {
      get(targetFs, property) {
        if (property === "renameSync") {
          return (sourcePath, targetPath) => {
            if (sourcePath.endsWith(".previous") && targetPath === target) {
              throw new Error("cannot restore previous helper");
            }
            return targetFs.renameSync(sourcePath, targetPath);
          };
        }
        return targetFs[property];
      },
    });

    assert.throws(
      () =>
        materializeStableComputerUseHelperApp({
          sourceAppPath: source,
          targetAppPath: target,
          fsOps,
          runCommand(command) {
            if (command === "codesign") {
              codesignCalls += 1;
              if (codesignCalls === 3) {
                throw new Error("final signature verification failed");
              }
            }
          },
        }),
      /rollback incomplete: failed to restore previous helper/,
    );
    assert.equal(fs.existsSync(target), false);
    const backup = fs
      .readdirSync(targetParent)
      .find((entry) => entry.endsWith(".previous"));
    assert.ok(backup);
    assert.equal(readHelperExecutable(path.join(targetParent, backup)), "old");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp cleans a failed fresh installation", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const targetParent = path.join(root, "Applications");
    const target = path.join(targetParent, "Root Worker Computer Use.app");
    writeHelperApp(source, { marker: "new" });
    let codesignCalls = 0;

    assert.throws(
      () =>
        materializeStableComputerUseHelperApp({
          sourceAppPath: source,
          targetAppPath: target,
          fsOps: fs,
          runCommand(command) {
            if (command === "codesign") {
              codesignCalls += 1;
              if (codesignCalls === 3) {
                throw new Error("final signature verification failed");
              }
            }
          },
        }),
      /final signature verification failed/,
    );
    assert.equal(fs.existsSync(target), false);
    assert.deepEqual(
      fs
        .readdirSync(targetParent)
        .filter(
          (entry) => entry.endsWith(".staged") || entry.endsWith(".previous"),
        ),
      [],
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp updates matching helper when Runtime Capsule payload changes", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "same", serverMarker: "same" });
    writeHelperApp(target, { marker: "same", serverMarker: "same" });
    const targetPayloadPath = path.join(
      target,
      "Contents",
      "Resources",
      "payload-electron-path",
    );
    fs.writeFileSync(targetPayloadPath, "/old/payload\n");
    const commands = [];
    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      payloadElectronPath: "/new/payload",
      fsOps: fs,
      runCommand(command, args) {
        commands.push({ command, args });
      },
    });

    assert.equal(result.status, "updated");
    assert.equal(readHelperExecutable(target), "same");
    assert.equal(readHelperPayloadPath(target), "/new/payload\n");
    assert.equal(commands.length, 4);
    assert.equal(commands[0].command, "codesign");
    assert.deepEqual(commands[0].args.slice(0, 3), [
      "--force",
      "--sign",
      "-",
    ]);
    assert.match(commands[0].args.at(-1), /\.staged$/);
    assertStrictHelperIdentityVerification(
      commands[1].command,
      commands[1].args,
      commands[1].args.at(-1),
    );
    assert.match(commands[1].args.at(-1), /\.staged$/);
    assert.match(
      commands[2].command,
      /\.staged\/Contents\/MacOS\/Root Worker Computer Use$/,
    );
    assert.equal(commands[2].args[0], "service-shutdown");
    assertStrictHelperIdentityVerification(
      commands[3].command,
      commands[3].args,
      target,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp keeps matching helper and payload unchanged", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "same", serverMarker: "same" });
    writeHelperApp(target, { marker: "same", serverMarker: "same" });
    const targetPayloadPath = path.join(
      target,
      "Contents",
      "Resources",
      "payload-electron-path",
    );
    fs.writeFileSync(targetPayloadPath, "/current/payload\n");
    const executablePath = path.join(
      target,
      "Contents",
      "MacOS",
      COMPUTER_USE_HELPER_APP_NAME,
    );
    const before = fs.statSync(executablePath);

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      payloadElectronPath: "/current/payload",
      fsOps: fs,
      runCommand(command, args) {
        assertStrictHelperIdentityVerification(command, args, target);
      },
    });

    assert.equal(result.status, "unchanged");
    assert.equal(readHelperPayloadPath(target), "/current/payload\n");
    assert.equal(fs.statSync(executablePath).ino, before.ino);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp replaces an equivalent helper with an invalid signature", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "same", serverMarker: "same" });
    writeHelperApp(target, { marker: "same", serverMarker: "same" });
    const commands = [];
    const identityVerificationTargets = [];

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      fsOps: fs,
      runCommand(command, args) {
        commands.push({ args, command });
        if (
          command === "codesign" &&
          args.includes("--test-requirement")
        ) {
          identityVerificationTargets.push(args.at(-1));
          if (identityVerificationTargets.length === 1) {
            throw new Error("code has no resources");
          }
        }
      },
    });

    assert.equal(result.status, "updated");
    assertStrictHelperIdentityVerification(
      commands[0].command,
      commands[0].args,
      target,
    );
    assert.equal(identityVerificationTargets.length, 3);
    assert.equal(identityVerificationTargets[0], target);
    assert.ok(identityVerificationTargets[1].endsWith(".staged"));
    assert.equal(identityVerificationTargets[2], target);
    assert.ok(
      commands.some(
        ({ args, command }) =>
          command === "codesign" &&
          args[0] === "--force" &&
          args.at(-1).endsWith(".staged"),
      ),
    );
    assert.equal(readHelperExecutable(target), "same");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp ignores Mach-O code signature differences", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    const sourceExecutable = fakeSignedMachO({
      code: "same-helper-code",
      signature: "packaged-signature",
    });
    const targetExecutable = fakeSignedMachO({
      code: "same-helper-code",
      signature: "stable-ad-hoc-signature",
    });
    writeHelperApp(source, { marker: sourceExecutable, serverMarker: "same" });
    writeHelperApp(target, { marker: targetExecutable, serverMarker: "same" });
    const targetExecutablePath = path.join(
      target,
      "Contents",
      "MacOS",
      COMPUTER_USE_HELPER_APP_NAME,
    );
    const before = fs.readFileSync(targetExecutablePath);

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      fsOps: fs,
      runCommand(command, args) {
        assertStrictHelperIdentityVerification(command, args, target);
      },
    });

    assert.equal(result.status, "unchanged");
    assert.deepEqual(fs.readFileSync(targetExecutablePath), before);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp ignores Mach-O linkedit signature size differences", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, {
      marker: fakeSignedMachO({
        code: "same-helper-code",
        includeLinkedit: true,
        signature: "packaged",
      }),
      serverMarker: "same",
    });
    writeHelperApp(target, {
      marker: fakeSignedMachO({
        code: "same-helper-code",
        includeLinkedit: true,
        signature: "stable-ad-hoc-signature-with-different-size",
      }),
      serverMarker: "same",
    });

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      fsOps: fs,
      runCommand(command, args) {
        assertStrictHelperIdentityVerification(command, args, target);
      },
    });

    assert.equal(result.status, "unchanged");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp ignores fat Mach-O signature offsets", () => {
  for (const isFat64 of [false, true]) {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
    try {
      const source = path.join(root, "source", "Root Worker Computer Use.app");
      const target = path.join(
        root,
        "Applications",
        "Root Worker Computer Use.app",
      );
      writeHelperApp(source, {
        marker: fakeFatSignedMachO({
          isFat64,
          slices: [
            { code: "slice-one-code", signature: "short" },
            { code: "slice-two-code", signature: "packaged" },
          ],
        }),
        serverMarker: "same",
      });
      writeHelperApp(target, {
        marker: fakeFatSignedMachO({
          isFat64,
          slices: [
            {
              code: "slice-one-code",
              signature: "stable-ad-hoc-signature-with-different-size",
            },
            { code: "slice-two-code", signature: "stable" },
          ],
        }),
        serverMarker: "same",
      });

      const result = materializeStableComputerUseHelperApp({
        sourceAppPath: source,
        targetAppPath: target,
        fsOps: fs,
        runCommand(command, args) {
          assertStrictHelperIdentityVerification(command, args, target);
        },
      });

      assert.equal(result.status, "unchanged");
    } finally {
      fs.rmSync(root, { force: true, recursive: true });
    }
  }
});

test("materializeStableComputerUseHelperApp updates when Mach-O code changes", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    const sourceExecutable = fakeSignedMachO({
      code: "new-helper-code",
      signature: "packaged-signature",
    });
    const targetExecutable = fakeSignedMachO({
      code: "old-helper-code",
      signature: "stable-ad-hoc-signature",
    });
    writeHelperApp(source, { marker: sourceExecutable, serverMarker: "same" });
    writeHelperApp(target, { marker: targetExecutable, serverMarker: "same" });

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      fsOps: fs,
      runCommand() {},
    });

    assert.equal(result.status, "updated");
    assert.deepEqual(
      fs.readFileSync(
        path.join(target, "Contents", "MacOS", COMPUTER_USE_HELPER_APP_NAME),
      ),
      sourceExecutable,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp updates when fat Mach-O slice code changes", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    const sourceExecutable = fakeFatSignedMachO({
      slices: [
        { code: "slice-one-code", signature: "packaged-one" },
        { code: "new-slice-two-code", signature: "packaged-two" },
      ],
    });
    writeHelperApp(source, {
      marker: sourceExecutable,
      serverMarker: "same",
    });
    writeHelperApp(target, {
      marker: fakeFatSignedMachO({
        slices: [
          { code: "slice-one-code", signature: "stable-one" },
          { code: "old-slice-two-code", signature: "stable-two" },
        ],
      }),
      serverMarker: "same",
    });

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      fsOps: fs,
      runCommand() {},
    });

    assert.equal(result.status, "updated");
    assert.deepEqual(
      fs.readFileSync(
        path.join(target, "Contents", "MacOS", COMPUTER_USE_HELPER_APP_NAME),
      ),
      sourceExecutable,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp updates when server resources differ", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "same", serverMarker: "new" });
    writeHelperApp(target, { marker: "same", serverMarker: "old" });

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      fsOps: fs,
      runCommand() {},
    });

    assert.equal(result.status, "updated");
    assert.equal(
      fs.readFileSync(
        path.join(
          target,
          "Contents",
          "Resources",
          "server",
          COMPUTER_USE_NATIVE_SCRIPT_FILE,
        ),
        "utf8",
      ),
      "native new\n",
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp keeps existing helper when codesign fails", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "new" });
    writeHelperApp(target, { marker: "old" });

    assert.throws(
      () =>
        materializeStableComputerUseHelperApp({
          sourceAppPath: source,
          targetAppPath: target,
          fsOps: fs,
          runCommand(command) {
            assert.equal(command, "codesign");
            throw new Error("codesign failed");
          },
        }),
      /codesign failed/,
    );

    assert.equal(readHelperExecutable(target), "old");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materializeStableComputerUseHelperApp skips non-product target", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-"));
  try {
    const source = path.join(root, "source", "Root Worker Computer Use.app");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    writeHelperApp(source, { marker: "new" });
    writeHelperApp(target, {
      bundleIdentifier: "com.example.other",
      marker: "other",
    });

    const result = materializeStableComputerUseHelperApp({
      sourceAppPath: source,
      targetAppPath: target,
      fsOps: fs,
    });

    assert.equal(result.status, "skipped");
    assert.match(result.reason, /different app bundle/);
    assert.equal(readHelperExecutable(target), "other");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("materialized stable Computer Use helper launches MCP server", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "stable-helper-launch-"));
  let child = null;
  try {
    const repoRoot = path.resolve(__dirname, "..", "..", "..");
    const sourceAppDir = path.join(repoRoot, "apps", "root-worker-prototype");
    const resourceRoot = path.join(root, "resources");
    const target = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    const payloadElectronPath = path.join(
      root,
      "runtime",
      "Contents",
      "MacOS",
      APP_NAME,
    );
    fs.mkdirSync(path.dirname(payloadElectronPath), { recursive: true });
    fs.writeFileSync(
      payloadElectronPath,
      '#!/bin/sh\nexec /usr/bin/env node "$@"\n',
      { mode: 0o755 },
    );
    stageComputerUseHelperApp(
      {
        sourceAppDir,
        workspace: repoRoot,
      },
      resourceRoot,
      {
        compileNativeHelper: compileFakeNativeHelper,
        fsOps: fs,
      },
    );

    const source = path.join(
      resourceRoot,
      ...COMPUTER_USE_HELPER_APP_RELATIVE_PATH.split(path.sep),
    );
    const commands = [];
    const result = materializeStableComputerUseHelperApp({
      fsOps: fs,
      payloadElectronPath,
      runCommand(command, args, options) {
        commands.push({ args, command, options });
      },
      sourceAppPath: source,
      targetAppPath: target,
    });

    assert.equal(result.status, "installed");
    assert.ok(
      commands.some(
        ({ args, command }) =>
          command === "codesign" &&
          args.length === 6 &&
          args.slice(0, 3).join(" ") === "--force --sign -" &&
          args[3] === "--identifier" &&
          args[4] === "com.openai.root-worker-prototype.computer-use.dev" &&
          args[5].endsWith(".staged"),
      ),
    );
    assert.ok(
      commands.some(
        ({ args, command }) =>
          command === "codesign" &&
          args.slice(0, 3).join(" ") === "--verify --deep --strict" &&
          args[5] === target,
      ),
    );
    assert.equal(readHelperPayloadPath(target), `${payloadElectronPath}\n`);

    child = spawn(
      path.join(target, "Contents", "MacOS", COMPUTER_USE_HELPER_APP_NAME),
      [],
      {
        env: process.env,
        stdio: ["pipe", "pipe", "pipe"],
      },
    );
    writeLineJson(child.stdin, {
      jsonrpc: "2.0",
      id: 1,
      method: "initialize",
      params: {},
    });
    writeLineJson(child.stdin, {
      jsonrpc: "2.0",
      id: 2,
      method: "tools/list",
      params: {},
    });

    const responses = await waitForLineJsonResponses(child, 2);
    assert.equal(responses[0].result.serverInfo.name, "morpheus-computer-use");
    assert.equal(responses[1].result.tools.length, 6);
    child.stdin.end();
    await waitForChildExit(child);
  } finally {
    if (child && child.exitCode === null) {
      child.kill();
    }
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test(
  "macOS helper remains independently strict-valid after outer signing and stable materialization",
  { skip: process.platform !== "darwin" },
  () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "helper-codesign-"));
    const runChecked = (command, args, options = {}) => {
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
    };
    try {
      const resourceRoot = path.join(root, "resources");
      stageComputerUseHelperApp(
        {
          sourceAppDir: path.resolve(__dirname, ".."),
          workspace: path.resolve(__dirname, "..", "..", ".."),
        },
        resourceRoot,
        {
          compileNativeHelper({ fsOps, targetPath }) {
            fsOps.mkdirSync(path.dirname(targetPath), { recursive: true });
            fsOps.copyFileSync("/usr/bin/true", targetPath);
            fsOps.chmodSync(targetPath, 0o755);
          },
          fsOps: fs,
          nativeSource: path.join(__dirname, "computerUseMacNative.swift"),
        },
      );
      const stagedHelper = path.join(
        resourceRoot,
        ...COMPUTER_USE_HELPER_APP_RELATIVE_PATH.split(path.sep),
      );
      const outer = path.join(root, `${APP_NAME}.app`);
      const outerExecutable = path.join(
        outer,
        "Contents",
        "MacOS",
        APP_NAME,
      );
      fs.mkdirSync(path.dirname(outerExecutable), { recursive: true });
      fs.copyFileSync("/usr/bin/true", outerExecutable);
      fs.chmodSync(outerExecutable, 0o755);
      fs.writeFileSync(
        path.join(outer, "Contents", "Info.plist"),
        `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>com.openai.root-worker-prototype.runtime.dev</string>
  <key>CFBundleExecutable</key>
  <string>${APP_NAME}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
</dict>
</plist>
`,
      );
      const packagedHelper = path.join(
        outer,
        "Contents",
        "Resources",
        ...COMPUTER_USE_HELPER_APP_RELATIVE_PATH.split(path.sep),
      );
      fs.mkdirSync(path.dirname(packagedHelper), { recursive: true });
      fs.cpSync(stagedHelper, packagedHelper, { recursive: true });

      runChecked("codesign", [
        "--force",
        "--sign",
        "-",
        "--identifier",
        COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
        packagedHelper,
      ]);
      runChecked("codesign", [
        "--verify",
        "--deep",
        "--strict",
        packagedHelper,
      ]);
      runChecked("codesign", ["--force", "--deep", "--sign", "-", outer]);
      runChecked("codesign", [
        "--verify",
        "--deep",
        "--strict",
        packagedHelper,
      ]);
      runChecked("codesign", ["--verify", "--deep", "--strict", outer]);

      const target = path.join(
        root,
        "Applications",
        `${COMPUTER_USE_HELPER_APP_NAME}.app`,
      );
      const materialized = materializeStableComputerUseHelperApp({
        fsOps: fs,
        payloadElectronPath: outerExecutable,
        runCommand: runChecked,
        sourceAppPath: packagedHelper,
        targetAppPath: target,
      });
      assert.equal(materialized.status, "installed");
      runChecked("codesign", ["--verify", "--deep", "--strict", target]);
      const signature = runChecked("codesign", [
        "-d",
        "--verbose=4",
        "-r-",
        target,
      ]);
      assert.match(
        `${signature.stdout}${signature.stderr}`,
        new RegExp(
          `Identifier=${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER.replaceAll(".", "\\.")}`,
        ),
      );
      assert.match(
        `${signature.stdout}${signature.stderr}`,
        /^# designated => /m,
      );
      runChecked("codesign", [
        "--verify",
        "--deep",
        "--strict",
        "--test-requirement",
        `=identifier "${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"`,
        target,
      ]);
      assert.ok(
        fs
          .readFileSync(path.join(target, "Contents", "Info.plist"), "utf8")
          .includes(
            `<string>${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}</string>`,
          ),
      );
    } finally {
      fs.rmSync(root, { force: true, recursive: true });
    }
  },
);

test("producer does not install stable helper when source commit capture fails", () => {
  const root = fs.mkdtempSync(
    path.join(os.tmpdir(), "capsule-producer-failure-"),
  );
  try {
    const sourceAppDir = path.join(
      root,
      "source",
      "apps",
      "root-worker-prototype",
    );
    const codexRsDir = path.join(root, "source", "codex-rs");
    const appServerBinaryPath = path.join(root, "app-server");
    const compactPath = path.join(root, "COMPACT.md");
    const stableHelperPath = path.join(
      root,
      "Applications",
      "Root Worker Computer Use.app",
    );
    fs.mkdirSync(sourceAppDir, { recursive: true });
    fs.mkdirSync(codexRsDir, { recursive: true });
    fs.writeFileSync(appServerBinaryPath, "server", { mode: 0o755 });
    fs.writeFileSync(compactPath, "compact");
    writeComputerUseHelperSources(path.join(root, "source"), sourceAppDir);
    const plan = {
      appServerBinaryPath,
      codexRsDir,
      commandEnv: {},
      defaultCompactPromptSourcePath: compactPath,
      sourceAppDir,
      stableComputerUseHelperAppPath: stableHelperPath,
      stateRoot: path.join(root, "state"),
      workspace: path.join(root, "source"),
    };

    assert.throws(
      () =>
        updateInstalledArtifacts(plan, {
          activationId: "activation-source-commit-failure",
          defaultFsOps: fs,
          isElectron: true,
          loadOriginalFileSystem: () => fs,
          runCommand(command, args) {
            if (handleFakeSwiftc(command, args)) {
              return;
            }
            if (command === "pnpm" && args.includes("@electron/packager")) {
              const out = args.find((arg) => arg.startsWith("--out=")).slice(6);
              const payload = path.join(
                out,
                `${APP_NAME}-darwin-arm64`,
                `${APP_NAME}.app`,
              );
              const executable = path.join(
                payload,
                "Contents",
                "MacOS",
                APP_NAME,
              );
              fs.mkdirSync(path.dirname(executable), { recursive: true });
              fs.writeFileSync(executable, "#!/bin/sh\n", { mode: 0o755 });
              fs.mkdirSync(path.join(payload, "Contents", "Resources"), {
                recursive: true,
              });
              fs.writeFileSync(
                path.join(payload, "Contents", "Resources", "app.asar"),
                "asar",
              );
              copyFakePackagerExtraResources(args, payload);
            }
          },
          spawnSync(command, args) {
            assert.equal(command, "git");
            assert.deepEqual(args, ["rev-parse", "HEAD"]);
            return { status: 1, stderr: "missing commit" };
          },
        }),
      /git rev-parse HEAD exited with 1: missing commit/,
    );
    assert.equal(fs.existsSync(stableHelperPath), false);
    assert.equal(
      fs.existsSync(
        path.join(
          plan.stateRoot,
          "incoming",
          "activation-source-commit-failure",
        ),
      ),
      false,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("producer writes a complete Electron app Capsule under incoming", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "capsule-producer-"));
  try {
    const sourceAppDir = path.join(
      root,
      "source",
      "apps",
      "root-worker-prototype",
    );
    const codexRsDir = path.join(root, "source", "codex-rs");
    const appServerBinaryPath = path.join(root, "app-server");
    const compactPath = path.join(root, "COMPACT.md");
    fs.mkdirSync(sourceAppDir, { recursive: true });
    fs.mkdirSync(codexRsDir, { recursive: true });
    fs.writeFileSync(appServerBinaryPath, "server", { mode: 0o755 });
    fs.writeFileSync(compactPath, "compact");
    writeComputerUseHelperSources(path.join(root, "source"), sourceAppDir);
    const plan = {
      appServerBinaryPath,
      codexRsDir,
      commandEnv: {},
      defaultCompactPromptSourcePath: compactPath,
      sourceAppDir,
      stableComputerUseHelperAppPath: path.join(
        root,
        "Applications",
        "Root Worker Computer Use.app",
      ),
      stateRoot: path.join(root, "state"),
      workspace: path.join(root, "source"),
    };
    const appAsarSuffix = path.join("Contents", "Resources", "app.asar");
    const patchedFs = new Proxy(fs, {
      get(target, property) {
        if (property === "lstatSync") {
          return (targetPath) => {
            if (targetPath.endsWith(appAsarSuffix)) {
              return {
                isDirectory: () => true,
                isFile: () => false,
                isSymbolicLink: () => false,
                mode: 0o755,
                nlink: 1,
              };
            }
            return target.lstatSync(targetPath);
          };
        }
        return target[property];
      },
    });
    let rawAppAsarReads = 0;
    const rawFs = new Proxy(fs, {
      get(target, property) {
        if (property === "readFileSync") {
          return (targetPath, ...args) => {
            if (targetPath.endsWith(appAsarSuffix)) {
              rawAppAsarReads += 1;
            }
            return target.readFileSync(targetPath, ...args);
          };
        }
        return target[property];
      },
    });
    let packagerArgs = null;
    const commands = [];
    const result = updateInstalledArtifacts(plan, {
      activationId: "activation-test",
      defaultFsOps: patchedFs,
      isElectron: true,
      loadOriginalFileSystem: () => rawFs,
      sourceCommit: "deadbeef",
      runCommand(command, args) {
        commands.push({ args, command });
        if (handleFakeSwiftc(command, args)) {
          return;
        }
        if (command === "pnpm" && args.includes("@electron/packager")) {
          packagerArgs = args;
          const out = args.find((arg) => arg.startsWith("--out=")).slice(6);
          const payload = path.join(
            out,
            `${APP_NAME}-darwin-arm64`,
            `${APP_NAME}.app`,
          );
          const executable = path.join(payload, "Contents", "MacOS", APP_NAME);
          fs.mkdirSync(path.dirname(executable), { recursive: true });
          fs.writeFileSync(executable, "#!/bin/sh\n", { mode: 0o755 });
          fs.mkdirSync(path.join(payload, "Contents", "Resources"), {
            recursive: true,
          });
          fs.writeFileSync(
            path.join(payload, "Contents", "Resources", "app.asar"),
            "asar",
          );
          copyFakePackagerExtraResources(args, payload);
        }
      },
    });
    assert.equal(result.activationId, "activation-test");
    assert.equal(result.computerUseHelper.status, "pending-selection");
    assert.equal(
      result.computerUseHelper.targetAppPath,
      plan.stableComputerUseHelperAppPath,
    );
    for (const generated of GENERATED_SOURCE_DIR_NAMES) {
      assert.ok(packagerArgs.includes(`--ignore=^/${generated}($|/)`));
    }
    assert.ok(packagerArgs.includes("--icon=assets/morpheus-icon"));
    assert.ok(
      packagerArgs.includes(
        `--extra-resource=${path.join(
          root,
          "state",
          "incoming",
          "activation-test",
          ".resources",
          "computer-use-helper",
        )}`,
      ),
    );
    assert.ok(
      packagerArgs.includes(
        `--extra-resource=${path.join(
          root,
          "state",
          "incoming",
          "activation-test",
          ".resources",
          "native",
        )}`,
      ),
    );
    assert.match(result.releaseId, /^sha256:[0-9a-f]{64}$/);
    assert.ok(
      fs
        .statSync(
          path.join(
            result.incomingRoot,
            ...PAYLOAD_EXECUTABLE_RELATIVE_PATH.split(path.sep),
          ),
        )
        .isFile(),
    );
    assert.ok(
      fs.statSync(path.join(result.incomingRoot, "capsule.json")).isFile(),
    );
    const appAsarEntry = result.manifest.entries.find(
      (entry) =>
        entry.path === `payload/${APP_NAME}.app/Contents/Resources/app.asar`,
    );
    assert.equal(appAsarEntry?.type, "file");
    assert.match(appAsarEntry?.sha256, /^[0-9a-f]{64}$/);
    const nativeHelperCapsulePath = capsulePath(
      "payload",
      `${APP_NAME}.app`,
      "Contents",
      "Resources",
      ...COMPUTER_USE_NATIVE_HELPER_EXECUTABLE_RELATIVE_PATH.split(path.sep),
    );
    const nativeHelperEntry = result.manifest.entries.find(
      (entry) => entry.path === nativeHelperCapsulePath,
    );
    assert.equal(nativeHelperEntry?.type, "file");
    assert.equal(nativeHelperEntry?.executable, true);
    assert.equal(
      fs.statSync(
        path.join(result.incomingRoot, ...nativeHelperCapsulePath.split("/")),
      ).mode & 0o111,
      0o111,
    );
    const iconEntry = result.manifest.entries.find(
      (entry) =>
        entry.path ===
        `payload/${APP_NAME}.app/Contents/Resources/morpheus-icon.icns`,
    );
    assert.equal(iconEntry?.type, "file");
    assert.match(iconEntry?.sha256, /^[0-9a-f]{64}$/);
    assert.ok(rawAppAsarReads > 0);
    const packagedHelperPath = path.join(
      result.incomingRoot,
      "payload",
      `${APP_NAME}.app`,
      "Contents",
      "Resources",
      ...COMPUTER_USE_HELPER_APP_RELATIVE_PATH.split(path.sep),
    );
    const payloadPath = path.join(
      result.incomingRoot,
      "payload",
      `${APP_NAME}.app`,
    );
    assert.deepEqual(
      commands
        .filter(({ command }) => command === "codesign")
        .map(({ args }) => args),
      [
        [
          "--force",
          "--sign",
          "-",
          "--identifier",
          COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
          packagedHelperPath,
        ],
        [
          "--verify",
          "--deep",
          "--strict",
          "--test-requirement",
          `=identifier "${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"`,
          packagedHelperPath,
        ],
        ["--force", "--deep", "--sign", "-", payloadPath],
        [
          "--verify",
          "--deep",
          "--strict",
          "--test-requirement",
          `=identifier "${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"`,
          packagedHelperPath,
        ],
        ["--verify", "--deep", "--strict", payloadPath],
      ],
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("Electron producer uses raw filesystem for regular app.asar and failure cleanup", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "capsule-raw-fs-"));
  try {
    const sourceAppDir = path.join(
      root,
      "source",
      "apps",
      "root-worker-prototype",
    );
    const codexRsDir = path.join(root, "source", "codex-rs");
    const appServerBinaryPath = path.join(root, "app-server");
    const compactPath = path.join(root, "COMPACT.md");
    fs.mkdirSync(sourceAppDir, { recursive: true });
    fs.mkdirSync(codexRsDir, { recursive: true });
    fs.writeFileSync(appServerBinaryPath, "server", { mode: 0o755 });
    fs.writeFileSync(compactPath, "compact");
    writeComputerUseHelperSources(path.join(root, "source"), sourceAppDir);
    const plan = {
      appServerBinaryPath,
      codexRsDir,
      commandEnv: {},
      defaultCompactPromptSourcePath: compactPath,
      sourceAppDir,
      stateRoot: path.join(root, "state"),
      workspace: path.join(root, "source"),
    };
    const appAsarSuffix = path.join("Contents", "Resources", "app.asar");
    const patchedFs = new Proxy(fs, {
      get(target, property) {
        if (property === "lstatSync") {
          return (targetPath) => {
            if (targetPath.endsWith(appAsarSuffix)) {
              return {
                isDirectory: () => true,
                isFile: () => false,
                isSymbolicLink: () => false,
                mode: 0o755,
                nlink: 1,
              };
            }
            return target.lstatSync(targetPath);
          };
        }
        if (property === "rmSync") {
          return (targetPath, options) => {
            if (
              targetPath.includes("activation-raw-failure") &&
              fs.existsSync(
                path.join(
                  targetPath,
                  "payload",
                  `${APP_NAME}.app`,
                  appAsarSuffix,
                ),
              )
            ) {
              const error = new Error(
                `not a directory, rmdir '${path.join(targetPath, appAsarSuffix)}'`,
              );
              error.code = "ENOTDIR";
              throw error;
            }
            return target.rmSync(targetPath, options);
          };
        }
        return target[property];
      },
    });
    let rawAppAsarStats = 0;
    const rawFs = new Proxy(fs, {
      get(target, property) {
        if (property === "lstatSync") {
          return (targetPath) => {
            if (targetPath.endsWith(appAsarSuffix)) {
              rawAppAsarStats += 1;
            }
            return target.lstatSync(targetPath);
          };
        }
        return target[property];
      },
    });

    assert.throws(
      () =>
        updateInstalledArtifacts(plan, {
          activationId: "activation-raw-failure",
          defaultFsOps: patchedFs,
          isElectron: true,
          loadOriginalFileSystem: () => rawFs,
          sourceCommit: "deadbeef",
          runCommand(command, args) {
            if (handleFakeSwiftc(command, args)) {
              return;
            }
            if (command === "pnpm" && args.includes("@electron/packager")) {
              const out = args.find((arg) => arg.startsWith("--out=")).slice(6);
              const payload = path.join(
                out,
                `${APP_NAME}-darwin-arm64`,
                `${APP_NAME}.app`,
              );
              const executable = path.join(
                payload,
                "Contents",
                "MacOS",
                APP_NAME,
              );
              fs.mkdirSync(path.dirname(executable), { recursive: true });
              fs.writeFileSync(executable, "#!/bin/sh\n", { mode: 0o755 });
              fs.mkdirSync(path.join(payload, "Contents", "Resources"), {
                recursive: true,
              });
              fs.writeFileSync(
                path.join(payload, "Contents", "Resources", "app.asar"),
                "asar",
              );
            }
            if (command === "codesign" && args[0] === "--verify") {
              throw new Error("signature verification failed");
            }
          },
        }),
      /signature verification failed/,
    );
    assert.equal(
      fs.existsSync(
        path.join(plan.stateRoot, "incoming", "activation-raw-failure"),
      ),
      false,
    );
    assert.ok(rawAppAsarStats > 0);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("producer preserves the primary failure when incoming cleanup also fails", () => {
  const root = fs.mkdtempSync(
    path.join(os.tmpdir(), "capsule-cleanup-failure-"),
  );
  const fsOps = new Proxy(fs, {
    get(target, property) {
      if (property === "rmSync") {
        return (targetPath, options) => {
          if (targetPath.endsWith("activation-cleanup-failure")) {
            throw new Error("secondary cleanup failure");
          }
          return target.rmSync(targetPath, options);
        };
      }
      return target[property];
    },
  });
  try {
    const sourceAppDir = path.join(root, "source-app");
    const codexRsDir = path.join(root, "codex-rs");
    fs.mkdirSync(sourceAppDir, { recursive: true });
    fs.mkdirSync(codexRsDir, { recursive: true });
    assert.throws(
      () =>
        updateInstalledArtifacts(
          {
            appServerBinaryPath: path.join(root, "missing-app-server"),
            codexRsDir,
            commandEnv: {},
            defaultCompactPromptSourcePath: path.join(root, "missing-compact"),
            sourceAppDir,
            stateRoot: path.join(root, "state"),
            workspace: root,
          },
          {
            activationId: "activation-cleanup-failure",
            fsOps,
            runCommand() {
              throw new Error("primary build failure");
            },
          },
        ),
      (error) => {
        assert.match(error.message, /^primary build failure;/);
        assert.match(error.message, /secondary cleanup failure/);
        assert.equal(error.cleanupError?.message, "secondary cleanup failure");
        return true;
      },
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("prepared candidate removal uses Electron original-fs", async () => {
  const calls = [];
  await removeInstalledArtifactTree("/tmp/candidate", {
    defaultFsOps: {
      promises: {
        async rm() {
          throw new Error("patched fs should not be used");
        },
      },
    },
    isElectron: true,
    loadOriginalFileSystem: () => ({
      promises: {
        async rm(targetPath, options) {
          calls.push([targetPath, options]);
        },
      },
    }),
  });
  assert.deepEqual(calls, [
    ["/tmp/candidate", { force: true, recursive: true }],
  ]);
});

test("normalization rejects hard links", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "capsule-hardlink-"));
  try {
    const first = path.join(root, "first");
    fs.writeFileSync(first, "same");
    fs.linkSync(first, path.join(root, "second"));
    assert.throws(
      () => normalizeRuntimeCapsuleTree(root),
      /must not be a hard link/,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});
