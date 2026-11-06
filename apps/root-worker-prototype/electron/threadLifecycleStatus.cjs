function normalizeThreadLifecycleStatus(status) {
  if (status && typeof status === "object" && typeof status.type === "string") {
    if (status.type === "idle") {
      if (status.reason === "waitChild") {
        return { type: "waiting", reason: "child" };
      }
      if (status.reason === "waitCommand") {
        return { type: "waiting", reason: "command" };
      }
      if (status.reason === "waitEventSubscription") {
        return { type: "waiting", reason: "eventSubscription" };
      }
      return { type: "final", result: { type: "completed" } };
    }
    if (status.type === "complete") {
      return { type: "final", result: { type: "completed" } };
    }
    if (status.type === "systemError") {
      return { type: "systemError", message: status.message ?? null };
    }
    if (status.type === "active") {
      return {
        type: "active",
        activeFlags: Array.isArray(status.activeFlags)
          ? status.activeFlags.filter((flag) => typeof flag === "string")
          : [],
      };
    }
    if (status.type === "waiting") {
      return {
        type: "waiting",
        reason: typeof status.reason === "string" ? status.reason : "unknown",
      };
    }
    if (status.type === "final") {
      const result =
        status.result && typeof status.result === "object"
          ? normalizeThreadLifecycleFinalStatus(status.result)
          : { type: "completed" };
      return { type: "final", result };
    }
    if (status.type === "initializing") {
      return { type: "initializing" };
    }
    if (status.type === "notLoaded") {
      return { type: "final", result: { type: "completed" } };
    }
    return { type: "final", result: { type: "completed" } };
  }

  if (typeof status === "string") {
    if (status === "idle" || status === "complete") {
      return { type: "final", result: { type: "completed" } };
    }
    if (status === "active") {
      return { type: "active", activeFlags: [] };
    }
    if (status === "systemError") {
      return { type: "systemError", message: null };
    }
    if (status === "initializing") {
      return { type: "initializing" };
    }
    if (status === "notLoaded") {
      return { type: "final", result: { type: "completed" } };
    }
    return { type: "final", result: { type: "completed" } };
  }

  return { type: "final", result: { type: "completed" } };
}

function normalizeThreadLifecycleFinalStatus(result) {
  if (result.type === "completed") {
    return {
      type: "completed",
      ...(typeof result.lastAgentMessage === "string"
        ? { lastAgentMessage: result.lastAgentMessage }
        : {}),
    };
  }
  if (result.type === "errored") {
    return {
      type: "errored",
      ...(typeof result.message === "string" ? { message: result.message } : {}),
    };
  }
  if (result.type === "runtimeRestartInterrupted") {
    return { type: "runtimeRestartInterrupted" };
  }
  if (result.type === "interrupted" || result.type === "shutdown") {
    return { type: result.type };
  }
  return { type: "completed" };
}

function isDoneThreadLifecycleStatus(status) {
  if (status?.type === "notLoaded") {
    return true;
  }
  if (status?.type === "waiting") {
    return !["child", "command", "eventSubscription"].includes(status.reason);
  }
  if (status?.type === "final") {
    return status.result?.type !== "errored";
  }
  if (
    status?.type === "initializing" ||
    status?.type === "active" ||
    status?.type === "systemError"
  ) {
    return false;
  }
  return true;
}

module.exports = {
  isDoneThreadLifecycleStatus,
  normalizeThreadLifecycleStatus,
};
