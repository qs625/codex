"use strict";

const { spawnSync } = require("node:child_process");
const path = require("node:path");
const {
  APP_NAME,
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  COMPUTER_USE_STABLE_HELPER_APP_PATH,
  PAYLOAD_RELATIVE_PATH,
  materializeStableComputerUseHelperApp,
} = require("./installedArtifactUpdate.cjs");

// Zero stops the Launcher. Explicit handoff/relaunch uses a nonzero status so
// supervision resumes whichever Runtime Capsule is currently selected.
const CAPSULE_SWITCH_EXIT_CODE = 1;

function createAppRelaunchAdapter({
  app,
  beforeExit,
  onFailure,
  setTimeout: scheduleExit = setTimeout,
  exitDelayMs = 50,
  logger = console,
} = {}) {
  let requested = false;
  let inFlight = null;
  return {
    async requestRelaunch(reason = null) {
      if (requested) {
        return { ok: true, relaunching: true, alreadyRequested: true };
      }
      if (inFlight) {
        return inFlight.then((result) => ({
          ...result,
          alreadyRequested: true,
        }));
      }
      if (
        !app ||
        typeof app.relaunch !== "function" ||
        typeof app.exit !== "function"
      ) {
        return {
          ok: false,
          relaunching: false,
          reason: "Application relaunch is unavailable in this environment",
        };
      }
      inFlight = (async () => {
        try {
          await beforeExit?.(reason);
        } catch (error) {
          try { onFailure?.(); } catch {}
          const message = error instanceof Error ? error.message : String(error);
          logger?.error?.(
            "[prototype] app relaunch cleanup failed",
            JSON.stringify({ reason: message }),
          );
          return {
            ok: false,
            relaunching: false,
            blocked: true,
            code: error?.code ?? "relaunch-cleanup-failed",
            alreadyRequested: false,
            reason: message,
          };
        }
        try {
          app.relaunch();
        } catch (error) {
          try { onFailure?.(); } catch {}
          return {
            ok: false,
            relaunching: false,
            alreadyRequested: false,
            reason: error instanceof Error ? error.message : String(error),
          };
        }
        requested = true;
        scheduleExit(() => app.exit(CAPSULE_SWITCH_EXIT_CODE), exitDelayMs);
        return {
          ok: true,
          relaunching: true,
          alreadyRequested: false,
          reason,
        };
      })().finally(() => {
        inFlight = null;
      });
      return inFlight;
    },
  };
}

function isClientRelaunchNotification(notification) {
  if (!notification || typeof notification !== "object") {
    return false;
  }
  if (notification.method === "client/relaunch/requested") {
    return true;
  }
  if (notification.method !== "client/lifecycle/actionRequested") {
    return false;
  }
  const action = notification.params?.action ?? notification.params?.kind;
  return action === "relaunch" || action === "restart";
}

function createClientRelaunchRequestHandler({
  getController,
  respond,
  reject,
  logger = console,
} = {}) {
  async function reportDeliveryFailure(details) {
    try {
      await logger.error("Runtime restart reply delivery failed.", details);
    } catch (diagnosticError) {
      // Own asynchronous loggers too; retain the original failures on fallback.
      try {
        await console.error("Runtime restart reply diagnostic failed.", {
          ...details,
          diagnosticError,
        });
      } catch {
        // No remaining diagnostic sink; never create another detached rejection.
      }
    }
  }
  return async function handleClientRelaunchRequest(request) {
    let handoff;
    try {
      const admission = await getController().handle(request);
      handoff = await (admission.handoff ?? admission);
    } catch (primaryError) {
      try {
        await reject(
          request.id,
          primaryError instanceof Error ? primaryError.message : String(primaryError),
          -32603,
        );
      } catch (deliveryError) {
        await reportDeliveryFailure({
          requestId: request.id,
          phase: "reject",
          primaryError,
          deliveryError,
        });
      }
      return;
    }
    try {
      await respond(request.id, {
        accepted: handoff?.ok === true,
        restarting: handoff?.ok === true && handoff?.restarting === true,
        unsupported: handoff?.unsupported === true,
        message:
          handoff?.ok === true
            ? "Runtime Capsule restart handoff is accepted by the Host executor."
            : (handoff?.reason ?? "Runtime Capsule restart handoff failed."),
      });
    } catch (deliveryError) {
      await reportDeliveryFailure({
        requestId: request.id,
        phase: "respond",
        handoff,
        deliveryError,
      });
    }
  };
}

