const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { EventEmitter } = require("node:events");

const {
  AppServerClient,
  findPackagedComputerUseHelper,
  materializeCurrentComputerUseHelperApp,
  __test: {
    buildDefaultAppServerCommand,
    buildAppServerEnvironment,
    withAllocationStackTraceFlag,
    buildMobileConnectionLaunch,
    prepareAppServerWorkspace,
    refreshMobileConnectionInfo,
    resolveDefaultAppServerBinary,
    resolveAppServerLaunch,
    resolveLanEndpoint,
    readTokenFile,
    writeTokenFile,
  },
} = require("./appServerClient.cjs");
const { ensureMorpheusHomeDefaults } = require("./homeDefaults.cjs");

function makeRunningChild({ pid = 1000 } = {}) {
  const { PassThrough } = require("node:stream");
  const child = new EventEmitter();
  child.pid = pid;
  child.exitCode = null;
  child.signalCode = null;
  child.stdout = new PassThrough();
  child.stderr = new PassThrough();
  child.stdin = new PassThrough();
  return child;
}

function makeClientSpawning(child) {
  const client = new AppServerClient({
    autoStart: false,
    spawnProcess: () => child,
  });
  client.initialize = async () => {};
  client.startMobileConnectionRefresh = () => {};
  return client;
}

test("diagnostic launch rejects command wrappers and incomplete pins", async () => {
  await assert.rejects(resolveAppServerLaunch({
    APP_SERVER_CMD: "launcher --app-server",
    MORPHEUS_DIAGNOSTIC_MALLOC_BINARY: "/tmp/app-server",
    MORPHEUS_DIAGNOSTIC_MALLOC_SHA256: "a".repeat(64),
  }), /custom app-server command/);
  await assert.rejects(resolveAppServerLaunch({
    MORPHEUS_DIAGNOSTIC_MALLOC_BINARY: "/tmp/app-server",
  }), /pinned native/);
});

test("diagnostic start uses actual three-argument direct spawn and preserves stdio args", async (t) => {
  if (process.platform !== "darwin") return t.skip("Mach-O boundary");
  const crypto = require("node:crypto");
  const { PassThrough } = require("node:stream");
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "diag-spawn-")));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const file = path.join(home, "app-server");
  // Synthetic Mach-O is never executed: the real start() boundary is intercepted.
  const header = Buffer.alloc(32);
  header.writeUInt32LE(0xfeedfacf, 0);
  header.writeUInt32LE(2, 12);
  fs.writeFileSync(file, header, { mode: 0o700 });
  const changes = {
    MORPHEUS_HOME: home,
    MORPHEUS_DIAGNOSTIC_MALLOC_BINARY: file,
    MORPHEUS_DIAGNOSTIC_MALLOC_SHA256: crypto.createHash("sha256").update(header).digest("hex"),
    ROOT_WORKER_MOBILE_LISTEN: "off",
    APP_SERVER_CMD: undefined,
    CODEX_APP_SERVER_CMD: undefined,
  };
  const previous = Object.fromEntries(Object.keys(changes).map((key) => [key, process.env[key]]));
  for (const [key, value] of Object.entries(changes)) {
    if (value === undefined) delete process.env[key]; else process.env[key] = value;
  }
  t.after(() => {
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete process.env[key]; else process.env[key] = value;
    }
  });
  let invocation;
  const parentLogging = process.env.MallocStackLogging;
  const client = new AppServerClient({ autoStart: false, spawnProcess: (...args) => {
    invocation = args;
    const child = new EventEmitter();
    child.stdout = new PassThrough();
    child.stderr = new PassThrough();
    return child;
  } });
  client.initialize = async () => {};
  client.startMobileConnectionRefresh = () => {};
  await client.start();
  assert.equal(invocation.length, 3);
  assert.equal(invocation[0], file);
  assert.deepEqual(invocation[1], ["--listen", "stdio://"]);
  assert.equal(invocation[2].shell, false);
  assert.equal(invocation[2].env.MallocStackLogging, "1");
  assert.equal(invocation[2].env.MORPHEUS_DIAGNOSTIC_MALLOC_BINARY, undefined);
  assert.equal(process.env.MallocStackLogging, parentLogging);
  const mobile = await resolveAppServerLaunch({
    ...changes, ROOT_WORKER_MOBILE_LISTEN: "ws://127.0.0.1:8910",
    ROOT_WORKER_MOBILE_TOKEN: "private-token",
  }, { morpheusHome: home, tokenFile: path.join(home, "token file") });
  assert.deepEqual(mobile.diagnostic.args, [
    "--listen", "stdio://", "--mobile-listen", "ws://127.0.0.1:8910",
    "--ws-auth", "capability-token", "--ws-token-file", path.join(home, "token file"),
  ]);
  assert.equal(mobile.mobileConnection.enabled, true);
  const resources = path.join(home, "Resources");
  fs.mkdirSync(path.join(resources, "bin"), { recursive: true });
  fs.copyFileSync(file, path.join(resources, "bin", "app-server"));
  const pinPath = path.join(resources, "morpheus-diagnostic-malloc.json");
  const pinned = { binary: "bin/app-server",
    sha256: changes.MORPHEUS_DIAGNOSTIC_MALLOC_SHA256 };
  fs.writeFileSync(pinPath, JSON.stringify(pinned));
  const installed = await resolveAppServerLaunch({ ROOT_WORKER_MOBILE_LISTEN: "off" },
    { resourcesPath: resources });
  assert.equal(installed.diagnostic.file, path.join(resources, "bin", "app-server"));
  assert.deepEqual(installed.diagnostic.args, ["--listen", "stdio://"]);
  await assert.rejects(resolveAppServerLaunch(changes, { resourcesPath: resources }),
    /cannot be overridden/);
  for (const invalid of [
    { ...pinned, binary: "../app-server" },
    { ...pinned, binary: "/tmp/app-server" },
    { ...pinned, sha256: "0".repeat(64) },
  ]) {
    fs.writeFileSync(pinPath, JSON.stringify(invalid));
    await assert.rejects(resolveAppServerLaunch({}, { resourcesPath: resources }));
  }
  fs.unlinkSync(pinPath);
  fs.symlinkSync(file, pinPath);
  await assert.rejects(resolveAppServerLaunch({}, { resourcesPath: resources }));
  fs.unlinkSync(pinPath);
  assert.equal((await resolveAppServerLaunch({ ROOT_WORKER_MOBILE_LISTEN: "off" },
    { resourcesPath: resources })).diagnostic, undefined);
  await assert.rejects(resolveAppServerLaunch({
    ...changes, MORPHEUS_DIAGNOSTIC_MALLOC_SHA256: "0".repeat(64),
  }), /hash mismatch/);
  const ordinary = await resolveAppServerLaunch({ ROOT_WORKER_MOBILE_LISTEN: "off" });
  assert.equal(ordinary.diagnostic, undefined);
  fs.writeFileSync(file, "#!/bin/sh\nexec app-server\n");
  await assert.rejects(resolveAppServerLaunch(changes), /thin native Mach-O/);
});

function computerUseHelperInfoPlist(bundleId = "com.openai.root-worker-prototype.computer-use.dev") {
  return `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>${bundleId}</string>
  <key>CFBundleExecutable</key>
  <string>Root Worker Computer Use</string>
</dict>
</plist>
`;
}

function networkInterfaces(address) {
  return {
    en0: [
      {
        family: "IPv4",
        internal: false,
        address,
      },
    ],
  };
}

test("app-server allocation stack flag requires exact bytes and overrides only child env", () => {
  const base = { MORPHEUS_HOME: "/tmp/test-home", MallocStackLogging: "full" };
  const parentValue = process.env.MallocStackLogging;
  let readPath;
  const enabled = withAllocationStackTraceFlag(base, (candidate) => {
    readPath = candidate;
    return Buffer.from("1");
  });
  assert.equal(readPath, "/tmp/test-home/diagnostics/allocation-stack-trace.flag");
  assert.equal(enabled.MallocStackLogging, "lite");
  assert.equal(base.MallocStackLogging, "full");
  assert.equal(process.env.MallocStackLogging, parentValue);
  for (const value of ["", "0", "true", "1\n", " 1", "11"]) {
    assert.equal(withAllocationStackTraceFlag(base, () => Buffer.from(value)), base);
  }
  assert.equal(withAllocationStackTraceFlag(base, () => { throw new Error("denied"); }), base);
  const unset = { MORPHEUS_HOME: "/tmp/test-home" };
  assert.equal(withAllocationStackTraceFlag(unset, () => { throw new Error("missing"); })
    .MallocStackLogging, undefined);
});

test("app-server allocation stack flag removal disables injection on next launch", (t) => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "allocation-stack-"));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const env = { MORPHEUS_HOME: home };
  const flag = path.join(home, "diagnostics", "allocation-stack-trace.flag");
  assert.equal(withAllocationStackTraceFlag(env).MallocStackLogging, undefined);
  fs.mkdirSync(path.dirname(flag));
  fs.writeFileSync(flag, "1");
  assert.equal(withAllocationStackTraceFlag(env).MallocStackLogging, "lite");
  fs.unlinkSync(flag);
  assert.equal(withAllocationStackTraceFlag(env).MallocStackLogging, undefined);
  fs.mkdirSync(flag);
  assert.equal(withAllocationStackTraceFlag(env).MallocStackLogging, undefined);
});

