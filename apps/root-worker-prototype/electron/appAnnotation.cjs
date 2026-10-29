const APP_ANNOTATION_DESTINATION = "/self";
const MAX_ANNOTATIONS = 20;
const MAX_PAYLOAD_BYTES = 24_000;

function createAppAnnotationController({
  now = () => new Date(),
  store,
  findAcknowledgement,
  resolveSelfProject,
  resolveSelfThread,
  sendToSelf,
}) {
  const inFlight = new Map();

  async function probe() {
    const project = await resolveProject(resolveSelfProject);
    return project.ok
      ? {
          ok: true,
          destinationPath: APP_ANNOTATION_DESTINATION,
          workspace: project.project.workspace,
        }
      : project;
  }

  async function submit(_window, payload) {
    const normalized = normalizeSubmission(payload);
    if (!normalized.ok) {
      return normalized;
    }
    if (inFlight.has(normalized.requestId)) {
      return inFlight.get(normalized.requestId);
    }
    const task = submitNormalized(normalized);
    inFlight.set(normalized.requestId, task);
    try {
      return await task;
    } finally {
      if (inFlight.get(normalized.requestId) === task) {
        inFlight.delete(normalized.requestId);
      }
    }
  }

  async function submitNormalized(normalized) {
    const project = await resolveProject(resolveSelfProject);
    if (!project.ok) {
      return project;
    }
    let thread;
    try {
      thread = await resolveSelfThread(project.project);
    } catch (error) {
      return appAnnotationError(
        "SELF_THREAD_UNAVAILABLE",
        errorMessage(error, "The exact /self thread is unavailable."),
      );
    }
    if (!thread?.id) {
      return appAnnotationError(
        "SELF_THREAD_UNAVAILABLE",
        "The exact /self thread is unavailable.",
      );
    }
    const prompt = formatAppAnnotationPrompt(normalized);
    try {
      const prepared = await store.prepare({
        requestId: normalized.requestId,
        destinationPath: APP_ANNOTATION_DESTINATION,
        selfThreadId: thread.id,
        payload: { prompt, annotations: normalized.annotations },
      });
      if (prepared?.existing) {
        return appAnnotationError(
          "DELIVERY_UNCERTAIN",
          "This request is already retained and will not be sent again. Reconcile its existing delivery.",
        );
      }
      await store.update(normalized.requestId, "dispatching");
    } catch (error) {
      return appAnnotationError(
        error?.code ?? "DELIVERY_BARRIER_FAILED",
        errorMessage(error, "The annotation could not be durably prepared."),
        !["REQUEST_CONFLICT", "REQUEST_ALREADY_COMPLETED"].includes(error?.code),
      );
    }
    try {
      const result = await sendToSelf({
        thread,
        requestId: normalized.requestId,
        prompt,
        annotations: normalized.annotations,
      });
      const turnId = boundedString(result?.turn?.id, 128);
      const threadId = boundedString(result?.thread?.id, 128);
      if (!turnId || !threadId || !turnIsCompleted(result.turn)) {
        await store.update(normalized.requestId, "delivery_uncertain", {
          lastError:
            "The /self turn was admitted but has no exact completion acknowledgement.",
        });
        return appAnnotationError(
          "DELIVERY_UNCERTAIN",
          "The annotation may have been sent to /self. Waiting for exact completion acknowledgement.",
        );
      }
      const acknowledgement = acknowledgementFor(
        normalized.requestId,
        threadId,
        turnId,
        normalized.annotations.length,
        now,
      );
      await store.acknowledge(normalized.requestId, acknowledgement);
      return { ok: true, acknowledgement };
    } catch (error) {
      await store
        .update(normalized.requestId, "delivery_uncertain", {
          lastError: errorMessage(error, "The delivery outcome is unknown."),
        })
        .catch(() => {});
      return appAnnotationError(
        "DELIVERY_UNCERTAIN",
        "The annotation may have been sent to /self. It will not be resent automatically.",
      );
    }
  }

  async function reconcile() {
    const snapshot = await store.snapshot();
    const deliveries = [];
    const acknowledgements = [...snapshot.completed];
    for (const record of snapshot.deliveries) {
      if (record.state === "prepared") {
        deliveries.push(
          await store.update(record.requestId, "confirmed_unsubmitted", {
            lastError: "Dispatch was never durably marked.",
          }),
        );
        continue;
      }
      let acknowledgement = null;
      try {
        acknowledgement = await findAcknowledgement(record);
      } catch {
        // History absence or read failure is never negative authority.
      }
      if (acknowledgement) {
        await store.acknowledge(record.requestId, acknowledgement);
        acknowledgements.push(acknowledgement);
      } else {
        deliveries.push(
          await store.update(record.requestId, "delivery_uncertain", {
            lastError:
              record.lastError ??
              "No exact typed /self completion acknowledgement is available.",
          }),
        );
      }
    }
    return { ok: true, deliveries, acknowledgements };
  }

  async function destroyDelivery(payload) {
    const requestId = boundedString(payload?.requestId, 128);
    if (!requestId) {
      return appAnnotationError(
        "INVALID_REQUEST",
        "Destroying a retained delivery requires a request id.",
      );
    }
    return { ok: true, ...(await store.destroy(requestId)) };
  }

  return { destroyDelivery, probe, reconcile, submit };
}