function createRuntimeRestartRequestController({
  execute,
} = {}) {
  // Lets Host supervision tell a controlled restart (whose app-server exit is
  // expected) apart from an unexpected crash.
  let inFlightCount = 0;
  return {
    isInFlight() {
      return inFlightCount > 0;
    },
    async handle(request) {
      inFlightCount += 1;
      let settleHandoff;
      let settled = false;
      const handoff = new Promise((resolve) => {
        settleHandoff = resolve;
      });
      const settle = (result) => {
        if (!settled) {
          settled = true;
          settleHandoff(result);
        }
      };
      const execution = Promise.resolve().then(() =>
        execute(request, {
          async markExpectedRestartHandoffReady() {
            settle({ ok: true, restarting: true });
          },
        }),
      );
      void execution.then(
        (result) =>
          settle({
            ok: result?.ok === true,
            restarting:
              result?.ok === true && result?.relaunching === true,
            unsupported: result?.unsupported === true,
            reason: result?.reason,
          }),
        (error) =>
          settle({
            ok: false,
            restarting: false,
            reason: error instanceof Error ? error.message : String(error),
          }),
      ).finally(() => {
        inFlightCount = Math.max(0, inFlightCount - 1);
      });
      return { ok: true, handoff };
    },
  };
}

function createClientRelaunchNotificationHandler({
  installedArtifactUpdate,
} = {}) {
  let inFlight = null;
  return function handleClientRelaunchNotification(notification) {
    const reason = notification?.params?.reason ?? notification?.method ?? null;
    const handoff =
      notification?.params?.runtimeRestartHandoff &&
      typeof notification.params.runtimeRestartHandoff === "object"
        ? notification.params.runtimeRestartHandoff
        : {};
    const requestId = normalizeClientRelaunchRequestId(
      notification?.params?.requestId,
    );
    const hasLegacyMode = Object.hasOwn(notification?.params ?? {}, "mode");
    const legacyMode = hasLegacyMode
      ? normalizeString(notification?.params?.mode)
      : null;
    if (hasLegacyMode && legacyMode !== "full") {
      return Promise.resolve({
        ok: false,
        unsupported: true,
        inPlace: false,
        relaunching: false,
        reloaded: false,
        updated: false,
        ...requestIdFields(requestId),
        reason:
          legacyMode === "hot"
            ? "Hot Runtime restart is unsupported; use the complete Runtime Capsule restart."
            : "Unsupported Runtime restart mode.",
      });
    }
    if (inFlight) {
      return inFlight.then((result) => ({
        ...result,
        alreadyRequested: true,
        ...requestIdFields(requestId ?? result?.requestId),
      }));
    }
    inFlight = runClientRelaunchNotification({
      installedArtifactUpdate,
      reason,
      requestId,
      markExpectedRestartHandoffReady:
        typeof handoff.markExpectedRestartHandoffReady === "function"
          ? handoff.markExpectedRestartHandoffReady
          : null,
    }).finally(() => {
      inFlight = null;
    });
    return inFlight;
  };
}

async function runClientRelaunchNotification({
  installedArtifactUpdate,
  markExpectedRestartHandoffReady,
  reason,
  requestId,
}) {
  if (
    installedArtifactUpdate &&
    typeof installedArtifactUpdate.requestUpdateAndRelaunch === "function"
  ) {
    const result = await installedArtifactUpdate.requestUpdateAndRelaunch(
      reason,
      requestId,
      { markExpectedRestartHandoffReady },
    );
    return result;
  }
  return {
    ok: false,
    unsupported: true,
    inPlace: false,
    relaunching: false,
    reloaded: false,
    updated: false,
    ...requestIdFields(requestId),
    reason:
      "Runtime Capsule candidate production is unavailable in this environment",
  };
}

async function observeClientRelaunchResult(
  resultPromise,
  { broadcastStatus, logger = console, reason = null, requestId = null } = {},
) {
  try {
    const result = await resultPromise;
    const lifecyclePhase = result?.ok
      ? result?.relaunching
        ? "exiting"
        : "completed"
      : "failed";
    broadcastStatus?.({
      lifecycle: {
        type: "clientRelaunch",
        phase: lifecyclePhase,
        ...requestIdFields(result?.requestId ?? requestId),
        reason: result?.reason ?? reason,
      },
      relaunch:
        result && typeof result === "object"
          ? (result.relaunch ?? result)
          : (result ?? null),
    });
    return result;
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    logger?.error?.(
      "[prototype] client relaunch notification failed",
      JSON.stringify({ reason: message }),
    );
    broadcastStatus?.({
      lifecycle: {
        type: "clientRelaunch",
        phase: "failed",
        ...requestIdFields(requestId),
        reason: message,
      },
    });
    return {
      ok: false,
      inPlace: false,
      relaunching: false,
      reloaded: false,
      updated: false,
      ...requestIdFields(requestId),
      reason: message,
    };
  }
}

