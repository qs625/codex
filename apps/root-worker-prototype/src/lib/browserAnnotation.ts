type BrowserAnnotationElement = {
  tag: string;
  role: string | null;
  name: string | null;
  text: string | null;
  attributes: Record<string, string>;
  rect: { x: number; y: number; width: number; height: number };
};

export type BrowserAnnotationSelection = {
  id: string;
  summary: string;
  selectorHint: string;
  role: string | null;
  bounds: BrowserAnnotationElement["rect"];
};

export type BrowserDomAnnotationSource = {
  type: "browser_dom";
  browserTabId: string;
  annotationSessionId: string;
  page: {
    url: string;
    title: string;
  };
};

export type AppDomAnnotationSource = {
  type: "app_dom";
  surface: "morpheus_app";
};

export type AppDomAnnotationSelection = {
  id: string;
  ordinal: number;
  summary: string;
  comment: string;
  descriptor: import("./appDomAnnotation").AppDomAnnotationDescriptor;
};

type ConversationAnnotationDraftBase = {
  version: 1;
  revision: number;
  id: string;
  threadId: string;
  comment: string;
  createdAtMs: number;
};

export type BrowserAnnotationDraft = ConversationAnnotationDraftBase & {
  source: BrowserDomAnnotationSource;
  selections: BrowserAnnotationSelection[];
};

export type AppDomAnnotationDraft = ConversationAnnotationDraftBase & {
  source: AppDomAnnotationSource;
  selections: AppDomAnnotationSelection[];
};

export type ConversationAnnotationDraft =
  | BrowserAnnotationDraft
  | AppDomAnnotationDraft;

export type BrowserAnnotationKey = {
  annotationSessionId: string;
  browserTabId: string;
  threadId: string;
};

export function nextBrowserAnnotationMode({
  enabled,
  pending,
}: {
  enabled: boolean;
  pending: boolean;
}) {
  return !(enabled || pending);
}

export function browserAnnotationTeardownTabIds(
  enabledTabIds: Iterable<string>,
  pendingTabIds: Iterable<string>,
) {
  return [...new Set([...enabledTabIds, ...pendingTabIds])];
}

export function browserAnnotationEventMatchesGeneration({
  enabledGeneration,
  eventGeneration,
  eventType,
  requestGeneration,
}: {
  enabledGeneration: number | null;
  eventGeneration: number;
  eventType: "ready" | "editing" | "selected" | "cancelled" | "error";
  requestGeneration: number | null;
}) {
  const terminal = eventType === "cancelled" || eventType === "error";
  if (requestGeneration !== null) {
    return terminal
      ? eventGeneration >= requestGeneration
      : eventGeneration === requestGeneration;
  }
  if (eventType === "ready" || enabledGeneration === null) {
    return false;
  }
  return terminal
    ? eventGeneration >= enabledGeneration
    : eventGeneration === enabledGeneration;
}

export type BrowserAnnotationSelectedEvent = {
  version: 1;
  type: "editing" | "selected";
  generation: number;
  url: string;
  selectionId: string;
  action?: "prompt" | "send";
  comment?: string;
  element: BrowserAnnotationElement;
};

export function browserAnnotationKey(key: BrowserAnnotationKey) {
  return [key.threadId, key.browserTabId, key.annotationSessionId].join(
    "\u001f",
  );
}

export function browserAnnotationBatchId(
  key: BrowserAnnotationKey,
  firstSelectionId: string,
) {
  return [
    key.threadId,
    key.browserTabId,
    key.annotationSessionId,
    firstSelectionId,
  ].join("\u001f");
}

export function upsertConversationAnnotationDraft(
  annotations: ConversationAnnotationDraft[],
  annotation: ConversationAnnotationDraft,
) {
  const existingIndex = annotations.findIndex(
    (candidate) => candidate.id === annotation.id,
  );
  if (existingIndex < 0) {
    return [...annotations, annotation];
  }
  const next = [...annotations];
  next[existingIndex] = annotation;
  return next;
}

export const upsertBrowserAnnotationDraft = upsertConversationAnnotationDraft;

export function browserAnnotationSelectionFromEvent(
  event: BrowserAnnotationSelectedEvent,
  id = event.selectionId,
): BrowserAnnotationSelection {
  return {
    id,
    summary: browserAnnotationElementSummary(event.element),
    selectorHint: browserAnnotationSelectorHint(event.element),
    role: event.element.role,
    bounds: event.element.rect,
  };
}

export function browserAnnotationElementSummary(
  element: BrowserAnnotationElement,
) {
  return (
    element.name ||
    element.attributes["aria-label"] ||
    element.text ||
    `<${element.tag}>`
  ).slice(0, 160);
}

function browserAnnotationSelectorHint(element: BrowserAnnotationElement) {
  return [
    element.tag,
    element.attributes.id ? `#${element.attributes.id}` : "",
    element.attributes.class
      ? `.${element.attributes.class
          .split(/\s+/)
          .filter(Boolean)
          .slice(0, 2)
          .join(".")}`
      : "",
  ]
    .join("")
    .slice(0, 300);
}
