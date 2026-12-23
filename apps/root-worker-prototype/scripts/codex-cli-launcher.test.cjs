"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const test = require("node:test");

const launcherSourcePath = path.resolve(
  __dirname,
  "..",
  "..",
  "..",
  "codex-cli",
  "bin",
  "codex.js",
);

function launcherTargetTriple(platform = process.platform, arch = process.arch) {
  if (platform === "linux" && arch === "x64") return "x86_64-unknown-linux-musl";
  if (platform === "linux" && arch === "arm64") return "aarch64-unknown-linux-musl";
  if (platform === "darwin" && arch === "x64") return "x86_64-apple-darwin";
  if (platform === "darwin" && arch === "arm64") return "aarch64-apple-darwin";
  return null;
}

function stageFakeLauncher(t, script) {
  const triple = launcherTargetTriple();
  if (!triple || process.platform === "win32") {
    t.skip("POSIX launcher signal semantics are only exercised on unix");
    return null;
  }
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "codex-cli-launcher-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const binDir = path.join(root, "bin");
  fs.mkdirSync(binDir, { recursive: true });
  fs.copyFileSync(launcherSourcePath, path.join(binDir, "codex.js"));
  const binaryDir = path.join(root, "vendor", triple, "codex");
  fs.mkdirSync(binaryDir, { recursive: true });
  const binaryPath = path.join(binaryDir, "codex");
  fs.writeFileSync(binaryPath, `#!/bin/sh\n${script}\n`, { mode: 0o755 });
  return { root, launcher: path.join(binDir, "codex.js") };
}

test("codex launcher mirrors a child killed by a signal with exit code 128+n", (t) => {
  const staged = stageFakeLauncher(t, 'kill -TERM "$$"');
  if (!staged) return;
  const result = spawnSync(process.execPath, [staged.launcher], {
    encoding: "utf8",
    timeout: 15000,
  });
  assert.equal(result.signal, null);
  assert.equal(result.status, 143, result.stderr);
});

test("codex launcher forwards SIGTERM to the child and exits with 143", async (t) => {
  const staged = stageFakeLauncher(
    t,
    `trap 'exit 143' TERM\nwhile true; do sleep 0.2; done`,
  );
  if (!staged) return;
  const { spawn } = require("node:child_process");
  const child = spawn(process.execPath, [staged.launcher], {
    stdio: ["ignore", "pipe", "pipe"],
  });
  const exitResult = new Promise((resolve) => {
    child.on("exit", (code, signal) => resolve({ code, signal }));
  });
  t.after(() => {
    try {
      child.kill("SIGKILL");
    } catch {}
  });
  await new Promise((resolve) => setTimeout(resolve, 400));
  child.kill("SIGTERM");
  const result = await exitResult;
  assert.equal(result.signal, null);
  assert.equal(result.code, 143);
});

test("codex launcher preserves an ordinary child exit code", (t) => {
  const staged = stageFakeLauncher(t, "exit 7");
  if (!staged) return;
  const result = spawnSync(process.execPath, [staged.launcher], {
    encoding: "utf8",
    timeout: 15000,
  });
  assert.equal(result.status, 7, result.stderr);
});
