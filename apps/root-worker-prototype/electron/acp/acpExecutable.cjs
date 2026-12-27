"use strict";

// Resolves ACP adapter executables (npx / traex) for the installed desktop
// app, whose PATH is the launcher's minimal `/usr/bin:/bin:/usr/sbin:/sbin`
// instead of the user's interactive shell PATH.
//
// Search order (results cached per resolver instance):
//   1. explicit override env (handled by the provider catalog)
//   2. current `env.PATH` (which semantics)
//   3. well-known user/toolchain bin dirs (fnm / nvm / volta / asdf / homebrew ...)
//   4. login shell PATH (`/bin/zsh -ilc 'printf %s "$PATH"'`, bounded, once)
//   5. `node` + npm's `npx-cli.js` when no `npx` binary exists

const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

const DEFAULT_FNM_SCAN_BUDGET_MS = 200;
const DEFAULT_FNM_SCAN_MAX_ENTRIES = 2000;
const DEFAULT_LOGIN_SHELL_TIMEOUT_MS = 1500;
const DEFAULT_SYSTEM_BIN_DIRS = ["/opt/homebrew/bin", "/usr/local/bin"];
// Only the variables an interactive login shell needs to compute PATH. The
// app's full environment (API keys, bearer tokens, admin tokens) must never be
// handed to a shell profile that may echo or persist it.
const LOGIN_SHELL_ENV_KEYS = ["HOME", "USER", "LOGNAME", "SHELL", "TERM", "PATH", "LANG", "LC_ALL"];

function loginShellEnv(env = process.env) {
  const minimal = {};
  for (const key of LOGIN_SHELL_ENV_KEYS) {
    if (typeof env?.[key] === "string") minimal[key] = env[key];
  }
  return minimal;
}

function splitPathList(value, delimiter = path.delimiter) {
  if (typeof value !== "string" || !value) return [];
  return value.split(delimiter).filter(Boolean);
}

function pathDelimiter(platform = process.platform) {
  return platform === "win32" ? ";" : ":";
}

function uniqueDirs(dirs) {
  const seen = new Set();
  const result = [];
  for (const dir of dirs) {
    if (typeof dir !== "string" || !dir) continue;
    const normalized = path.normalize(dir);
    if (seen.has(normalized)) continue;
    seen.add(normalized);
    result.push(normalized);
  }
  return result;
}

function executableCandidates(name, platform = process.platform, env = process.env) {
  if (platform !== "win32") return [name];
  const extensions = String(env.PATHEXT || ".EXE;.CMD;.BAT;.COM")
    .split(";")
    .map((extension) => extension.trim())
    .filter(Boolean);
  const lowerName = name.toLowerCase();
  const names = [];
  if (extensions.some((extension) => lowerName.endsWith(extension.toLowerCase()))) {
    names.push(name);
  }
  for (const extension of extensions) names.push(`${name}${extension}`);
  names.push(name);
  return [...new Set(names)];
}

