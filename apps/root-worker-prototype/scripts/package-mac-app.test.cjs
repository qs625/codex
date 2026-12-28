"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const test = require("node:test");
const { resolveCargoCommand } = require("../electron/environment.cjs");
const {
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
} = require("../electron/installedArtifactUpdate.cjs");
const {
  collectRuntimeCapsuleEntries,
  computeRuntimeCapsuleReleaseId,
} = require("../electron/runtimeCapsule.cjs");
const {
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
  offlineElectronArgs,
  prepareSeedCapsule,
} = require("./package-mac-app.cjs");
const { packageMacCapsule } = require("./package-mac-capsule.cjs");

test("optional offline Electron rejects absent or wrong ZIP before staging and pins valid argv", (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "offline-electron-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const cwd = path.resolve(__dirname, "..");
  const plan = buildMacAppPackagePlan({ cwd });
  const filename = "electron-v37.10.3-darwin-arm64.zip";
  const zip = path.join(dir, filename);
  const data = Buffer.alloc(70001, 42);
  const digest = require("node:crypto").createHash("sha256").update(data).digest("hex");
  const pkg = require("electron/package.json");
  assert.equal(pkg.version, "37.10.3");
  const fsOps = {
    ...fs,
    readFileSync(file, ...args) {
      if (path.basename(file) === "checksums.json") return JSON.stringify({ [filename]: digest });
      return fs.readFileSync(file, ...args);
    },
    rmSync() { assert.fail("invalid offline input must fail before staging mutation"); },
  };
  const badCapsule = () => packageMacCapsule({ cwd, env: { MORPHEUS_ELECTRON_ZIP_DIR: dir },
    fsOps, platform: "darwin", packageRuntimeCapsule() { assert.fail("must not package"); } });
  assert.deepEqual(offlineElectronArgs(plan, undefined, {}), []);
  assert.throws(badCapsule, /ENOENT/);
  fs.writeFileSync(zip, "wrong");
  assert.throws(badCapsule, /Invalid offline Electron ZIP/);
  fs.writeFileSync(zip, data);
  const offlineArgs = [
    "--electron-version=37.10.3", `--electron-zip-dir=${fs.realpathSync(dir)}`,
  ];
  fs.chmodSync(dir, 0o775);
  assert.throws(badCapsule, /must be owned and not group- or world-writable/);
  fs.chmodSync(dir, 0o755);
  const original = `${zip}.original`;
  fs.renameSync(zip, original);
  fs.symlinkSync(original, zip);
  assert.throws(badCapsule, /Invalid offline Electron ZIP/);
  fs.unlinkSync(zip);
  fs.renameSync(original, zip);

  const stopped = new Error("stop at Packager");
  const stubFs = { ...fsOps, statSync: () => ({ isFile: () => true }),
    rmSync() {}, mkdirSync() {}, copyFileSync() {}, chmodSync() {}, writeFileSync() {} };
  for (const selected of [undefined, dir]) {
    assert.throws(() => packageMacRuntimeCapsule(plan, {
      env: {}, fsOps: stubFs, electronZipDir: selected,
      runCommand(command, args, options) {
        if (command !== process.execPath) return;
        assert.equal(options.cwd, cwd);
        assert.deepEqual(args.slice(1), [
          ...buildElectronPackagerArgs({
            ...plan,
            cwd,
            appVersion: JSON.parse(
              fs.readFileSync(path.join(cwd, "package.json"), "utf8"),
            ).version,
          }),
          ...(selected ? offlineArgs : []),
        ]);
        throw stopped;
      },
    }), (error) => error === stopped);
  }
  assert.throws(() => packageMacRuntimeCapsule(plan, {
    env: { MORPHEUS_CLIENT_VERSION: "9.9.9" }, fsOps: stubFs,
    runCommand(command, args, options) {
      if (command !== process.execPath) return;
      assert.equal(options.cwd, cwd);
      assert.deepEqual(args.slice(1), [
        ...buildElectronPackagerArgs({ ...plan, cwd, appVersion: "9.9.9" }),
      ]);
      throw stopped;
    },
  }), (error) => error === stopped);
  assert.throws(() => packageMacCapsule({
    cwd, platform: "darwin", env: { MORPHEUS_ELECTRON_ZIP_DIR: dir }, fsOps: stubFs,
    packageRuntimeCapsule(runtimePlan, options) {
      fs.writeFileSync(zip, "changed after preflight");
      return packageMacRuntimeCapsule(runtimePlan, {
        ...options, fsOps: stubFs,
        runCommand(command) { assert.notEqual(command, process.execPath); },
      });
    },
  }), /Invalid offline Electron ZIP/);
});

