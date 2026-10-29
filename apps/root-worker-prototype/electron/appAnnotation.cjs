const APP_ANNOTATION_DESTINATION = "/self";
const MAX_APP_ANNOTATION_SELECTIONS = 20;
const MAX_APP_ANNOTATION_COMMENT_LENGTH = 1_200;
const MAX_APP_ANNOTATION_COMMENT_TOTAL_LENGTH = 12_000;
const MAX_APP_ANNOTATION_PAYLOAD_BYTES = 24_000;
const MAX_COMPLETED_ACKNOWLEDGEMENTS_PER_WINDOW = 16;
const COMPLETED_ACKNOWLEDGEMENT_TTL_MS = 5 * 60 * 1_000;

function createAppAnnotationController({
  captureWindow,
  now = () => new Date(),
  nowMs = () => Date.now(),
  readWindowGeometry,
  deliveryStore,
  findAcknowledgement,
  resolveSelfProject,
  resolveSelfThread,
  sendToSelf,
}) {
  const sessionsByWindowId = new Map();
  const pendingStartsByWindowId = new Map();
  const inFlightByScopedRequestId = new Map();
  const stopIntentsByScopedRequestId = new Set();
  const acknowledgementsByWindowId = new Map();
  const closedWindowIds = new Set();

  async function probe(window) {
    const windowId = windowIdentity(window);
    if (windowId === null) {
      return appAnnotationError(
        "WINDOW_UNAVAILABLE",
        "The Morpheus window is unavailable for annotation.",
      );
    }
    closedWindowIds.delete(windowId);
    const projectResult = await resolveProject(resolveSelfProject);
    if (!projectResult.ok) {
      return projectResult;
    }
    return {
      ok: true,
      destinationPath: APP_ANNOTATION_DESTINATION,
      workspace: projectResult.project.workspace,
      windowId,
    };
  }

  function start(window, payload) {
    const sessionIdentity = normalizeSessionIdentity(payload);
    if (!sessionIdentity) {
      return Promise.resolve(appAnnotationError(
        "INVALID_REQUEST",
        "Annotation start requires a valid request id and generation.",
      ));
    }
    const windowId = windowIdentity(window);
    if (windowId === null) {
      return Promise.resolve(
        appAnnotationError(
          "WINDOW_UNAVAILABLE",
          "The Morpheus window is unavailable for annotation.",
        ),
      );
    }
    closedWindowIds.delete(windowId);
    const current = sessionsByWindowId.get(windowId);
    if (
      current &&
      current.requestId === sessionIdentity.requestId &&
      current.generation === sessionIdentity.generation
    ) {
      return Promise.resolve(activeSessionResult(current));
    }
    if (current && current.generation > sessionIdentity.generation) {
      return Promise.resolve(appAnnotationError(
        "STALE_GENERATION",
        "A newer annotation session is already active.",
      ));
    }
    const pending = pendingStartsByWindowId.get(windowId);
    if (
      pending?.requestId === sessionIdentity.requestId &&
      pending?.generation === sessionIdentity.generation
    ) {
      return pending.promise;
    }
    if (pending && pending.generation > sessionIdentity.generation) {
      return Promise.resolve(
        appAnnotationError(
          "STALE_GENERATION",
          "A newer annotation session is already starting.",
        ),
      );
    }

    const token = { ...sessionIdentity, promise: null };
    const promise = (async () => {
      const projectResult = await resolveProject(resolveSelfProject);
      if (!projectResult.ok) {
        return projectResult;
      }
      let capture;
      try {
        capture = await captureWindow(window);
      } catch (error) {
        return appAnnotationError(
          "CAPTURE_FAILED",
          errorMessage(error, "The Morpheus window could not be captured."),
        );
      }
      if (pendingStartsByWindowId.get(windowId) !== token) {
        return appAnnotationError(
          "SESSION_CANCELLED",
          "The annotation start was cancelled.",
        );
      }
      const captureSize = normalizeCaptureSize(capture);
      if (!captureSize) {
        return appAnnotationError(
          "CAPTURE_UNAVAILABLE",
          "Window capture is unavailable for the current Morpheus window.",
        );
      }
      const geometry = safeReadWindowGeometry(readWindowGeometry, window);
      if (!geometry) {
        return appAnnotationError(
          "WINDOW_GEOMETRY_UNAVAILABLE",
          "The Morpheus window geometry is unavailable for annotation.",
        );
      }
      const session = {
        ...sessionIdentity,
        captureSize,
        geometry,
        destinationPath: APP_ANNOTATION_DESTINATION,
        project: projectResult.project,
        screenshotBytes:
          typeof capture.toPNG === "function" ? capture.toPNG() : Buffer.alloc(0),
        windowId,
      };
      sessionsByWindowId.set(windowId, session);
      return activeSessionResult(session);
    })().finally(() => {
      if (pendingStartsByWindowId.get(windowId) === token) {
        pendingStartsByWindowId.delete(windowId);
      }
    });
    token.promise = promise;
    pendingStartsByWindowId.set(windowId, token);
    return promise;
  }

  function cancel(window, payload) {
    const sessionIdentity = normalizeSessionIdentity(payload);
    if (!sessionIdentity) {
      return appAnnotationError(
        "INVALID_REQUEST",
        "Annotation cancellation requires a valid request id and generation.",
      );
    }
    const windowId = windowIdentity(window);
    if (windowId === null) {
      return { ok: true, cancelled: false };
    }
    const current = sessionsByWindowId.get(windowId);
    const pending = pendingStartsByWindowId.get(windowId);
    if (
      pending?.requestId === sessionIdentity.requestId &&
      pending?.generation === sessionIdentity.generation
    ) {
      pendingStartsByWindowId.delete(windowId);
      return { ok: true, cancelled: true };
    }
    if (
      !current ||
      current.requestId !== sessionIdentity.requestId ||
      current.generation !== sessionIdentity.generation
    ) {
      return { ok: true, cancelled: false };
    }
    sessionsByWindowId.delete(windowId);
    return { ok: true, cancelled: true };
  }

  function teardownWindow(windowId) {
    if (Number.isSafeInteger(windowId)) {
      sessionsByWindowId.delete(windowId);
      pendingStartsByWindowId.delete(windowId);
      acknowledgementsByWindowId.delete(windowId);
      if (
        [...inFlightByScopedRequestId.keys()].some((key) =>
          key.startsWith(`${windowId}:`),
        )
      ) {
        closedWindowIds.add(windowId);
      }
    }
  }

  async function submit(window, payload) {
    const normalized = normalizeSubmission(payload);
    if (!normalized.ok) {
      return normalized;
    }
    const windowId = windowIdentity(window);
    if (windowId === null) {
      return appAnnotationError(
        "WINDOW_UNAVAILABLE",
        "The Morpheus window is unavailable for annotation.",
      );
    }
    const scopedRequestId = `${windowId}:${normalized.requestId}`;
    const existingAck = readAcknowledgement(
      acknowledgementsByWindowId,
      windowId,
      normalized.requestId,
      nowMs(),
    );
    if (existingAck) {
      return { ok: true, acknowledgement: existingAck };
    }
    const existingRequest = inFlightByScopedRequestId.get(scopedRequestId);
    if (existingRequest) {
      return existingRequest;
    }
    const session = sessionsByWindowId.get(windowId);
    if (
      !session ||
      session.requestId !== normalized.requestId ||
      session.generation !== normalized.generation
    ) {
      return appAnnotationError(
        "SESSION_UNAVAILABLE",
        "The annotation session is no longer active.",
      );
    }
    const currentGeometry = safeReadWindowGeometry(readWindowGeometry, window);
    if (!currentGeometry || !windowGeometryMatches(session.geometry, currentGeometry)) {
      sessionsByWindowId.delete(windowId);
      return appAnnotationError(
        "CAPTURE_STALE",
        "The Morpheus window geometry changed. Start a new annotation session.",
      );
    }

    const request = (async () => {
      const projectResult = await resolveProject(resolveSelfProject);
      if (!projectResult.ok) {
        return projectResult;
      }
      const currentSession = sessionsByWindowId.get(windowId);
      const sendGeometry =
        windowIdentity(window) === windowId
          ? safeReadWindowGeometry(readWindowGeometry, window)
          : null;
      const stoppedBeforeResolution =
        stopIntentsByScopedRequestId.has(scopedRequestId);
      if (
        !stoppedBeforeResolution &&
        (currentSession !== session ||
          !sendGeometry ||
          !windowGeometryMatches(session.geometry, sendGeometry))
      ) {
        if (sessionsByWindowId.get(windowId) === session) {
          sessionsByWindowId.delete(windowId);
        }
        return appAnnotationError(
          currentSession === session || stoppedBeforeResolution
            ? "CAPTURE_STALE"
            : "SESSION_CANCELLED",
          currentSession === session || stoppedBeforeResolution
            ? "The Morpheus window geometry changed. Start a new annotation session."
            : "The annotation session was cancelled before delivery.",
        );
      }
      let selfThread;
      try {
        selfThread = await resolveSelfThread(projectResult.project);
      } catch (error) {
        return appAnnotationError(
          "SELF_THREAD_UNAVAILABLE",
          errorMessage(error, "The exact /self thread is unavailable."),
        );
      }
      if (!selfThread?.id) {
        return appAnnotationError(
          "SELF_THREAD_UNAVAILABLE",
          "The exact /self thread is unavailable.",
        );
      }
      const barrierGeometry = safeReadWindowGeometry(readWindowGeometry, window);
      const barrierSessionActive =
        sessionsByWindowId.get(windowId) === session;
      const stoppedBeforeDispatch =
        stopIntentsByScopedRequestId.has(scopedRequestId);
      if (
        !stoppedBeforeDispatch &&
        (!barrierSessionActive ||
          !barrierGeometry ||
          !windowGeometryMatches(session.geometry, barrierGeometry))
      ) {
        if (barrierSessionActive) {
          sessionsByWindowId.delete(windowId);
        }
        return appAnnotationError(
          barrierSessionActive || stoppedBeforeDispatch
            ? "CAPTURE_STALE"
            : "SESSION_CANCELLED",
          barrierSessionActive || stoppedBeforeDispatch
            ? "The Morpheus window geometry changed before delivery."
            : "The annotation session was cancelled before delivery.",
        );
      }
      const prompt = formatAppAnnotationPrompt({
        captureSize: session.captureSize,
        generation: session.generation,
        geometry: session.geometry,
        requestId: normalized.requestId,
        selections: normalized.selections,
        windowId,
      });
      let prepared;
      try {
        prepared = await deliveryStore.prepare(
          {
            requestId: normalized.requestId,
            destinationPath: APP_ANNOTATION_DESTINATION,
            selfThreadId: selfThread.id,
            payload: {
              prompt,
              generation: session.generation,
              geometry: session.geometry,
              captureSize: session.captureSize,
              selections: normalized.selections,
            },
          },
          session.screenshotBytes,
        );
      } catch (error) {
        return appAnnotationError(
          error?.code ?? "DELIVERY_BARRIER_FAILED",
          errorMessage(
            error,
            "The annotation could not be durably prepared before delivery.",
          ),
        );
      }
      if (prepared.cleanupErrors?.length) {
        return appAnnotationError(
          "DELIVERY_STORAGE_CLEANUP_FAILED",
          "Pending annotation evidence was retained, but stale screenshot cleanup failed. Delivery was not dispatched.",
        );
      }
      if (
        sessionsByWindowId.get(windowId) !== session ||
        stopIntentsByScopedRequestId.has(scopedRequestId)
      ) {
        await deliveryStore.update(
          normalized.requestId,
          "confirmed_unsubmitted",
        );
        return appAnnotationError(
          "SESSION_CANCELLED",
          "The annotation session was cancelled before delivery.",
        );
      }
      try {
        const dispatchMarker = await deliveryStore.update(
          normalized.requestId,
          "dispatching",
          {
          selfThreadId: selfThread.id,
          },
        );
        if (dispatchMarker.cleanupErrors?.length) {
          return appAnnotationError(
            "DELIVERY_STORAGE_CLEANUP_FAILED",
            "The dispatch marker was retained, but screenshot cleanup failed. Delivery was not dispatched.",
          );
        }
      } catch (error) {
        return appAnnotationError(
          "DELIVERY_BARRIER_FAILED",
          errorMessage(
            error,
            "The annotation dispatch marker could not be durably recorded.",
          ),
        );
      }
      try {
        const result = await sendToSelf({
          thread: selfThread,
          requestId: normalized.requestId,
          selections: normalized.selections,
          appAnnotation: {
            requestId: normalized.requestId,
            destinationPath: APP_ANNOTATION_DESTINATION,
            screenshotSha256: prepared.record.screenshot.sha256,
            selectionCount: normalized.selections.length,
            prompt,
          },
        });
        const turnId =
          typeof result?.turn?.id === "string" && result.turn.id.trim()
            ? result.turn.id.trim()
            : null;
        const threadId =
          typeof result?.thread?.id === "string" && result.thread.id.trim()
            ? result.thread.id.trim()
            : null;
        if (!turnId || !threadId) {
          await deliveryStore.update(
            normalized.requestId,
            "delivery_uncertain",
            {
              lastError:
                "The /self turn/start response did not contain a valid typed turn.",
            },
          );
          return appAnnotationError(
            "DELIVERY_UNCERTAIN",
            "The annotation may have been sent to /self, but its typed turn response was invalid.",
            false,
          );
        }
        if (!turnIsCompleted(result.turn)) {
          await deliveryStore.update(
            normalized.requestId,
            "delivery_uncertain",
            {
              lastError:
                "The /self turn accepted the annotation and is still awaiting exact completion acknowledgement.",
            },
          );
          return appAnnotationError(
            "DELIVERY_UNCERTAIN",
            "The annotation may have been sent to /self. Waiting for exact completion acknowledgement.",
            false,
          );
        }
        const acknowledgement = {
          type: "SEND_ACKNOWLEDGED",
          requestId: normalized.requestId,
          destinationPath: APP_ANNOTATION_DESTINATION,
          threadId,
          ackId: turnId,
          selectionCount: normalized.selections.length,
          acknowledgedAt: now().toISOString(),
        };
        if (!closedWindowIds.has(windowId)) {
          rememberAcknowledgement(
            acknowledgementsByWindowId,
            windowId,
            acknowledgement,
            nowMs(),
          );
        }
        const settlement = await deliveryStore.acknowledge(
          normalized.requestId,
          acknowledgement,
        );
        sessionsByWindowId.delete(windowId);
        return {
          ok: true,
          acknowledgement,
          ...(settlement.cleanupErrors?.length
            ? { cleanupErrors: settlement.cleanupErrors }
            : {}),
        };
      } catch (error) {
        await deliveryStore
          .update(normalized.requestId, "delivery_uncertain", {
            lastError: errorMessage(
              error,
              "The /self delivery outcome could not be confirmed.",
            ),
          })
          .catch(() => {});
        return appAnnotationError(
          "DELIVERY_UNCERTAIN",
          "The annotation may have been sent to /self. Its payload was retained for reconciliation.",
          false,
        );
      }
    })();
    inFlightByScopedRequestId.set(scopedRequestId, request);
    try {
      return await request;
    } finally {
      if (inFlightByScopedRequestId.get(scopedRequestId) === request) {
        inFlightByScopedRequestId.delete(scopedRequestId);
      }
      if (
        closedWindowIds.has(windowId) &&
        ![...inFlightByScopedRequestId.keys()].some((key) =>
          key.startsWith(`${windowId}:`),
        )
      ) {
        closedWindowIds.delete(windowId);
      }
    }
  }

  async function reconcile() {
    const snapshot = await deliveryStore.snapshot();
    const acknowledgements = [...snapshot.completed];
    const deliveries = [];
    for (const record of snapshot.deliveries) {
      if (record.state === "prepared") {
        const result = await deliveryStore.update(
          record.requestId,
          "confirmed_unsubmitted",
        );
        deliveries.push(result.record);
        continue;
      }
      if (record.state === "confirmed_unsubmitted") {
        deliveries.push(record);
        continue;
      }
      let acknowledgement = null;
      if (record.selfThreadId) {
        try {
          acknowledgement = await findAcknowledgement(record);
        } catch {
          // A failed or incomplete history read is never negative evidence.
        }
      }
      if (acknowledgement) {
        await deliveryStore.acknowledge(record.requestId, acknowledgement);
        acknowledgements.push(acknowledgement);
        continue;
      }
      const result = await deliveryStore.update(
        record.requestId,
        "delivery_uncertain",
        {
          lastError:
            record.lastError ??
            "No typed /self acknowledgement is currently available.",
        },
      );
      deliveries.push(result.record);
    }
    return {
      ok: true,
      deliveries,
      acknowledgements,
      cleanupErrors: snapshot.cleanupErrors,
    };
  }

  async function stopWaiting(window, payload) {
    const identity = normalizeSessionIdentity(payload);
    if (!identity) {
      return appAnnotationError(
        "INVALID_REQUEST",
        "Stopping delivery wait requires a valid request id and generation.",
      );
    }
    const windowId = windowIdentity(window);
    if (windowId === null) {
      return appAnnotationError(
        "WINDOW_UNAVAILABLE",
        "The Morpheus window is unavailable for annotation.",
      );
    }
    const scopedRequestId = `${windowId}:${identity.requestId}`;
    const existingAck = readAcknowledgement(
      acknowledgementsByWindowId,
      windowId,
      identity.requestId,
      nowMs(),
    );
    if (existingAck) {
      return { ok: true, acknowledgement: existingAck };
    }
    stopIntentsByScopedRequestId.add(scopedRequestId);
    const session = sessionsByWindowId.get(windowId);
    if (
      session?.requestId === identity.requestId &&
      session.generation === identity.generation
    ) {
      sessionsByWindowId.delete(windowId);
    }
    try {
      let snapshot = await deliveryStore.snapshot();
      let record = snapshot.deliveries.find(
        (candidate) => candidate.requestId === identity.requestId,
      );
      if (!record || record.state === "prepared") {
        const inFlight = inFlightByScopedRequestId.get(scopedRequestId);
        if (inFlight) {
          await inFlight;
        }
        snapshot = await deliveryStore.snapshot();
        record = snapshot.deliveries.find(
          (candidate) => candidate.requestId === identity.requestId,
        );
      }
      const completed = snapshot.completed.find(
        (candidate) => candidate.requestId === identity.requestId,
      );
      if (completed) {
        return { ok: true, acknowledgement: completed };
      }
      if (!record) {
        return appAnnotationError(
          "DELIVERY_NOT_FOUND",
          "No retained annotation delivery is available.",
        );
      }
      const state =
        record.state === "prepared" ||
        record.state === "confirmed_unsubmitted"
          ? "confirmed_unsubmitted"
          : "delivery_uncertain";
      try {
        const result = await deliveryStore.update(identity.requestId, state, {
          lastError:
            state === "confirmed_unsubmitted"
              ? "Delivery was stopped before dispatch."
              : "The user stopped waiting for the delivery result.",
        });
        return { ok: true, delivery: result.record };
      } catch (error) {
        if (error?.code !== "DELIVERY_NOT_FOUND") {
          throw error;
        }
        const settled = await deliveryStore.snapshot();
        const acknowledgement = settled.completed.find(
          (candidate) => candidate.requestId === identity.requestId,
        );
        return acknowledgement
          ? { ok: true, acknowledgement }
          : appAnnotationError(
              "DELIVERY_NOT_FOUND",
              "No retained annotation delivery is available.",
            );
      }
    } finally {
      stopIntentsByScopedRequestId.delete(scopedRequestId);
    }
  }

  async function destroyDelivery(payload) {
    const requestId =
      typeof payload?.requestId === "string" ? payload.requestId.trim() : "";
    if (!requestId) {
      return appAnnotationError(
        "INVALID_REQUEST",
        "Destroying a retained delivery requires a request id.",
      );
    }
    const result = await deliveryStore.destroy(requestId);
    return { ok: true, destroyed: result.destroyed };
  }

  return {
    cancel,
    destroyDelivery,
    probe,
    reconcile,
    start,
    stopWaiting,
    submit,
    teardownWindow,
  };
}