function normalizeSubmission(payload) {
  const requestId = boundedString(payload?.requestId, 128);
  const generation = payload?.generation;
  if (
    !requestId ||
    !Number.isSafeInteger(generation) ||
    generation < 1 ||
    !Array.isArray(payload?.annotations)
  ) {
    return appAnnotationError(
      "INVALID_REQUEST",
      "Annotation submission requires a valid request, generation, and annotations.",
    );
  }
  if (!payload.annotations.length || payload.annotations.length > MAX_ANNOTATIONS) {
    return appAnnotationError(
      payload.annotations.length ? "TOO_MANY_ANNOTATIONS" : "EMPTY_ANNOTATION",
      `App annotation requires 1-${MAX_ANNOTATIONS} annotations.`,
    );
  }
  const annotations = [];
  const annotationIds = new Set();
  for (const value of payload.annotations) {
    const annotation = normalizeAnnotation(value);
    if (!annotation) {
      return appAnnotationError(
        "INVALID_ANNOTATION",
        "Each annotation requires a bounded DOM descriptor and comment.",
      );
    }
    if (annotationIds.has(annotation.id)) {
      return appAnnotationError(
        "DUPLICATE_ANNOTATION_ID",
        "Each annotation requires a unique id.",
      );
    }
    annotationIds.add(annotation.id);
    annotations.push(annotation);
  }
  if (
    Buffer.byteLength(
      JSON.stringify({ requestId, generation, annotations }),
      "utf8",
    ) > MAX_PAYLOAD_BYTES
  ) {
    return appAnnotationError(
      "PAYLOAD_TOO_LARGE",
      "The annotation payload is too large.",
    );
  }
  return { ok: true, requestId, generation, annotations };
}

function normalizeAnnotation(value) {
  const id = boundedString(value?.id, 128);
  const surface = boundedString(value?.surface, 64);
  const region = boundedString(value?.region, 100);
  const tag = boundedString(value?.tag, 64)?.toLowerCase();
  const comment = boundedString(value?.comment, 1_200);
  if (!id || surface !== "morpheus_app" || !region || !tag || !comment) {
    return null;
  }
  const ancestryHints = Array.isArray(value.ancestryHints)
    ? value.ancestryHints
        .slice(0, 5)
        .map((hint) => boundedString(hint, 160))
        .filter(Boolean)
    : [];
  return {
    id,
    surface,
    region,
    tag,
    role: boundedNullable(value.role, 100),
    label: boundedNullable(value.label, 256),
    textExcerpt: boundedNullable(value.textExcerpt, 512),
    ancestryHints,
    comment,
  };
}

function formatAppAnnotationPrompt({ requestId, annotations }) {
  return [
    "Morpheus App DOM annotations",
    `Request id: ${requestId}`,
    `Annotations: ${annotations.length}`,
    "",
    ...annotations.flatMap((annotation, index) => [
      `${index + 1}. ${annotation.region} <${annotation.tag}>${
        annotation.role ? ` role=${annotation.role}` : ""
      }`,
      `   Label: ${annotation.label ?? annotation.textExcerpt ?? "(none)"}`,
      `   Comment: ${annotation.comment}`,
    ]),
    "",
    "Review these live Morpheus UI element annotations and handle the requested changes in /self.",
  ].join("\n");
}

async function resolveProject(resolveSelfProject) {
  try {
    const project = await resolveSelfProject();
    if (
      project?.id !== APP_ANNOTATION_DESTINATION ||
      project?.path !== APP_ANNOTATION_DESTINATION ||
      !boundedString(project?.workspace, 4_096)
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

function acknowledgementFor(
  requestId,
  threadId,
  ackId,
  annotationCount,
  now,
) {
  return {
    type: "SEND_ACKNOWLEDGED",
    requestId,
    destinationPath: APP_ANNOTATION_DESTINATION,
    threadId,
    ackId,
    annotationCount,
    acknowledgedAt: now().toISOString(),
  };
}

function turnIsCompleted(turn) {
  return turn?.status === "completed" || turn?.status?.type === "completed";
}

function boundedString(value, length) {
  return typeof value === "string" ? value.trim().slice(0, length) : "";
}

function boundedNullable(value, length) {
  const normalized = boundedString(value, length);
  return normalized || null;
}

function appAnnotationError(code, message, retryable = false) {
  return { ok: false, error: { code, message, retryable } };
}

function errorMessage(error, fallback) {
  return error instanceof Error && error.message ? error.message : fallback;
}

module.exports = {
  APP_ANNOTATION_DESTINATION,
  createAppAnnotationController,
  formatAppAnnotationPrompt,
  normalizeSubmission,
};
