const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  adapterNotFoundMessage,
  createAcpExecutableResolver,
  defaultCandidateDirs,
  fnmMultishellDirs,
  loginShellEnv,
  prependExecutableDirsToEnv,
} = require("./acpExecutable.cjs");

function tempDir(prefix = "acp-exec-test-") {
  return fs.mkdtempSync(path.join(os.tmpdir(), prefix));
}

function writeExecutable(filePath, contents = "#!/bin/sh\nexit 0\n") {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, contents, { mode: 0o755 });
  fs.chmodSync(filePath, 0o755);
  return filePath;
}

function writeFile(filePath, contents = "") {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, contents, "utf8");
  return filePath;
}

test("resolves an executable from the current PATH first", () => {
  const root = tempDir();
  const pathBin = path.join(root, "path-bin");
  const candidateBin = path.join(root, "candidate-bin");
  const npx = writeExecutable(path.join(pathBin, "npx"));
  writeExecutable(path.join(candidateBin, "npx"));

  const resolver = createAcpExecutableResolver({
    env: { PATH: pathBin },
    platform: "darwin",
    home: root,
    candidateDirs: [candidateBin],
    spawnSyncImpl: () => {
      throw new Error("login shell must not be consulted when PATH matches");
    },
  });

  const resolved = resolver.resolve("npx");
  assert.equal(resolved.path, npx);
  assert.equal(resolved.source, "path");
});

test("falls back to well-known candidate directories when PATH is minimal", () => {
  const root = tempDir();
  const candidateBin = path.join(root, "homebrew", "bin");
  const npx = writeExecutable(path.join(candidateBin, "npx"));
  writeExecutable(path.join(candidateBin, "node"));

  const resolver = createAcpExecutableResolver({
    env: { PATH: "/usr/bin:/bin:/usr/sbin:/sbin" },
    platform: "darwin",
    home: root,
    candidateDirs: [candidateBin],
    spawnSyncImpl: () => {
      throw new Error("login shell must not be consulted when candidates match");
    },
  });

  const resolved = resolver.resolve("npx");
  assert.equal(resolved.path, npx);
  assert.equal(resolved.source, "candidate");

  const npxResolution = resolver.resolveNpx();
  assert.equal(npxResolution.kind, "npx");
  assert.equal(npxResolution.command, npx);
  assert.deepEqual(npxResolution.argsPrefix, []);
  assert.deepEqual(npxResolution.dirs, [candidateBin]);
});

test("falls back to the login shell PATH when candidates miss", () => {
  const root = tempDir();
  const shellBin = path.join(root, "shell-bin");
  const npx = writeExecutable(path.join(shellBin, "npx"));
  const calls = [];

  const resolver = createAcpExecutableResolver({
    env: { PATH: "/usr/bin:/bin:/usr/sbin:/sbin" },
    platform: "darwin",
    home: root,
    candidateDirs: [],
    spawnSyncImpl: (shell, args) => {
      calls.push({ shell, args });
      return { status: 0, stdout: `${shellBin}:/usr/bin\n` };
    },
  });

  const resolved = resolver.resolve("npx");
  assert.equal(resolved.path, npx);
  assert.equal(resolved.source, "login-shell");
  assert.equal(calls.length, 1);
  assert.match(calls[0].args.join(" "), /PATH/);

  // The login shell result is cached across resolutions.
  resolver.resolve("node");
  assert.equal(calls.length, 1);
});

test("returns null and an actionable message when nothing resolves", () => {
  const root = tempDir();
  const resolver = createAcpExecutableResolver({
    env: { PATH: "/usr/bin:/bin:/usr/sbin:/sbin" },
    platform: "darwin",
    home: root,
    candidateDirs: [],
    spawnSyncImpl: () => ({ status: 1, stdout: "" }),
  });

  assert.equal(resolver.resolve("npx"), null);
  assert.equal(resolver.resolveNpx(), null);
  assert.match(
    adapterNotFoundMessage({
      binaryName: "npx",
      overrideEnvVar: "MORPHEUS_ACP_CODEX_COMMAND",
    }),
    /npx.*Node.*MORPHEUS_ACP_CODEX_COMMAND/,
  );
  assert.match(
    adapterNotFoundMessage({
      binaryName: "traex",
      overrideEnvVar: "MORPHEUS_ACP_TRAEX_COMMAND",
    }),
    /traex.*MORPHEUS_ACP_TRAEX_COMMAND/,
  );
});

test("resolves node + npx-cli.js when no npx binary exists", () => {
  const root = tempDir();
  const nodeBin = path.join(root, "node-bin");
  const node = writeExecutable(path.join(nodeBin, "node"));
  const npxCli = writeFile(
    path.join(nodeBin, "..", "lib", "node_modules", "npm", "bin", "npx-cli.js"),
    "// npx cli",
  );

  const resolver = createAcpExecutableResolver({
    env: { PATH: nodeBin },
    platform: "darwin",
    home: root,
    candidateDirs: [],
    spawnSyncImpl: () => ({ status: 1, stdout: "" }),
  });

  const resolved = resolver.resolveNpx();
  assert.equal(resolved.kind, "node-npx-cli");
  assert.equal(resolved.command, node);
  assert.deepEqual(resolved.argsPrefix, [npxCli]);
  assert.deepEqual(resolved.dirs, [nodeBin]);
});