test("app-server environment includes enhanced PATH and MORPHEUS_HOME", () => {
  const env = buildAppServerEnvironment(
    {
      MORPHEUS_HOME: "/tmp/morpheus-home",
      ROOT_WORKER_TEST_VALUE: "preserved",
      HOME: "/Users/alice",
      PATH: "/usr/bin",
    },
    {
      platform: "darwin",
      shellPath: "/shell/bin",
    },
  );

  assert.equal(env.MORPHEUS_HOME, "/tmp/morpheus-home");
  assert.equal(env.ROOT_WORKER_TEST_VALUE, "preserved");
  assert.ok(env.PATH.startsWith("/usr/bin:/shell/bin:"));
  assert.ok(env.PATH.includes("/opt/homebrew/bin"));
  assert.ok(env.PATH.includes("/usr/local/bin"));
});

test("app-server environment trims MORPHEUS_HOME and ignores blank overrides", () => {
  const trimmedEnv = buildAppServerEnvironment(
    {
      MORPHEUS_HOME: "  /tmp/trimmed-home  ",
      HOME: "/Users/alice",
      PATH: "/usr/bin",
    },
    { platform: "darwin", shellPath: "" },
  );
  assert.equal(trimmedEnv.MORPHEUS_HOME, "/tmp/trimmed-home");

  const blankEnv = buildAppServerEnvironment(
    {
      MORPHEUS_HOME: "   ",
      HOME: "/Users/alice",
      PATH: "/usr/bin",
    },
    { platform: "darwin", shellPath: "" },
  );
  assert.equal(blankEnv.MORPHEUS_HOME, path.join("/Users/alice", ".morpheus"));
});

test("app-server environment strips Computer Use helper spawn identity", () => {
  const env = buildAppServerEnvironment({
    HOME: "/Users/alice",
    PATH: "/usr/bin",
    MORPHEUS_COMPUTER_USE_HELPER_MODE: "packaged-helper-app",
    MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE: "/tmp/helper",
    MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID: "com.example.helper",
    MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH: "/tmp/Helper.app",
    MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH: "/Applications/Helper.app",
  });
  for (const name of Object.keys(env)) {
    assert.equal(name.startsWith("MORPHEUS_COMPUTER_USE_HELPER_"), false);
    assert.notEqual(name, "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH");
  }
});

test("app-server environment supports sparse desktop launch env", () => {
  const env = buildAppServerEnvironment(
    {
      HOME: "/Users/alice",
      OPENAI_API_KEY: "keep-key",
      PATH: "/usr/bin",
    },
    {
      platform: "darwin",
      shellPath: "",
    },
  );

  assert.equal(env.HOME, "/Users/alice");
  assert.equal(env.OPENAI_API_KEY, "keep-key");
  assert.equal(env.MORPHEUS_HOME, path.join("/Users/alice", ".morpheus"));
  assert.ok(env.PATH.startsWith("/usr/bin:"));
  assert.ok(env.PATH.includes("/opt/homebrew/bin"));
  assert.ok(env.PATH.includes("/Users/alice/.cargo/bin"));
  assert.equal(env.APP_SERVER_CMD, undefined);
  assert.equal(env.CODEX_APP_SERVER_CMD, undefined);
});

test("app-server environment supplies HOME when desktop env omits it", () => {
  const env = buildAppServerEnvironment(
    {
      OPENAI_API_KEY: "keep-key",
      PATH: "/usr/bin",
    },
    {
      home: "/Users/alice",
      platform: "darwin",
      shellPath: "",
    },
  );

  assert.equal(env.HOME, "/Users/alice");
  assert.equal(env.OPENAI_API_KEY, "keep-key");
  assert.equal(env.MORPHEUS_HOME, path.join("/Users/alice", ".morpheus"));
  assert.ok(env.PATH.includes("/Users/alice/.cargo/bin"));
  assert.ok(env.PATH.includes("/opt/homebrew/bin"));
});

test("app-server environment ignores CODEX_HOME for MORPHEUS_HOME", () => {
  const env = buildAppServerEnvironment({
    CODEX_HOME: "/tmp/legacy-codex-home",
    HOME: "/Users/alice",
    PATH: "/usr/bin",
  });

  assert.notEqual(env.MORPHEUS_HOME, "/tmp/legacy-codex-home");
  assert.ok(env.MORPHEUS_HOME.endsWith("/.morpheus"));
});

test("app-server launch keeps APP_SERVER_CMD priority over CODEX_APP_SERVER_CMD", async () => {
  const launch = await resolveAppServerLaunch({
    APP_SERVER_CMD: "/custom/app-server --listen stdio://",
    CODEX_APP_SERVER_CMD: "/other/app-server --listen stdio://",
  });
  assert.equal(launch.command, "/custom/app-server --listen stdio://");
});

test("app-server launch accepts CODEX_APP_SERVER_CMD when APP_SERVER_CMD is absent", async () => {
  const launch = await resolveAppServerLaunch({
    CODEX_APP_SERVER_CMD: "/custom/codex-app-server --listen stdio://",
  });
  assert.equal(launch.command, "/custom/codex-app-server --listen stdio://");
});

test("default app-server binary prefers packaged resources", () => {
  const resourcesPath = "/Applications/Root Worker.app/Contents/Resources";
  const packagedBinary = path.join(resourcesPath, "bin/app-server");
  const workspaceBinary = "/repo/codex-rs/target/debug/app-server";
  const seen = [];

  assert.equal(
    resolveDefaultAppServerBinary({
      resourcesPath,
      startDir: "/repo/apps/root-worker-prototype/electron",
      existsSync: (candidate) => {
        seen.push(candidate);
        return candidate === packagedBinary || candidate === workspaceBinary;
      },
    }),
    `"${packagedBinary}"`,
  );
  assert.deepEqual(seen, [packagedBinary]);
});

test("default app-server binary follows the selected external runtime resources", () => {
  const runtimeRoot = "/tmp/runtime-launcher/artifacts/build-2";
  const resourcesPath = path.join(
    runtimeRoot,
    "payload/Root Worker Runtime.app/Contents/Resources",
  );
  const packagedBinary = path.join(resourcesPath, "bin/app-server");

  assert.equal(
    resolveDefaultAppServerBinary({
      resourcesPath,
      existsSync: (candidate) => candidate === packagedBinary,
    }),
    `"${packagedBinary}"`,
  );
});

