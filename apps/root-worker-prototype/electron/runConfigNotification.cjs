// Normalization helpers for the `thread/runConfig/updated` notification.
//
// The renderer and the Electron main-process runtime cache both key off the
// same four run-config fields, so keep the shape canonical in one place.

function normalizeRunConfig(runConfig) {
  if (!runConfig || typeof runConfig !== "object") {
    return null;
  }
  return {
    model: typeof runConfig.model === "string" ? runConfig.model : "",
    modelProvider:
      typeof runConfig.modelProvider === "string"
        ? runConfig.modelProvider
        : "",
    reasoningEffort:
      typeof runConfig.reasoningEffort === "string"
        ? runConfig.reasoningEffort
        : null,
    serviceTier:
      typeof runConfig.serviceTier === "string" ? runConfig.serviceTier : null,
  };
}

function threadRunConfigFromNotification(notification) {
  if (notification?.method !== "thread/runConfig/updated") {
    return null;
  }
  const threadId = notification.params?.threadId;
  const runConfig = normalizeRunConfig(notification.params?.runConfig);
  if (typeof threadId !== "string" || !threadId || !runConfig) {
    return null;
  }
  return { threadId, runConfig };
}

function buildThreadRunConfigUpdatedNotification(threadId, runConfig) {
  const normalizedRunConfig = normalizeRunConfig(runConfig);
  if (typeof threadId !== "string" || !threadId || !normalizedRunConfig) {
    return null;
  }
  return {
    method: "thread/runConfig/updated",
    params: { threadId, runConfig: normalizedRunConfig },
  };
}

module.exports = {
  normalizeRunConfig,
  threadRunConfigFromNotification,
  buildThreadRunConfigUpdatedNotification,
};
