#!/usr/bin/env node

import { spawn, spawnSync } from "node:child_process";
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

export function launchComputerUseHelper({
  platform = process.platform,
  spawnImpl = spawn,
  spawnSyncImpl = spawnSync,
} = {}) {
  if (platform !== "darwin") {
    const error = new Error("Computer Use helper is available only on macOS");
    error.code = "computer-use-platform-unsupported";
    throw error;
  }
  buildComputerUseHelper({ platform, spawnSyncImpl, quiet: true });
  return spawnImpl(helperExecutablePath, ["mcp-server"], {
    stdio: "inherit",
  });
}

export async function mirrorChildLifecycle(child) {
  const signalHandlers = new Map();
  for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) {
    const handler = () => child.kill(signal);
    signalHandlers.set(signal, handler);
    process.on(signal, handler);
  }
  const removeSignalHandlers = () => {
    for (const [signal, handler] of signalHandlers) {
      process.off(signal, handler);
    }
  };

  let code;
  let signal;
  try {
    [code, signal] = await new Promise((resolve, reject) => {
      child.once("error", reject);
      child.once("exit", (exitCode, exitSignal) =>
        resolve([exitCode, exitSignal]),
      );
    });
  } finally {
    removeSignalHandlers();
  }
  if (signal) {
    process.kill(process.pid, signal);
    return;
  }
  process.exitCode = code ?? 1;
}

async function main() {
  const mode = process.argv[2];
  if (mode === "build") {
    const result = buildComputerUseHelper();
    if (result.status === "skipped") {
      process.stdout.write(
        `Computer Use helper build skipped: ${result.reason}\n`,
      );
    }
    return;
  }
  if (mode !== "run") {
    throw new Error("Usage: computer-use-helper.mjs <build|run>");
  }
  const child = launchComputerUseHelper();
  await mirrorChildLifecycle(child);
}

if (process.argv[1] && path.resolve(process.argv[1]) === scriptPath) {
  main().catch((error) => {
    process.stderr.write(`${error?.code ?? "computer-use-launch-failed"}: ${error.message}\n`);
    process.exitCode =
      error?.code === "computer-use-platform-unsupported" ? 78 : 1;
  });
}