function normalizeSessionIdentity(payload) {
  const requestId =
    typeof payload?.requestId === "string" ? payload.requestId.trim() : "";
  const generation = payload?.generation;
  if (
    !requestId ||
    requestId.length > 128 ||
    !Number.isSafeInteger(generation) ||
    generation < 1
  ) {
    return null;
  }
  return { requestId, generation };
}

function normalizeSubmission(payload) {
  const identity = normalizeSessionIdentity(payload);
  if (!identity || !Array.isArray(payload?.selections)) {
    return appAnnotationError(
      "INVALID_REQUEST",
      "Annotation submission requires a valid session and selections.",
    );
  }
  if (payload.selections.length > MAX_APP_ANNOTATION_SELECTIONS) {
    return appAnnotationError(
      "TOO_MANY_SELECTIONS",
      `App annotation supports at most ${MAX_APP_ANNOTATION_SELECTIONS} selections.`,
    );
  }
  const selections = [];
  let totalCommentLength = 0;
  for (const value of payload.selections) {
    const id = typeof value?.id === "string" ? value.id.trim().slice(0, 128) : "";
    const comment =
      typeof value?.comment === "string"
        ? value.comment.trim().slice(0, MAX_APP_ANNOTATION_COMMENT_LENGTH)
        : "";
    const rect = normalizeRect(value?.rect);
    if (!id || !comment || !rect) {
      return appAnnotationError(
        "INVALID_SELECTION",
        "Each annotation requires an id, comment, and bounded window region.",
      );
    }
    totalCommentLength += comment.length;
    if (totalCommentLength > MAX_APP_ANNOTATION_COMMENT_TOTAL_LENGTH) {
      return appAnnotationError(
        "PAYLOAD_TOO_LARGE",
        "The combined annotation text is too large.",
      );
    }
    selections.push({ id, comment, rect });
  }
  if (!selections.length) {
    return appAnnotationError(
      "EMPTY_ANNOTATION",
      "Add at least one annotation before sending to /self.",
    );
  }
  if (
    Buffer.byteLength(
      JSON.stringify({
        requestId: identity.requestId,
        generation: identity.generation,
        selections,
      }),
      "utf8",
    ) > MAX_APP_ANNOTATION_PAYLOAD_BYTES
  ) {
    return appAnnotationError(
      "PAYLOAD_TOO_LARGE",
      "The annotation payload is too large.",
    );
  }
  return { ok: true, ...identity, selections };
}