test("packaged Computer Use helper falls back to selected runtime resources", () => {
  const resourcesPath = "/runtime/payload/Root Worker Runtime.app/Contents/Resources";
  const executablePath = path.join(
    resourcesPath,
    "computer-use-helper",
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  assert.deepEqual(
    findPackagedComputerUseHelper({
      resourcesPath,
      existsSync: (candidate) => candidate === executablePath,
    }),
    {
      executablePath,
      bundleIdentifier: "com.openai.root-worker-prototype.computer-use.dev",
      bundlePath: path.join(
        resourcesPath,
        "computer-use-helper",
        "Root Worker Computer Use.app",
      ),
      stableHelperAppPath: "/Applications/Root Worker Computer Use.app",
      stable: false,
      fallbackReason: "stable Computer Use helper app is unavailable",
    },
  );
});

test("packaged Computer Use helper prefers stable app path", () => {
  const resourcesPath = "/runtime/payload/Root Worker Runtime.app/Contents/Resources";
  const stableHelperAppPath = "/tmp/Root Worker Computer Use.app";
  const stableExecutable = path.join(
    stableHelperAppPath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  assert.deepEqual(
    findPackagedComputerUseHelper({
      resourcesPath,
      stableComputerUseHelperAppPath: stableHelperAppPath,
      existsSync: (candidate) => candidate === stableExecutable,
      readFileSync: () => computerUseHelperInfoPlist(),
    }),
    {
      executablePath: stableExecutable,
      bundleIdentifier: "com.openai.root-worker-prototype.computer-use.dev",
      bundlePath: stableHelperAppPath,
      stableHelperAppPath,
      stable: true,
    },
  );
});

test("packaged Computer Use helper ignores non-product stable app path", () => {
  const resourcesPath = "/runtime/payload/Root Worker Runtime.app/Contents/Resources";
  const stableHelperAppPath = "/tmp/Root Worker Computer Use.app";
  const stableExecutable = path.join(
    stableHelperAppPath,
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  const releaseExecutable = path.join(
    resourcesPath,
    "computer-use-helper",
    "Root Worker Computer Use.app",
    "Contents",
    "MacOS",
    "Root Worker Computer Use",
  );
  assert.deepEqual(
    findPackagedComputerUseHelper({
      resourcesPath,
      stableComputerUseHelperAppPath: stableHelperAppPath,
      existsSync: (candidate) =>
        candidate === stableExecutable || candidate === releaseExecutable,
      readFileSync: () => computerUseHelperInfoPlist("com.example.other"),
    }),
    {
      executablePath: releaseExecutable,
      bundleIdentifier: "com.openai.root-worker-prototype.computer-use.dev",
      bundlePath: path.join(
        resourcesPath,
        "computer-use-helper",
        "Root Worker Computer Use.app",
      ),
      stableHelperAppPath,
      stable: false,
      fallbackReason:
        "stable Computer Use helper path contains a different app bundle",
    },
  );
});

test("default app-server launch uses bundled binary without PATH dependency", async () => {
  const resourcesPath = "/Applications/Root Worker.app/Contents/Resources";
  const packagedBinary = path.join(resourcesPath, "bin/app-server");

  const launch = await resolveAppServerLaunch(
    {
      HOME: "/Users/alice",
      PATH: "/usr/bin",
      ROOT_WORKER_MOBILE_LISTEN: "off",
    },
    {
      resourcesPath,
      existsSync: (candidate) => candidate === packagedBinary,
    },
  );

  assert.equal(launch.command, `"${packagedBinary}" --listen stdio://`);
  assert.equal(launch.mobileConnection.enabled, false);
});

test("packaged app-server launch without source uses operational cwd and no self project", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-packaged-workspace-"));
  const resourcesPath = path.join(dir, "resources");
  const packagedBinary = path.join(resourcesPath, "bin/app-server");
  const morpheusHome = path.join(dir, "home");
  const env = {
    MORPHEUS_HOME: morpheusHome,
  };
  const calls = [];

  const cwd = prepareAppServerWorkspace(env, {
    cwd: "/source-tree",
    resourcesPath,
    existsSync: (candidate) =>
      candidate === packagedBinary || fs.existsSync(candidate),
    spawnSync: (...args) => calls.push(args),
  });

  const workspace = path.join(morpheusHome, "root_workspace");
  assert.equal(cwd, workspace);
  assert.equal(env.ROOT_WORKER_WORKSPACE, undefined);
  assert.equal(
    fs.existsSync(
      path.join(morpheusHome, "instructions/morpheus-source-workspace.md"),
    ),
    false,
  );
  assert.equal(fs.existsSync(path.join(morpheusHome, "self-project.json")), false);
  assert.deepEqual(calls, []);

  fs.rmSync(dir, { recursive: true, force: true });
});

test("packaged launch without source removes stale managed source metadata", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-stale-source-"));
  try {
    const resourcesPath = path.join(dir, "resources");
    const packagedBinary = path.join(resourcesPath, "bin/app-server");
    const morpheusHome = path.join(dir, "home");
    const instructionPath = path.join(
      morpheusHome,
      "instructions/morpheus-source-workspace.md",
    );
    const projectPath = path.join(morpheusHome, "self-project.json");
    fs.mkdirSync(path.dirname(instructionPath), { recursive: true });
    fs.writeFileSync(
      instructionPath,
      "<!-- managed-by-morpheus-source-workspace -->\nstale\n",
    );
    fs.writeFileSync(
      projectPath,
      `${JSON.stringify({
        id: "/self",
        path: "/self",
        workspace: "/missing/source",
        managedBy: "morpheus",
      })}\n`,
    );

    prepareAppServerWorkspace(
      { MORPHEUS_HOME: morpheusHome },
      {
        resourcesPath,
        existsSync: (candidate) =>
          candidate === packagedBinary || fs.existsSync(candidate),
      },
    );

    assert.equal(fs.existsSync(instructionPath), false);
    assert.equal(fs.existsSync(projectPath), false);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("packaged app-server launch keeps explicit workspace without clone", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-explicit-workspace-"));
  const resourcesPath = path.join(dir, "resources");
  const packagedBinary = path.join(resourcesPath, "bin/app-server");
  const morpheusHome = path.join(dir, "home");
  const explicitWorkspace = path.join(dir, "custom-workspace");
  fs.mkdirSync(
    path.join(explicitWorkspace, "apps/root-worker-prototype"),
    { recursive: true },
  );
  fs.writeFileSync(
    path.join(explicitWorkspace, "apps/root-worker-prototype/package.json"),
    "{}\n",
  );
  fs.mkdirSync(path.join(explicitWorkspace, "codex-rs"), { recursive: true });
  fs.writeFileSync(path.join(explicitWorkspace, "codex-rs/Cargo.toml"), "\n");
  const env = {
    MORPHEUS_HOME: morpheusHome,
    ROOT_WORKER_WORKSPACE: explicitWorkspace,
  };
  const calls = [];

  const cwd = prepareAppServerWorkspace(env, {
    cwd: "/source-tree",
    resourcesPath,
    existsSync: (candidate) =>
      candidate === packagedBinary || fs.existsSync(candidate),
    spawnSync: (...args) => {
      calls.push(args);
      return { status: 0, stderr: "" };
    },
  });

  assert.equal(cwd, explicitWorkspace);
  assert.equal(env.ROOT_WORKER_WORKSPACE, explicitWorkspace);
  assert.deepEqual(calls, []);
  assert.match(
    fs.readFileSync(
      path.join(morpheusHome, "instructions/morpheus-source-workspace.md"),
      "utf8",
    ),
    new RegExp(escapeRegExp(explicitWorkspace)),
  );
  assert.equal(
    JSON.parse(fs.readFileSync(path.join(morpheusHome, "self-project.json"), "utf8"))
      .workspace,
    explicitWorkspace,
  );

  fs.rmSync(dir, { recursive: true, force: true });
});

test("default app-server binary falls back to dev workspace binary", () => {
  const workspaceBinary = "/repo/codex-rs/target/debug/app-server";

  assert.equal(
    resolveDefaultAppServerBinary({
      resourcesPath: "/missing/resources",
      startDir: "/repo/apps/root-worker-prototype/electron",
      existsSync: (candidate) => candidate === workspaceBinary,
    }),
    `"${workspaceBinary}"`,
  );
});

test("default app-server binary falls back to PATH when no local binary exists", () => {
  assert.equal(
    resolveDefaultAppServerBinary({
      resourcesPath: "/missing/resources",
      startDir: "/repo/apps/root-worker-prototype/electron",
      existsSync: () => false,
    }),
    "app-server",
  );
});

test("default app-server launch adds authenticated same-runtime mobile websocket listener", async () => {
  const writes = [];
  const mobileLaunch = await buildMobileConnectionLaunch(
    {
      ROOT_WORKER_MOBILE_LISTEN: "ws://0.0.0.0:8910",
      ROOT_WORKER_MOBILE_ENDPOINT: "wss://tunnel.example/root-worker",
      ROOT_WORKER_MOBILE_TOKEN: "test-token",
    },
    {
      morpheusHome: "/tmp/morpheus-home",
      writeTokenFile: (tokenFile, token) => writes.push({ tokenFile, token }),
      checkListenAvailable: async () => true,
    },
  );

  assert.equal(mobileLaunch.enabled, true);
  assert.deepEqual(writes, [
    {
      tokenFile: "/tmp/morpheus-home/root-worker-mobile-ws-token",
      token: "test-token",
    },
  ]);
  assert.deepEqual(mobileLaunch.info, {
    enabled: true,
    bindEndpoint: "ws://0.0.0.0:8910",
    endpoint: "wss://tunnel.example/root-worker",
    token: "test-token",
    auth: "capability-token",
  });
  assert.equal(
    buildDefaultAppServerCommand({
      appServerBinary: "/app-server",
      mobileLaunch,
    }),
    '/app-server --listen stdio:// --mobile-listen "ws://0.0.0.0:8910" --ws-auth capability-token --ws-token-file "/tmp/morpheus-home/root-worker-mobile-ws-token"',
  );
});

test("default app-server launch falls back when the mobile bind is unavailable", async () => {
  const writes = [];
  const checks = [];
  const mobileLaunch = await buildMobileConnectionLaunch(
    {
      ROOT_WORKER_MOBILE_LISTEN: "ws://0.0.0.0:8910",
      ROOT_WORKER_MOBILE_TOKEN: "test-token",
    },
    {
      morpheusHome: "/tmp/morpheus-home",
      writeTokenFile: (tokenFile, token) => writes.push({ tokenFile, token }),
      checkListenAvailable: async (listenUrl) => {
        checks.push(listenUrl);
        return listenUrl === "ws://0.0.0.0:8911";
      },
    },
  );

  assert.equal(mobileLaunch.enabled, true);
  assert.deepEqual(checks, ["ws://0.0.0.0:8910", "ws://0.0.0.0:8911"]);
  assert.deepEqual(writes, [
    {
      tokenFile: "/tmp/morpheus-home/root-worker-mobile-ws-token",
      token: "test-token",
    },
  ]);
  assert.deepEqual(mobileLaunch.info, {
    enabled: true,
    bindEndpoint: "ws://0.0.0.0:8911",
    endpoint: resolveLanEndpoint("ws://0.0.0.0:8911"),
    token: "test-token",
    auth: "capability-token",
  });
  assert.equal(
    buildDefaultAppServerCommand({
      appServerBinary: "/app-server",
      mobileLaunch,
    }),
    '/app-server --listen stdio:// --mobile-listen "ws://0.0.0.0:8911" --ws-auth capability-token --ws-token-file "/tmp/morpheus-home/root-worker-mobile-ws-token"',
  );
});

test("default app-server launch fallback resolves IPv6 wildcard endpoints to a reachable host", async () => {
  const mobileLaunch = await buildMobileConnectionLaunch(
    {
      ROOT_WORKER_MOBILE_LISTEN: "ws://[::]:8910",
      ROOT_WORKER_MOBILE_TOKEN: "test-token",
    },
    {
      morpheusHome: "/tmp/morpheus-home",
      writeTokenFile: () => {},
      checkListenAvailable: async (listenUrl) => listenUrl === "ws://[::]:8911",
    },
  );

  assert.equal(mobileLaunch.enabled, true);
  assert.equal(mobileLaunch.listenUrl, "ws://[::]:8911");
  assert.equal(mobileLaunch.info.bindEndpoint, "ws://[::]:8911");
  assert.equal(mobileLaunch.info.endpoint, resolveLanEndpoint("ws://[::]:8911"));
  assert.notEqual(mobileLaunch.info.endpoint, "ws://[::]:8911/");
});

test("default app-server launch disables mobile listener when no fallback port is available", async () => {
  const writes = [];
  const checks = [];
  const mobileLaunch = await buildMobileConnectionLaunch(
    {
      ROOT_WORKER_MOBILE_LISTEN: "ws://0.0.0.0:8910",
      ROOT_WORKER_MOBILE_TOKEN: "test-token",
    },
    {
      morpheusHome: "/tmp/morpheus-home",
      writeTokenFile: (tokenFile, token) => writes.push({ tokenFile, token }),
      checkListenAvailable: async (listenUrl) => {
        checks.push(listenUrl);
        return false;
      },
    },
  );

  assert.equal(mobileLaunch.enabled, false);
  assert.equal(checks.length, 21);
  assert.equal(checks[0], "ws://0.0.0.0:8910");
  assert.equal(checks.at(-1), "ws://0.0.0.0:8930");
  assert.deepEqual(writes, []);
  assert.deepEqual(mobileLaunch.info, {
    enabled: false,
    reason:
      "Mobile listener bind address is unavailable: ws://0.0.0.0:8910. No fallback port was available.",
  });
  assert.equal(
    buildDefaultAppServerCommand({
      appServerBinary: "/app-server",
      mobileLaunch,
    }),
    "/app-server --listen stdio://",
  );
});

test("default app-server launch does not fake endpoint overrides when the bind is unavailable", async () => {
  const writes = [];
  const checks = [];
  const mobileLaunch = await buildMobileConnectionLaunch(
    {
      ROOT_WORKER_MOBILE_LISTEN: "ws://0.0.0.0:8910",
      ROOT_WORKER_MOBILE_ENDPOINT: "wss://tunnel.example/root-worker",
      ROOT_WORKER_MOBILE_TOKEN: "test-token",
    },
    {
      morpheusHome: "/tmp/morpheus-home",
      writeTokenFile: (tokenFile, token) => writes.push({ tokenFile, token }),
      checkListenAvailable: async (listenUrl) => {
        checks.push(listenUrl);
        return false;
      },
    },
  );

  assert.equal(mobileLaunch.enabled, false);
  assert.deepEqual(checks, ["ws://0.0.0.0:8910"]);
  assert.deepEqual(writes, []);
  assert.deepEqual(mobileLaunch.info, {
    enabled: false,
    reason:
      "Mobile listener bind address is unavailable: ws://0.0.0.0:8910. Automatic port fallback is disabled because ROOT_WORKER_MOBILE_ENDPOINT is set.",
  });
});

test("default app-server launch disables mobile listener for non-socket-address listen URLs", async () => {
  for (const listenUrl of [
    "ws://localhost:8910",
    "ws://127.0.0.1:8910/path",
  ]) {
    const writes = [];
    const mobileLaunch = await buildMobileConnectionLaunch(
      {
        ROOT_WORKER_MOBILE_LISTEN: listenUrl,
        ROOT_WORKER_MOBILE_TOKEN: "test-token",
      },
      {
        morpheusHome: "/tmp/morpheus-home",
        writeTokenFile: (tokenFile, token) => writes.push({ tokenFile, token }),
        checkListenAvailable: async () => true,
      },
    );

    assert.equal(mobileLaunch.enabled, false);
    assert.deepEqual(writes, []);
    assert.deepEqual(mobileLaunch.info, {
      enabled: false,
      reason: "ROOT_WORKER_MOBILE_LISTEN must be a ws://IP:PORT bind URL.",
    });
    assert.equal(
      buildDefaultAppServerCommand({
        appServerBinary: "/app-server",
        mobileLaunch,
      }),
      "/app-server --listen stdio://",
    );
  }
});

test("custom app-server command leaves mobile listener ownership to the override", async () => {
  const launch = await resolveAppServerLaunch({
    APP_SERVER_CMD: "/custom/app-server --listen stdio://",
  });

  assert.equal(launch.command, "/custom/app-server --listen stdio://");
  assert.deepEqual(launch.mobileConnection, {
    enabled: false,
    reason:
      "Mobile listener is unavailable when APP_SERVER_CMD overrides app-server launch.",
  });
});

test("custom CODEX_APP_SERVER_CMD leaves mobile listener ownership to the override", async () => {
  const launch = await resolveAppServerLaunch({
    CODEX_APP_SERVER_CMD: "/custom/codex-app-server --listen stdio://",
  });

  assert.equal(launch.command, "/custom/codex-app-server --listen stdio://");
  assert.deepEqual(launch.mobileConnection, {
    enabled: false,
    reason:
      "Mobile listener is unavailable when APP_SERVER_CMD overrides app-server launch.",
  });
});

test("app-server client restart rejects pending requests and starts a fresh child", async () => {
  const oldChild = new EventEmitter();
  oldChild.pid = 11;
  oldChild.exitCode = null;
  oldChild.kill = () => {
    oldChild.exitCode = 0;
    queueMicrotask(() => oldChild.emit("exit", 0, null));
    return true;
  };
  const client = new AppServerClient({ autoStart: false });
  const statuses = [];
  let rejectedPending = null;
  let startCount = 0;
  client.child = oldChild;
  client.pending.set(1, {
    reject: (error) => {
      rejectedPending = error;
    },
  });
  client.on("status", (status) => statuses.push(status));
  client.start = async () => {
    startCount += 1;
    client.child = { pid: 22, exitCode: null };
    client.readyResolve();
  };

  const result = await client.restart("runtime refresh");

  assert.deepEqual(result, {
    ok: true,
    restarted: true,
    pid: 22,
    reason: "runtime refresh",
  });
  assert.equal(startCount, 1);
  assert.equal(client.pending.size, 0);
  assert.match(rejectedPending.message, /app-server restarting: runtime refresh/);
  assert.equal(
    statuses.some(
      (status) => status.restarting && status.reason === "runtime refresh",
    ),
    true,
  );
});

test("app-server client drops the pending entry when write() throws", async () => {
  const client = new AppServerClient({ autoStart: false });
  await assert.rejects(
    client.sendRequest("thread/read", { threadId: "t" }),
    /app-server process is not running/,
  );
  assert.equal(client.pending.size, 0);

  const child = new EventEmitter();
  child.stdin = {
    write() {
      throw new Error("broken pipe");
    },
  };
  client.child = child;
  await assert.rejects(
    client.sendRequest("thread/read", { threadId: "t" }),
    /broken pipe/,
  );
  assert.equal(client.pending.size, 0);
});

test("closed app-server stdout rejects pending requests and stops the orphaned child", async () => {
  const child = makeRunningChild({ pid: 4243 });
  const signals = [];
  child.kill = (signal = "SIGTERM") => {
    signals.push(signal);
    return true;
  };
  const originalWarn = console.warn;
  const warnings = [];
  console.warn = (...args) => warnings.push(args);
  try {
    const client = makeClientSpawning(child);
    const statuses = [];
    const exits = [];
    client.on("status", (status) => statuses.push(status));
    client.on("exit", (facts) => exits.push(facts));
    await client.start();
    let rejected = null;
    const pending = client.sendRequest("thread/input", { threadId: "t" });
    pending.catch((error) => { rejected = error; });

    child.stdout.end();
    await new Promise((resolve) => setImmediate(resolve));

    assert.equal(client.pending.size, 0);
    assert.match(rejected?.message ?? "", /stdio transport closed unexpectedly/);
    assert.deepEqual(signals, ["SIGTERM"]);
    assert.match(warnings.map((entry) => String(entry[0])).join("\n"), /stdio transport closed unexpectedly/);
    assert.equal(statuses.length, 0);

    child.exitCode = 143;
    child.emit("exit", 143, null);
    assert.equal(statuses.at(-1).connected, false);
    assert.match(exits.at(-1).reason, /stdio transport closed unexpectedly/);
  } finally {
    console.warn = originalWarn;
  }
});

test("host-requested stop closes stdout without treating it as a transport failure", async () => {
  const child = makeRunningChild({ pid: 4244 });
  child.kill = () => {
    child.exitCode = 0;
    queueMicrotask(() => child.emit("exit", 0, null));
    return true;
  };
  const client = makeClientSpawning(child);
  const exits = [];
  client.on("exit", (facts) => exits.push(facts));
  await client.start();
  const stopped = await client.stopChildProcess({
    reason: "application quit",
    pendingMessage: "stopping",
    timeoutMs: 1,
    forceKill: true,
  });
  assert.equal(stopped.ok, true);
  child.stdout.end();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(client.lastExit.expected, true);
  assert.equal(exits.at(-1).reason, "app-server exited (0 / null)");
});

test("app-server stdout error rejects pending requests as a transport failure", async () => {
  const child = makeRunningChild({ pid: 4245 });
  child.kill = () => true;
  const originalWarn = console.warn;
  console.warn = () => {};
  try {
    const client = makeClientSpawning(child);
    await client.start();
    let rejected = null;
    const pending = client.sendRequest("thread/list", {});
    pending.catch((error) => { rejected = error; });

    child.stdout.destroy(new Error("EPIPE"));
    await new Promise((resolve) => setImmediate(resolve));

    assert.equal(client.pending.size, 0);
    assert.match(rejected?.message ?? "", /stdio transport errored/);
  } finally {
    console.warn = originalWarn;
  }
});

test("app-server client stop rejects pending requests and terminates owned child", async () => {
  const child = new EventEmitter();
  child.pid = 11;
  child.exitCode = null;
  child.kill = () => {
    child.exitCode = 0;
    queueMicrotask(() => child.emit("exit", 0, null));
    return true;
  };
  const client = new AppServerClient({ autoStart: false });
  let rejectedPending = null;
  client.child = child;
  client.pending.set(1, {
    reject: (error) => {
      rejectedPending = error;
    },
  });

  const result = await client.stop("application quit");

  assert.deepEqual(result, { ok: true, forced: false });
  assert.equal(client.pending.size, 0);
  assert.equal(client.child, null);
  assert.match(rejectedPending.message, /app-server stopping: application quit/);
});

test("app-server client graceful shutdown stops the owned child after sealing", async () => {
  const child = new EventEmitter();
  child.pid = 11;
  child.exitCode = null;
  const signals = [];
  child.kill = (signal = "SIGTERM") => {
    signals.push(signal);
    child.exitCode = 0;
    queueMicrotask(() => child.emit("exit", 0, signal));
    return true;
  };
  const requests = [];
  const client = new AppServerClient({ autoStart: false });
  client.child = child;
  client.request = async (method, params) => {
    requests.push([method, params]);
    return { shutdown: true };
  };

  const result = await client.gracefulShutdown("capsule switch");

  assert.equal(result.ok, true);
  assert.deepEqual(requests, [
    ["client/lifecycle/shutdown", { reason: "capsule switch" }],
  ]);
  assert.deepEqual(signals, ["SIGTERM"]);
  assert.equal(client.child, null);
});

test("quit and restart close stdin and wait for the same child exit event", async () => {
  for (const restart of [false, true]) {
    const child = new EventEmitter();
    child.pid = 11;
    child.exitCode = null;
    let closeStdin;
    const stdinClosed = new Promise((resolve) => { closeStdin = resolve; });
    const calls = [];
    child.stdin = new EventEmitter();
    child.stdin.end = () => {
      calls.push("eof");
      closeStdin();
    };
    child.kill = () => {
      assert.fail("a child exiting on EOF should not receive a signal");
    };
    const client = new AppServerClient({ autoStart: false });
    client.child = child;
    client.request = async (method, params) => {
      assert.equal(method, "client/lifecycle/shutdown");
      assert.deepEqual(params, { reason: "restart" });
      calls.push("shutdown");
      return { shutdown: true };
    };
    let settled = false;
    const stop = (restart
      ? client.gracefulShutdown("restart")
      : client.stop("quit")
    ).then((result) => {
      settled = true;
      return result;
    });
    await stdinClosed;
    const concurrentStop = client.stop("same child");
    assert.deepEqual(calls, restart ? ["shutdown", "eof"] : ["eof"]);
    assert.equal(settled, false);
    assert.equal(client.child, child);
    child.exitCode = 0;
    child.emit("exit", 0, null);
    assert.equal((await stop).ok, true);
    assert.deepEqual(await concurrentStop, { ok: true, forced: false });
    assert.deepEqual(calls, restart ? ["shutdown", "eof"] : ["eof"]);
    assert.equal(child.listenerCount("exit"), 0);
    assert.equal(child.stdin.listenerCount("error"), 0);
    assert.equal(client.child, null);
  }
});

test("ordinary graceful shutdown still skips when no child is running", async () => {
  const client = new AppServerClient({ autoStart: false });

  assert.deepEqual(await client.gracefulShutdown("application quit"), {
    ok: true,
    skipped: true,
    reason: "app-server is not running",
  });
});

test("runtime restart stops the child after the shutdown ack", async () => {
  const events = [];
  const requests = [];
  const client = new AppServerClient({ autoStart: false });
  client.child = { pid: 11, exitCode: null };
  client.request = async (method, params) => {
    events.push("request");
    requests.push([method, params]);
    return { shutdown: true };
  };
  client.stopChildProcess = async () => {
    events.push("stop");
    return { ok: true, forced: false };
  };

  const result = await client.gracefulShutdown("capsule switch");

  assert.equal(result.ok, true);
  assert.deepEqual(requests, [
    ["client/lifecycle/shutdown", { reason: "capsule switch" }],
  ]);
  assert.deepEqual(events, ["request", "stop"]);
});

test("graceful shutdown force-stops the child when the shutdown is not acknowledged", async () => {
  const requests = [];
  const client = new AppServerClient({ autoStart: false });
  client.child = { pid: 11, exitCode: null };
  client.request = async (method, params) => {
    requests.push([method, params]);
    return { shutdown: false };
  };
  const stops = [];
  client.stopChildProcess = async (options) => {
    stops.push(options);
    return { ok: true, forced: true };
  };

  const result = await client.gracefulShutdown("capsule switch");

  assert.equal(result.ok, false);
  assert.equal(result.forced, true);
  assert.deepEqual(requests, [
    ["client/lifecycle/shutdown", { reason: "capsule switch" }],
  ]);
  assert.equal(stops.length, 1);
  assert.equal(stops[0].forceKill, true);
  assert.equal(stops[0].timeoutMs, client.gracefulShutdownStopTimeoutMs);
});

test("graceful shutdown force-stops the child after the acknowledgement times out", async () => {
  const client = new AppServerClient({
    autoStart: false,
    gracefulShutdownTimeoutMs: 10,
    gracefulShutdownStopTimeoutMs: 5,
  });
  client.child = { pid: 11, exitCode: null };
  client.request = () => new Promise(() => {});
  const stops = [];
  client.stopChildProcess = async (options) => {
    stops.push(options);
    return { ok: true, forced: true };
  };

  const result = await client.gracefulShutdown("capsule switch");

  assert.equal(result.ok, false);
  assert.equal(result.forced, true);
  assert.equal(result.timedOut, true);
  assert.match(result.reason, /Timed out waiting 10 ms/);
  assert.equal(stops.length, 1);
  assert.equal(stops[0].forceKill, true);
  assert.equal(stops[0].timeoutMs, 5);
});

test("graceful shutdown reports timedOut:false for a non-timeout request failure", async () => {
  const client = new AppServerClient({
    autoStart: false,
    gracefulShutdownTimeoutMs: 50,
    gracefulShutdownStopTimeoutMs: 5,
  });
  client.child = { pid: 11, exitCode: null };
  client.request = async () => {
    throw new Error("transport closed");
  };
  const stops = [];
  client.stopChildProcess = async (options) => {
    stops.push(options);
    return { ok: true, forced: true };
  };

  const result = await client.gracefulShutdown("capsule switch");

  assert.equal(result.ok, false);
  assert.equal(result.timedOut, false);
  assert.match(result.reason, /transport closed/);
  assert.equal(stops.length, 1);
});

test("graceful shutdown reports success when the child exits while acknowledging", async () => {
  const client = new AppServerClient({ autoStart: false });
  client.child = { pid: 11, exitCode: null };
  client.request = async () => {
    client.child = null;
    return { shutdown: false };
  };
  client.stopChildProcess = async () => {
    throw new Error("an already-exited child must not be stopped");
  };

  const result = await client.gracefulShutdown("capsule switch");

  assert.equal(result.ok, true);
  assert.equal(result.exited, true);
});

test("app-server graceful shutdown accepts a child already cleared by its exit handler", async () => {
  const child = new EventEmitter();
  child.pid = 11;
  child.exitCode = null;
  child.kill = () => {
    throw new Error("an already exited child must not be signaled");
  };
  const client = new AppServerClient({ autoStart: false });
  client.child = child;
  client.request = async () => {
    child.exitCode = 0;
    client.child = null;
    child.emit("exit", 0, null);
    return { shutdown: true };
  };

  const result = await client.gracefulShutdown("capsule switch");

  assert.equal(result.ok, true);
  assert.equal(client.child, null);
});

test("app-server client treats signal-exited children as stopped", async () => {
  const child = new EventEmitter();
  child.pid = 11;
  child.exitCode = null;
  child.signalCode = "SIGTERM";
  child.kill = () => {
    throw new Error("already stopped child should not be killed again");
  };
  const client = new AppServerClient({ autoStart: false });
  client.child = child;

  assert.equal(client.status.connected, false);
  assert.deepEqual(await client.stop("application relaunch"), { ok: true });
  assert.equal(client.child, null);
});

test("a failed stop does not make a later crash of the same child look expected", async () => {
  const child = makeRunningChild({ pid: 11 });
  // Every kill attempt fails, so the stop can never prove the child exited.
  child.kill = () => false;
  const client = makeClientSpawning(child);
  const exits = [];
  client.on("exit", (facts) => exits.push(facts));
  await client.start();

  const stopped = await client.stopChildProcess({
    reason: "unit test",
    pendingMessage: "stopping",
    timeoutMs: 1,
    forceKill: false,
  });
  assert.equal(stopped.ok, false);
  // The stop intent must not linger on a still-running child.
  assert.equal(client.expectedExits.has(child), false);

  // The same child now crashes on its own.
  child.exitCode = 1;
  child.emit("exit", 1, null);

  assert.equal(exits.length, 1);
  assert.equal(exits[0].expected, false);
});

test("app-server client force kills owned child when graceful stop times out", async () => {
  const child = new EventEmitter();
  child.pid = 11;
  child.exitCode = null;
  child.stdin = new EventEmitter();
  child.stdin.end = () => {
    child.stdin.emit("error", new Error("broken pipe"));
  };
  const signals = [];
  child.kill = (signal = "SIGTERM") => {
    signals.push(signal);
    if (signal === "SIGKILL") {
      child.exitCode = 0;
      queueMicrotask(() => child.emit("exit", 0, signal));
    }
    return true;
  };
  const client = new AppServerClient({ autoStart: false });
  client.child = child;

  const result = await client.stopChildProcess({
    reason: "unit test",
    pendingMessage: "stopping",
    timeoutMs: 1,
    forceKill: true,
  });

  assert.deepEqual(result, { ok: true, forced: true });
  assert.equal(client.child, null);
  assert.deepEqual(signals, ["SIGTERM", "SIGKILL"]);
});

test("unexpected app-server exit emits typed exit facts for Host supervision", async () => {
  const child = makeRunningChild({ pid: 4242 });
  const client = makeClientSpawning(child);
  const exits = [];
  const statuses = [];
  client.on("exit", (facts) => exits.push(facts));
  client.on("status", (status) => statuses.push(status));

  await client.start();
  child.exitCode = 137;
  child.emit("exit", 137, null);

  assert.equal(exits.length, 1);
  assert.deepEqual(
    {
      code: exits[0].code,
      signal: exits[0].signal,
      pid: exits[0].pid,
      expected: exits[0].expected,
    },
    { code: 137, signal: null, pid: 4242, expected: false },
  );
  assert.match(exits[0].reason, /app-server exited \(137 \/ null\)/);
  assert.equal(statuses.at(-1).connected, false);
  assert.equal(client.status.lastExit.expected, false);
});

test("spawn error before a child pid is recorded as a typed exit instead of crashing Main", async () => {
  const child = makeRunningChild();
  child.pid = undefined;
  const client = makeClientSpawning(child);
  const exits = [];
  const statuses = [];
  client.on("exit", (facts) => exits.push(facts));
  client.on("status", (status) => statuses.push(status));
  const pending = client.pending;
  let rejected = null;
  pending.set(1, { reject: (error) => { rejected = error; } });

  await client.start();
  child.emit("error", Object.assign(new Error("spawn /missing/app-server ENOENT"), { code: "ENOENT" }));

  assert.equal(exits.length, 1);
  assert.match(exits[0].reason, /app-server failed to start: spawn \/missing\/app-server ENOENT/);
  assert.equal(exits[0].expected, false);
  assert.equal(exits[0].pid, null);
  assert.match(rejected.message, /app-server failed to start/);
  assert.equal(client.pending.size, 0);
  assert.equal(client.child, null);
  assert.equal(statuses.at(-1).connected, false);

  // A later real exit for the same child must not emit a second exit fact.
  child.exitCode = -2;
  child.emit("exit", -2, null);
  assert.equal(exits.length, 1);
});

test("a post-spawn child error without a failed spawn is logged and left to the exit event", async () => {
  const child = makeRunningChild({ pid: 99 });
  const client = makeClientSpawning(child);
  const exits = [];
  const errors = [];
  const originalError = console.error;
  console.error = (...args) => errors.push(args);
  try {
    client.on("exit", (facts) => exits.push(facts));
    await client.start();
    child.emit("error", new Error("kill EPERM"));
    assert.equal(exits.length, 0);
    assert.equal(client.child, child);
    assert.equal(errors.length, 1);
    assert.match(String(errors[0][1]), /kill EPERM/);
    child.exitCode = 1;
    child.emit("exit", 1, null);
    assert.equal(exits.length, 1);
  } finally {
    console.error = originalError;
  }
});

test("host-initiated stop marks the exit as expected", async () => {
  const child = makeRunningChild({ pid: 77 });
  child.kill = () => {
    child.exitCode = 0;
    queueMicrotask(() => child.emit("exit", 0, null));
    return true;
  };
  const client = makeClientSpawning(child);
  const exits = [];
  client.on("exit", (facts) => exits.push(facts));
  await client.start();

  await client.stop("application quit");

  assert.equal(exits.length, 1);
  assert.equal(exits[0].expected, true);
});

test("a later crash of a replacement child is not mislabelled as expected", async () => {
  const first = makeRunningChild({ pid: 11 });
  first.kill = () => {
    first.exitCode = 0;
    queueMicrotask(() => first.emit("exit", 0, null));
    return true;
  };
  const second = makeRunningChild({ pid: 22 });
  const children = [first, second];
  const client = new AppServerClient({
    autoStart: false,
    spawnProcess: () => children.shift(),
  });
  client.initialize = async () => {};
  client.startMobileConnectionRefresh = () => {};
  const exits = [];
  client.on("exit", (facts) => exits.push(facts));
  await client.start();
  await client.stop("runtime restart");

  // A fresh child starts, then crashes on its own.
  await client.start();
  second.exitCode = 1;
  second.emit("exit", 1, null);

  assert.equal(exits.length, 2);
  assert.equal(exits[0].expected, true);
  assert.equal(exits[1].expected, false);
});

test("restarting after a crash does not mark the dead child or the next crash as expected", async () => {
  // This is the supervision recovery path: restart() -> stop() sees an
  // already-exited child (stop() early-returns before recording intent), then
  // start() spawns a replacement whose own crash must stay "unexpected".
  const crashed = makeRunningChild({ pid: 11 });
  const replacement = makeRunningChild({ pid: 22 });
  const children = [crashed, replacement];
  const client = new AppServerClient({
    autoStart: false,
    spawnProcess: () => children.shift(),
  });
  // restart() awaits ready(), so the stub resolves it like a real
  // initialize + client/lifecycle/register handshake would.
  client.initialize = async () => {
    client.readyResolve();
  };
  client.startMobileConnectionRefresh = () => {};
  const exits = [];
  client.on("exit", (facts) => exits.push(facts));

  await client.start();
  // Crash the first child on its own, before any Host stop() is involved.
  crashed.exitCode = 1;
  crashed.emit("exit", 1, null);
  assert.equal(exits.at(-1).expected, false);

  // Host supervision now restarts: stop() is a no-op for the dead child.
  const restart = await client.restart("app-server crashed");
  assert.equal(restart.ok, true);
  assert.equal(client.child, replacement);
  // Only the crash exit was emitted; restarting added no expected exit.
  assert.equal(exits.length, 1);

  // The replacement crashing on its own is still classified unexpected.
  replacement.exitCode = 2;
  replacement.emit("exit", 2, null);
  assert.equal(exits.length, 2);
  assert.equal(exits[1].expected, false);
});

test("app-server client restart rejects ready when start fails", async () => {
  const oldChild = new EventEmitter();
  oldChild.pid = 11;
  oldChild.exitCode = 0;
  const client = new AppServerClient({ autoStart: false });
  client.child = oldChild;
  client.start = async () => {
    throw new Error("launch failed");
  };

  const result = await client.restart("runtime refresh");

  assert.deepEqual(result, {
    ok: false,
    restarted: false,
    reason: "launch failed",
  });
  await assert.rejects(client.ready(), /launch failed/);
});

test("morpheus home defaults seed missing compact prompt", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-home-seed-"));
  const seedPath = path.join(dir, "seed-COMPACT.md");
  const morpheusHome = path.join(dir, "home");
  fs.writeFileSync(seedPath, "default compact prompt\n");

  const result = ensureMorpheusHomeDefaults(morpheusHome, {
    defaultCompactPromptSeedPath: seedPath,
  });

  const compactPromptPath = path.join(morpheusHome, "compact/COMPACT.md");
  const configPath = path.join(morpheusHome, "config.toml");
  assert.deepEqual(result, {
    configPath,
    seededConfig: false,
    configSeedPath: null,
    compactPromptPath,
    seededCompactPrompt: true,
    compactPromptSeedPath: seedPath,
  });
  assert.equal(fs.readFileSync(compactPromptPath, "utf8"), "default compact prompt\n");
});

test("morpheus home defaults do not overwrite custom compact prompt", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-home-custom-"));
  const seedPath = path.join(dir, "seed-COMPACT.md");
  const compactPromptPath = path.join(dir, "home/compact/COMPACT.md");
  fs.mkdirSync(path.dirname(compactPromptPath), { recursive: true });
  fs.writeFileSync(seedPath, "default compact prompt\n");
  fs.writeFileSync(compactPromptPath, "custom compact prompt\n");

  const result = ensureMorpheusHomeDefaults(path.join(dir, "home"), {
    defaultCompactPromptSeedPath: seedPath,
  });

  assert.equal(result.seededCompactPrompt, false);
  assert.equal(result.compactPromptSeedPath, null);
  assert.equal(fs.readFileSync(compactPromptPath, "utf8"), "custom compact prompt\n");
});

test("morpheus home defaults use packaged compact seed before source fallback", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-packaged-seed-"));
  const resourcesPath = path.join(dir, "resources");
  const packagedSeed = path.join(
    resourcesPath,
    "default-config/compact/COMPACT.md",
  );
  const packagedConfig = path.join(resourcesPath, "default-config/config.toml");
  const sourceSeed = path.join(
    dir,
    "codex-rs/thread-service/templates/compact/prompt.md",
  );
  fs.mkdirSync(path.dirname(packagedSeed), { recursive: true });
  fs.mkdirSync(path.dirname(sourceSeed), { recursive: true });
  fs.writeFileSync(packagedSeed, "packaged compact prompt\n");
  fs.writeFileSync(packagedConfig, "[mcp_servers.computer_use]\ncommand = \"sh\"\n");
  fs.writeFileSync(sourceSeed, "source compact prompt\n");

  const result = ensureMorpheusHomeDefaults(path.join(dir, "home"), {
    resourcesPath,
    startDir: path.join(dir, "apps/root-worker-prototype/electron"),
  });

  assert.equal(result.seededConfig, true);
  assert.equal(result.configSeedPath, packagedConfig);
  assert.equal(
    fs.readFileSync(path.join(dir, "home/config.toml"), "utf8"),
    "[mcp_servers.computer_use]\ncommand = \"sh\"\n",
  );
  assert.equal(
    fs.readFileSync(path.join(dir, "home/compact/COMPACT.md"), "utf8"),
    "packaged compact prompt\n",
  );
});