test("both macOS wrappers preserve existing outputs when Packager is absent", (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "missing-mac-packager-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const cwd = path.join(root, "apps", "root-worker-prototype");
  const plan = buildMacAppPackagePlan({ cwd });
  const outputs = [plan.distDir, plan.payloadStagingDir, plan.seedStagingDir, plan.resourceStagingDir];
  for (const dir of outputs) {
    fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(path.join(dir, "prior-output"), "keep");
  }
  for (const entry of [packageMacApp, packageMacCapsule]) {
    assert.throws(() => entry({ cwd, platform: "darwin" }), /Local macOS Packager is missing/);
    for (const dir of outputs) assert.equal(fs.readFileSync(path.join(dir, "prior-output"), "utf8"), "keep");
  }
});

test("Capsule app-server profile pairs fixed cargo arguments and artifact directory", () => {
  for (const profile of [undefined, "release", "profiling"]) {
    const plan = buildMacAppPackagePlan({ cwd: "/repo/apps/root-worker-prototype",
      ...(profile ? { appServerProfile: profile } : {}) });
    const selected = profile ?? "release";
    assert.equal(plan.appServerBinaryPath, `/repo/codex-rs/target/${selected}/app-server`);
    const sentinel = new Error("stop before packaging");
    let cargoArgs;
    assert.throws(() => packageMacRuntimeCapsule(plan, {
      fsOps: { statSync: () => ({ isFile: () => true }), readFileSync: fs.readFileSync },
      runCommand(command, args) {
        if (command === "pnpm") return;
        cargoArgs = args;
        throw sentinel;
      },
    }), (error) => error === sentinel);
    assert.deepEqual(cargoArgs, [
      "build", "--manifest-path", "/repo/codex-rs/Cargo.toml",
      "-p", "app-server", "--bin", "app-server",
      ...(selected === "profiling" ? ["--profile", "profiling"] : ["--release"]),
    ]);
  }
  assert.throws(() => buildMacAppPackagePlan({ appServerProfile: "debug" }), /release or profiling/);
});

test("missing isolated Packager fails before any command can launch", () => {
  const plan = buildMacAppPackagePlan({ cwd: "/fixture/apps/root-worker-prototype" });
  assert.throws(() => packageMacRuntimeCapsule(plan, {
    fsOps: { statSync(file) {
      assert.equal(file, "/fixture/tools/macos-packager/node_modules/@electron/packager/bin/electron-packager.mjs");
      return undefined;
    } },
    runCommand() { assert.fail("must fail before running any command"); },
  }), /Local macOS Packager is missing/);
});

test("Capsule-local malloc pin hashes final deep-signed binary before outer seal and manifest", (t) => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "capsule-pin-")));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const crypto = require("node:crypto");
  const plan = buildMacAppPackagePlan({ cwd: path.join(root, "apps", "root-worker-prototype"),
    diagnosticMalloc: true });
  assert.equal(plan.appServerProfile, "release");
  const resources = path.join(plan.payloadBundlePath, "Contents", "Resources");
  const native = path.join(resources, "bin", "app-server");
  fs.mkdirSync(path.dirname(native), { recursive: true });
  const bytes = Buffer.alloc(64);
  bytes.writeUInt32LE(0xfeedfacf, 0);
  bytes.writeUInt32LE(2, 12);
  fs.writeFileSync(native, bytes, { mode: 0o755 });
  const payloadExecutable = path.join(plan.payloadBundlePath, "Contents", "MacOS", "Root Worker Runtime");
  fs.mkdirSync(path.dirname(payloadExecutable), { recursive: true });
  fs.writeFileSync(payloadExecutable, bytes, { mode: 0o755 });
  const commands = [];
  const manifest = prepareSeedCapsule(plan, { runCommand(command, args) {
    commands.push(args);
    const staged = path.join(plan.seedPayloadPath, "Contents", "Resources");
    const pin = path.join(staged, "morpheus-diagnostic-malloc.json");
    if (args.includes("--force") && args.includes("--deep")) {
      assert.equal(fs.existsSync(pin), false);
      // Model deep-sign mutating nested executable bytes before the hash.
      fs.appendFileSync(path.join(staged, "bin", "app-server"), "signed");
    }
    if (args.includes("--force") && !args.includes("--deep") &&
        args.at(-1) === plan.seedPayloadPath) assert.equal(fs.existsSync(pin), true);
  } });
  const staged = path.join(plan.seedPayloadPath, "Contents", "Resources");
  const pin = JSON.parse(fs.readFileSync(path.join(staged, "morpheus-diagnostic-malloc.json")));
  assert.equal(fs.statSync(path.join(staged, "morpheus-diagnostic-malloc.json")).mode & 0o777, 0o644);
  assert.equal(pin.binary, "bin/app-server");
  assert.equal(pin.sha256, crypto.createHash("sha256")
    .update(fs.readFileSync(path.join(staged, "bin", "app-server"))).digest("hex"));
  assert.ok(manifest.entries.some((entry) => entry.path.endsWith("/morpheus-diagnostic-malloc.json")));
  assert.ok(commands.some((args) => args.includes("--force") && !args.includes("--deep") &&
    args.at(-1) === plan.seedPayloadPath));
  assert.equal(buildMacAppPackagePlan().diagnosticMalloc, false);
});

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
  return { helper, runtime: plan.payloadBundlePath };
}