function normalizeRect(rect) {
  const values = [rect?.x, rect?.y, rect?.width, rect?.height];
  if (
    values.some((value) => typeof value !== "number" || !Number.isFinite(value))
  ) {
    return null;
  }
  const [x, y, width, height] = values;
  if (
    x < 0 ||
    y < 0 ||
    width <= 0 ||
    height <= 0 ||
    x > 1 ||
    y > 1 ||
    width > 1 ||
    height > 1 ||
    x + width > 1.000001 ||
    y + height > 1.000001
  ) {
    return null;
  }
  return { x, y, width, height };
}

function normalizeCaptureSize(capture) {
  if (!capture || typeof capture.isEmpty !== "function" || capture.isEmpty()) {
    return null;
  }
  const size = typeof capture.getSize === "function" ? capture.getSize() : null;
  if (
    !Number.isFinite(size?.width) ||
    !Number.isFinite(size?.height) ||
    size.width <= 0 ||
    size.height <= 0
  ) {
    return null;
  }
  return { width: size.width, height: size.height };
}

function normalizeWindowGeometry(value) {
  const bounds = value?.contentBounds;
  const values = [
    bounds?.x,
    bounds?.y,
    bounds?.width,
    bounds?.height,
    value?.zoomFactor,
    value?.displayScaleFactor,
  ];
  if (values.some((item) => typeof item !== "number" || !Number.isFinite(item))) {
    return null;
  }
  if (
    bounds.width <= 0 ||
    bounds.height <= 0 ||
    value.zoomFactor <= 0 ||
    value.displayScaleFactor <= 0
  ) {
    return null;
  }
  return {
    contentBounds: {
      x: bounds.x,
      y: bounds.y,
      width: bounds.width,
      height: bounds.height,
    },
    zoomFactor: value.zoomFactor,
    displayScaleFactor: value.displayScaleFactor,
  };
}

