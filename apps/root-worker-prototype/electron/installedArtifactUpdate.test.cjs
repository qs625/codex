"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const {
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
  COMPUTER_USE_HELPER_EXECUTABLE_RELATIVE_PATH,
  COMPUTER_USE_HELPER_APP_NAME,
  assertNotAdhocSigned,
  assertSignedBundle,
  materializeStableComputerUseHelperApp,
  normalizeRuntimeCapsuleTree,
  resolveCodesignIdentity,
  resolveRuntimeLauncherStateRoot,
  signRuntimeBundleWithComputerUseHelper,
  stagePayloadResources,
  verifyRuntimeBundleWithComputerUseHelper,
  __test: {
    COMPUTER_USE_PACKAGED_MCP_CONFIG_RELATIVE_PATH,
    COMPUTER_USE_NATIVE_SCRIPT_FILE,
    resolveInstalledArtifactFileSystem,
  },
} = require("./installedArtifactUpdate.cjs");

const SIGNED_DVV_OUTPUT = [
  "Executable=/tmp/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime",
  "Identifier=com.openai.root-worker-prototype.runtime.dev",
  "Format=app bundle with Mach-O thin (arm64)",
  "CodeDirectory v=20400 size=2909 flags=0x10000(runtime) hashes=84+3 location=embedded",
  "Authority=Codex Dev Local Signer",
  "Authority=Codex Dev Local Signer",
].join("\n");

const ADHOC_DVV_OUTPUT = [
  "CodeDirectory v=20400 size=2909 flags=0x2(adhoc) hashes=84+3 location=embedded",
  "Signature=adhoc",
  "TeamIdentifier=not set",
].join("\n");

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
}

