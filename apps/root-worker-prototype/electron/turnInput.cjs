function buildTurnInput(payload) {
  const input = [];

  for (const skill of payload.skills ?? []) {
    if (!skill?.name || !skill?.path) {
      continue;
    }
    input.push({
      type: "skill",
      name: skill.name,
      path: skill.path,
    });
  }

  if (payload.appAnnotations?.length) {
    input.push(...payload.appAnnotations.map(normalizeAppAnnotation));
  } else if (payload.text.trim()) {
    input.push({
      type: "text",
      text: payload.text.trim(),
      text_elements: [],
    });
  }

  for (const annotation of payload.browserAnnotations ?? []) {
    input.push(normalizeBrowserAnnotation(annotation, payload.threadId));
  }

  for (const image of payload.images ?? []) {
    if (!image?.bytes || !image?.mimeType) {
      continue;
    }
    input.push({
      type: "image",
      url: `data:${image.mimeType};base64,${Buffer.from(image.bytes).toString("base64")}`,
    });
  }

  return input;
}

function normalizeAppAnnotation(annotation) {
  if (
    !annotation ||
    typeof annotation.requestId !== "string" ||
    typeof annotation.annotationId !== "string" ||
    annotation.surface !== "morpheus_app" ||
    typeof annotation.region !== "string" ||
    typeof annotation.tag !== "string" ||
    typeof annotation.comment !== "string" ||
    !annotation.comment.trim()
  ) {
    throw new TypeError("App annotation input is invalid");
  }
  return {
    type: "appAnnotation",
    requestId: boundedString(annotation.requestId.trim(), 128),
    annotationId: boundedString(annotation.annotationId.trim(), 128),
    surface: "morpheus_app",
    region: boundedString(annotation.region.trim(), 100),
    tag: boundedString(annotation.tag.trim().toLowerCase(), 64),
    role:
      typeof annotation.role === "string"
        ? boundedString(annotation.role.trim(), 100) || null
        : null,
    label:
      typeof annotation.label === "string"
        ? boundedString(annotation.label.trim(), 256) || null
        : null,
    textExcerpt:
      typeof annotation.textExcerpt === "string"
        ? boundedString(annotation.textExcerpt.trim(), 512) || null
        : null,
    ancestryHints: Array.isArray(annotation.ancestryHints)
      ? annotation.ancestryHints
          .slice(0, 5)
          .map((hint) => boundedString(hint, 160))
          .filter(Boolean)
      : [],
    comment: boundedString(annotation.comment.trim(), 1_200),
  };
}

function normalizeBrowserAnnotation(annotation, threadId) {
  if (
    !annotation ||
    annotation.version !== 1 ||
    annotation.threadId !== threadId ||
    typeof annotation.browserTabId !== "string" ||
    typeof annotation.annotationSessionId !== "string" ||
    !annotation.page ||
    !Array.isArray(annotation.selections)
  ) {
    throw new TypeError("Browser annotation does not match the destination thread");
  }
  const selections = annotation.selections
    .slice(0, 8)
    .map((selection) => ({
      id: boundedString(selection?.id, 256),
      summary: boundedString(selection?.summary, 160),
      selectorHint: boundedString(selection?.selectorHint, 300),
      role:
        typeof selection?.role === "string"
          ? boundedString(selection.role, 100)
          : null,
    }))
    .filter((selection) => selection.id && selection.summary);
  if (
    !selections.length ||
    !annotation.browserTabId ||
    !annotation.annotationSessionId
  ) {
    throw new TypeError("Browser annotation must include a bounded selection");
  }
  return {
    type: "browserAnnotation",
    annotationSessionId: boundedString(annotation.annotationSessionId, 256),
    browserTabId: boundedString(annotation.browserTabId, 256),
    pageUrl: boundedString(annotation.page.url, 2_048),
    pageTitle: boundedString(annotation.page.title, 256),
    destinationThreadId: boundedString(annotation.threadId, 256),
    comment: boundedString(annotation.comment, 1_200),
    selections,
  };
}

function boundedString(value, maxLength) {
  return typeof value === "string" ? value.slice(0, maxLength) : "";
}

function readTurnStartResponse(response) {
  const turn = response?.turn;
  if (!turn || typeof turn !== "object") {
    throw new TypeError("turn/start response must include a turn");
  }
  return turn;
}

module.exports = {
  buildTurnInput,
  readTurnStartResponse,
};