test("morpheus home defaults do not replace an existing user config", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-config-existing-"));
  const resourcesPath = path.join(dir, "resources");
  const packagedConfig = path.join(resourcesPath, "default-config/config.toml");
  const userConfig = path.join(dir, "home/config.toml");
  fs.mkdirSync(path.dirname(packagedConfig), { recursive: true });
  fs.mkdirSync(path.dirname(userConfig), { recursive: true });
  fs.writeFileSync(packagedConfig, "packaged config\n");
  fs.writeFileSync(userConfig, "user config\n");

  const result = ensureMorpheusHomeDefaults(path.join(dir, "home"), {
    resourcesPath,
    defaultCompactPromptSeedPath: "/missing/COMPACT.md",
  });

  assert.equal(result.seededConfig, false);
  assert.equal(result.configSeedPath, null);
  assert.equal(fs.readFileSync(userConfig, "utf8"), "user config\n");
});

test("morpheus home defaults follow the selected external runtime resources", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-external-seed-"));
  const runtimeRoot = path.join(dir, "artifacts/build-2");
  const resourcesPath = path.join(
    runtimeRoot,
    "payload/Root Worker Runtime.app/Contents/Resources",
  );
  const selectedSeed = path.join(
    resourcesPath,
    "default-config/compact/COMPACT.md",
  );
  fs.mkdirSync(path.dirname(selectedSeed), { recursive: true });
  fs.writeFileSync(selectedSeed, "external compact prompt\n");

  ensureMorpheusHomeDefaults(path.join(dir, "home"), {
    resourcesPath,
  });

  assert.equal(
    fs.readFileSync(path.join(dir, "home/compact/COMPACT.md"), "utf8"),
    "external compact prompt\n",
  );
});

