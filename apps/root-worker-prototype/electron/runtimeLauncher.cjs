"use strict";

const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const { nullableTrimmed: normalizeString } = require("./textNormalize.cjs");

const RUNTIME_LAUNCHER_MAX_BUFFER_BYTES = 64 * 1024 * 1024;

function createRuntimeLauncher({
  env = process.env,
  spawnSync: spawn = spawnSync,
} = {}) {
  const launcherPath = resolveRuntimeLauncherPath({ env });
  const stateRoot = resolveRuntimeLauncherStateRoot(env);
  const invocationOptions = { env, spawnSync: spawn };
  return {
    supported: Boolean(launcherPath),
    launcherPath,
    stateRoot,
    status: () =>
      normalizeStatusResult(
        invokeLauncher(launcherPath, ["--state-root", stateRoot, "status"], {
          ...invocationOptions,
        }),
      ),
    selectCandidate: (requestPath) =>
      normalizeSelectCandidateResult(
        invokeLauncher(
          launcherPath,
          [
            "--state-root",
            stateRoot,
            "select-candidate",
            "--request",
            requireRequestPath(requestPath),
          ],
          { ...invocationOptions },
        ),
      ),
  };
}

function normalizeStatusResult(response) {
  const result = response?.result ?? response;
  if (!result?.control || typeof result.control !== "object") {
    throw new Error("Runtime launcher status did not return typed control state");
  }
  return result;
}

function normalizeSelectCandidateResult(response) {
  const result = response?.result ?? response;
  if (
    !result ||
    typeof result !== "object" ||
    typeof result.activationId !== "string" ||
    result.activationId.trim().length === 0 ||
    typeof result.releaseId !== "string" ||
    result.releaseId.trim().length === 0 ||
    !result.control ||
    typeof result.control !== "object"
  ) {
    throw new Error(
      "Runtime launcher select-candidate did not return a typed selection result",
    );
  }
  return result;
}

function requireRequestPath(requestPath) {
  const normalized = normalizeString(requestPath);
  if (!normalized) {
    throw new Error("Runtime launcher select-candidate requires a request path");
  }
  return normalized;
}

function resolveRuntimeLauncherPath({
  env = process.env,
} = {}) {
  if (normalizeString(env.RUNTIME_CAPSULE_LAUNCHER_PATH)) {
    return path.resolve(env.RUNTIME_CAPSULE_LAUNCHER_PATH);
  }
  if (normalizeString(env.MORPHEUS_LAUNCHER_PATH)) {
    return path.resolve(env.MORPHEUS_LAUNCHER_PATH);
  }
  return null;
}

function resolveRuntimeLauncherStateRoot(env = process.env) {
  const configured =
    normalizeString(env.RUNTIME_CAPSULE_LAUNCHER_HOME) ??
    normalizeString(env.MORPHEUS_RUNTIME_LAUNCHER_HOME);
  if (configured) {
    return path.resolve(configured);
  }
  const morpheusHome =
    normalizeString(env.MORPHEUS_HOME) ??
    (normalizeString(env.HOME)
      ? path.join(path.resolve(env.HOME), ".morpheus")
      : null);
  return morpheusHome
    ? path.join(morpheusHome, "runtime-launcher")
    : path.join(os.tmpdir(), "morpheus-runtime-launcher");
}

function invokeLauncher(launcherPath, args, options = {}) {
  assertLauncherAvailable(launcherPath);
  const result = (options.spawnSync ?? spawnSync)(launcherPath, args, {
    encoding: "utf8",
    env: options.env ?? process.env,
    maxBuffer: RUNTIME_LAUNCHER_MAX_BUFFER_BYTES,
    stdio: "pipe",
  });
  if (result?.error) {
    throw result.error;
  }
  const stdout = String(result?.stdout ?? "").trim();
  let parsed = null;
  try {
    parsed = stdout ? JSON.parse(stdout) : null;
  } catch (error) {
    throw new Error(`Runtime launcher returned invalid JSON: ${error.message}`);
  }
  if (result?.status !== 0 || parsed?.ok !== true) {
    const message =
      normalizeString(parsed?.error?.message) ??
      normalizeString(parsed?.error) ??
      normalizeString(parsed?.reason) ??
      normalizeString(result?.stderr) ??
      `exit status ${String(result?.status)}`;
    const error = new Error(message);
    error.name = "RuntimeLauncherError";
    error.launcherResult = parsed;
    throw error;
  }
  return parsed;
}

function assertLauncherAvailable(launcherPath) {
  if (!launcherPath) {
    throw new Error("Runtime Capsule launcher is unavailable");
  }
}

module.exports = {
  RUNTIME_LAUNCHER_MAX_BUFFER_BYTES,
  createRuntimeLauncher,
  invokeLauncher,
  resolveRuntimeLauncherPath,
  resolveRuntimeLauncherStateRoot,
};