function compileFakeNativeHelper({ fsOps = fs, sourcePath, targetPath }) {
  assert.match(sourcePath, /computerUseMacNative\.swift$/);
  fsOps.mkdirSync(path.dirname(targetPath), { recursive: true });
  fsOps.writeFileSync(
    targetPath,
    `#!/bin/sh
exit 1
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

test("resolveCodesignIdentity defaults to adhoc and trims explicit identities", () => {
  assert.equal(resolveCodesignIdentity({}), "-");
  assert.equal(resolveCodesignIdentity(undefined), "-");
  assert.equal(resolveCodesignIdentity({ MORPHEUS_CODESIGN_IDENTITY: "" }), "-");
  assert.equal(
    resolveCodesignIdentity({ MORPHEUS_CODESIGN_IDENTITY: "   " }),
    "-",
  );
  assert.equal(
    resolveCodesignIdentity({
      MORPHEUS_CODESIGN_IDENTITY: "  Codex Dev Local Signer  ",
    }),
    "Codex Dev Local Signer",
  );
});

test("assertNotAdhocSigned accepts Authority output and rejects adhoc or authority-less output", () => {
  assert.equal(assertNotAdhocSigned(SIGNED_DVV_OUTPUT), SIGNED_DVV_OUTPUT);
  assert.throws(
    () => assertNotAdhocSigned(ADHOC_DVV_OUTPUT),
    /adhoc-signed bundle/,
  );
  assert.throws(
    () => assertNotAdhocSigned("CodeDirectory flags=0x10000(runtime)\nTeamIdentifier=not set"),
    /without a signing Authority/,
  );
  assert.throws(() => assertNotAdhocSigned(""), /without a signing Authority/);
});

test("assertSignedBundle verifies deep strict and requires non-adhoc Authority", () => {
  const calls = [];
  const runCommand = (command, args, options) => {
    calls.push({ command, args, options });
    if (args[0] === "-dvv") return SIGNED_DVV_OUTPUT;
    return "";
  };

  assert.equal(
    assertSignedBundle({ appPath: "/tmp/Outer.app", cwd: "/repo", runCommand }),
    SIGNED_DVV_OUTPUT,
  );
  assert.deepEqual(calls[0], {
    command: "codesign",
    args: ["--verify", "--deep", "--strict", "/tmp/Outer.app"],
    options: { cwd: "/repo" },
  });
  assert.deepEqual(calls[1], {
    command: "codesign",
    args: ["-dvv", "/tmp/Outer.app"],
    options: { cwd: "/repo", capture: true, captureStderr: true },
  });

  const adhocCalls = [];
  assert.throws(
    () =>
      assertSignedBundle({
        appPath: "/tmp/Outer.app",
        runCommand(command, args, options) {
          adhocCalls.push({ command, args, options });
          return args[0] === "-dvv" ? { stderr: ADHOC_DVV_OUTPUT } : "";
        },
      }),
    /adhoc-signed bundle/,
  );
  assert.equal(adhocCalls.length, 2);
});

test("signRuntimeBundleWithComputerUseHelper keeps default adhoc argv", () => {
  const calls = [];
  signRuntimeBundleWithComputerUseHelper({
    helperAppPath: "/tmp/helper.app",
    outerAppPath: "/tmp/Outer.app",
    cwd: "/repo",
    runCommand(command, args, options) {
      calls.push({ command, args, options });
      return "";
    },
  });

  assert.equal(calls.length, 5);
  assert.deepEqual(calls[0].args, [
    "--force",
    "--sign",
    "-",
    "--identifier",
    COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
    "/tmp/helper.app",
  ]);
  assert.deepEqual(calls[1].args, [
    "--verify",
    "--deep",
    "--strict",
    "--test-requirement",
    `=identifier "${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"`,
    "/tmp/helper.app",
  ]);
  assert.deepEqual(calls[2].args, [
    "--force",
    "--deep",
    "--sign",
    "-",
    "/tmp/Outer.app",
  ]);
  assert.deepEqual(calls[3].args, [
    "--verify",
    "--deep",
    "--strict",
    "--test-requirement",
    `=identifier "${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"`,
    "/tmp/helper.app",
  ]);
  assert.deepEqual(calls[4].args, [
    "--verify",
    "--deep",
    "--strict",
    "/tmp/Outer.app",
  ]);
});

test("signRuntimeBundleWithComputerUseHelper injects identity and validates both bundles", () => {
  const calls = [];
  signRuntimeBundleWithComputerUseHelper({
    helperAppPath: "/tmp/helper.app",
    outerAppPath: "/tmp/Outer.app",
    cwd: "/repo",
    identity: "Codex Dev Local Signer",
    runCommand(command, args, options) {
      calls.push({ command, args, options });
      if (args[0] === "-dvv") {
        return args.at(-1) === "/tmp/helper.app"
          ? SIGNED_DVV_OUTPUT
          : { stderr: SIGNED_DVV_OUTPUT };
      }
      return "";
    },
  });

  assert.deepEqual(calls[0].args, [
    "--force",
    "--sign",
    "Codex Dev Local Signer",
    "--identifier",
    COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
    "/tmp/helper.app",
  ]);
  assert.deepEqual(
    calls.find(
      ({ args }) => args[0] === "--force" && args.includes("--deep"),
    ).args,
    [
      "--force",
      "--deep",
      "--sign",
      "Codex Dev Local Signer",
      "/tmp/Outer.app",
    ],
  );
  assert.deepEqual(
    calls.filter(({ args }) => args[0] === "-dvv").map(({ args }) => args),
    [
      ["-dvv", "/tmp/helper.app"],
      ["-dvv", "/tmp/Outer.app"],
    ],
  );
});

test("signRuntimeBundleWithComputerUseHelper rejects adhoc output for explicit identity", () => {
  assert.throws(
    () =>
      signRuntimeBundleWithComputerUseHelper({
        helperAppPath: "/tmp/helper.app",
        outerAppPath: "/tmp/Outer.app",
        identity: "Codex Dev Local Signer",
        runCommand(command, args) {
          return args[0] === "-dvv" ? ADHOC_DVV_OUTPUT : "";
        },
      }),
    /adhoc-signed bundle/,
  );
});

test("verifyRuntimeBundleWithComputerUseHelper stays compatible and opts into strict identity validation", () => {
  const defaultCalls = [];
  verifyRuntimeBundleWithComputerUseHelper({
    helperAppPath: "/tmp/helper.app",
    outerAppPath: "/tmp/Outer.app",
    runCommand(command, args) {
      defaultCalls.push(args);
      return "";
    },
  });
  assert.equal(defaultCalls.length, 2);
  assert.equal(defaultCalls.some((args) => args[0] === "-dvv"), false);

  const signedCalls = [];
  verifyRuntimeBundleWithComputerUseHelper({
    helperAppPath: "/tmp/helper.app",
    outerAppPath: "/tmp/Outer.app",
    requireSigned: true,
    runCommand(command, args) {
      signedCalls.push(args);
      return args[0] === "-dvv" ? SIGNED_DVV_OUTPUT : "";
    },
  });
  assert.deepEqual(
    signedCalls.map((args) => args[0]),
    ["--verify", "-dvv", "--verify", "-dvv"],
  );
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
    const config = fs.readFileSync(
      path.join(
        target,
        ...COMPUTER_USE_PACKAGED_MCP_CONFIG_RELATIVE_PATH.split(path.sep),
      ),
      "utf8",
    );
    assert.match(config, /\[mcp_servers\.computer_use\]/);
    assert.ok(config.includes('url = "http://127.0.0.1:1/mcp"'));
    assert.ok(
      config.includes(
        'bearer_token_env_var = "MORPHEUS_COMPUTER_USE_HTTP_BEARER_TOKEN"',
      ),
    );
    assert.doesNotMatch(config, /command|env_vars|OVERLAY_SOCKET/);
    assert.doesNotMatch(config, /computerUseMacNative\.swift/);
    const helperExecutable = path.join(
      target,
      ...COMPUTER_USE_HELPER_EXECUTABLE_RELATIVE_PATH.split(path.sep),
    );
    assert.ok(fs.statSync(helperExecutable).isFile());
    assert.equal(fs.statSync(helperExecutable).mode & 0o111, 0o111);
    assert.doesNotMatch(
      fs.readFileSync(helperExecutable, "utf8"),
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
    assert.equal(
      fs.existsSync(path.join(path.dirname(helperExecutable), "..", "Resources", "server")),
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

test("materializeStableComputerUseHelperApp verifies an existing helper replacement", () => {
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
    assert.equal(commands[2].command, "codesign");
    assertStrictHelperIdentityVerification(
      commands[2].command,
      commands[2].args,
      target,
    );
    assert.equal(readHelperExecutable(target), "new");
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

test("materializeStableComputerUseHelperApp keeps an equivalent signed helper unchanged", () => {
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
      fsOps: fs,
      runCommand(command, args) {
        assertStrictHelperIdentityVerification(command, args, target);
      },
    });

    assert.equal(result.status, "unchanged");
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
