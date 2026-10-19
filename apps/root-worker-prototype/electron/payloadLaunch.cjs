"use strict";

const GENERATION_ENVIRONMENT_KEYS = Object.freeze({
  releaseId: "RUNTIME_CAPSULE_RELEASE_ID",
  launchInstanceId: "RUNTIME_CAPSULE_LAUNCH_INSTANCE_ID",
  spawnAttemptId: "RUNTIME_CAPSULE_SPAWN_ATTEMPT_ID",
});

function createPayloadLaunchGuard({
  app,
  env = process.env,
  onActivate,
  logger = console,
} = {}) {
  function claimLaunch() {
    const generation = readLaunchGeneration(env);
    if (app?.isPackaged && !generation) {
      return {
        ok: false,
        enabled: true,
        exitCode: 1,
        reason: "missing trusted Runtime Launcher generation environment",
      };
    }

    const lockData = generation ?? { development: true };
    const hasLock = app?.requestSingleInstanceLock?.(lockData);
    if (hasLock !== true) {
      return {
        ok: false,
        enabled: true,
        exitCode: 0,
        reason: "another payload instance owns the Electron single-instance lock",
      };
    }

    app.on?.("second-instance", (_event, _argv, _cwd, data) => {
      if (generation && !sameGeneration(data, generation)) {
        logger.warn?.(
          "[prototype] ignored secondary payload from a different Launcher generation",
        );
        return;
      }
      Promise.resolve(app.whenReady?.())
        .then(() => onActivate?.())
        .catch((error) => {
          logger.error?.(
            "[prototype] failed to activate the primary payload window",
            error instanceof Error ? error.message : String(error),
          );
        });
    });
    return {
      ok: true,
      enabled: true,
      generation,
    };
  }

  return { claimLaunch };
}

function readLaunchGeneration(env) {
  const generation = Object.fromEntries(
    Object.entries(GENERATION_ENVIRONMENT_KEYS).map(([field, key]) => [
      field,
      typeof env?.[key] === "string" ? env[key].trim() : "",
    ]),
  );
  return Object.values(generation).every(Boolean) ? generation : null;
}

function sameGeneration(candidate, expected) {
  return (
    candidate?.releaseId === expected.releaseId &&
    candidate?.launchInstanceId === expected.launchInstanceId &&
    candidate?.spawnAttemptId === expected.spawnAttemptId
  );
}

module.exports = {
  GENERATION_ENVIRONMENT_KEYS,
  createPayloadLaunchGuard,
  readLaunchGeneration,
  sameGeneration,
};