function createInstalledArtifactUpdateLifecycleAdapter({
  appExit,
  cleanupPreparedArtifact,
  resolvePlan,
  runtimeLauncher,
  updateArtifacts,
  materializeComputerUseHelper = materializeSelectedComputerUseHelperApp,
  runCommand = runLifecycleCommand,
  broadcastStatus,
  gracefulShutdownAppServer,
  logger = console,
} = {}) {
  let inFlight = null;
  return {
    requestUpdateAndRelaunch(reason = null, requestId = null, options = {}) {
      if (inFlight) {
        return inFlight.then((result) => ({
          ...result,
          alreadyRequested: true,
          ...requestIdFields(requestId ?? result?.requestId),
        }));
      }
      if (typeof resolvePlan !== "function") {
        return Promise.resolve({ ok: false, unsupported: true });
      }
      inFlight = resolveAndRunInstalledArtifactUpdate({
        appExit,
        cleanupPreparedArtifact,
        gracefulShutdownAppServer,
        resolvePlan,
        runtimeLauncher,
        updateArtifacts,
        materializeComputerUseHelper,
        runCommand,
        broadcastStatus,
        logger,
        reason,
        requestId,
        markExpectedRestartHandoffReady:
          typeof options?.markExpectedRestartHandoffReady === "function"
            ? options.markExpectedRestartHandoffReady
            : null,
      }).finally(() => {
        inFlight = null;
      });
      return inFlight;
    },
  };
}

async function resolveAndRunInstalledArtifactUpdate({
  appExit,
  cleanupPreparedArtifact,
  resolvePlan,
  runtimeLauncher,
  updateArtifacts,
  materializeComputerUseHelper,
  runCommand,
  broadcastStatus,
  gracefulShutdownAppServer,
  logger,
  reason,
  requestId,
  markExpectedRestartHandoffReady,
}) {
  let plan;
  try {
    plan = await resolvePlan();
  } catch (error) {
    return installedUpdateFailure(error, {
      broadcastStatus,
      logger,
      phase: "planning",
      reason,
      requestId,
    });
  }
  if (!plan) {
    return { ok: false, unsupported: true };
  }
  if (plan.disabled) {
    return {
      ok: false,
      unsupported: true,
      disabled: true,
      inPlace: false,
      relaunching: false,
      reloaded: false,
      updated: false,
      ...requestIdFields(requestId),
      reason:
        plan.reason ?? "Runtime Capsule candidate production is unavailable",
    };
  }
  return runInstalledArtifactUpdate({
    appExit,
    cleanupPreparedArtifact,
    plan,
    runtimeLauncher,
    updateArtifacts,
    materializeComputerUseHelper,
    runCommand,
    broadcastStatus,
    logger,
    reason,
    requestId,
    markExpectedRestartHandoffReady,
    gracefulShutdownAppServer,
  });
}