function isExecutableFile(filePath, platform = process.platform, fsImpl = fs) {
  try {
    const stat = fsImpl.statSync(filePath);
    if (!stat.isFile()) return false;
    if (platform !== "win32") fsImpl.accessSync(filePath, fs.constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

function findInDirs(dirs, name, { platform = process.platform, env = process.env, fsImpl = fs } = {}) {
  const names = executableCandidates(name, platform, env);
  for (const dir of dirs) {
    if (!dir) continue;
    for (const candidateName of names) {
      const candidate = path.join(dir, candidateName);
      if (isExecutableFile(candidate, platform, fsImpl)) {
        return { path: candidate, dir: path.dirname(candidate) };
      }
    }
  }
  return null;
}

function compareNodeVersionsDesc(left, right) {
  const parse = (value) => {
    const match = /^v?(\d+)(?:\.(\d+))?(?:\.(\d+))?/.exec(String(value));
    if (!match) return null;
    return [Number(match[1] ?? 0), Number(match[2] ?? 0), Number(match[3] ?? 0)];
  };
  const a = parse(left);
  const b = parse(right);
  if (a && b) {
    for (let index = 0; index < 3; index += 1) {
      if (a[index] !== b[index]) return b[index] - a[index];
    }
  }
  return String(left).localeCompare(String(right));
}

// `fnm_multishells` can hold hundreds of thousands of symlink entries; a full
// readdirSync is unusable (tens of seconds). Scan a bounded slice and prefer
// the most recently created shells.
function fnmMultishellDirs({
  home,
  fsImpl = fs,
  budgetMs = DEFAULT_FNM_SCAN_BUDGET_MS,
  maxEntries = DEFAULT_FNM_SCAN_MAX_ENTRIES,
} = {}) {
  const root = path.join(home, ".local", "state", "fnm_multishells");
  let dir;
  try {
    dir = fsImpl.opendirSync(root);
  } catch {
    return [];
  }
  const startedAt = Date.now();
  const entries = [];
  try {
    for (let count = 0; count < maxEntries; count += 1) {
      if (Date.now() - startedAt > budgetMs) break;
      const entry = dir.readSync();
      if (!entry) break;
      let mtimeMs = 0;
      try {
        mtimeMs = fsImpl.lstatSync(path.join(root, entry.name)).mtimeMs;
      } catch {
        mtimeMs = 0;
      }
      entries.push({ name: entry.name, mtimeMs });
    }
  } catch {
    // Ignore a partial scan; the alias fallback below still covers fnm.
  } finally {
    try {
      dir.closeSync();
    } catch {
      // Already closed.
    }
  }
  entries.sort((left, right) => right.mtimeMs - left.mtimeMs);
  return entries.map((entry) => path.join(root, entry.name, "bin"));
}

function nvmVersionDirs({ home, fsImpl = fs } = {}) {
  const root = path.join(home, ".nvm", "versions", "node");
  let names;
  try {
    names = fsImpl.readdirSync(root);
  } catch {
    return [];
  }
  return names
    .filter((name) => /^v?\d+/.test(name))
    .sort(compareNodeVersionsDesc)
    .map((name) => path.join(root, name, "bin"));
}

function fnmNodeVersionInstallations({ home, fsImpl = fs } = {}) {
  const root = path.join(home, ".local", "share", "fnm", "node-versions");
  let names;
  try {
    names = fsImpl.readdirSync(root);
  } catch {
    return [];
  }
  return names
    .filter((name) => /^v?\d+/.test(name))
    .sort(compareNodeVersionsDesc)
    .map((name) => path.join(root, name, "installation"));
}

function defaultCandidateDirs({
  home = os.homedir(),
  fsImpl = fs,
  budgetMs = DEFAULT_FNM_SCAN_BUDGET_MS,
  maxEntries = DEFAULT_FNM_SCAN_MAX_ENTRIES,
  systemDirs = DEFAULT_SYSTEM_BIN_DIRS,
} = {}) {
  return uniqueDirs([
    path.join(home, ".local", "bin"),
    ...systemDirs,
    path.join(home, "Library", "pnpm"),
    path.join(home, ".volta", "bin"),
    path.join(home, ".asdf", "shims"),
    path.join(home, ".bun", "bin"),
    // Stable fnm alias target: does not depend on the bounded multishell scan.
    path.join(home, ".local", "share", "fnm", "aliases", "default", "bin"),
    ...nvmVersionDirs({ home, fsImpl }),
    // Expensive (can hold hundreds of thousands of entries); checked last.
    ...fnmMultishellDirs({ home, fsImpl, budgetMs, maxEntries }),
  ]);
}

function loginShellPath({
  env = process.env,
  platform = process.platform,
  timeoutMs = DEFAULT_LOGIN_SHELL_TIMEOUT_MS,
  spawnSyncImpl = spawnSync,
  shell,
  fsImpl = fs,
} = {}) {
  if (platform === "win32") return null;
  let shellPath = shell;
  if (!shellPath) {
    shellPath = fsImpl.existsSync("/bin/zsh") ? "/bin/zsh" : "/bin/sh";
  }
  try {
    const result = spawnSyncImpl(shellPath, ["-ilc", 'printf %s "$PATH"'], {
      encoding: "utf8",
      timeout: timeoutMs,
      env: loginShellEnv(env),
      stdio: ["ignore", "pipe", "ignore"],
    });
    if (!result || result.error || result.status !== 0) return null;
    const output = typeof result.stdout === "string" ? result.stdout.trim() : "";
    return output || null;
  } catch {
    return null;
  }
}

function findNpxCliPath({ nodePath, home, fsImpl = fs }) {
  const candidates = [];
  const nodeDir = path.dirname(nodePath);
  candidates.push(
    path.resolve(nodeDir, "..", "lib", "node_modules", "npm", "bin", "npx-cli.js"),
  );
  candidates.push(
    path.join(
      home,
      ".local",
      "share",
      "fnm",
      "aliases",
      "default",
      "lib",
      "node_modules",
      "npm",
      "bin",
      "npx-cli.js",
    ),
  );
  for (const binDir of nvmVersionDirs({ home, fsImpl })) {
    candidates.push(
      path.resolve(binDir, "..", "lib", "node_modules", "npm", "bin", "npx-cli.js"),
    );
  }
  for (const installation of fnmNodeVersionInstallations({ home, fsImpl })) {
    candidates.push(
      path.join(installation, "lib", "node_modules", "npm", "bin", "npx-cli.js"),
    );
  }
  for (const candidate of uniqueDirs(candidates)) {
    try {
      if (fsImpl.statSync(candidate).isFile()) return candidate;
    } catch {
      // Try the next layout.
    }
  }
  return null;
}

function createAcpExecutableResolver({
  env = process.env,
  platform = process.platform,
  home = os.homedir(),
  fsImpl = fs,
  spawnSyncImpl = spawnSync,
  shell,
  fnmScanBudgetMs = DEFAULT_FNM_SCAN_BUDGET_MS,
  fnmScanMaxEntries = DEFAULT_FNM_SCAN_MAX_ENTRIES,
  loginShellTimeoutMs = DEFAULT_LOGIN_SHELL_TIMEOUT_MS,
  candidateDirs,
  systemDirs = DEFAULT_SYSTEM_BIN_DIRS,
} = {}) {
  const cache = new Map();
  const delimiter = pathDelimiter(platform);
  let candidateDirsCache = null;
  let loginShellComputed = false;
  let loginShellCache = null;

  function resolveLoginShellPath() {
    if (loginShellComputed) return loginShellCache;
    const resolved = loginShellPath({
        env,
        platform,
        timeoutMs: loginShellTimeoutMs,
        spawnSyncImpl,
        shell,
        fsImpl,
    });
    // Only cache a usable PATH. A null result means the login shell failed or
    // was not usable yet; caching it would permanently hide a later install.
    if (resolved) {
      loginShellComputed = true;
      loginShellCache = resolved;
    }
    return resolved;
  }

  function computeCandidateDirs() {
    if (candidateDirsCache) return candidateDirsCache;
    if (typeof candidateDirs === "function") {
      candidateDirsCache = uniqueDirs(candidateDirs());
    } else if (Array.isArray(candidateDirs)) {
      candidateDirsCache = uniqueDirs(candidateDirs);
    } else {
      candidateDirsCache = defaultCandidateDirs({
        home,
        fsImpl,
        budgetMs: fnmScanBudgetMs,
        maxEntries: fnmScanMaxEntries,
        systemDirs,
      });
    }
    return candidateDirsCache;
  }

  function resolve(name) {
    if (typeof name !== "string" || !name.trim()) return null;
    const cacheKey = `${name}\u0000${env.PATH ?? ""}`;
    if (cache.has(cacheKey)) return cache.get(cacheKey);
    const result = resolveUncached(name);
    // A miss is never cached: the user may install Node/npx (or an adapter)
    // while the app is running, and the next resolution must see it without a
    // restart.
    if (result) cache.set(cacheKey, result);
    return result;
  }

  function resolveUncached(name) {
    if (name.includes("/") || name.includes("\\")) {
      const resolvedPath = path.resolve(name);
      if (isExecutableFile(resolvedPath, platform, fsImpl)) {
        return { path: resolvedPath, dir: path.dirname(resolvedPath), source: "explicit" };
      }
      return null;
    }
    const envDirs = splitPathList(env.PATH, delimiter);
    const fromPath = findInDirs(envDirs, name, { platform, env, fsImpl });
    if (fromPath) return { ...fromPath, source: "path" };

    const fromCandidates = findInDirs(computeCandidateDirs(), name, {
      platform,
      env,
      fsImpl,
    });
    if (fromCandidates) return { ...fromCandidates, source: "candidate" };

    const loginPath = resolveLoginShellPath();
    if (loginPath) {
      const fromLogin = findInDirs(splitPathList(loginPath, delimiter), name, {
        platform,
        env,
        fsImpl,
      });
      if (fromLogin) return { ...fromLogin, source: "login-shell" };
    }
    return null;
  }

  function resolveNpx() {
    const npx = resolve("npx");
    if (npx) {
      const node = resolve("node");
      return {
        kind: "npx",
        command: npx.path,
        argsPrefix: [],
        dirs: uniqueDirs([npx.dir, node?.dir]),
        nodePath: node?.path ?? null,
        source: npx.source,
      };
    }
    const node = resolve("node");
    if (!node) return null;
    const npxCli = findNpxCliPath({ nodePath: node.path, home, fsImpl });
    if (!npxCli) return null;
    return {
      kind: "node-npx-cli",
      command: node.path,
      argsPrefix: [npxCli],
      dirs: uniqueDirs([node.dir]),
      nodePath: node.path,
      source: `${node.source}+npx-cli`,
    };
  }

  return {
    resolve,
    resolveNpx,
    candidateDirs: computeCandidateDirs,
    loginShellPath: resolveLoginShellPath,
  };
}

function prependExecutableDirsToEnv(env, dirs, platform = process.platform) {
  const delimiter = pathDelimiter(platform);
  const pathKey = platform === "win32" && env.Path !== undefined && env.PATH === undefined
    ? "Path"
    : "PATH";
  const existingValue = env[pathKey];
  if (existingValue === undefined && (!Array.isArray(dirs) || dirs.length === 0)) {
    return { ...env };
  }
  const existing = typeof existingValue === "string" ? existingValue : "";
  const merged = uniqueDirs([...uniqueDirs(dirs), ...splitPathList(existing, delimiter)]);
  return { ...env, [pathKey]: merged.join(delimiter) };
}

function adapterNotFoundMessage({ binaryName, overrideEnvVar }) {
  if (binaryName === "npx") {
    return `未找到 npx/Node，请安装 Node.js 或设置 ${overrideEnvVar}`;
  }
  return `未找到 ${binaryName}，请安装 ${binaryName} CLI 或设置 ${overrideEnvVar}`;
}

module.exports = {
  adapterNotFoundMessage,
  createAcpExecutableResolver,
  defaultCandidateDirs,
  executableCandidates,
  findInDirs,
  fnmMultishellDirs,
  isExecutableFile,
  loginShellEnv,
  loginShellPath,
  nvmVersionDirs,
  prependExecutableDirsToEnv,
  splitPathList,
  uniqueDirs,
};