test("package plan separates outer app, payload staging, and Seed Capsule", () => {
  const plan = buildMacAppPackagePlan({ cwd: "/repo/apps/root-worker-prototype" });
  assert.equal(
    plan.appBundlePath,
    "/repo/apps/root-worker-prototype/dist-app/Root Worker Prototype-darwin-arm64/Root Worker Prototype.app",
  );
  assert.match(plan.payloadBundlePath, /dist-capsule-payload/);
  assert.match(plan.seedCapsuleDir, /Contents\/Resources\/seed-capsule$/);
  assert.equal(LAUNCHER_BINARY_NAME, "runtime-capsule-launcher");
  assert.match(
    plan.launcherBinaryPath,
    /target\/release\/runtime-capsule-launcher$/,
  );
  assert.match(plan.launcherExecutablePath, /Contents\/MacOS\/MorpheusLauncher$/);
  assert.match(plan.appIconSourcePath, /assets\/morpheus-icon\.icns$/);
  assert.match(plan.appIconResourcePath, /Contents\/Resources\/morpheus-icon\.icns$/);
  assert.match(plan.payloadIconResourcePath, /Contents\/Resources\/morpheus-icon\.icns$/);
  assert.match(
    plan.computerUseHelperResourceDir,
    new RegExp(`dist-package-resources\\/${COMPUTER_USE_HELPER_RESOURCE_DIR_NAME}$`),
  );
});

test("Electron packager creates the complete inner Runtime app", () => {
  const args = buildElectronPackagerArgs({
    cwd: "/repo/apps/root-worker-prototype",
    payloadStagingDir: "/repo/payload",
    binResourceDir: "/repo/resources/bin",
    computerUseHelperResourceDir: "/repo/resources/computer-use-helper",
    defaultConfigResourceDir: "/repo/resources/default-config",
  });
  assert.deepEqual(args.slice(0, 2), [".", "Root Worker Runtime"]);
  assert.ok(args.includes("--extend-info=electron/PayloadInfo.plist"));
  assert.ok(args.includes("--icon=assets/morpheus-icon"));
  assert.ok(args.includes("--asar"));
  for (const generated of [
    "dist-app",
    "dist-package-resources",
    "dist-capsule-payload",
    "dist-seed-capsule",
  ]) {
    assert.ok(args.includes(`--ignore=^/${generated}($|/)`));
  }
  assert.ok(args.includes("--extra-resource=../../resources/bin"));
  assert.ok(args.includes("--extra-resource=../../resources/computer-use-helper"));
  assert.ok(args.includes("--extra-resource=../../resources/default-config"));
  assert.equal(
    args.some((arg) => arg.endsWith("/resources/native")),
    false,
  );
  assert.equal(args.some((arg) => arg.startsWith("--app-version=")), false);
  assert.ok(
    buildElectronPackagerArgs({
      cwd: "/repo/apps/root-worker-prototype",
      payloadStagingDir: "/repo/payload",
      binResourceDir: "/repo/resources/bin",
      computerUseHelperResourceDir: "/repo/resources/computer-use-helper",
      defaultConfigResourceDir: "/repo/resources/default-config",
      appVersion: "1.4.0",
    }).includes("--app-version=1.4.0"),
  );
});