function safeReadWindowGeometry(readWindowGeometry, window) {
  try {
    return normalizeWindowGeometry(readWindowGeometry(window));
  } catch {
    return null;
  }
}

function windowGeometryMatches(left, right) {
  return (
    left.contentBounds.x === right.contentBounds.x &&
    left.contentBounds.y === right.contentBounds.y &&
    left.contentBounds.width === right.contentBounds.width &&
    left.contentBounds.height === right.contentBounds.height &&
    left.zoomFactor === right.zoomFactor &&
    left.displayScaleFactor === right.displayScaleFactor
  );
}

function windowIdentity(window) {
  return window &&
    typeof window.isDestroyed === "function" &&
    !window.isDestroyed() &&
    Number.isSafeInteger(window.id)
    ? window.id
    : null;
}

async function resolveProject(resolveSelfProject) {
  try {
    const project = await resolveSelfProject();
    if (
      !project ||
      project.id !== APP_ANNOTATION_DESTINATION ||
      project.path !== APP_ANNOTATION_DESTINATION ||
      typeof project.workspace !== "string" ||
      !project.workspace.trim()
    ) {
      return appAnnotationError(
        "SELF_THREAD_UNAVAILABLE",
        "The exact /self project is unavailable.",
      );
    }
    return { ok: true, project };
  } catch (error) {
    return appAnnotationError(
      "SELF_PROJECT_ERROR",
      errorMessage(error, "The exact /self project could not be resolved."),
    );
  }
}