async function runInstalledArtifactUpdate({
  appExit,
  cleanupPreparedArtifact,
  plan,
  runtimeLauncher,
  updateArtifacts,
  materializeComputerUseHelper,
  runCommand,
  broadcastStatus,
  gracefulShutdownAppServer,
  logger,
  reason,
  requestId,
  markExpectedRestartHandoffReady,
}) {
  if (typeof updateArtifacts !== "function") {
    return {
      ok: false,
      unsupported: false,
      relaunching: false,
      updated: false,
      ...requestIdFields(requestId),
      reason: "Runtime Capsule producer is unavailable",
    };
  }
  broadcastStatus?.({
    lifecycle: {
      type: "installedArtifactUpdate",
      phase: "preparing",
      ...requestIdFields(requestId),
      reason,
    },
  });
  let update = null;
  let selected = null;
  let candidateSelected = false;
  let computerUseHelper = null;
  let appServerStopped = false;
  let exitRequested = false;
  let exitHandoffError = null;
  try {
    update = await updateArtifacts(plan);
    if (!update?.ok || !update.activationId || !update.releaseId) {
      throw new Error(
        update?.reason ?? "Runtime Capsule production did not complete",
      );
    }
    if (!runtimeLauncher?.supported) {
      throw new Error("Runtime Capsule launcher is unavailable");
    }
    if (typeof appExit !== "function") {
      throw new Error(
        "Application exit is unavailable before Runtime Capsule selection",
      );
    }
    if (typeof gracefulShutdownAppServer !== "function") {
      throw new Error(
        "app-server graceful shutdown is unavailable before Runtime Capsule selection",
      );
    }
    broadcastStatus?.({
      lifecycle: {
        type: "installedArtifactUpdate",
        phase: "shuttingDownAppServer",
        activationId: update.activationId,
        releaseId: update.releaseId,
        ...requestIdFields(requestId),
        reason,
      },
    });
    const shutdown = await gracefulShutdownAppServer(
      reason ?? "Runtime Capsule switch",
      {
        occurrenceId: `runtime-restart:${requestId ?? update.activationId}`,
        activationId: update.activationId,
        releaseId: update.releaseId,
      },
    );
    if (shutdown && typeof shutdown === "object" && shutdown.ok === false) {
      throw new Error(
        shutdown.reason ?? "app-server graceful shutdown did not complete",
      );
    }
    appServerStopped = true;
    selected = await runtimeLauncher.selectCandidate({
      activationId: update.activationId,
      reason,
      target: update.manifest?.target,
    });
    if (
      selected?.activationId !== update.activationId ||
      selected?.releaseId !== update.releaseId
    ) {
      throw new Error(
        "Runtime Capsule selection result does not match the produced candidate",
      );
    }
    candidateSelected = true;
    try {
      computerUseHelper = await materializeComputerUseHelper?.({
        plan,
        runCommand,
        runtimeLauncher,
        selected,
        update,
      });
    } catch (error) {
      computerUseHelper = {
        status: "failed",
        reason: error instanceof Error ? error.message : String(error),
      };
      logger?.warn?.(
        "[prototype] stable Computer Use helper materialization failed",
        JSON.stringify({ reason: computerUseHelper.reason }),
      );
    }
    broadcastStatus?.({
      lifecycle: {
        type: "installedArtifactUpdate",
        phase: "candidateStaged",
        activationId: update.activationId,
        releaseId: update.releaseId,
        ...(computerUseHelper ? { computerUseHelper } : {}),
        ...requestIdFields(requestId),
        reason,
      },
    });
    if (typeof markExpectedRestartHandoffReady === "function") {
      await markExpectedRestartHandoffReady({
        activationId: update.activationId,
        releaseId: update.releaseId,
      });
    }
    await appExit(CAPSULE_SWITCH_EXIT_CODE);
    exitRequested = true;
    const relaunch = {
      ok: true,
      relaunching: true,
      supervised: true,
      exitCode: CAPSULE_SWITCH_EXIT_CODE,
    };
    broadcastStatus?.({
      lifecycle: {
        type: "installedArtifactUpdate",
        phase: "exiting",
        activationId: update.activationId,
        releaseId: update.releaseId,
        ...requestIdFields(requestId),
        reason,
      },
      relaunch,
    });
    return {
      ok: true,
      activationId: update.activationId,
      releaseId: update.releaseId,
      inPlace: false,
      relaunching: true,
      reloaded: false,
      updated: true,
      selected,
      ...(computerUseHelper ? { computerUseHelper } : {}),
      relaunch,
      ...requestIdFields(requestId),
      reason,
    };
  } catch (error) {
    if (
      (candidateSelected || appServerStopped) &&
      !exitRequested &&
      typeof appExit === "function"
    ) {
      try {
        await appExit(CAPSULE_SWITCH_EXIT_CODE);
        exitRequested = true;
      } catch (exitError) {
        exitHandoffError = exitError;
        logger?.error?.(
          "[prototype] failed to return stopped app-server ownership to the Runtime Capsule launcher",
          JSON.stringify({
            reason:
              exitError instanceof Error
                ? exitError.message
                : String(exitError),
          }),
        );
      }
    }
    if (candidateSelected && exitRequested) {
      const failureReason =
        error instanceof Error ? error.message : String(error);
      const relaunch = {
        ok: true,
        relaunching: true,
        supervised: true,
        exitCode: CAPSULE_SWITCH_EXIT_CODE,
        reason: failureReason,
      };
      broadcastStatus?.({
        lifecycle: {
          type: "installedArtifactUpdate",
          phase: "exiting",
          activationId: update?.activationId ?? null,
          releaseId: update?.releaseId ?? null,
          ...requestIdFields(requestId),
          reason: failureReason,
        },
        relaunch,
      });
      return {
        ok: true,
        activationId: update?.activationId ?? null,
        releaseId: update?.releaseId ?? null,
        inPlace: false,
        relaunching: true,
        reloaded: false,
        updated: true,
        selected,
        ...(computerUseHelper ? { computerUseHelper } : {}),
        relaunch,
        ...requestIdFields(requestId),
        reason: failureReason,
      };
    }
    if (update?.incomingRoot && !selected) {
      await cleanupUnselectedCandidate(
        cleanupPreparedArtifact,
        update.incomingRoot,
        logger,
      );
    }
    return installedUpdateFailure(exitHandoffError ?? error, {
      broadcastStatus,
      logger,
      phase: selected ? "candidateStaged" : "preparing",
      reason,
      requestId,
      update,
    });
  }
}

