import { useCallback, useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n/react";
import { en as browserEnglish } from "../i18n/catalogs/browser";

class AnnotationPreloadError extends Error {
  constructor() { super(browserEnglish.preloadUnavailable); }
}

type AnnotationError = { raw: string } | {
  key: "editorRecoveryFailed" | "preloadNotReady" | "chooseThread" | "cleanupSuperseded"
    | "addedCleanupFailed" | "sentCleanupFailed" | "draftRestoreFailed" | "annotationUnavailable"
    | "actionFailed" | "preloadUnavailable";
  detail?: string | { key: "preloadUnavailable" };
};

import {
  browserAnnotationCollectionRestoreState,
  browserAnnotationCollectionSelections,
  browserAnnotationSelectionSyncState,
  browserAnnotationBatchId,
  browserAnnotationDeliveryKey,
  browserAnnotationDeliveryWasReopened,
  browserAnnotationDraftDeliveryKeys,
  browserAnnotationEventMatchesGeneration,
  browserAnnotationSelectionFromEvent,
  browserAnnotationTeardownTabIds,
  browserAnnotationVisibleSelectionCount,
  browserAnnotationVisibleSelections,
  continueBrowserAnnotationDraft,
  nextBrowserAnnotationMode,
  latestBrowserAnnotationDraft,
  type BrowserAnnotationDraft,
  type BrowserAnnotationSelection,
} from "../lib/browserAnnotation";

type BrowserAnnotationApi = Pick<
  Window["codexDesktop"],
  | "setBrowserAnnotationMode"
  | "setBrowserAnnotationSelections"
  | "subscribeBrowserAnnotation"
>;

type BrowserAnnotationEventPayload = Parameters<
  Parameters<BrowserAnnotationApi["subscribeBrowserAnnotation"]>[0]
>[0];

type BrowserAnnotationTab = {
  id: string;
  url: string | null;
  title: string | null;
};

export function useBrowserAnnotationController({
  activeRelatedThreadId,
  activeTab,
  browserSurfaceId,
  draftBrowserAnnotations,
  formatError,
  getBrowserApi,
  onAddBrowserAnnotationToPrompt,
  onSendBrowserAnnotation,
  reopenAnnotationRequest,
}: {
  activeRelatedThreadId: string | null;
  activeTab: BrowserAnnotationTab | null;
  browserSurfaceId: string;
  draftBrowserAnnotations: BrowserAnnotationDraft[];
  formatError: (error: unknown) => string;
  getBrowserApi: () => BrowserAnnotationApi | null;
  onAddBrowserAnnotationToPrompt?: (
    draft: BrowserAnnotationDraft,
  ) => void | Promise<void>;
  onSendBrowserAnnotation?: (draft: BrowserAnnotationDraft) => Promise<void>;
  reopenAnnotationRequest?: {
    annotation: BrowserAnnotationDraft;
    token: number;
  } | null;
}) {
  const [enabledTabIds, setEnabledTabIds] = useState<Set<string>>(
    () => new Set(),
  );
  const enabledTabIdsRef = useRef<Set<string>>(new Set());
  const modeRequestRef = useRef(
    new Map<
      string,
      {
        enabled: boolean;
        generation: number | null;
        pendingEvents: BrowserAnnotationEventPayload[];
        timer: ReturnType<typeof setTimeout> | null;
      }
    >(),
  );
  const enabledGenerationRef = useRef(new Map<string, number>());
  const eventHandlerRef = useRef<
    (payload: BrowserAnnotationEventPayload) => void
  >(() => {});
  const lastTabIdRef = useRef<string | null>(null);
  const [session, setSession] = useState<{
    threadId: string;
    browserTabId: string;
    generation: number;
    previewSelectionId: string | null;
    selections: BrowserAnnotationSelection[];
  } | null>(null);
  const deliveryRef = useRef(new Set<string>());
  const deliveredRef = useRef(new Set<string>());
  const deliveryEpochRef = useRef(new Map<string, number>());
  const reopenedDraftByDeliveryKeyRef = useRef(
    new Map<string, BrowserAnnotationDraft>(),
  );
  const acceptedDraftIdsRef = useRef(new Set<string>());
  const { t } = useI18n("browser");
  const [errorState, setError] = useState<AnnotationError | null>(null);
  const error = errorState && ("raw" in errorState ? errorState.raw
    : t(errorState.key, { detail: typeof errorState.detail === "object"
      ? t(errorState.detail.key) : errorState.detail ?? "" }));
  const errorDetail = (cause: unknown): NonNullable<Exclude<AnnotationError, { raw: string }>["detail"]> =>
    cause instanceof AnnotationPreloadError ? { key: "preloadUnavailable" } : formatError(cause);

  const enabled = activeTab ? enabledTabIds.has(activeTab.id) : false;
  const activeSession =
    session?.threadId === activeRelatedThreadId &&
    session.browserTabId === activeTab?.id
      ? session
      : null;
  enabledTabIdsRef.current = enabledTabIds;
  const activeDraft = latestBrowserAnnotationDraft(
    draftBrowserAnnotations.filter(
      (draft) => !acceptedDraftIdsRef.current.has(draft.id),
    ),
    activeRelatedThreadId,
    activeTab?.id ?? null,
  );
  const annotationsWithDraft = useCallback(
    (draft: BrowserAnnotationDraft) => [
      ...draftBrowserAnnotations.filter(
        (annotation) => annotation.id !== draft.id,
      ),
      draft,
    ],
    [draftBrowserAnnotations],
  );
  const collectionRestoreState = useCallback(
    (previewDraft: BrowserAnnotationDraft | null = null) =>
      browserAnnotationCollectionRestoreState(
        previewDraft ? annotationsWithDraft(previewDraft) : draftBrowserAnnotations,
        activeRelatedThreadId,
        activeTab?.id ?? null,
        previewDraft,
      ),
    [
      activeRelatedThreadId,
      activeTab?.id,
      annotationsWithDraft,
      draftBrowserAnnotations,
    ],
  );
  const collectionSelections = useCallback(
    (previewDraft: BrowserAnnotationDraft | null = null) =>
      browserAnnotationCollectionSelections(
        previewDraft ? annotationsWithDraft(previewDraft) : draftBrowserAnnotations,
        activeRelatedThreadId,
        activeTab?.id ?? null,
      ),
    [
      activeRelatedThreadId,
      activeTab?.id,
      annotationsWithDraft,
      draftBrowserAnnotations,
    ],
  );

  const clearModeRequest = useCallback((tabId: string) => {
    const request = modeRequestRef.current.get(tabId);
    if (request?.timer) {
      clearTimeout(request.timer);
    }
    modeRequestRef.current.delete(tabId);
  }, []);

  const removeEnabledTab = useCallback((tabId: string) => {
    setEnabledTabIds((current) => {
      if (!current.has(tabId)) {
        return current;
      }
      const next = new Set(current);
      next.delete(tabId);
      return next;
    });
  }, []);

  const clearTabAnnotationState = useCallback((tabId: string) => {
    clearModeRequest(tabId);
    enabledGenerationRef.current.delete(tabId);
    removeEnabledTab(tabId);
    setSession(null);
  }, [clearModeRequest, removeEnabledTab]);

  // Delivery bookkeeping is keyed by `<tabId>:<generation>[:<selectionId>]`
  // (or by a draft id that embeds `\u001f<tabId>\u001f`); dropping a tab's
  // entries keeps the three ref maps from growing for the whole session.
  const forgetTabDeliveryState = useCallback((tabId: string) => {
    const prefix = `${tabId}:`;
    for (const key of deliveredRef.current) {
      if (key.startsWith(prefix)) deliveredRef.current.delete(key);
    }
    for (const key of deliveryEpochRef.current.keys()) {
      if (key.startsWith(prefix)) deliveryEpochRef.current.delete(key);
    }
    for (const key of reopenedDraftByDeliveryKeyRef.current.keys()) {
      if (key.startsWith(prefix)) reopenedDraftByDeliveryKeyRef.current.delete(key);
    }
    const draftMarker = `\u001f${tabId}\u001f`;
    for (const id of acceptedDraftIdsRef.current) {
      if (id.includes(draftMarker)) acceptedDraftIdsRef.current.delete(id);
    }
  }, []);

  const clearTabAnnotationStateAndDelivery = useCallback(
    (tabId: string) => {
      clearTabAnnotationState(tabId);
      forgetTabDeliveryState(tabId);
    },
    [clearTabAnnotationState, forgetTabDeliveryState],
  );

  const restoreEditor = useCallback(
    (
      tabId: string,
      selectionId: string,
      restoreError: unknown,
      draft?: BrowserAnnotationDraft,
    ) => {
      const message = formatError(restoreError);
      const acceptedState = collectionRestoreState();
      const editorState = draft
        ? collectionRestoreState(draft)
        : {
            ...acceptedState,
            retainedSelectionIds: [
              ...acceptedState.retainedSelectionIds,
              selectionId,
            ],
            previewSelectionId: selectionId,
          };
      void getBrowserApi()
        ?.setBrowserAnnotationSelections?.({
          surfaceId: browserSurfaceId,
          tabId,
          ...editorState,
          acceptedSelectionIds: acceptedState.acceptedSelectionIds,
          error: message,
        })
        .catch((ackError) => {
          setError(
            { key: "editorRecoveryFailed", detail: errorDetail(ackError) },
          );
        });
    },
    [collectionRestoreState],
  );

  const setMode = useCallback(
    async (tabId: string, nextEnabled: boolean) => {
      const browserApi = getBrowserApi();
      if (!browserApi?.setBrowserAnnotationMode) {
        throw new AnnotationPreloadError();
      }
      clearModeRequest(tabId);
      const request = {
        enabled: nextEnabled,
        generation: null as number | null,
        pendingEvents: [] as BrowserAnnotationEventPayload[],
        timer: null as ReturnType<typeof setTimeout> | null,
      };
      modeRequestRef.current.set(tabId, request);
      try {
        const result = await browserApi.setBrowserAnnotationMode({
          enabled: nextEnabled,
          surfaceId: browserSurfaceId,
          tabId,
        });
        if (modeRequestRef.current.get(tabId) !== request) {
          return;
        }
        request.generation = result.generation;
        const pendingEvents = request.pendingEvents.splice(0);
        for (const pendingEvent of pendingEvents) {
          eventHandlerRef.current(pendingEvent);
        }
      } catch (modeError) {
        if (modeRequestRef.current.get(tabId) !== request) {
          return;
        }
        clearModeRequest(tabId);
        throw modeError;
      }
      if (modeRequestRef.current.get(tabId) !== request) {
        return;
      }
      if (nextEnabled) {
        const timer = setTimeout(() => {
          if (modeRequestRef.current.get(tabId) !== request) {
            return;
          }
          clearModeRequest(tabId);
          removeEnabledTab(tabId);
          if (lastTabIdRef.current === tabId) {
            setSession(null);
            setError({ key: "preloadNotReady" });
          }
          void browserApi
            .setBrowserAnnotationMode({
              enabled: false,
              surfaceId: browserSurfaceId,
              tabId,
            })
            .catch(() => {});
        }, 1_500);
        request.timer = timer;
        return;
      }
      clearModeRequest(tabId);
      enabledGenerationRef.current.delete(tabId);
      forgetTabDeliveryState(tabId);
      removeEnabledTab(tabId);
      setSession(null);
    },
    [clearModeRequest, forgetTabDeliveryState, removeEnabledTab],
  );

  const handleEvent = useCallback(
    (payload: BrowserAnnotationEventPayload) => {
      if (!activeTab || payload.tabId !== activeTab.id) {
        return;
      }
      const request = modeRequestRef.current.get(payload.tabId);
      if (request && request.generation === null) {
        if (request.pendingEvents.length >= 8) {
          request.pendingEvents.shift();
        }
        request.pendingEvents.push(payload);
        return;
      }
      const enabledGeneration =
        enabledGenerationRef.current.get(payload.tabId) ?? null;
      if (
        !browserAnnotationEventMatchesGeneration({
          enabledGeneration,
          eventGeneration: payload.event.generation,
          eventType: payload.event.type,
          requestGeneration: request?.generation ?? null,
        })
      ) {
        return;
      }
      if (
        payload.event.type === "editing" ||
        payload.event.type === "selected"
      ) {
        const annotationSessionId = `${payload.tabId}:${payload.event.generation}`;
        const selection = browserAnnotationSelectionFromEvent(payload.event);
        const threadId = activeRelatedThreadId;
        if (!threadId) {
          if (payload.event.type === "selected") {
            restoreEditor(
              payload.tabId,
              selection.id,
              "Choose a thread before confirming this annotation.",
            );
          } else {
            setError({ key: "chooseThread" });
          }
          return;
        }
        const draftId = browserAnnotationBatchId(
          {
            threadId,
            browserTabId: payload.tabId,
            annotationSessionId,
          },
          selection.id,
        );
        if (payload.event.type === "editing") {
          const acceptedSelections = collectionSelections();
          setSession({
            threadId,
            browserTabId: payload.tabId,
            generation: payload.event.generation,
            previewSelectionId: selection.id,
            selections: browserAnnotationVisibleSelections(
              acceptedSelections,
              selection,
            ),
          });
          setError(null);
          return;
        }
        const newDraft: BrowserAnnotationDraft = {
          version: 1,
          revision:
            (draftBrowserAnnotations.find(
              (annotation) => annotation.id === draftId,
            )?.revision ?? 0) + 1,
          id: draftId,
          threadId,
          source: {
            type: "browser_dom",
            browserTabId: payload.tabId,
            annotationSessionId,
            page: {
              url: (activeTab.url ?? "").slice(0, 2_048),
              title: (activeTab.title ?? "").slice(0, 256),
            },
          },
          selections: [selection],
          comment: payload.event.comment.trim().slice(0, 1_200),
          createdAtMs: Date.now(),
        };
        const draft = continueBrowserAnnotationDraft({
          currentDraft: newDraft,
          fallbackDraft: activeDraft,
          selection,
          comment: newDraft.comment,
          createdAtMs: newDraft.createdAtMs,
        });
        if (payload.event.action === "prompt") {
          if (!onAddBrowserAnnotationToPrompt) {
            restoreEditor(
              payload.tabId,
              selection.id,
              "Conversation composer is unavailable.",
              draft,
            );
            return;
          }
          const deliveryKey = browserAnnotationDeliveryKey(
            annotationSessionId,
            payload.event.selectionId,
          );
          if (
            deliveryRef.current.has(deliveryKey) ||
            deliveredRef.current.has(deliveryKey)
          ) {
            return;
          }
          deliveryRef.current.add(deliveryKey);
          const deliveryEpoch = deliveryEpochRef.current.get(deliveryKey) ?? 0;
          acceptedDraftIdsRef.current.add(draft.id);
          void Promise.resolve()
            .then(() => onAddBrowserAnnotationToPrompt(draft))
            .then(
              () => {
                const browserApi = getBrowserApi();
                if (!browserApi?.setBrowserAnnotationSelections) {
                  throw new AnnotationPreloadError();
                }
                return browserApi
                  .setBrowserAnnotationSelections({
                    surfaceId: browserSurfaceId,
                    tabId: payload.tabId,
                    ...collectionRestoreState(draft),
                    previewSelectionId: null,
                    error: null,
                  })
                  .then(() => {
                    deliveryRef.current.delete(deliveryKey);
                    const currentEpoch =
                      deliveryEpochRef.current.get(deliveryKey) ?? 0;
                    if (
                      browserAnnotationDeliveryWasReopened(
                        deliveryEpoch,
                        currentEpoch,
                      )
                    ) {
                      const reopenedDraft =
                        reopenedDraftByDeliveryKeyRef.current.get(deliveryKey);
                      if (reopenedDraft) {
                        return browserApi.setBrowserAnnotationSelections({
                          surfaceId: browserSurfaceId,
                          tabId: payload.tabId,
                          ...browserAnnotationCollectionRestoreState(
                            annotationsWithDraft(reopenedDraft),
                            activeRelatedThreadId,
                            payload.tabId,
                            reopenedDraft,
                          ),
                        });
                      }
                      return;
                    }
                    deliveredRef.current.add(deliveryKey);
                    reopenedDraftByDeliveryKeyRef.current.delete(deliveryKey);
                    setSession({
                      threadId,
                      browserTabId: payload.tabId,
                      generation: payload.event.generation,
                      previewSelectionId: null,
                      selections: collectionSelections(draft),
                    });
                    setError(null);
                  });
              },
              (promptError) => {
                deliveryRef.current.delete(deliveryKey);
                acceptedDraftIdsRef.current.delete(draft.id);
                restoreEditor(payload.tabId, selection.id, promptError, draft);
              },
            )
            .catch((cleanupError) => {
              deliveryRef.current.delete(deliveryKey);
              const currentEpoch =
                deliveryEpochRef.current.get(deliveryKey) ?? 0;
              if (
                browserAnnotationDeliveryWasReopened(
                  deliveryEpoch,
                  currentEpoch,
                )
              ) {
                setError(
                  { key: "cleanupSuperseded", detail: errorDetail(cleanupError) },
                );
                return;
              }
              deliveredRef.current.add(deliveryKey);
              reopenedDraftByDeliveryKeyRef.current.delete(deliveryKey);
              setSession(null);
              setError(
                { key: "addedCleanupFailed", detail: errorDetail(cleanupError) },
              );
            });
          return;
        }
        if (!onSendBrowserAnnotation) {
          restoreEditor(
            payload.tabId,
            selection.id,
            "Thread submission is unavailable.",
            draft,
          );
          return;
        }
        const deliveryKey = browserAnnotationDeliveryKey(
          annotationSessionId,
          payload.event.selectionId,
        );
        if (
          deliveryRef.current.has(deliveryKey) ||
          deliveredRef.current.has(deliveryKey)
        ) {
          return;
        }
        deliveryRef.current.add(deliveryKey);
        void Promise.resolve()
          .then(() => onSendBrowserAnnotation(draft))
          .then(
            () => {
              deliveryRef.current.delete(deliveryKey);
              deliveredRef.current.add(deliveryKey);
              setSession(null);
              setError(null);
              void setMode(payload.tabId, false).catch((cleanupError) => {
                setError(
                  { key: "sentCleanupFailed", detail: errorDetail(cleanupError) },
                );
              });
            },
            (sendError) => {
              deliveryRef.current.delete(deliveryKey);
              restoreEditor(payload.tabId, selection.id, sendError, draft);
            },
          );
      } else if (payload.event.type === "ready") {
        if (request?.enabled !== true) {
          return;
        }
        clearModeRequest(payload.tabId);
        enabledGenerationRef.current.set(
          payload.tabId,
          payload.event.generation,
        );
        setEnabledTabIds((current) => {
          const next = new Set(current);
          next.add(payload.tabId);
          return next;
        });
        const restoredSelections = browserAnnotationCollectionSelections(
          draftBrowserAnnotations,
          activeRelatedThreadId,
          payload.tabId,
        );
        setSession(
          activeRelatedThreadId
            ? {
                threadId: activeRelatedThreadId,
                browserTabId: payload.tabId,
                generation: payload.event.generation,
                previewSelectionId: null,
                selections: restoredSelections,
              }
            : null,
        );
        void getBrowserApi()
          ?.setBrowserAnnotationSelections?.({
            surfaceId: browserSurfaceId,
            tabId: payload.tabId,
            ...browserAnnotationCollectionRestoreState(
              draftBrowserAnnotations,
              activeRelatedThreadId,
              payload.tabId,
            ),
          })
          .catch((restoreError) => {
            setError({ key: "draftRestoreFailed", detail: errorDetail(restoreError) });
          });
      } else if (payload.event.type === "cancelled") {
        clearTabAnnotationStateAndDelivery(payload.tabId);
      } else if (payload.event.type === "error") {
        clearTabAnnotationStateAndDelivery(payload.tabId);
        setError({ key: "annotationUnavailable", detail: payload.event.code });
      }
    },
    [
      activeRelatedThreadId,
      activeTab,
      clearModeRequest,
      onAddBrowserAnnotationToPrompt,
      onSendBrowserAnnotation,
      activeDraft,
      annotationsWithDraft,
      collectionSelections,
      clearTabAnnotationStateAndDelivery,
      draftBrowserAnnotations,
      removeEnabledTab,
      restoreEditor,
      setMode,
    ],
  );
  eventHandlerRef.current = handleEvent;

  useEffect(() => {
    const browserApi = getBrowserApi();
    const unsubscribe = browserApi?.subscribeBrowserAnnotation?.(handleEvent);
    return () => unsubscribe?.();
  }, [handleEvent]);

  useEffect(() => {
    const activeGeneration = activeTab
      ? (enabledGenerationRef.current.get(activeTab.id) ?? null)
      : null;
    const previewSelectionId =
      enabled &&
      activeSession &&
      activeGeneration === activeSession.generation
        ? activeSession.previewSelectionId
        : null;
    const previewDeliveryPending =
      activeTab &&
      activeGeneration &&
      previewSelectionId
        ? deliveryRef.current.has(
            browserAnnotationDeliveryKey(
              `${activeTab.id}:${activeGeneration}`,
              previewSelectionId,
            ),
          )
        : false;
    const acceptedSelections = collectionSelections();
    setSession((current) => {
      if (!enabled || !activeRelatedThreadId || !activeTab || !activeGeneration) {
        return null;
      }
      const currentMatches =
        current?.threadId === activeRelatedThreadId &&
        current.browserTabId === activeTab.id &&
        current.generation === activeGeneration;
      const nextPreviewSelectionId = currentMatches
        ? current.previewSelectionId
        : null;
      const previewSelection = nextPreviewSelectionId
        ? (current?.selections.find(
            (selection) => selection.id === nextPreviewSelectionId,
          ) ?? null)
        : null;
      const selections = browserAnnotationVisibleSelections(
        acceptedSelections,
        previewSelection,
      );
      if (currentMatches && previewDeliveryPending) {
        return current;
      }
      if (
        currentMatches &&
        current.selections.length === selections.length &&
        current.selections.every(
          (selection, index) => selection.id === selections[index]?.id,
        )
      ) {
        return current;
      }
      return {
        threadId: activeRelatedThreadId,
        browserTabId: activeTab.id,
        generation: activeGeneration,
        previewSelectionId: nextPreviewSelectionId,
        selections,
      };
    });
    if (activeTab && !previewDeliveryPending) {
      const collectionState = browserAnnotationCollectionRestoreState(
        enabled ? draftBrowserAnnotations : [],
        activeRelatedThreadId,
        activeTab.id,
      );
      void getBrowserApi()
        ?.setBrowserAnnotationSelections?.({
          surfaceId: browserSurfaceId,
          tabId: activeTab.id,
          ...browserAnnotationSelectionSyncState(
            collectionState,
            previewSelectionId,
          ),
        })
        .catch(() => {});
    }
  }, [
    activeRelatedThreadId,
    activeTab?.id,
    activeTab?.url,
    draftBrowserAnnotations,
    collectionSelections,
    enabled,
    session,
  ]);

  useEffect(() => {
    const currentTabId = activeTab?.id ?? null;
    const previousTabId = lastTabIdRef.current;
    lastTabIdRef.current = currentTabId;
    if (
      !previousTabId ||
      previousTabId === currentTabId ||
      (!enabledTabIdsRef.current.has(previousTabId) &&
        !modeRequestRef.current.has(previousTabId))
    ) {
      return;
    }
    clearModeRequest(previousTabId);
    enabledGenerationRef.current.delete(previousTabId);
    removeEnabledTab(previousTabId);
    setSession(null);
    void getBrowserApi()
      ?.setBrowserAnnotationMode?.({
        enabled: false,
        surfaceId: browserSurfaceId,
        tabId: previousTabId,
      })
      .catch(() => {});
  }, [activeTab?.id, clearModeRequest, removeEnabledTab]);

  useEffect(
    () => () => {
      for (const tabId of browserAnnotationTeardownTabIds(
        enabledTabIdsRef.current,
        modeRequestRef.current.keys(),
      )) {
        clearModeRequest(tabId);
        enabledGenerationRef.current.delete(tabId);
        void getBrowserApi()
          ?.setBrowserAnnotationMode?.({
            enabled: false,
            surfaceId: browserSurfaceId,
            tabId,
          })
          .catch(() => {});
      }
    },
    [clearModeRequest],
  );

  useEffect(() => {
    const annotation = reopenAnnotationRequest?.annotation;
    if (
      !annotation ||
      !activeTab ||
      annotation.source.browserTabId !== activeTab.id ||
      annotation.threadId !== activeRelatedThreadId
    ) {
      return;
    }
    acceptedDraftIdsRef.current.delete(annotation.id);
    for (const deliveryKey of browserAnnotationDraftDeliveryKeys(annotation)) {
      deliveredRef.current.delete(deliveryKey);
      deliveryEpochRef.current.set(
        deliveryKey,
        (deliveryEpochRef.current.get(deliveryKey) ?? 0) + 1,
      );
      reopenedDraftByDeliveryKeyRef.current.set(deliveryKey, annotation);
    }
    setSession({
      threadId: annotation.threadId,
      browserTabId: annotation.source.browserTabId,
      generation:
        enabledGenerationRef.current.get(annotation.source.browserTabId) ?? 0,
      previewSelectionId: annotation.selections.at(-1)?.id ?? null,
      selections: collectionSelections(annotation),
    });
    setError(null);
    if (enabled) {
      void getBrowserApi()
        ?.setBrowserAnnotationSelections?.({
          surfaceId: browserSurfaceId,
          tabId: activeTab.id,
          ...browserAnnotationCollectionRestoreState(
            annotationsWithDraft(annotation),
            activeRelatedThreadId,
            activeTab.id,
            annotation,
          ),
        })
        .catch((restoreError) => {
          setError(
            { key: "draftRestoreFailed", detail: errorDetail(restoreError) },
          );
        });
    }
  }, [
    reopenAnnotationRequest?.token,
    activeRelatedThreadId,
    activeTab?.id,
    annotationsWithDraft,
    collectionSelections,
  ]);

  const toggle = async () => {
    if (!activeTab) {
      return;
    }
    setError(null);
    try {
      await setMode(
        activeTab.id,
        nextBrowserAnnotationMode({
          enabled,
          pending: modeRequestRef.current.has(activeTab.id),
        }),
      );
    } catch (toggleError) {
      setError(toggleError instanceof AnnotationPreloadError ? { key: "preloadUnavailable" }
        : toggleError instanceof Error && toggleError.message || typeof toggleError === "string" && toggleError
          ? { raw: formatError(toggleError) } : { key: "actionFailed" });
    }
  };

  return {
    enabled,
    error,
    selectionCount: activeSession
      ? browserAnnotationVisibleSelectionCount(
          activeSession.selections,
          activeSession.previewSelectionId,
        )
      : null,
    toggle,
  };
}