test("morpheus home defaults use source compact seed in dev mode", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-source-seed-"));
  const sourceSeed = path.join(
    dir,
    "codex-rs/thread-service/templates/compact/prompt.md",
  );
  fs.mkdirSync(path.dirname(sourceSeed), { recursive: true });
  fs.writeFileSync(sourceSeed, "source compact prompt\n");

  const result = ensureMorpheusHomeDefaults(path.join(dir, "home"), {
    resourcesPath: path.join(dir, "missing-resources"),
    startDir: path.join(dir, "apps/root-worker-prototype/electron"),
  });

  assert.equal(result.seededCompactPrompt, true);
  assert.equal(result.compactPromptSeedPath, sourceSeed);
  assert.equal(
    fs.readFileSync(path.join(dir, "home/compact/COMPACT.md"), "utf8"),
    "source compact prompt\n",
  );
});

test("morpheus home defaults skip compact seed non-fatally when no seed exists", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-missing-seed-"));
  const warnings = [];

  const result = ensureMorpheusHomeDefaults(path.join(dir, "home"), {
    resourcesPath: path.join(dir, "missing-resources"),
    startDir: path.join(dir, "apps/root-worker-prototype/electron"),
    existsSync: () => false,
    warn: (message) => warnings.push(message),
  });

  assert.equal(result.seededCompactPrompt, false);
  assert.equal(result.compactPromptSeedPath, null);
  assert.deepEqual(warnings, [
    `Default compact prompt seed was not found; ${path.join(dir, "home/compact/COMPACT.md")} was not created.`,
  ]);
  assert.equal(fs.existsSync(path.join(dir, "home/compact/COMPACT.md")), false);
});