async function cleanupUnselectedCandidate(cleanup, incomingRoot, logger) {
  if (!incomingRoot || typeof cleanup !== "function") {
    return;
  }
  try {
    await cleanup(incomingRoot);
  } catch (error) {
    logger?.warn?.(
      "[prototype] Runtime Capsule cleanup failed",
      JSON.stringify({
        reason: error instanceof Error ? error.message : String(error),
      }),
    );
  }
}

async function materializeSelectedComputerUseHelperApp({
  runCommand,
  runtimeLauncher,
  selected,
  update,
} = {}) {
  if (update?.computerUseHelper?.status !== "pending-selection") {
    return update?.computerUseHelper ?? null;
  }
  const selectedRoot = selectedRuntimeCapsuleRoot(selected, runtimeLauncher);
  if (!selectedRoot) {
    return {
      status: "skipped",
      reason: "selected Runtime Capsule root is unavailable",
      targetAppPath:
        update.computerUseHelper.targetAppPath ??
        COMPUTER_USE_STABLE_HELPER_APP_PATH,
    };
  }
  return materializeStableComputerUseHelperApp({
    sourceAppPath: path.join(
      selectedRoot,
      ...PAYLOAD_RELATIVE_PATH.split(path.sep),
      "Contents",
      "Resources",
      ...COMPUTER_USE_HELPER_APP_RELATIVE_PATH.split(path.sep),
    ),
    runCommand,
    targetAppPath:
      update.computerUseHelper.targetAppPath ??
      COMPUTER_USE_STABLE_HELPER_APP_PATH,
  });
}

function selectedRuntimeCapsuleRoot(selected, runtimeLauncher) {
  const selectedCapsuleRoot = normalizeString(
    selected?.control?.selected?.capsule?.root,
  );
  if (
    selectedCapsuleRoot &&
    selected?.control?.selected?.capsule?.releaseId === selected?.releaseId
  ) {
    return selectedCapsuleRoot;
  }
  const digest = releaseDigest(selected?.releaseId);
  const stateRoot = normalizeString(runtimeLauncher?.stateRoot);
  return digest && stateRoot ? path.join(stateRoot, "artifacts", digest) : null;
}

function releaseDigest(releaseId) {
  const value = normalizeString(releaseId);
  const match = /^sha256:([0-9a-f]{64})$/.exec(value ?? "");
  return match?.[1] ?? null;
}

function runLifecycleCommand(command, args, options = {}) {
  const result = (options.spawnSync ?? spawnSync)(command, args, {
    cwd: options.cwd,
    encoding: "utf8",
    env: options.env,
    stdio: options.stdio ?? "pipe",
  });
  if (result?.error) {
    throw result.error;
  }
  if (result?.status !== 0) {
    const stderr = normalizeString(result?.stderr);
    throw new Error(
      `${command} ${args.join(" ")} exited with ${String(result?.status)}${stderr ? `: ${stderr}` : ""}`,
    );
  }
  return result.stdout ?? "";
}

function installedUpdateFailure(
  error,
  { broadcastStatus, logger, phase, reason, requestId, update } = {},
) {
  const message = error instanceof Error ? error.message : String(error);
  logger?.error?.(
    "[prototype] Runtime Capsule update failed",
    JSON.stringify({ phase, reason: message }),
  );
  broadcastStatus?.({
    lifecycle: {
      type: "installedArtifactUpdate",
      phase: "failed",
      activationId: update?.activationId ?? null,
      releaseId: update?.releaseId ?? null,
      ...requestIdFields(requestId),
      reason: message,
    },
  });
  return {
    ok: false,
    activationId: update?.activationId ?? null,
    releaseId: update?.releaseId ?? null,
    inPlace: false,
    partial: Boolean(error?.partial),
    blocked: Boolean(error?.blocked),
    ...(error?.code ? { code: error.code } : {}),
    ...(error?.recovery ? { recovery: error.recovery } : {}),
    relaunching: false,
    reloaded: false,
    updated: Boolean(error?.updated),
    ...requestIdFields(requestId),
    reason: message,
  };
}

function normalizeClientRelaunchRequestId(requestId) {
  return typeof requestId === "string" && requestId.trim()
    ? requestId.trim()
    : null;
}

