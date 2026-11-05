"use strict";

const BROWSER_PAGE_ANNOTATION_VERSION = 1;
const BROWSER_PAGE_ANNOTATION_COMMAND_CHANNEL =
  "codex:browser-page:annotation-command";
const BROWSER_PAGE_ANNOTATION_EVENT_CHANNEL =
  "codex:browser-page:annotation-event";
const BROWSER_ANNOTATION_RENDERER_EVENT_CHANNEL = "codex:browser:annotation";

const MAX_URL_LENGTH = 2_048;
const MAX_NAME_LENGTH = 256;
const MAX_TEXT_LENGTH = 512;
const MAX_COMMENT_LENGTH = 1_200;
const MAX_ATTRIBUTE_LENGTH = 512;
const MAX_ERROR_CODE_LENGTH = 64;
const MAX_SELECTION_ID_LENGTH = 128;
const MAX_SELECTOR_HINT_LENGTH = 300;
const MAX_RECT_COORDINATE = 10_000_000;
const ALLOWED_ATTRIBUTES = new Set([
  "alt",
  "aria-label",
  "class",
  "id",
  "name",
  "role",
  "title",
  "type",
]);

function createBrowserPageAnnotationCommand({ enabled, generation }) {
  if (typeof enabled !== "boolean") {
    throw new TypeError("Browser page annotation enabled must be a boolean");
  }
  if (!isPositiveSafeInteger(generation)) {
    throw new TypeError(
      "Browser page annotation generation must be a positive safe integer",
    );
  }
  return {
    version: BROWSER_PAGE_ANNOTATION_VERSION,
    type: "set-mode",
    enabled,
    generation,
  };
}

function createBrowserPageAnnotationSelectionCommand({
  acceptedSelectionIds,
  error,
  generation,
  retainedSelectionIds,
  previewSelectionId,
  restoredSelections,
}) {
  if (!isPositiveSafeInteger(generation)) {
    throw new TypeError(
      "Browser page annotation generation must be a positive safe integer",
    );
  }
  return {
    version: BROWSER_PAGE_ANNOTATION_VERSION,
    type: "selection-state",
    generation,
    retainedSelectionIds: normalizeSelectionIds(retainedSelectionIds),
    acceptedSelectionIds: normalizeSelectionIds(acceptedSelectionIds),
    restoredSelections: normalizeRestoredSelections(restoredSelections),
    previewSelectionId:
      previewSelectionId == null
        ? null
        : boundedString(previewSelectionId, MAX_SELECTION_ID_LENGTH),
    error: optionalBoundedString(error, MAX_TEXT_LENGTH),
  };
}

function normalizeRestoredSelections(selections) {
  if (!Array.isArray(selections)) return [];
  return selections.slice(0, 8).flatMap((selection) => {
    const id = boundedString(selection?.id, MAX_SELECTION_ID_LENGTH);
    const selectorHint = boundedString(selection?.selectorHint, 300);
    const bounds = normalizeRect(selection?.bounds);
    if (!id || !selectorHint || !bounds) {
      return [];
    }
    return [
      {
        id,
        selectorHint,
        bounds: {
          x: bounds.x,
          y: bounds.y,
          width: bounds.width,
          height: bounds.height,
        },
        comment: boundedString(selection?.comment, MAX_COMMENT_LENGTH),
      },
    ];
  });
}

function normalizeBrowserPageAnnotationEvent(payload) {
  if (
    !payload ||
    typeof payload !== "object" ||
    payload.version !== BROWSER_PAGE_ANNOTATION_VERSION ||
    !isPositiveSafeInteger(payload.generation)
  ) {
    return null;
  }

  const url = boundedString(payload.url, MAX_URL_LENGTH);
  if (url === null) {
    return null;
  }

  if (payload.type === "ready") {
    return {
      version: BROWSER_PAGE_ANNOTATION_VERSION,
      type: "ready",
      generation: payload.generation,
      url,
    };
  }

  if (payload.type === "cancelled") {
    return {
      version: BROWSER_PAGE_ANNOTATION_VERSION,
      type: "cancelled",
      generation: payload.generation,
      url,
    };
  }

  if (payload.type === "error") {
    const code = boundedString(payload.code, MAX_ERROR_CODE_LENGTH);
    if (code === null || !code) {
      return null;
    }
    return {
      version: BROWSER_PAGE_ANNOTATION_VERSION,
      type: "error",
      generation: payload.generation,
      url,
      code,
    };
  }

  if (payload.type !== "editing" && payload.type !== "selected") {
    return null;
  }
  const element = normalizeElementDescriptor(payload.element);
  const selectionId = boundedString(
    payload.selectionId,
    MAX_SELECTION_ID_LENGTH,
  );
  const selectorHint = boundedString(
    payload.selectorHint,
    MAX_SELECTOR_HINT_LENGTH,
  );
  if (!element || !selectionId || !selectorHint) {
    return null;
  }
  if (
    payload.type === "selected" &&
    payload.action !== "prompt" &&
    payload.action !== "send"
  ) {
    return null;
  }
  return {
    version: BROWSER_PAGE_ANNOTATION_VERSION,
    type: payload.type,
    generation: payload.generation,
    url,
    selectionId,
    selectorHint,
    element,
    ...(payload.type === "selected"
      ? {
          action: payload.action,
          comment:
            optionalBoundedString(payload.comment, MAX_COMMENT_LENGTH) ?? "",
        }
      : {}),
  };
}