test("mobile websocket token file permissions are tightened on rewrite", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-mobile-token-"));
  const tokenFile = path.join(dir, "token");
  fs.writeFileSync(tokenFile, "old-token\n", { mode: 0o644 });

  writeTokenFile(tokenFile, "new-token");

  assert.equal(fs.readFileSync(tokenFile, "utf8"), "new-token\n");
  assert.equal(fs.statSync(tokenFile).mode & 0o777, 0o600);
});

test("mobile websocket token is reused across launches so restarts keep clients connected", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-token-reuse-"));
  const tokenFile = path.join(dir, "root-worker-mobile-ws-token");
  let generated = 0;
  const options = {
    morpheusHome: dir,
    tokenFile,
    writeTokenFile,
    checkListenAvailable: async () => true,
    randomToken: () => `generated-${++generated}`,
  };
  const env = { ROOT_WORKER_MOBILE_LISTEN: "ws://0.0.0.0:8910" };

  const first = await buildMobileConnectionLaunch(env, options);
  const firstContents = fs.readFileSync(tokenFile, "utf8");
  // A second launch models either a second Host instance or a supervisor
  // restart against the same shared token file.
  const second = await buildMobileConnectionLaunch(env, options);

  assert.equal(first.enabled, true);
  assert.equal(first.token, "generated-1");
  assert.equal(second.token, first.token);
  assert.equal(generated, 1, "existing token must not trigger regeneration");
  assert.equal(fs.readFileSync(tokenFile, "utf8"), firstContents);
  assert.equal(fs.statSync(tokenFile).mode & 0o777, 0o600);
});