function activeSessionResult(session) {
  return {
    ok: true,
    requestId: session.requestId,
    generation: session.generation,
    destinationPath: session.destinationPath,
    captureSize: session.captureSize,
  };
}

function appAnnotationError(code, message, retryable = false) {
  return {
    ok: false,
    error: {
      code,
      message,
      retryable,
    },
  };
}

function errorMessage(error, fallback) {
  return error instanceof Error && error.message ? error.message : fallback;
}

function turnIsCompleted(turn) {
  return turn?.status === "completed" || turn?.status?.type === "completed";
}

function formatAppAnnotationPrompt({
  captureSize,
  generation,
  geometry,
  requestId,
  selections,
  windowId,
}) {
  const bounds = geometry.contentBounds;
  const lines = [
    "Morpheus App annotation",
    `Request id: ${requestId}`,
    `Session generation: ${generation}`,
    `Destination: ${APP_ANNOTATION_DESTINATION}`,
    `Window identity: ${windowId}`,
    `Capture pixels: ${captureSize.width}x${captureSize.height}`,
    `Content bounds: x=${bounds.x}, y=${bounds.y}, width=${bounds.width}, height=${bounds.height}`,
    `Zoom factor: ${geometry.zoomFactor}`,
    `Display scale factor: ${geometry.displayScaleFactor}`,
    `Annotations: ${selections.length}`,
    "",
  ];
  for (const [index, selection] of selections.entries()) {
    const { x, y, width, height } = selection.rect;
    lines.push(
      `${index + 1}. Region x=${x.toFixed(4)}, y=${y.toFixed(4)}, width=${width.toFixed(4)}, height=${height.toFixed(4)}`,
      `   ${selection.comment}`,
    );
  }
  lines.push(
    "",
    "Review these annotations against the current Morpheus App UI and handle the requested changes in /self.",
  );
  return lines.join("\n");
}

