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

  if (payload.text.trim()) {
    input.push({
      type: "text",
      text: payload.text.trim(),
      text_elements: [],
    });
  }

  for (const annotation of payload.annotations ?? []) {
    input.push(normalizeConversationAnnotation(annotation, payload.threadId));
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

function normalizeConversationAnnotation(annotation, threadId) {
  if (
    !annotation ||
    annotation.version !== 1 ||
    annotation.destinationThreadId !== threadId ||
    !["browser_dom", "app_dom"].includes(annotation.source?.type) ||
    !Array.isArray(annotation.selections)
  ) {
    throw new TypeError("Annotation does not match the destination thread");
  }
  const selections = annotation.selections
    .slice(0, 8)
    .map((selection) =>
      annotation.source.type === "browser_dom"
        ? {
            type: "browser_dom",
            id: boundedString(selection?.id, 256),
            summary: boundedString(selection?.summary, 160),
            selectorHint: boundedString(selection?.selectorHint, 300),
            role:
              typeof selection?.role === "string"
                ? boundedString(selection.role, 100)
                : null,
          }
        : {
            type: "app_dom",
            id: boundedString(selection?.id, 256),
            ordinal:
              Number.isSafeInteger(selection?.ordinal) &&
              selection.ordinal > 0 &&
              selection.ordinal <= 0xffff_ffff
                ? selection.ordinal
                : 0,
            summary: boundedString(selection?.summary, 160),
            comment: boundedString(selection?.comment, 1_200),
            descriptor: {
              surface: "morpheus_app",
              region: boundedString(selection?.descriptor?.region, 100),
              tag: boundedString(selection?.descriptor?.tag, 64),
              role: selection?.descriptor?.role ?? null,
              label: selection?.descriptor?.label ?? null,
              textExcerpt: selection?.descriptor?.textExcerpt ?? null,
              ancestryHints: (selection?.descriptor?.ancestryHints ?? []).slice(0, 5),
            },
          },
    )
    .filter((selection) => selection.id && selection.summary);
  if (
    !selections.length ||
    (annotation.source.type === "browser_dom" &&
      (!annotation.source.browserTabId ||
        !annotation.source.annotationSessionId))
  ) {
    throw new TypeError("Annotation must include a bounded selection");
  }
  return {
    type: "conversationAnnotation",
    id: boundedString(annotation.id, 256),
    destination_thread_id: boundedString(
      annotation.destinationThreadId,
      256,
    ),
    source:
      annotation.source.type === "browser_dom"
        ? {
            type: "browser_dom",
            annotationSessionId: boundedString(
              annotation.source.annotationSessionId,
              256,
            ),
            browserTabId: boundedString(annotation.source.browserTabId, 256),
            pageUrl: boundedString(annotation.source.page.url, 2_048),
            pageTitle: boundedString(annotation.source.page.title, 256),
          }
        : { type: "app_dom", surface: "morpheus_app" },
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