test("mobile websocket token is generated and persisted when the file is missing", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-token-missing-"));
  const tokenFile = path.join(dir, "root-worker-mobile-ws-token");

  const launch = await buildMobileConnectionLaunch(
    { ROOT_WORKER_MOBILE_LISTEN: "ws://0.0.0.0:8910" },
    {
      morpheusHome: dir,
      tokenFile,
      writeTokenFile,
      checkListenAvailable: async () => true,
      randomToken: () => "fresh-token",
    },
  );

  assert.equal(launch.enabled, true);
  assert.equal(launch.token, "fresh-token");
  assert.equal(fs.readFileSync(tokenFile, "utf8"), "fresh-token\n");
});

test("mobile websocket token regenerates when the file is empty or whitespace", async () => {
  for (const contents of ["", "   \n\t\n"]) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-token-blank-"));
    const tokenFile = path.join(dir, "root-worker-mobile-ws-token");
    fs.writeFileSync(tokenFile, contents, { mode: 0o600 });

    const launch = await buildMobileConnectionLaunch(
      { ROOT_WORKER_MOBILE_LISTEN: "ws://0.0.0.0:8910" },
      {
        morpheusHome: dir,
        tokenFile,
        writeTokenFile,
        checkListenAvailable: async () => true,
        randomToken: () => "regenerated",
      },
    );

    assert.equal(launch.token, "regenerated");
    assert.equal(fs.readFileSync(tokenFile, "utf8"), "regenerated\n");
  }
});

test("ROOT_WORKER_MOBILE_TOKEN overrides the persisted file and rewrites it", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-token-env-"));
  const tokenFile = path.join(dir, "root-worker-mobile-ws-token");
  fs.writeFileSync(tokenFile, "persisted-token\n", { mode: 0o600 });

  const launch = await buildMobileConnectionLaunch(
    {
      ROOT_WORKER_MOBILE_LISTEN: "ws://0.0.0.0:8910",
      ROOT_WORKER_MOBILE_TOKEN: "env-token",
    },
    {
      morpheusHome: dir,
      tokenFile,
      writeTokenFile,
      checkListenAvailable: async () => true,
      randomToken: () => "should-not-be-used",
    },
  );

  assert.equal(launch.token, "env-token");
  assert.equal(fs.readFileSync(tokenFile, "utf8"), "env-token\n");
});

test("writeTokenFile leaves unchanged contents untouched and still enforces 0600", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-token-unchanged-"));
  const tokenFile = path.join(dir, "token");
  fs.writeFileSync(tokenFile, "stable-token\n", { mode: 0o644 });
  const before = fs.statSync(tokenFile);

  writeTokenFile(tokenFile, "stable-token");

  const after = fs.statSync(tokenFile);
  assert.equal(fs.readFileSync(tokenFile, "utf8"), "stable-token\n");
  // No rewrite: the inode's mtime must not advance.
  assert.equal(after.mtimeMs, before.mtimeMs);
  assert.equal(after.mode & 0o777, 0o600);
});

test("readTokenFile treats a missing file as absent and trims whitespace", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-token-read-"));
  const missing = path.join(dir, "missing");
  assert.equal(readTokenFile(missing), null);

  const present = path.join(dir, "present");
  fs.writeFileSync(present, "  spaced-token  \n");
  assert.equal(readTokenFile(present), "spaced-token");
});