function readAcknowledgement(
  acknowledgementsByWindowId,
  windowId,
  requestId,
  currentTime,
) {
  pruneAcknowledgements(acknowledgementsByWindowId, windowId, currentTime);
  return acknowledgementsByWindowId.get(windowId)?.get(requestId)?.value ?? null;
}

function rememberAcknowledgement(
  acknowledgementsByWindowId,
  windowId,
  acknowledgement,
  currentTime,
) {
  pruneAcknowledgements(acknowledgementsByWindowId, windowId, currentTime);
  let acknowledgements = acknowledgementsByWindowId.get(windowId);
  if (!acknowledgements) {
    acknowledgements = new Map();
    acknowledgementsByWindowId.set(windowId, acknowledgements);
  }
  acknowledgements.set(acknowledgement.requestId, {
    expiresAt: currentTime + COMPLETED_ACKNOWLEDGEMENT_TTL_MS,
    value: acknowledgement,
  });
  while (acknowledgements.size > MAX_COMPLETED_ACKNOWLEDGEMENTS_PER_WINDOW) {
    acknowledgements.delete(acknowledgements.keys().next().value);
  }
}

function pruneAcknowledgements(
  acknowledgementsByWindowId,
  windowId,
  currentTime,
) {
  const acknowledgements = acknowledgementsByWindowId.get(windowId);
  if (!acknowledgements) {
    return;
  }
  for (const [requestId, entry] of acknowledgements) {
    if (entry.expiresAt <= currentTime) {
      acknowledgements.delete(requestId);
    }
  }
  if (acknowledgements.size === 0) {
    acknowledgementsByWindowId.delete(windowId);
  }
}

module.exports = {
  APP_ANNOTATION_DESTINATION,
  createAppAnnotationController,
  formatAppAnnotationPrompt,
  normalizeSessionIdentity,
  normalizeSubmission,
  normalizeWindowGeometry,
  windowGeometryMatches,
};
