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

type BrowserDomAnnotationSource = {
  type: "browser_dom";
  browserTabId: string;
  annotationSessionId: string;
  page: {
    url: string;
    title: string;
  };
};

type AppDomAnnotationSource = {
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

function isAppDomAnnotationDraft(
  annotation: ConversationAnnotationDraft,
): annotation is AppDomAnnotationDraft {
  return annotation.source.type === "app_dom";
}

export function latestAppDomAnnotationDraft(
  annotations: readonly ConversationAnnotationDraft[],
  threadId: string | null,
): AppDomAnnotationDraft | null {
  if (!threadId) return null;
  for (let index = annotations.length - 1; index >= 0; index -= 1) {
    const annotation = annotations[index];
    if (
      annotation.threadId === threadId &&
      isAppDomAnnotationDraft(annotation)
    ) {
      return annotation;
    }
  }
  return null;
}

export function latestBrowserAnnotationDraft(
  annotations: readonly BrowserAnnotationDraft[],
  threadId: string | null,
  browserTabId: string | null,
): BrowserAnnotationDraft | null {
  if (!threadId || !browserTabId) return null;
  for (let index = annotations.length - 1; index >= 0; index -= 1) {
    const annotation = annotations[index];
    if (
      annotation.threadId === threadId &&
      annotation.source.browserTabId === browserTabId
    ) {
      return annotation;
    }
  }
  return null;
}

export function browserAnnotationRestoreState(
  draft: BrowserAnnotationDraft | null,
) {
  if (!draft) {
    return {
      retainedSelectionIds: [],
      acceptedSelectionIds: [],
      previewSelectionId: null,
      restoredSelections: [],
    };
  }
  return {
    retainedSelectionIds: draft.selections.map((selection) => selection.id),
    acceptedSelectionIds: draft.selections.map((selection) => selection.id),
    previewSelectionId: draft.selections.at(-1)?.id ?? null,
    restoredSelections: draft.selections.map((selection) => ({
      id: selection.id,
      selectorHint: selection.selectorHint,
      bounds: selection.bounds,
      comment: draft.comment,
    })),
  };
}

export function browserAnnotationCollectionRestoreState(
  annotations: readonly BrowserAnnotationDraft[],
  threadId: string | null,
  browserTabId: string | null,
  previewDraft: BrowserAnnotationDraft | null = null,
) {
  const matching = annotations.filter(
    (annotation) =>
      annotation.threadId === threadId &&
      annotation.source.browserTabId === browserTabId,
  );
  const restoredById = new Map<
    string,
    {
      id: string;
      selectorHint: string;
      bounds: BrowserAnnotationSelection["bounds"];
      comment: string;
    }
  >();
  for (const annotation of matching) {
    for (const selection of annotation.selections) {
      restoredById.set(selection.id, {
        id: selection.id,
        selectorHint: selection.selectorHint,
        bounds: selection.bounds,
        comment: annotation.comment,
      });
    }
  }
  const previewSelectionId = previewDraft?.selections.at(-1)?.id ?? null;
  return {
    retainedSelectionIds: [...restoredById.keys()],
    acceptedSelectionIds: [...restoredById.keys()],
    previewSelectionId,
    restoredSelections: [...restoredById.values()],
  };
}

export function browserAnnotationCollectionSelections(
  annotations: readonly BrowserAnnotationDraft[],
  threadId: string | null,
  browserTabId: string | null,
) {
  const selectionsById = new Map<string, BrowserAnnotationSelection>();
  for (const annotation of annotations) {
    if (
      annotation.threadId !== threadId ||
      annotation.source.browserTabId !== browserTabId
    ) {
      continue;
    }
    for (const selection of annotation.selections) {
      selectionsById.set(selection.id, selection);
    }
  }
  return [...selectionsById.values()];
}

export function browserAnnotationSelectionSyncState(
  collectionState: ReturnType<typeof browserAnnotationCollectionRestoreState>,
  previewSelectionId: string | null,
) {
  return {
    ...collectionState,
    retainedSelectionIds:
      previewSelectionId &&
      !collectionState.retainedSelectionIds.includes(previewSelectionId)
        ? [...collectionState.retainedSelectionIds, previewSelectionId]
        : collectionState.retainedSelectionIds,
    previewSelectionId,
  };
}

export function browserAnnotationVisibleSelectionCount(
  selections: readonly BrowserAnnotationSelection[],
  previewSelectionId: string | null,
) {
  const selectionIds = new Set(
    selections.map((selection) => selection.id),
  );
  if (previewSelectionId) {
    selectionIds.add(previewSelectionId);
  }
  return selectionIds.size;
}

export function browserAnnotationVisibleSelections(
  acceptedSelections: readonly BrowserAnnotationSelection[],
  previewSelection: BrowserAnnotationSelection | null,
) {
  if (!previewSelection) {
    return [...acceptedSelections];
  }
  return [
    ...acceptedSelections.filter(
      (selection) => selection.id !== previewSelection.id,
    ),
    previewSelection,
  ];
}

export function browserAnnotationDeliveryKey(
  annotationSessionId: string,
  selectionId: string,
) {
  return `${annotationSessionId}:${selectionId}`;
}

export function browserAnnotationDraftDeliveryKeys(
  draft: BrowserAnnotationDraft,
) {
  return draft.selections.map((selection) =>
    browserAnnotationDeliveryKey(
      draft.source.annotationSessionId,
      selection.id,
    ),
  );
}

export function browserAnnotationDeliveryWasReopened(
  startedEpoch: number,
  currentEpoch: number,
) {
  return currentEpoch !== startedEpoch;
}

export function continueBrowserAnnotationDraft({
  currentDraft,
  fallbackDraft,
  selection,
  comment,
  createdAtMs,
}: {
  currentDraft: BrowserAnnotationDraft;
  fallbackDraft: BrowserAnnotationDraft | null;
  selection: BrowserAnnotationSelection;
  comment: string;
  createdAtMs: number;
}): BrowserAnnotationDraft {
  if (!fallbackDraft) return currentDraft;
  return {
    ...fallbackDraft,
    revision: fallbackDraft.revision + 1,
    selections: [
      ...fallbackDraft.selections.filter(
        (existing) => existing.id !== selection.id,
      ),
      selection,
    ],
    comment,
    createdAtMs,
  };
}

type BrowserAnnotationKey = {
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

type BrowserAnnotationSelectedEvent = {
  version: 1;
  type: "editing" | "selected";
  generation: number;
  url: string;
  selectionId: string;
  action?: "prompt" | "send";
  comment?: string;
  element: BrowserAnnotationElement;
};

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

export function editConversationAnnotationDraftComment(
  annotations: readonly ConversationAnnotationDraft[],
  annotationId: string,
  comment: string,
) {
  return annotations.map((annotation) =>
    annotation.id === annotationId
      ? {
          ...annotation,
          revision: annotation.revision + 1,
          comment: comment.trim().slice(0, 1_200),
        }
      : annotation,
  );
}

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

function browserAnnotationElementSummary(element: BrowserAnnotationElement) {
  return (
    element.name ||
    element.attributes["aria-label"] ||
    element.text ||
    `<${element.tag}>`
  ).slice(0, 160);
}

function browserAnnotationSelectorHint(element: BrowserAnnotationElement) {
  const tag = /^[a-z][a-z0-9-]*$/i.test(element.tag) ? element.tag : "*";
  const fragments = [
    element.attributes.id
      ? `#${escapeCssIdentifier(element.attributes.id)}`
      : "",
    ...(element.attributes.class ?? "")
      .split(/\s+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((token) => `.${escapeCssIdentifier(token)}`),
  ];
  let selector = tag;
  for (const fragment of fragments) {
    if (selector.length + fragment.length > 300) break;
    selector += fragment;
  }
  return selector;
}

function escapeCssIdentifier(value: string) {
  return Array.from(value, (character, index) => {
    const codePoint = character.codePointAt(0) ?? 0;
    const safe =
      /[a-z0-9_-]/i.test(character) &&
      !(
        /[0-9]/.test(character) &&
        (index === 0 || (index === 1 && value[0] === "-"))
      );
    if (safe && !(value.length === 1 && character === "-")) {
      return character;
    }
    return `\\${codePoint.toString(16)} `;
  }).join("");
}