test("only the packaged Runtime payload owns regular macOS UI lifecycle", () => {
  const outerInfo = fs.readFileSync(
    path.join(__dirname, "../electron/Info.plist"),
    "utf8",
  );
  const payloadInfo = fs.readFileSync(
    path.join(__dirname, "../electron/PayloadInfo.plist"),
    "utf8",
  );
  assert.doesNotMatch(payloadInfo, /<key>LSUIElement<\/key>/);
  assert.match(
    fs.readFileSync(path.join(__dirname, "package-mac-app.cjs"), "utf8"),
    /--extend-info=electron\/PayloadInfo\.plist/,
  );
  // The local Capsule producer (and its `PayloadInfo.plist` staging) was
  // removed; Capsules are now produced by the canonical CI path, so only the
  // packager owns the payload Info.plist extension.
  assert.doesNotMatch(
    fs.readFileSync(
      path.join(__dirname, "../electron/installedArtifactUpdate.cjs"),
      "utf8",
    ),
    /PayloadInfo\.plist/,
  );
  const launcherSource = fs.readFileSync(
    path.join(
      __dirname,
      "../../../codex-rs/runtime-launcher/src/main.rs",
    ),
    "utf8",
  );
  assert.doesNotMatch(launcherSource, /NSApplication|setActivationPolicy|macos_app/);
  assert.match(outerInfo, /<key>LSUIElement<\/key>\s*<true\/>/);
  const payloadMain = fs.readFileSync(
    path.join(__dirname, "../electron/main.cjs"),
    "utf8",
  );
  assert.doesNotMatch(
    payloadMain,
    /payloadActivation|RUNTIME_CAPSULE_ACTIVATION_SOCKET_PATH|RUNTIME_CAPSULE_ACTIVATION_TOKEN/,
  );
  assert.match(
    payloadMain,
    /app\.on\("activate", \(\) => \{\s*void requestPayloadWindowActivation\(\)\.catch\(handleStartupError\);/,
  );
  assert.doesNotMatch(
    payloadMain,
    /app\.on\("activate"[\s\S]{0,160}!app\.isPackaged/,
  );
  assert.match(
    payloadMain,
    /if \(payloadLaunchClaim\.ok\) \{\s*void \(\s*computerUseHttpProxy\?\.start\(\)/,
  );
  assert.doesNotMatch(
    payloadMain,
    /computerUseHttpProxy\?\.start\(\)[\s\S]{0,500}\.finally\(/,
  );
  assert.doesNotMatch(
    payloadMain,
    /environmentOptions:\s*\{\s*resolvedComputerUseHelper/,
  );
  assert.match(
    payloadMain,
    /async function stopRootWorkerDirectChildren[\s\S]{0,900}await computerUseHttpProxy\?\.stop\(\)[\s\S]{0,200}computerUseHttpSupervisor\?\.stop\(\)[\s\S]{0,900}await appServerClient\.stop\(reason\)/,
  );
  assert.match(
    payloadMain,
    /async function exitPayloadAfterOwnedChildrenStopped[\s\S]{0,500}await stopRootWorkerDirectChildren\(reason\)[\s\S]{0,300}app\.exit\(code\)/,
  );
  assert.match(
    payloadMain,
    /createAppRelaunchAdapter\(\{[\s\S]{0,250}beforeExit: \(reason\) =>\s*stopRootWorkerDirectChildren\(reason \?\? "application relaunch"\)/,
  );
  assert.match(
    payloadMain,
    /async function handleStartupError[\s\S]{0,700}await exitPayloadAfterOwnedChildrenStopped\(1, "payload startup failure"\)/,
  );
  assert.match(
    payloadMain,
    /app\.on\("before-quit"[\s\S]{0,700}stopRootWorkerDirectChildren\("application quit"\)[\s\S]{0,400}app\.quit\(\)/,
  );
  assert.equal(
    [...payloadMain.matchAll(/app\.exit\(/g)].length,
    2,
    "payload main may exit directly only before helper construction or inside the proven-stop exit helper",
  );
  assert.ok(
    payloadMain.indexOf("app.exit(payloadLaunchClaim.exitCode)") <
      payloadMain.indexOf("const computerUseHttpSupervisor"),
    "unmanaged payload rejection must remain before helper construction",
  );
  const lifecycleSource = fs.readFileSync(
    path.join(__dirname, "../electron/appLifecycle.cjs"),
    "utf8",
  );
  assert.doesNotMatch(
    lifecycleSource,
    /shutdownComputerUseHelperBeforeExit|shutdownComputerUseHelperForExit|computerUseHelperStopped|computerUseHelperShutdownAttempted|computer-use-helper-exit-unproven|scope controller/i,
  );
  assert.match(
    lifecycleSource,
    /await beforeExit\?\.\(reason\)[\s\S]{0,900}app\.relaunch\(\)[\s\S]{0,320}scheduleExit\(\(\) => app\.exit\(CAPSULE_SWITCH_EXIT_CODE\), exitDelayMs\)/,
  );
  const computerUseNativeSource = fs.readFileSync(
    path.join(__dirname, "../electron/computerUseMacNative.swift"),
    "utf8",
  );
  assert.match(computerUseNativeSource, /CommandLine\.arguments\[1\] == "http-server"/);
  assert.doesNotMatch(
    computerUseNativeSource,
    /CommandLine\.arguments\[1\] == "mcp-server"|func runMcpServer\(|func writeMcpResponse\(/,
  );
  assert.equal(
    fs.existsSync(
      path.join(
        __dirname,
        "../../../scripts/morpheus-computer-use-overlay-helper.cjs",
      ),
    ),
    false,
  );
  assert.match(
    payloadMain,
    /if \(payloadLaunchClaim\.ok\) \{\s*app\s*\.whenReady\(\)/,
  );
  assert.match(
    payloadMain,
    /await appServerClient\.ready\(\);\s*const window = await restoreBrowserStartupWindows\(\);\s*resolvePayloadStartupReady\(\);/,
  );
  assert.match(
    payloadMain,
    /function requestPayloadWindowActivation\(\) \{\s*return payloadStartupReady\.then\(\(\) =>\s*fatalPayloadExitRequested \? null : activateCurrentPayloadWindow\(\)\);/,
  );
  assert.doesNotMatch(
    payloadMain,
    /const window = await createWindow\(\);\s*resolvePayloadStartupReady/,
  );
});

test("Launcher build uses the generic Cargo bin and embeds the Seed release", () => {
  const commands = [];
  buildLauncher(
    {
      codexRsCargoManifestPath: "/repo/codex-rs/Cargo.toml",
      repoRoot: "/repo",
    },
    `sha256:${"a".repeat(64)}`,
    {
      runCommand(command, args, options) {
        commands.push([command, args, options]);
      },
    },
  );
  assert.equal(commands[0][0], resolveCargoCommand());
  assert.ok(commands[0][1].includes("runtime-capsule-launcher"));
  assert.equal(
    commands[0][2].env.RUNTIME_CAPSULE_SEED_RELEASE_ID,
    `sha256:${"a".repeat(64)}`,
  );
  assert.equal(
    commands[0][2].env.RUNTIME_CAPSULE_BUNDLE_ID,
    "com.openai.root-worker-prototype.dev",
  );
});

test("full mac packaging reuses the Runtime Capsule stage before Launcher packaging", () => {
  const source = fs.readFileSync(path.join(__dirname, "package-mac-app.cjs"), "utf8");
  const fullPackageStart = source.indexOf("function packageMacApp");
  const runtimePackageStart = source.indexOf("function packageMacRuntimeCapsule");
  const capsuleCall = source.indexOf("packageRuntimeCapsule(plan", fullPackageStart);
  const launcherCall = source.indexOf("buildLauncher(plan, manifest.releaseId)", fullPackageStart);
  const dmgReference = source.indexOf("create-mac-dmg", fullPackageStart);
  const packagerCall = source.indexOf("packagerCli,", runtimePackageStart);
  const iconInstallCall = source.indexOf("installPayloadAppIcon(plan", runtimePackageStart);
  const seedPrepareCall = source.indexOf("prepareSeedCapsule(plan", runtimePackageStart);

  assert.notEqual(fullPackageStart, -1);
  assert.notEqual(runtimePackageStart, -1);
  assert.notEqual(capsuleCall, -1);
  assert.notEqual(launcherCall, -1);
  assert.notEqual(packagerCall, -1);
  assert.notEqual(iconInstallCall, -1);
  assert.notEqual(seedPrepareCall, -1);
  assert.ok(capsuleCall < launcherCall);
  assert.ok(packagerCall < iconInstallCall);
  assert.ok(iconInstallCall < seedPrepareCall);
  assert.equal(dmgReference, -1);
  assert.equal(typeof packageMacRuntimeCapsule, "function");
});

test("packageMacApp validates and forwards MORPHEUS_ELECTRON_ZIP_DIR before staging", () => {
  const cwd = path.resolve(__dirname, "..");
  const plan = buildMacAppPackagePlan({ cwd });
  assert.throws(
    () => packageMacApp({
      cwd,
      platform: "darwin",
      env: { MORPHEUS_CLIENT_VERSION: "not-a-version" },
      requirePackager() {},
    }),
    /MORPHEUS_CLIENT_VERSION must be a semantic version/,
  );
  assert.throws(
    () => packageMacApp({
      cwd,
      platform: "darwin",
      env: { MORPHEUS_ELECTRON_ZIP_DIR: "relative/dir" },
      requirePackager() {},
      fsOps: {
        ...fs,
        rmSync() { assert.fail("invalid zip dir must fail before clearing staging"); },
      },
    }),
    /must be an absolute directory path/,
  );

  const env = {};
  const stopped = new Error("stop at Runtime Capsule");
  assert.throws(
    () => packageMacApp({
      cwd,
      platform: "darwin",
      env,
      requirePackager() {},
      fsOps: { ...fs, rmSync() {} },
      packageRuntimeCapsule(runtimePlan, options) {
        assert.equal(runtimePlan.appBundlePath, plan.appBundlePath);
        assert.equal(options.electronZipDir, undefined);
        assert.equal(options.env, env);
        throw stopped;
      },
    }),
    (error) => error === stopped,
  );
});

test("client version is publishable and matches the outer Info.plist", () => {
  const pkg = JSON.parse(
    fs.readFileSync(path.join(__dirname, "..", "package.json"), "utf8"),
  );
  const info = fs.readFileSync(
    path.join(__dirname, "..", "electron", "Info.plist"),
    "utf8",
  );
  assert.match(
    pkg.version,
    /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z.-]+)?$/,
  );
  // client-release.yaml refuses to publish 0.0.0: the feed would always be
  // "up to date" and no client could ever be offered an update.
  assert.notEqual(pkg.version, "0.0.0");
  assert.ok(
    info.includes(
      `<key>CFBundleShortVersionString</key>\n  <string>${pkg.version}</string>`,
    ),
  );
});

test("assembleOuterApp writes the packaged client version into the outer Info.plist", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "outer-app-version-"));
  try {
    const cwd = path.join(root, "apps", "root-worker-prototype");
    fs.mkdirSync(cwd, { recursive: true });
    const plan = buildMacAppPackagePlan({ cwd });
    fs.mkdirSync(path.dirname(plan.launcherBinaryPath), { recursive: true });
    fs.writeFileSync(plan.launcherBinaryPath, "launcher", { mode: 0o755 });
    fs.mkdirSync(path.dirname(plan.outerInfoPlistSourcePath), {
      recursive: true,
    });
    fs.writeFileSync(
      plan.outerInfoPlistSourcePath,
      fs.readFileSync(
        path.join(__dirname, "..", "electron", "Info.plist"),
        "utf8",
      ),
    );
    fs.mkdirSync(path.dirname(plan.appIconSourcePath), { recursive: true });
    fs.writeFileSync(plan.appIconSourcePath, "icon");
    fs.mkdirSync(plan.seedStagingDir, { recursive: true });

    assembleOuterApp(plan, { appVersion: "2.3.4" });
    const info = fs.readFileSync(plan.appBundleInfoPlistPath, "utf8");
    assert.ok(
      info.includes(
        "<key>CFBundleShortVersionString</key>\n  <string>2.3.4</string>",
      ),
    );

    // Without an explicit version the checked-in Info.plist is copied as-is.
    assembleOuterApp(plan);
    assert.equal(
      fs.readFileSync(plan.appBundleInfoPlistPath, "utf8"),
      fs.readFileSync(plan.outerInfoPlistSourcePath, "utf8"),
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("Seed Capsule contains the signed complete payload and outer app contains only Launcher plus Seed", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "seed-package-"));
  try {
    const cwd = path.join(root, "apps", "root-worker-prototype");
    fs.mkdirSync(cwd, { recursive: true });
    const plan = buildMacAppPackagePlan({ cwd });
    const executable = path.join(
      plan.payloadBundlePath,
      "Contents",
      "MacOS",
      "Root Worker Runtime",
    );
    fs.mkdirSync(path.dirname(executable), { recursive: true });
    fs.writeFileSync(executable, "#!/bin/sh\n", { mode: 0o755 });
    fs.mkdirSync(path.dirname(plan.launcherBinaryPath), { recursive: true });
    fs.writeFileSync(plan.launcherBinaryPath, "launcher", { mode: 0o755 });
    fs.mkdirSync(path.dirname(plan.outerInfoPlistSourcePath), {
      recursive: true,
    });
    fs.writeFileSync(plan.outerInfoPlistSourcePath, "<plist/>");
    fs.mkdirSync(path.dirname(plan.appIconSourcePath), { recursive: true });
    fs.writeFileSync(plan.appIconSourcePath, "icon");
    const commands = [];
    const manifest = prepareSeedCapsule(plan, {
      sourceCommit: "deadbeef",
      runCommand(command, args) {
        commands.push([command, args]);
      },
    });
    assembleOuterApp(plan, { appVersion: "1.2.3" });
    assert.ok(
      fs
        .readFileSync(plan.appBundleInfoPlistPath, "utf8")
        .includes(
          "<key>CFBundleShortVersionString</key>\n  <string>1.2.3</string>",
        ),
    );
    assertMacRuntimeLayout(plan, manifest);
    assert.match(manifest.releaseId, /^sha256:[0-9a-f]{64}$/);
    assert.equal(commands.filter(([command]) => command === "codesign").length, 5);
    assert.equal(
      fs.existsSync(path.join(plan.appBundlePath, "Contents", "Frameworks")),
      false,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test(
  "prepareSeedCapsule keeps the nested Computer Use helper strict-valid after outer signing",
  { skip: process.platform !== "darwin" },
  () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "seed-codesign-"));
    try {
      const cwd = path.join(root, "apps", "root-worker-prototype");
      fs.mkdirSync(cwd, { recursive: true });
      const plan = buildMacAppPackagePlan({ cwd });
      writeSyntheticRuntimeBundle(plan);

      const manifest = prepareSeedCapsule(plan, {
        sourceCommit: "deadbeef",
        runCommand: runChecked,
      });
      const helper = path.join(
        plan.seedPayloadPath,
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
      runChecked("codesign", [
        "--verify",
        "--deep",
        "--strict",
        plan.seedPayloadPath,
      ]);
      assert.equal(
        fs.existsSync(
          path.join(
            helper,
            "Contents",
            "MacOS",
            "Root Worker Computer Use",
          ),
        ),
        true,
      );
      assert.equal(
        fs.existsSync(
          path.join(
            helper,
            "Contents",
            "Resources",
            "server",
            "computerUseMacNative.swift",
          ),
        ),
        false,
      );
      assert.equal(
        computeRuntimeCapsuleReleaseId(manifest),
        manifest.releaseId,
      );
      assert.deepEqual(
        collectRuntimeCapsuleEntries(plan.seedStagingDir),
        manifest.entries,
      );
      assert.equal(manifest.metadata.sourceCommit, "deadbeef");
    } finally {
      fs.rmSync(root, { force: true, recursive: true });
    }
  },
);

test("outer signing does not recursively mutate the sealed Seed Capsule", () => {
  const commands = [];
  const plan = {
    appIconResourcePath: "/tmp/Outer.app/Contents/Resources/morpheus-icon.icns",
    appBundleInfoPlistPath: "/tmp/Outer.app/Contents/Info.plist",
    appBundlePath: "/tmp/Outer.app",
    launcherExecutablePath: "/tmp/Outer.app/Contents/MacOS/MorpheusLauncher",
    seedCapsuleDir: "/tmp/Outer.app/Contents/Resources/seed-capsule",
    sourceAppDir: "/repo",
  };
  finalizeMacRuntimeBundle(
    plan,
    { releaseId: `sha256:${"a".repeat(64)}` },
    {
      fsOps: {
        lstatSync() {
          return { isFile: () => true };
        },
        existsSync() {
          return false;
        },
      },
      runCommand(command, args) {
        commands.push([command, args]);
      },
    },
  );
  assert.deepEqual(commands[0], [
    "codesign",
    ["--force", "--sign", "-", "/tmp/Outer.app"],
  ]);
  assert.deepEqual(commands[1], [
    "codesign",
    ["--verify", "--deep", "--strict", "/tmp/Outer.app"],
  ]);
});

test("finalizeMacRuntimeBundle signs and validates an injected identity", () => {
  const commands = [];
  const plan = {
    appIconResourcePath: "/tmp/Outer.app/Contents/Resources/morpheus-icon.icns",
    appBundleInfoPlistPath: "/tmp/Outer.app/Contents/Info.plist",
    appBundlePath: "/tmp/Outer.app",
    launcherExecutablePath: "/tmp/Outer.app/Contents/MacOS/MorpheusLauncher",
    seedCapsuleDir: "/tmp/Outer.app/Contents/Resources/seed-capsule",
    sourceAppDir: "/repo",
  };
  finalizeMacRuntimeBundle(
    plan,
    { releaseId: `sha256:${"a".repeat(64)}` },
    {
      env: { MORPHEUS_CODESIGN_IDENTITY: "Codex Dev Local Signer" },
      fsOps: {
        lstatSync() {
          return { isFile: () => true };
        },
        existsSync() {
          return false;
        },
      },
      runCommand(command, args, options) {
        commands.push({ command, args, options });
        if (args[0] === "-dvv") {
          return "Authority=Codex Dev Local Signer\nflags=0x10000(runtime)";
        }
        return "";
      },
    },
  );
  assert.deepEqual(commands.map(({ command, args }) => [command, args]), [
    ["codesign", ["--force", "--sign", "Codex Dev Local Signer", "/tmp/Outer.app"]],
    ["codesign", ["--verify", "--deep", "--strict", "/tmp/Outer.app"]],
    ["codesign", ["-dvv", "/tmp/Outer.app"]],
  ]);
  assert.equal(commands[2].options.capture, true);
});

test("prepareSeedCapsule injects identity into deep signing and diagnostic pin", (t) => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "seed-identity-")));
  t.after(() => fs.rmSync(root, { force: true, recursive: true }));
  const cwd = path.join(root, "apps", "root-worker-prototype");
  fs.mkdirSync(cwd, { recursive: true });
  fs.writeFileSync(path.join(root, "package.json"), "{}\n");
  fs.writeFileSync(path.join(cwd, "package.json"), "{}\n");
  const plan = buildMacAppPackagePlan({
    cwd,
    diagnosticMalloc: true,
  });
  const bytes = Buffer.alloc(64);
  bytes.writeUInt32LE(0xfeedfacf, 0);
  bytes.writeUInt32LE(2, 12);
  for (const file of [
    path.join(plan.payloadBundlePath, "Contents", "Resources", "bin", "app-server"),
    path.join(plan.payloadBundlePath, "Contents", "MacOS", "Root Worker Runtime"),
  ]) {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, bytes, { mode: 0o755 });
  }
  const commands = [];
  prepareSeedCapsule(plan, {
    env: { MORPHEUS_CODESIGN_IDENTITY: "Codex Dev Local Signer" },
    runCommand(command, args, options) {
      commands.push({ command, args, options });
      if (args[0] === "-dvv") {
        return "Authority=Codex Dev Local Signer\nflags=0x10000(runtime)";
      }
      return "";
    },
    sourceCommit: "deadbeef",
  });
  const signCommands = commands.filter(
    ({ command, args }) => command === "codesign" && args[0] === "--force",
  );
  assert.equal(signCommands.length, 3);
  for (const { args } of signCommands) {
    assert.equal(args[args.indexOf("--sign") + 1], "Codex Dev Local Signer");
  }
  assert.ok(
    commands.some(
      ({ command, args }) =>
        command === "codesign" &&
        args[0] === "--force" &&
        !args.includes("--deep") &&
        args.at(-1) === plan.seedPayloadPath,
    ),
  );
  assert.ok(
    commands.some(
      ({ command, args }) =>
        command === "codesign" &&
        args[0] === "-dvv" &&
        args.at(-1) === plan.seedPayloadPath,
    ),
  );
});