function normalizeSelectionIds(value) {
  if (!Array.isArray(value)) {
    return [];
  }
  return value
    .slice(0, 8)
    .map((selectionId) => boundedString(selectionId, MAX_SELECTION_ID_LENGTH))
    .filter(Boolean);
}

function resolveBrowserPageAnnotationEvent({
  event,
  payload,
  findTabByWebContents,
}) {
  if (
    !event ||
    !event.sender ||
    !isTopFrameSender(event) ||
    typeof findTabByWebContents !== "function"
  ) {
    return null;
  }
  const owner = findTabByWebContents(event.sender);
  if (!owner?.panel || !owner?.tab) {
    return null;
  }
  const annotationEvent = normalizeBrowserPageAnnotationEvent(payload);
  if (
    !annotationEvent ||
    annotationEvent.generation !== owner.tab.annotationGeneration ||
    !owner.tab.annotationEnabled
  ) {
    return null;
  }
  return {
    panel: owner.panel,
    tab: owner.tab,
    annotationEvent,
  };
}

function isTopFrameSender(event) {
  const senderFrame = event.senderFrame;
  if (!senderFrame) {
    return false;
  }
  try {
    return senderFrame.top === senderFrame;
  } catch {
    return false;
  }
}

function normalizeElementDescriptor(element) {
  if (!element || typeof element !== "object") {
    return null;
  }
  const tag = boundedString(element.tag, MAX_NAME_LENGTH);
  const rect = normalizeRect(element.rect);
  if (tag === null || !tag || !rect) {
    return null;
  }
  return {
    tag: tag.toLowerCase(),
    role: optionalBoundedString(element.role, MAX_NAME_LENGTH),
    name: optionalBoundedString(element.name, MAX_NAME_LENGTH),
    text: optionalBoundedString(element.text, MAX_TEXT_LENGTH),
    attributes: normalizeAttributes(element.attributes),
    rect,
  };
}

function normalizeAttributes(attributes) {
  if (
    !attributes ||
    typeof attributes !== "object" ||
    Array.isArray(attributes)
  ) {
    return {};
  }
  const normalized = {};
  for (const name of ALLOWED_ATTRIBUTES) {
    if (!(name in attributes)) {
      continue;
    }
    const value = boundedString(attributes[name], MAX_ATTRIBUTE_LENGTH);
    if (value !== null) {
      normalized[name] = value;
    }
  }
  return normalized;
}

function normalizeRect(rect) {
  if (!rect || typeof rect !== "object") {
    return null;
  }
  const normalized = {};
  for (const key of ["x", "y", "width", "height"]) {
    const value = Number(rect[key]);
    if (!Number.isFinite(value)) {
      return null;
    }
    normalized[key] = Math.max(
      key === "width" || key === "height" ? 0 : -MAX_RECT_COORDINATE,
      Math.min(MAX_RECT_COORDINATE, value),
    );
  }
  return normalized;
}

function optionalBoundedString(value, maxLength) {
  if (value === null || value === undefined) {
    return null;
  }
  return boundedString(value, maxLength);
}

function boundedString(value, maxLength) {
  if (typeof value !== "string") {
    return null;
  }
  return value.slice(0, maxLength);
}

function isPositiveSafeInteger(value) {
  return Number.isSafeInteger(value) && value > 0;
}

module.exports = {
  BROWSER_ANNOTATION_RENDERER_EVENT_CHANNEL,
  BROWSER_PAGE_ANNOTATION_COMMAND_CHANNEL,
  BROWSER_PAGE_ANNOTATION_EVENT_CHANNEL,
  BROWSER_PAGE_ANNOTATION_VERSION,
  createBrowserPageAnnotationCommand,
  createBrowserPageAnnotationSelectionCommand,
  normalizeBrowserPageAnnotationEvent,
  resolveBrowserPageAnnotationEvent,
};