function normalizeString(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function requestIdFields(requestId) {
  return requestId ? { requestId } : {};
}

function createRendererReloadLifecycleAdapter({
  fullRelaunch,
  reloadWindows,
  broadcastStatus,
  logger = console,
} = {}) {
  let inFlight = null;
  return {
    requestReload(reason = null) {
      if (inFlight) {
        return inFlight.then((result) => ({
          ...result,
          alreadyRequested: true,
        }));
      }
      inFlight = runRendererReload({
        fullRelaunch,
        reloadWindows,
        broadcastStatus,
        logger,
        reason,
      }).finally(() => {
        inFlight = null;
      });
      return inFlight;
    },
  };
}

async function runRendererReload({
  fullRelaunch,
  reloadWindows,
  broadcastStatus,
  logger,
  reason,
}) {
  if (typeof reloadWindows !== "function") {
    return requestFullRelaunchFallback(fullRelaunch, reason, {
      broadcastStatus,
      logger,
      reason: "Renderer reload is unavailable in this environment",
    });
  }
  broadcastStatus?.({
    lifecycle: { type: "rendererReload", phase: "reloading", reason },
  });
  try {
    const reload = await reloadWindows({ reason });
    broadcastStatus?.({
      lifecycle: { type: "rendererReload", phase: "reloaded", reason },
    });
    return {
      ok: true,
      inPlace: true,
      relaunching: false,
      reloaded: true,
      alreadyRequested: false,
      windowsReloaded: reload?.windowsReloaded ?? null,
      reason,
    };
  } catch (error) {
    return requestFullRelaunchFallback(fullRelaunch, reason, {
      broadcastStatus,
      logger,
      reason: error instanceof Error ? error.message : String(error),
    });
  }
}

async function requestFullRelaunchFallback(
  fullRelaunch,
  reason,
  { reason: fallbackReason, broadcastStatus, logger } = {},
) {
  logger?.warn?.(
    "[prototype] renderer reload unavailable; falling back to full relaunch",
    JSON.stringify({ reason: fallbackReason }),
  );
  const fallback =
    fullRelaunch && typeof fullRelaunch.requestRelaunch === "function"
      ? await fullRelaunch.requestRelaunch(reason)
      : {
          ok: false,
          relaunching: false,
          reason: "Application relaunch fallback is unavailable",
        };
  const result = {
    ok: fallback.ok,
    inPlace: false,
    relaunching: Boolean(fallback.relaunching),
    reloaded: false,
    fallback,
    reason: fallback.reason ?? fallbackReason ?? reason,
  };
  broadcastStatus?.({
    lifecycle: {
      type: "rendererReload",
      phase: fallback.ok ? "fullRelaunchFallback" : "failed",
      reason: result.reason,
    },
    relaunch: fallback,
  });
  return result;
}

const RENDERER_CRASH_REPEAT_WINDOW_MS = 10_000;
const RENDERER_CRASH_EVIDENCE_TEXT_MAX_CHARS = 240;

function createRendererCrashRecoveryController({
  now = Date.now,
  setTimeoutFn = setTimeout,
  clearTimeoutFn = clearTimeout,
  showRecoveryShell,
  reloadRenderer,
  recordEvidence,
  requestPayloadExit,
  recoveryBudget = null,
  initialGeneration = 1,
  readinessDeadlineMs = RENDERER_CRASH_REPEAT_WINDOW_MS,
} = {}) {
  let generation = initialGeneration;
  let crashedThreadId = null;
  let readinessTimer = null;
  let automaticRecoveryAttempted = false;
  let awaitingHealthy = false;
  let recoveringFromGeneration = null;
  let terminalFailureRequested = false;
  let disposed = false;
  let loadSequence = 0;
  let latestCrashState = null;

  function clearReadinessDeadline() {
    if (readinessTimer !== null) {
      clearTimeoutFn(readinessTimer);
      readinessTimer = null;
    }
  }

  function requestTerminalFailure(reason) {
    if (disposed || terminalFailureRequested) {
      return;
    }
    terminalFailureRequested = true;
    awaitingHealthy = false;
    clearReadinessDeadline();
    try {
      requestPayloadExit?.(
        new Error(
          boundedRendererCrashText(reason) ||
            "Renderer failed after its controlled reload",
        ),
      );
    } catch (error) {
      // The caller owns the fatal payload exit path. Do not start another
      // recovery attempt if invoking it itself throws.
      console.error("[prototype] failed to request fatal payload exit", error);
    }
  }

  function startReadinessDeadline(expectedGeneration) {
    clearReadinessDeadline();
    readinessTimer = setTimeoutFn(() => {
      readinessTimer = null;
      if (
        disposed ||
        terminalFailureRequested ||
        !awaitingHealthy ||
        generation !== expectedGeneration
      ) {
        return;
      }
      requestTerminalFailure(
        `Renderer generation ${expectedGeneration} did not report healthy after reload`,
      );
    }, readinessDeadlineMs);
  }

  async function safelyShowRecoveryShell(state) {
    if (disposed) {
      return false;
    }
    try {
      await showRecoveryShell?.(state);
      return true;
    } catch {
      return false;
    }
  }

  async function loadRendererWithFallback({ safeMode, terminalOnFailure }) {
    if (disposed) {
      return { ok: false, disposed: true };
    }
    const requestSequence = ++loadSequence;
    generation += 1;
    try {
      await reloadRenderer?.({
        generation,
        safeMode,
        crashedThreadId,
      });
      if (terminalOnFailure && awaitingHealthy) {
        startReadinessDeadline(generation);
      }
      return { ok: true, generation };
    } catch (error) {
      if (disposed || requestSequence !== loadSequence) {
        return { ok: false, disposed };
      }
      const reason = boundedRendererCrashText(
        error instanceof Error ? error.message : String(error),
      );
      if (terminalOnFailure) {
        requestTerminalFailure(reason);
      } else {
        await showStableShell({
          ...(latestCrashState ?? {
            exitCode: null,
            timestamp: new Date(now()).toISOString(),
          }),
          reason,
        });
      }
      return { ok: false, generation, reason };
    }
  }

  async function showStableShell(state) {
    return safelyShowRecoveryShell({
      ...state,
      mode: "safe",
      generation,
      threadId: crashedThreadId,
    });
  }

  return {
    async handleRenderProcessGone({
      reason,
      exitCode,
      threadId = null,
      reportedGeneration = null,
    } = {}) {
      return this.handleFatal({
        reason,
        exitCode,
        threadId,
        reportedGeneration,
      });
    },
    async handleFatal({
      reason,
      exitCode,
      threadId = null,
      reportedGeneration = null,
    } = {}) {
      if (disposed) {
        return { mode: "disposed", generation };
      }
      if (
        reportedGeneration !== null &&
        reportedGeneration !== generation
      ) {
        return { mode: "stale", generation };
      }
      if (
        recoveringFromGeneration !== null &&
        reportedGeneration === recoveringFromGeneration
      ) {
        return { mode: "coalesced", generation };
      }
      const timestampMs = now();
      const normalizedReason = boundedRendererCrashText(reason) || "unknown";
      const normalizedExitCode = Number.isFinite(exitCode) ? exitCode : null;
      crashedThreadId = boundedRendererCrashText(threadId);
      const state = {
        reason: normalizedReason,
        exitCode: normalizedExitCode,
        generation,
        timestamp: new Date(timestampMs).toISOString(),
        threadId: crashedThreadId,
      };
      latestCrashState = state;
      const canRecoverAutomatically =
        normalizedReason !== "clean-exit" &&
        !automaticRecoveryAttempted &&
        !terminalFailureRequested &&
        recoveryBudget !== null &&
        recoveryBudget.reloadAttempted === false;
      if (canRecoverAutomatically) {
        automaticRecoveryAttempted = true;
        recoveryBudget.reloadAttempted = true;
        recoveringFromGeneration = generation;
        awaitingHealthy = true;
      }
      try {
        await recordEvidence?.(state);
      } catch {
        // Crash recovery must not fail because optional evidence recording did.
      }

      if (!canRecoverAutomatically) {
        if (normalizedReason === "clean-exit" && !automaticRecoveryAttempted) {
          await showStableShell(state);
          return { mode: "safe", generation };
        }
        requestTerminalFailure(normalizedReason);
        return { mode: "terminal", generation };
      }

      const result = await loadRendererWithFallback({
        safeMode: false,
        terminalOnFailure: true,
      });
      recoveringFromGeneration = null;
      return {
        mode: result.ok ? "recovering" : "terminal",
        generation: result.generation,
      };
    },
    reportHealthy(reportedGeneration) {
      if (
        disposed ||
        terminalFailureRequested ||
        !awaitingHealthy ||
        reportedGeneration !== generation
      ) {
        return { ok: false, generation };
      }
      awaitingHealthy = false;
      clearReadinessDeadline();
      return { ok: true, generation };
    },
    retryCurrentThread() {
      return loadRendererWithFallback({
        safeMode: false,
        terminalOnFailure: false,
      });
    },
    openSafeWorkspace() {
      return loadRendererWithFallback({
        safeMode: true,
        terminalOnFailure: false,
      });
    },
    dispose() {
      disposed = true;
      loadSequence += 1;
      clearReadinessDeadline();
    },
    state() {
      return {
        generation,
        crashedThreadId,
        automaticRecoveryAttempted,
        awaitingHealthy,
        pendingRecovery: readinessTimer !== null,
        terminalFailureRequested,
        payloadIdentity: recoveryBudget?.payloadIdentity ?? null,
        disposed,
      };
    },
  };
}

function createRendererRecoveryBudget(payloadIdentity) {
  if (
    typeof payloadIdentity?.releaseId !== "string" ||
    payloadIdentity.releaseId.length === 0 ||
    !Number.isSafeInteger(payloadIdentity?.pid) ||
    payloadIdentity.pid <= 0 ||
    !Number.isSafeInteger(payloadIdentity?.startIdentity) ||
    payloadIdentity.startIdentity < 0
  ) {
    return null;
  }
  return {
    payloadIdentity,
    reloadAttempted: false,
  };
}

function rendererCrashRecoveryHtml({
  mode,
  reason,
  exitCode,
  generation,
  timestamp,
  threadId,
} = {}) {
  const normalizedMode = mode === "recovering" ? "recovering" : "safe";
  const title =
    normalizedMode === "recovering"
      ? "Renderer stopped unexpectedly"
      : "Renderer stopped unexpectedly";
  const message =
    normalizedMode === "recovering"
      ? "Morpheus is reopening a safe workspace without the previous thread."
      : "Automatic recovery stopped to avoid a crash loop. Open a safe workspace or explicitly retry the previous thread.";
  const evidence = [
    ["Reason", boundedRendererCrashText(reason) || "unknown"],
    ["Exit code", Number.isFinite(exitCode) ? String(exitCode) : "unavailable"],
    [
      "Generation",
      Number.isFinite(generation) ? String(generation) : "unknown",
    ],
    ["Time", boundedRendererCrashText(timestamp) || "unknown"],
    ["Thread", boundedRendererCrashText(threadId) || "none selected"],
  ];
  const evidenceHtml = evidence
    .map(
      ([label, value]) =>
        `<div class="fact"><dt>${escapeRendererCrashHtml(label)}</dt><dd>${escapeRendererCrashHtml(value)}</dd></div>`,
    )
    .join("");
  const disabled = normalizedMode === "recovering" ? " disabled" : "";
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${escapeRendererCrashHtml(title)}</title>
  <style>
    :root { color-scheme: dark; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; background: #0c1117; color: #e6edf3; }
    * { box-sizing: border-box; }
    body { margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 32px; background: #0c1117; }
    main { width: min(620px, 100%); border: 1px solid #30363d; border-radius: 14px; background: #161b22; padding: 28px; box-shadow: 0 18px 50px rgba(0,0,0,.28); }
    .eyebrow { margin: 0 0 8px; color: #f2cc60; font-size: 12px; font-weight: 700; letter-spacing: .08em; text-transform: uppercase; }
    h1 { margin: 0; font-size: 24px; line-height: 1.25; }
    p { margin: 12px 0 0; color: #9da7b1; line-height: 1.55; }
    dl { margin: 22px 0 0; padding: 14px 16px; border: 1px solid #30363d; border-radius: 10px; background: #0d1117; }
    .fact { display: grid; grid-template-columns: 108px minmax(0, 1fr); gap: 12px; padding: 5px 0; }
    dt { color: #7d8590; }
    dd { margin: 0; overflow-wrap: anywhere; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; }
    .actions { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 22px; }
    button { appearance: none; border: 1px solid #3d444d; border-radius: 8px; padding: 9px 13px; color: #e6edf3; background: #21262d; font: inherit; font-weight: 600; cursor: pointer; }
    button.primary { border-color: #2f81f7; background: #1f6feb; color: white; }
    button:disabled { cursor: wait; opacity: .55; }
    .note { font-size: 12px; }
  </style>
</head>
<body>
  <main>
    <p class="eyebrow">${normalizedMode === "recovering" ? "Recovering" : "Safe recovery"}</p>
    <h1>${escapeRendererCrashHtml(title)}</h1>
    <p>${escapeRendererCrashHtml(message)}</p>
    <dl>${evidenceHtml}</dl>
    <div class="actions">
      <button class="primary" type="button"${disabled} onclick="window.codexDesktop.openRendererSafeEntry()">Open safe workspace</button>
      <button type="button"${disabled} onclick="window.codexDesktop.retryRendererCrash()">Retry current thread</button>
    </div>
    <p class="note">The crash evidence above is bounded and does not include conversation payloads.</p>
  </main>
</body>
</html>`;
}

function boundedRendererCrashText(value) {
  if (typeof value !== "string") {
    return value == null
      ? null
      : String(value).slice(0, RENDERER_CRASH_EVIDENCE_TEXT_MAX_CHARS);
  }
  return value.slice(0, RENDERER_CRASH_EVIDENCE_TEXT_MAX_CHARS);
}

function escapeRendererCrashHtml(value) {
  return String(value)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

module.exports = {
  createAppRelaunchAdapter,
  createClientRelaunchNotificationHandler,
  createClientRelaunchRequestHandler,
  createRuntimeRestartRequestController,
  createInstalledArtifactUpdateLifecycleAdapter,
  createRendererRecoveryBudget,
  createRendererCrashRecoveryController,
  createRendererReloadLifecycleAdapter,
  isClientRelaunchNotification,
  observeClientRelaunchResult,
  rendererCrashRecoveryHtml,
};