test("prepends resolved dirs to the child PATH without duplicating entries", () => {
  const env = prependExecutableDirsToEnv(
    { PATH: "/usr/bin:/opt/homebrew/bin:/bin", HOME: "/Users/me" },
    ["/opt/homebrew/bin", "/Users/me/.local/bin"],
    "darwin",
  );
  assert.equal(env.HOME, "/Users/me");
  assert.equal(
    env.PATH,
    "/opt/homebrew/bin:/Users/me/.local/bin:/usr/bin:/bin",
  );

  const untouched = prependExecutableDirsToEnv({ HOME: "/Users/me" }, [], "darwin");
  assert.deepEqual(untouched, { HOME: "/Users/me" });
  assert.equal("PATH" in untouched, false);
});

test("fnm multishell scan is bounded and prefers the newest entries", () => {
  const root = tempDir();
  const multishells = path.join(root, ".local", "state", "fnm_multishells");
  fs.mkdirSync(multishells, { recursive: true });
  for (const name of ["old-1", "new-2", "mid-3", "new-1"]) {
    fs.mkdirSync(path.join(multishells, name, "bin"), { recursive: true });
  }
  fs.utimesSync(path.join(multishells, "old-1"), new Date(1000), new Date(1000));
  fs.utimesSync(path.join(multishells, "mid-3"), new Date(2000), new Date(2000));
  fs.utimesSync(path.join(multishells, "new-1"), new Date(3000), new Date(3000));
  fs.utimesSync(path.join(multishells, "new-2"), new Date(4000), new Date(4000));

  assert.equal(fnmMultishellDirs({ home: root, maxEntries: 2 }).length, 2);

  const dirs = fnmMultishellDirs({ home: root, maxEntries: 10 });
  assert.equal(dirs.length, 4);
  assert.deepEqual(
    dirs.map((dir) => path.basename(path.dirname(dir))),
    ["new-2", "new-1", "mid-3", "old-1"],
  );
});

test("defaultCandidateDirs puts the stable fnm alias ahead of the multishell scan", () => {
  const root = tempDir();
  const multishells = path.join(root, ".local", "state", "fnm_multishells");
  const shellBin = path.join(multishells, "shell-1", "bin");
  writeExecutable(path.join(shellBin, "npx"));
  const aliasBin = path.join(
    root,
    ".local",
    "share",
    "fnm",
    "aliases",
    "default",
    "bin",
  );
  writeExecutable(path.join(aliasBin, "npx"));

  const resolver = createAcpExecutableResolver({
    env: { PATH: "/usr/bin:/bin" },
    platform: "darwin",
    home: root,
    systemDirs: [],
    spawnSyncImpl: () => ({ status: 1, stdout: "" }),
  });
  const resolved = resolver.resolve("npx");
  assert.equal(resolved.path, path.join(aliasBin, "npx"));
  assert.equal(resolved.source, "candidate");
  const dirs = defaultCandidateDirs({
    home: root,
    systemDirs: [],
  });
  assert.equal(
    dirs.indexOf(aliasBin) < dirs.indexOf(shellBin),
    true,
    "stable fnm alias should be checked before the bounded multishell scan",
  );
});

test("explicit override paths are validated as executables", () => {
  const root = tempDir();
  const custom = writeExecutable(path.join(root, "custom-acp"));
  const resolver = createAcpExecutableResolver({
    env: { PATH: "/usr/bin:/bin" },
    platform: "darwin",
    home: root,
    candidateDirs: [],
    spawnSyncImpl: () => ({ status: 1, stdout: "" }),
  });
  assert.equal(resolver.resolve(custom).path, custom);
  assert.equal(resolver.resolve(custom).source, "explicit");
  assert.equal(resolver.resolve(path.join(root, "missing-acp")), null);
});

test("login shell probe receives only a minimal env and never app secrets", () => {
  const env = {
    PATH: "/usr/bin:/bin",
    HOME: "/Users/me",
    SHELL: "/bin/zsh",
    USER: "me",
    TERM: "xterm-256color",
    ANTHROPIC_API_KEY: "sk-ant-secret",
    MORPHEUS_BROWSER_MCP_ADMIN_TOKEN: "admin-secret",
  };
  const minimal = loginShellEnv(env);
  assert.deepEqual(Object.keys(minimal).sort(), [
    "HOME",
    "PATH",
    "SHELL",
    "TERM",
    "USER",
  ]);
  assert.equal(minimal.ANTHROPIC_API_KEY, undefined);
  assert.equal(minimal.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN, undefined);
});

test("a failed resolution is not cached so a later install is picked up", () => {
  const root = tempDir();
  const bin = path.join(root, "late-bin");
  const resolver = createAcpExecutableResolver({
    env: { PATH: "/usr/bin:/bin" },
    platform: "darwin",
    home: root,
    candidateDirs: [bin],
    spawnSyncImpl: () => ({ status: 1, stdout: "" }),
  });
  assert.equal(resolver.resolve("npx"), null);
  const npx = writeExecutable(path.join(bin, "npx"));
  const resolved = resolver.resolve("npx");
  assert.equal(resolved.path, npx);
  assert.equal(resolved.source, "candidate");
});

test("a failed login shell probe is retried on the next resolution", () => {
  const root = tempDir();
  const shellBin = path.join(root, "shell-bin");
  let calls = 0;
  const resolver = createAcpExecutableResolver({
    env: { PATH: "/usr/bin:/bin" },
    platform: "darwin",
    home: root,
    candidateDirs: [],
    spawnSyncImpl: () => {
      calls += 1;
      if (calls === 1) return { status: 1, stdout: "" };
      writeExecutable(path.join(shellBin, "npx"));
      return { status: 0, stdout: `${shellBin}:/usr/bin\n` };
    },
  });
  assert.equal(resolver.resolve("npx"), null);
  const resolved = resolver.resolve("npx");
  assert.equal(resolved.source, "login-shell");
  assert.equal(calls, 2);
});
