"use strict";

const { errorMessage } = require("./errorMessage.cjs");

const CAPSULE_ENVIRONMENT_KEYS = Object.freeze({
  releaseId: "RUNTIME_CAPSULE_RELEASE_ID",
});

function createPayloadLaunchGuard({
  app,
  env = process.env,
  onActivate,
  logger = console,
} = {}) {
  function claimLaunch() {
    const capsule = readLaunchCapsule(env);
    if (app?.isPackaged && !capsule) {
      return {
        ok: false,
        enabled: true,
        exitCode: 1,
        reason: "missing trusted Runtime Capsule environment",
      };
    }

    const lockData = capsule ?? { development: true };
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
      if (capsule && !sameCapsule(data, capsule)) {
        logger.warn?.(
          "[prototype] ignored secondary payload from a different Runtime Capsule",
        );
        return;
      }
      Promise.resolve(app.whenReady?.())
        .then(() => onActivate?.())
        .catch((error) => {
          logger.error?.(
            "[prototype] failed to activate the primary payload window",
            errorMessage(error),
          );
        });
    });
    return {
      ok: true,
      enabled: true,
      capsule,
    };
  }

  return { claimLaunch };
}

function readLaunchCapsule(env) {
  const capsule = Object.fromEntries(
    Object.entries(CAPSULE_ENVIRONMENT_KEYS).map(([field, key]) => [
      field,
      typeof env?.[key] === "string" ? env[key].trim() : "",
    ]),
  );
  return Object.values(capsule).every(Boolean) ? capsule : null;
}

function sameCapsule(candidate, expected) {
  return candidate?.releaseId === expected.releaseId;
}

module.exports = {
  createPayloadLaunchGuard,
  readLaunchCapsule,
  sameCapsule,
};
