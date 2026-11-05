"use strict";

const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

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
    selectCandidate: ({ activationId, reason, target }) => {
      const response = invokeLauncherRequest(
        launcherPath,
        stateRoot,
        "select-candidate",
        {
          schemaVersion: 1,
          activationId: requiredString(activationId),
          target: requireTarget(target),
          reason: normalizeString(reason) ?? "",
        },
        invocationOptions,
      );
      return normalizeSelectionResult(response, activationId);
    },
    status: () =>
      normalizeStatusResult(
        invokeLauncher(launcherPath, ["--state-root", stateRoot, "status"], {
          ...invocationOptions,
        }),
      ),
    activeSourceGeneration: () =>
      canonicalActiveSourceGeneration(
        normalizeStatusResult(
          invokeLauncher(launcherPath, ["--state-root", stateRoot, "status"], {
            ...invocationOptions,
          }),
        ),
        process.pid,
      ),
  };
}

function canonicalActiveSourceGeneration(status, expectedPid) {
  const selectedReleaseId = normalizeString(
    status?.control?.selected?.capsule?.releaseId,
  );
  const directChild = status?.control?.directChild;
  const directChildReleaseId = normalizeString(directChild?.releaseId);
  if (
    !selectedReleaseId ||
    !directChildReleaseId ||
    selectedReleaseId !== directChildReleaseId
  ) {
    throw new Error(
      "Runtime launcher status does not identify the selected active payload generation",
    );
  }
  if (
    !Number.isSafeInteger(directChild?.pid) ||
    directChild.pid <= 0 ||
    !Number.isSafeInteger(expectedPid) ||
    expectedPid <= 0 ||
    directChild.pid !== expectedPid ||
    !Number.isSafeInteger(directChild?.startIdentity) ||
    directChild.startIdentity <= 0
  ) {
    throw new Error(
      "Runtime launcher active payload generation does not match this Host process identity",
    );
  }
  return JSON.stringify({
    releaseId: directChildReleaseId,
    pid: directChild.pid,
    startIdentity: directChild.startIdentity,
  });
}

function normalizeSelectionResult(response, activationId) {
  const result = response?.result ?? response;
  if (!result || typeof result !== "object") {
    throw new Error("Runtime launcher selection did not return a typed result");
  }
  if (result.activationId !== requiredString(activationId)) {
    throw new Error("Runtime launcher selection result does not match the request");
  }
  if (!normalizeString(result.releaseId) || !result.control || typeof result.control !== "object") {
    throw new Error("Runtime launcher selection result is incomplete");
  }
  return result;
}

function normalizeStatusResult(response) {
  const result = response?.result ?? response;
  if (!result?.control || typeof result.control !== "object") {
    throw new Error("Runtime launcher status did not return typed control state");
  }
  return result;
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

function invokeLauncherRequest(
  launcherPath,
  stateRoot,
  command,
  request,
  options = {},
) {
  assertLauncherAvailable(launcherPath);
  const temporaryRoot = (options.mkdtempSync ?? fs.mkdtempSync)(
    path.join(os.tmpdir(), "runtime-capsule-launch-request-"),
  );
  const requestPath = path.join(temporaryRoot, "request.json");
  try {
    (options.writeFileSync ?? fs.writeFileSync)(
      requestPath,
      `${JSON.stringify(request, null, 2)}\n`,
      { encoding: "utf8", mode: 0o600 },
    );
    return invokeLauncher(
      launcherPath,
      ["--state-root", stateRoot, command, "--request", requestPath],
      options,
    );
  } finally {
    (options.rmSync ?? fs.rmSync)(temporaryRoot, {
      force: true,
      recursive: true,
    });
  }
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

function requireTarget(value) {
  if (
    !value ||
    typeof value !== "object" ||
    !normalizeString(value.os) ||
    !normalizeString(value.arch)
  ) {
    throw new Error("Runtime Capsule target must include os and arch");
  }
  return { os: value.os.trim(), arch: value.arch.trim() };
}

function requiredString(value) {
  if (typeof value !== "string" || !value.trim()) {
    throw new Error("Runtime launcher argument must be a non-empty string");
  }
  return value;
}

function normalizeString(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

module.exports = {
  RUNTIME_LAUNCHER_MAX_BUFFER_BYTES,
  canonicalActiveSourceGeneration,
  createRuntimeLauncher,
  invokeLauncher,
  normalizeSelectionResult,
  normalizeStatusResult,
  resolveRuntimeLauncherPath,
  resolveRuntimeLauncherStateRoot,
};
