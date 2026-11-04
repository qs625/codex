#!/usr/bin/env node

import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptPath = fileURLToPath(import.meta.url);
const repoRoot = path.resolve(path.dirname(scriptPath), "..");
const buildScriptPath = path.join(
  repoRoot,
  "scripts",
  "build-computer-use-helper.sh",
);
const helperExecutablePath = path.join(
  repoRoot,
  ".morpheus",
  "bin",
  "root-worker-computer-use",
);

export function buildComputerUseHelper({
  platform = process.platform,
  spawnSyncImpl = spawnSync,
  quiet = false,
} = {}) {
  if (platform !== "darwin") {
    return { status: "skipped", reason: "macOS-only" };
  }
  const result = spawnSyncImpl(buildScriptPath, [], {
    stdio: quiet ? ["ignore", "ignore", "inherit"] : "inherit",
  });
  if (result.error) {
    throw result.error;
  }
  if (result.status !== 0) {
    throw new Error(`Computer Use helper build exited with ${result.status}`);
  }
  return { status: "built", executablePath: helperExecutablePath };
}

function main() {
  const mode = process.argv[2];
  if (mode !== "build") {
    throw new Error("Usage: computer-use-helper.mjs build");
  }
  const result = buildComputerUseHelper();
  if (result.status === "skipped") {
    process.stdout.write(
      `Computer Use helper build skipped: ${result.reason}\n`,
    );
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === scriptPath) {
  try {
    main();
  } catch (error) {
    process.stderr.write(`${error?.code ?? "computer-use-launch-failed"}: ${error.message}\n`);
    process.exitCode = 1;
  }
}