test("writeTokenFile replaces atomically and leaves no temp residue", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "root-worker-token-atomic-"));
  const tokenFile = path.join(dir, "token");
  fs.writeFileSync(tokenFile, "old-token\n", { mode: 0o600 });

  writeTokenFile(tokenFile, "rotated-token");

  assert.equal(fs.readFileSync(tokenFile, "utf8"), "rotated-token\n");
  assert.equal(fs.statSync(tokenFile).mode & 0o777, 0o600);
  // Only the token file remains; the sibling temp file was renamed away.
  assert.deepEqual(fs.readdirSync(dir), ["token"]);
});

test("mobile websocket endpoint resolves wildcard binds to a reachable host", () => {
  assert.equal(
    resolveLanEndpoint("ws://0.0.0.0:8910", {
      ROOT_WORKER_MOBILE_ENDPOINT: "wss://tunnel.example/root-worker",
    }),
    "wss://tunnel.example/root-worker",
  );
  assert.match(resolveLanEndpoint("ws://127.0.0.1:8910"), /^ws:\/\/127\.0\.0\.1:8910\/$/);
});

test("mobile websocket endpoint refresh follows wildcard LAN address changes", () => {
  const first = refreshMobileConnectionInfo(
    {
      enabled: true,
      bindEndpoint: "ws://0.0.0.0:8910",
      endpoint: "ws://192.168.1.10:8910/",
      token: "test-token",
      auth: "capability-token",
    },
    {},
    { networkInterfaces: () => networkInterfaces("192.168.1.44") },
  );

  assert.deepEqual(first, {
    enabled: true,
    bindEndpoint: "ws://0.0.0.0:8910",
    endpoint: "ws://192.168.1.44:8910/",
    token: "test-token",
    auth: "capability-token",
  });
});

test("mobile websocket endpoint refresh keeps explicit endpoint overrides stable", () => {
  const info = {
    enabled: true,
    bindEndpoint: "ws://0.0.0.0:8910",
    endpoint: "wss://tunnel.example/root-worker",
    token: "test-token",
    auth: "capability-token",
  };

  assert.equal(
    refreshMobileConnectionInfo(
      info,
      { ROOT_WORKER_MOBILE_ENDPOINT: "wss://tunnel.example/root-worker" },
      { networkInterfaces: () => networkInterfaces("192.168.1.44") },
    ),
    info,
  );
});

test("mobile websocket endpoint refresh keeps concrete listen hosts stable", () => {
  const info = {
    enabled: true,
    bindEndpoint: "ws://192.168.1.10:8910",
    endpoint: "ws://192.168.1.10:8910/",
    token: "test-token",
    auth: "capability-token",
  };

  assert.equal(
    refreshMobileConnectionInfo(
      info,
      {},
      { networkInterfaces: () => networkInterfaces("192.168.1.44") },
    ),
    info,
  );
});

test("mobile websocket endpoint refresh leaves unavailable listener state unchanged", () => {
  const info = {
    enabled: false,
    reason: "Mobile listener is disabled by ROOT_WORKER_MOBILE_LISTEN=off.",
  };

  assert.equal(
    refreshMobileConnectionInfo(
      info,
      {},
      { networkInterfaces: () => networkInterfaces("192.168.1.44") },
    ),
    info,
  );
});

test("app-server client refresh updates mobile connection and broadcasts status", () => {
  const client = new EventEmitter();
  Object.setPrototypeOf(client, AppServerClient.prototype);
  client.child = { exitCode: null, pid: 1234 };
  client.mobileConnectionRefreshEnv = {};
  client.mobileConnection = {
    enabled: true,
    bindEndpoint: "ws://0.0.0.0:8910",
    endpoint: "ws://192.168.1.10:8910/",
    token: "test-token",
    auth: "capability-token",
  };
  const statuses = [];
  client.on("status", (status) => statuses.push(status));

  assert.equal(
    client.refreshMobileConnectionInfo({
      networkInterfaces: () => networkInterfaces("192.168.1.44"),
    }),
    true,
  );

  assert.equal(client.mobileConnection.endpoint, "ws://192.168.1.44:8910/");
  assert.equal(statuses.length, 1);
  assert.equal(
    statuses[0].mobileConnection.endpoint,
    "ws://192.168.1.44:8910/",
  );
});

test("app-server client emits server requests for renderer approval handling", () => {
  const client = Object.create(AppServerClient.prototype);
  const requests = [];
  const writes = [];
  client.on("request", (request) => requests.push(request));
  client.write = (message) => writes.push(message);

  client.handleMessage({
    id: "approval-1",
    method: "item/commandExecution/requestApproval",
    params: { threadId: "thread-1" },
  });

  assert.deepEqual(requests, [
    {
      id: "approval-1",
      method: "item/commandExecution/requestApproval",
      params: { threadId: "thread-1" },
    },
  ]);
  assert.deepEqual(writes, []);
});

test("app-server client preserves typed JSON-RPC error facts", async () => {
  const client = Object.create(AppServerClient.prototype);
  client.pending = new Map();
  const pending = new Promise((resolve, reject) => {
    client.pending.set(7, { resolve, reject });
  });

  client.handleMessage({
    id: 7,
    error: {
      code: -32600,
      message: "Invalid request: missing field `sourceGeneration`",
    },
  });

  await assert.rejects(pending, (error) => {
    assert.equal(error.rpcCode, -32600);
    assert.equal(
      error.rpcMessage,
      "Invalid request: missing field `sourceGeneration`",
    );
    return true;
  });
});

test("config errors retain only recognized config codes", async () => {
  for (const code of ["configVersionConflict", "unrecognized-secret-code"]) {
    const client = Object.create(AppServerClient.prototype);
    client.pending = new Map();
    const pending = new Promise((resolve, reject) => client.pending.set(7, { resolve, reject }));
    client.handleMessage({
      id: 7,
      error: { code: -32600, message: "Safe failure", data: {
        config_write_error_code: code,
        private_diagnostic: "must-not-be-forwarded",
      } },
    });
    await assert.rejects(pending, (error) => {
      assert.equal(error.configWriteErrorCode, code === "configVersionConflict" ? code : undefined);
      assert.equal(error.rpcData, undefined);
      assert.equal(error.data, undefined);
      assert.ok(!JSON.stringify(error).includes("must-not-be-forwarded"));
      return true;
    });
  }
});

test("app-server client writes server request responses and rejections", async () => {
  const client = Object.create(AppServerClient.prototype);
  const writes = [];
  client.ready = async () => {};
  client.write = (message) => writes.push(message);

  await client.respondToServerRequest("approval-1", { decision: "accept" });
  await client.rejectServerRequest("approval-2", "unsupported");

  assert.deepEqual(writes, [
    { id: "approval-1", result: { decision: "accept" } },
    {
      id: "approval-2",
      error: {
        code: -32601,
        message: "unsupported",
      },
    },
  ]);
});

test("app-server client registers the Host lifecycle consumer before becoming ready", async () => {
  const client = Object.create(AppServerClient.prototype);
  const calls = [];
  client.hostInstanceId = "host-1";
  client.request = async (method) => {
    calls.push(["request", method]);
    return { serverInfo: { name: "app-server" } };
  };
  client.notify = async (method) => {
    calls.push(["notify", method]);
  };
  client.sendRequest = async (method, params) => {
    calls.push(["sendRequest", method, params]);
    return { registered: true, hostId: params.hostId };
  };
  client.readyResolve = () => calls.push(["ready"]);
  client.readyReject = (error) => {
    throw error;
  };
  client.emit = (event) => calls.push(["emit", event]);
  client.child = { exitCode: null, pid: 1234 };
  client.mobileConnection = { enabled: false };

  await client.initialize();

  assert.deepEqual(calls.slice(0, 4), [
    ["request", "initialize"],
    ["notify", "initialized"],
    [
      "sendRequest",
      "client/lifecycle/register",
      { hostId: "host-1" },
    ],
    ["ready"],
  ]);
});

function escapeRegExp(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

test("app-server client forwards child stderr chunks to the onStderr diagnostics hook", async () => {
  const child = makeRunningChild({ pid: 4242 });
  const seen = [];
  const client = new AppServerClient({
    autoStart: false,
    spawnProcess: () => child,
    onStderr: (chunk, info) => seen.push({ chunk: String(chunk), info }),
  });
  client.initialize = async () => {};
  client.startMobileConnectionRefresh = () => {};
  await client.start();

  child.stderr.write("thread 'main' panicked at src/main.rs:1:1\n");
  await new Promise((resolve) => setImmediate(resolve));

  assert.equal(seen.length, 1);
  assert.match(seen[0].chunk, /panicked at src\/main\.rs/);
  assert.deepEqual(seen[0].info, { pid: 4242 });
});

test("a throwing onStderr hook never breaks the app-server stderr stream", async () => {
  const child = makeRunningChild({ pid: 4243 });
  const client = new AppServerClient({
    autoStart: false,
    spawnProcess: () => child,
    onStderr: () => {
      throw new Error("diagnostics disk full");
    },
  });
  client.initialize = async () => {};
  client.startMobileConnectionRefresh = () => {};
  await client.start();

  assert.doesNotThrow(() => child.stderr.write("panic line\n"));
  await new Promise((resolve) => setImmediate(resolve));
});
