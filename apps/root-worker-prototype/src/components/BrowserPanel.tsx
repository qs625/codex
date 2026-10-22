import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import {
  ArrowLeftIcon,
  ArrowRightIcon,
  BrowserIcon,
  CodeIcon,
  OpenIcon,
  PlusIcon,
  RefreshIcon,
  StopIcon,
  XIcon,
} from "./icons";
import { normalizeBrowserUrl } from "../lib/browserUrl";
import {
  browserAnnotationBatchId,
  browserAnnotationEventMatchesGeneration,
  browserAnnotationSelectionFromEvent,
  browserAnnotationTeardownTabIds,
  nextBrowserAnnotationMode,
  type BrowserAnnotationDraft,
  type BrowserAnnotationSelection,
} from "../lib/browserAnnotation";
import {
  deriveRelatedThreadContext,
  type RelatedThreadContext,
} from "../lib/relatedThreadContext";
import type { Thread } from "../types";
import {
  writeWorkspaceObjectDragData,
  type WorkspaceObjectDragPayload,
} from "../lib/workspaceObjectDrag";

type BrowserViewBounds = {
  x: number;
  y: number;
  width: number;
  height: number;
  sequence?: number;
};

export type BrowserPanelTabState = {
  id: string;
  url: string | null;
  title: string | null;
  loading: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  error: string | null;
};

export type BrowserWorkspaceTabDescriptor = Extract<
  WorkspaceObjectDragPayload,
  { kind: "browser" }
>;

type BrowserPanelActiveState = Omit<BrowserPanelTabState, "id">;

type BrowserPanelState = BrowserPanelActiveState & {
  activeTabId: string | null;
  tabs: BrowserPanelTabState[];
};

type BrowserPanelApi = Pick<
  Window["codexDesktop"],
  | "browserGoBack"
  | "browserGoForward"
  | "captureBrowserView"
  | "closeBrowserTab"
  | "createBrowserTab"
  | "hideBrowserView"
  | "navigateBrowserView"
  | "openLink"
  | "reloadBrowserView"
  | "selectBrowserTab"
  | "setBrowserAnnotationMode"
  | "setBrowserAnnotationSelections"
  | "setBrowserViewBounds"
  | "showBrowserView"
  | "stopBrowserView"
  | "subscribeBrowserState"
  | "subscribeBrowserAnnotation"
> &
  Partial<Pick<Window["codexDesktop"], "openBrowserDevTools">>;

type BrowserDevToolsCommandPending = {
  current: boolean;
};

let browserPanelSurfaceCounter = 0;

function nextBrowserPanelSurfaceId() {
  browserPanelSurfaceCounter += 1;
  return `browser-surface-${browserPanelSurfaceCounter}`;
}

const EMPTY_BROWSER_STATE: BrowserPanelState = {
  url: null,
  title: null,
  loading: false,
  canGoBack: false,
  canGoForward: false,
  error: null,
  activeTabId: null,
  tabs: [],
};

function BrowserDevToolsButton({
  disabled,
  onClick,
}: {
  disabled: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className="browser-icon-button"
      aria-label="Open DevTools"
      title="Open DevTools"
      disabled={disabled}
      onClick={onClick}
    >
      <CodeIcon />
    </button>
  );
}

function BrowserStatusRow({
  displayUrl,
  error,
  loading,
}: {
  displayUrl: string;
  error: string | null;
  loading: boolean;
}) {
  return (
    <div className="browser-status-row" role="status">
      <span className={`browser-status-dot ${loading ? "loading" : "idle"}`} />
      <span title={error ?? displayUrl}>
        {error ?? (displayUrl || "Ready")}
      </span>
    </div>
  );
}

export async function runBrowserDevToolsCommand({
  openDevTools,
  onPendingChange,
  pending,
  selectTabForSurface,
  showTab,
  surfaceId,
  tab,
}: {
  openDevTools: (options: {
    surfaceId: string;
    tabId: string;
  }) => Promise<BrowserPanelState>;
  onPendingChange: (pending: boolean) => void;
  pending: BrowserDevToolsCommandPending;
  selectTabForSurface: () => Promise<void>;
  showTab: (tab: BrowserPanelTabState) => Promise<void>;
  surfaceId: string;
  tab: BrowserPanelTabState;
}) {
  if (pending.current) {
    return null;
  }
  pending.current = true;
  onPendingChange(true);
  try {
    await selectTabForSurface();
    await showTab(tab);
    return await openDevTools({ surfaceId, tabId: tab.id });
  } finally {
    pending.current = false;
    onPendingChange(false);
  }
}

export function resolveBrowserPanelTabSelection({
  tabs,
  activeTabId,
  activeBrowserTabId = null,
  managerSelectedBrowserTabId = null,
  isManagerVariant,
  detachedBrowserTabIds = [],
}: {
  tabs: BrowserPanelTabState[];
  activeTabId: string | null;
  activeBrowserTabId?: string | null;
  managerSelectedBrowserTabId?: string | null;
  isManagerVariant: boolean;
  detachedBrowserTabIds?: string[];
}) {
  const {
    renderedTabs,
    surfaceActiveTab,
    managerHasDetachedTabs,
    managerActiveTabDetached,
  } = selectBrowserPanelTabs({
    tabs,
    activeTabId,
    activeBrowserTabId,
    managerSelectedBrowserTabId,
    isManagerVariant,
    detachedBrowserTabIds,
  });
  return {
    renderedTabs,
    activeTab: surfaceActiveTab,
    managerHasDetachedTabs,
    managerActiveTabDetached,
  };
}

function selectBrowserPanelTabs({
  tabs,
  activeTabId,
  activeBrowserTabId,
  managerSelectedBrowserTabId,
  isManagerVariant,
  detachedBrowserTabIds,
}: {
  tabs: BrowserPanelTabState[];
  activeTabId: string | null;
  activeBrowserTabId: string | null;
  managerSelectedBrowserTabId: string | null;
  isManagerVariant: boolean;
  detachedBrowserTabIds: string[];
}) {
  const detachedBrowserTabIdSet = new Set(detachedBrowserTabIds);
  const managerHasDetachedTabs =
    isManagerVariant && detachedBrowserTabIdSet.size > 0;
  const renderedTabs: BrowserPanelTabState[] = managerHasDetachedTabs
    ? []
    : tabs;
  const selectedBrowserTabId = isManagerVariant
    ? (managerSelectedBrowserTabId ?? activeTabId)
    : activeBrowserTabId;
  let normalizedActiveTab: BrowserPanelTabState | null = null;
  let surfaceActiveTab: BrowserPanelTabState | null = null;
  let firstRenderedTab: BrowserPanelTabState | null = null;
  for (const tab of tabs) {
    if (tab.id === activeTabId) {
      normalizedActiveTab = tab;
    }
    const visible = !isManagerVariant || !detachedBrowserTabIdSet.has(tab.id);
    if (visible && managerHasDetachedTabs) {
      renderedTabs.push(tab);
    }
    if (visible && firstRenderedTab === null) {
      firstRenderedTab = tab;
    }
    if (visible && tab.id === selectedBrowserTabId) {
      surfaceActiveTab = tab;
    }
  }
  normalizedActiveTab ??= tabs[0] ?? null;
  if (isManagerVariant && surfaceActiveTab === null) {
    surfaceActiveTab = firstRenderedTab;
  }
  const managerActiveTabDetached =
    isManagerVariant &&
    activeTabId != null &&
    detachedBrowserTabIdSet.has(activeTabId);
  return {
    normalizedActiveTab,
    renderedTabs,
    surfaceActiveTab,
    managerHasDetachedTabs,
    managerActiveTabDetached,
  };
}

function projectBrowserPanelStateForSurface(
  state: BrowserPanelState | BrowserPanelActiveState,
  surface: {
    activeBrowserTabId: string | null;
    detachedBrowserTabIds: string[];
    isManagerVariant: boolean;
    managerSelectedBrowserTabId: string | null;
  },
) {
  const candidateState = state as Partial<BrowserPanelState> &
    BrowserPanelActiveState;
  const tabs =
    Array.isArray(candidateState.tabs) && candidateState.tabs.length > 0
      ? candidateState.tabs
      : browserTabsFromActiveState(candidateState);
  const activeTabId =
    typeof candidateState.activeTabId === "string"
      ? candidateState.activeTabId
      : null;
  const selection = selectBrowserPanelTabs({
    tabs,
    activeTabId,
    ...surface,
  });
  const normalizedActiveTab = selection.normalizedActiveTab;
  return {
    normalizedState: {
      url: normalizedActiveTab?.url ?? candidateState.url,
      title: normalizedActiveTab?.title ?? candidateState.title,
      loading: normalizedActiveTab?.loading ?? candidateState.loading,
      canGoBack: normalizedActiveTab?.canGoBack ?? candidateState.canGoBack,
      canGoForward:
        normalizedActiveTab?.canGoForward ?? candidateState.canGoForward,
      error: normalizedActiveTab?.error ?? candidateState.error,
      activeTabId: normalizedActiveTab?.id ?? null,
      tabs,
    } satisfies BrowserPanelState,
    ...selection,
  };
}

export function BrowserPanel({
  active = true,
  variant = "manager",
  nativeOverlayActive,
  nativePreviewOverlayActive = false,
  resizing,
  navigationRequest,
  onNavigationRequestHandled,
  onOpenBrowserTabInWorkspace,
  onBrowserTabIdsChange,
  onWorkspaceBrowserTabBound,
  activeBrowserTabId,
  focusBrowserTabRequest,
  detachedBrowserTabIds = [],
  threads = [],
  relatedThreadId = null,
  onRelatedThreadChange,
  onOpenRelatedThread,
  onAddBrowserAnnotationToPrompt,
  onSendBrowserAnnotation,
  reopenAnnotationRequest,
  draftBrowserAnnotations = [],
}: {
  active?: boolean;
  variant?: "manager" | "workspace";
  nativeOverlayActive: boolean;
  nativePreviewOverlayActive?: boolean;
  resizing: boolean;
  navigationRequest: { url: string; token: number } | null;
  onNavigationRequestHandled?: (token: number) => void;
  onOpenBrowserTabInWorkspace?: (tab: BrowserWorkspaceTabDescriptor) => void;
  onBrowserTabIdsChange?: (tabIds: string[]) => void;
  onWorkspaceBrowserTabBound?: (tab: BrowserWorkspaceTabDescriptor) => void;
  activeBrowserTabId?: string | null;
  focusBrowserTabRequest?: { tabId: string; token: number } | null;
  detachedBrowserTabIds?: string[];
  threads?: Thread[];
  relatedThreadId?: string | null;
  onRelatedThreadChange?: (threadId: string | null) => void;
  onOpenRelatedThread?: (threadId: string) => void;
  onAddBrowserAnnotationToPrompt?: (draft: BrowserAnnotationDraft) => void;
  onSendBrowserAnnotation?: (draft: BrowserAnnotationDraft) => Promise<void>;
  reopenAnnotationRequest?: {
    annotation: BrowserAnnotationDraft;
    token: number;
  } | null;
  draftBrowserAnnotations?: BrowserAnnotationDraft[];
}) {
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const boundsSequenceRef = useRef(0);
  const passiveBoundsCorrectionRef = useRef<(() => void) | null>(null);
  const addressInputFocusedRef = useRef(false);
  const lastAddressTabIdRef = useRef<string | null>(null);
  const nativePreviewRequestRef = useRef(0);
  const nativePreviewOverlayActiveRef = useRef(nativePreviewOverlayActive);
  const nativePreviewWasActiveRef = useRef(false);
  const lastNativeFrozenPreviewRef = useRef<{
    dataUrl: string;
    tabId: string;
  } | null>(null);
  const nativePreviewRestoreRef = useRef({
    active,
    activeTab: null as BrowserPanelTabState | null,
    managerNativeViewBlocked: false,
    nativeOverlayActive,
    resizing,
  });
  const workspaceBrowserTabCreatePendingRef = useRef(false);
  const browserDevToolsCommandPendingRef = useRef(false);
  const browserSurfaceRef = useRef({
    activeBrowserTabId,
    detachedBrowserTabIds,
    isManagerVariant: variant === "manager",
    managerSelectedBrowserTabId: null as string | null,
  });
  const browserSurfaceIdRef = useRef(nextBrowserPanelSurfaceId());
  const lastBrowserTabFocusRequestTokenRef = useRef(0);
  const onBrowserTabIdsChangeRef = useRef(onBrowserTabIdsChange);
  const [address, setAddress] = useState("");
  const [managerSelectedBrowserTabId, setManagerSelectedBrowserTabId] =
    useState<string | null>(null);
  const [state, setState] = useState<BrowserPanelState>(EMPTY_BROWSER_STATE);
  const stateRef = useRef<BrowserPanelState>(EMPTY_BROWSER_STATE);
  const [localError, setLocalError] = useState<string | null>(null);
  const [openingDevTools, setOpeningDevTools] = useState(false);
  const [nativeFrozenPreview, setNativeFrozenPreview] = useState<string | null>(
    null,
  );
  const [nativeFrozenPreviewUnavailable, setNativeFrozenPreviewUnavailable] =
    useState(false);
  const [annotationEnabledTabIds, setAnnotationEnabledTabIds] = useState<
    Set<string>
  >(() => new Set());
  const annotationEnabledTabIdsRef = useRef<Set<string>>(new Set());
  const annotationModeRequestRef = useRef(
    new Map<
      string,
      {
        enabled: boolean;
        generation: number | null;
        pendingEvents: BrowserAnnotationEvent[];
        timer: ReturnType<typeof setTimeout> | null;
      }
    >(),
  );
  const annotationEnabledGenerationRef = useRef(new Map<string, number>());
  const annotationEventHandlerRef = useRef<
    (payload: BrowserAnnotationEvent) => void
  >(() => {});
  const lastAnnotationTabIdRef = useRef<string | null>(null);
  const [annotationSession, setAnnotationSession] = useState<{
    key: string;
    threadId: string;
    browserTabId: string;
    annotationSessionId: string;
    draftId: string;
    selections: BrowserAnnotationSelection[];
    lastDelivery: "prompt" | "sent" | null;
  } | null>(null);
  const [annotationComment, setAnnotationComment] = useState("");
  const [annotationSending, setAnnotationSending] = useState(false);
  const annotationSendingRef = useRef(false);
  const [annotationError, setAnnotationError] = useState<string | null>(null);
  const [overlayCollapsed, setOverlayCollapsed] = useState(false);
  const [relatedThreadIdByTab, setRelatedThreadIdByTab] = useState<
    Record<string, string | null>
  >({});
  const hasBrowserApi = currentBrowserPanelApi() !== null;
  const hasBrowserDevToolsApi =
    currentBrowserPanelApi()?.openBrowserDevTools != null;
  const isManagerVariant = variant === "manager";
  onBrowserTabIdsChangeRef.current = onBrowserTabIdsChange;
  nativePreviewOverlayActiveRef.current = nativePreviewOverlayActive;
  browserSurfaceRef.current = {
    activeBrowserTabId,
    detachedBrowserTabIds,
    isManagerVariant,
    managerSelectedBrowserTabId,
  };
  const tabs = useMemo(
    () =>
      state.tabs.length > 0 || isManagerVariant
        ? state.tabs
        : browserTabsFromActiveState(state),
    [
      isManagerVariant,
      state.canGoBack,
      state.canGoForward,
      state.error,
      state.loading,
      state.tabs,
      state.title,
      state.url,
    ],
  );
  const {
    renderedTabs,
    activeTab,
    managerHasDetachedTabs,
    managerActiveTabDetached,
  } = useMemo(
    () =>
      resolveBrowserPanelTabSelection({
        tabs,
        activeTabId: state.activeTabId,
        activeBrowserTabId,
        managerSelectedBrowserTabId,
        isManagerVariant,
        detachedBrowserTabIds,
      }),
    [
      activeBrowserTabId,
      detachedBrowserTabIds,
      isManagerVariant,
      managerSelectedBrowserTabId,
      state.activeTabId,
      tabs,
    ],
  );
  const managerNativeViewBlocked =
    managerActiveTabDetached || (managerHasDetachedTabs && activeTab == null);
  const workspaceSelectionMissing = !isManagerVariant && activeTab == null;
  nativePreviewRestoreRef.current = {
    active,
    activeTab,
    managerNativeViewBlocked,
    nativeOverlayActive,
    resizing,
  };
  const displayUrl =
    activeTab?.url ??
    (!isManagerVariant && !workspaceSelectionMissing ? state.url : "") ??
    "";
  const error = activeTab
    ? (localError ?? activeTab.error ?? state.error)
    : localError;
  const panelChromeLabels = useMemo(
    () => resolveBrowserPanelChromeLabels(activeTab),
    [activeTab],
  );
  const activeRelatedThreadId = activeTab
    ? (relatedThreadIdByTab[activeTab.id] ?? relatedThreadId)
    : relatedThreadId;
  const activeRelatedThread =
    threads.find((thread) => thread.id === activeRelatedThreadId) ?? null;
  const relatedThreadContext = useMemo<RelatedThreadContext | null>(
    () =>
      activeRelatedThread
        ? deriveRelatedThreadContext(activeRelatedThread)
        : null,
    [activeRelatedThread],
  );
  const activeAnnotationSession =
    annotationSession?.threadId === activeRelatedThreadId &&
    annotationSession.browserTabId === activeTab?.id
      ? annotationSession
      : null;
  const annotationEnabled = activeTab
    ? annotationEnabledTabIds.has(activeTab.id)
    : false;
  annotationEnabledTabIdsRef.current = annotationEnabledTabIds;
  const syncAddressFromTab = (
    tab: BrowserPanelTabState | null,
    { force = false }: { force?: boolean } = {},
  ) => {
    const tabId = tab?.id ?? null;
    const tabChanged = tabId !== lastAddressTabIdRef.current;
    lastAddressTabIdRef.current = tabId;
    if (!force && addressInputFocusedRef.current && !tabChanged) {
      return;
    }
    setAddress(tab?.url ?? "");
  };
  const handleAddressInputBlur = (
    event: React.FocusEvent<HTMLInputElement>,
  ) => {
    addressInputFocusedRef.current = false;
    const nextFocusedElement = event.relatedTarget;
    if (
      typeof Node !== "undefined" &&
      nextFocusedElement instanceof Node &&
      event.currentTarget.form?.contains(nextFocusedElement)
    ) {
      return;
    }
    syncAddressFromTab(activeTab);
  };

  const applyBrowserState = (nextState: BrowserPanelState) => {
    const projection = projectBrowserPanelStateForSurface(
      nextState,
      browserSurfaceRef.current,
    );
    const { normalizedState, normalizedActiveTab, surfaceActiveTab } =
      projection;
    stateRef.current = normalizedState;
    setState(normalizedState);
    onBrowserTabIdsChangeRef.current?.(
      normalizedState.tabs.map((tab) => tab.id),
    );
    syncAddressFromTab(surfaceActiveTab);
    if (shouldClearBrowserLocalError(normalizedState, normalizedActiveTab)) {
      setLocalError(null);
    }
    passiveBoundsCorrectionRef.current?.();
    return normalizedState;
  };
  const clearAnnotationModeRequest = useCallback((tabId: string) => {
    const request = annotationModeRequestRef.current.get(tabId);
    if (request?.timer) {
      clearTimeout(request.timer);
    }
    annotationModeRequestRef.current.delete(tabId);
  }, []);
  const removeAnnotationEnabledTab = useCallback((tabId: string) => {
    setAnnotationEnabledTabIds((current) => {
      if (!current.has(tabId)) {
        return current;
      }
      const next = new Set(current);
      next.delete(tabId);
      return next;
    });
  }, []);
  const setAnnotationMode = useCallback(
    async (tabId: string, enabled: boolean) => {
      const browserApi = currentBrowserPanelApi();
      if (!browserApi?.setBrowserAnnotationMode) {
        throw new Error("Annotation preload is unavailable.");
      }
      clearAnnotationModeRequest(tabId);
      const request = {
        enabled,
        generation: null as number | null,
        pendingEvents: [] as BrowserAnnotationEvent[],
        timer: null as ReturnType<typeof setTimeout> | null,
      };
      annotationModeRequestRef.current.set(tabId, request);
      try {
        const result = await browserApi.setBrowserAnnotationMode({
          enabled,
          surfaceId: browserSurfaceIdRef.current,
          tabId,
        });
        if (annotationModeRequestRef.current.get(tabId) !== request) {
          return;
        }
        request.generation = result.generation;
        const pendingEvents = request.pendingEvents.splice(0);
        for (const pendingEvent of pendingEvents) {
          annotationEventHandlerRef.current(pendingEvent);
        }
      } catch (error) {
        if (annotationModeRequestRef.current.get(tabId) !== request) {
          return;
        }
        clearAnnotationModeRequest(tabId);
        throw error;
      }
      if (annotationModeRequestRef.current.get(tabId) !== request) {
        return;
      }
      if (enabled) {
        const timer = setTimeout(() => {
          if (annotationModeRequestRef.current.get(tabId) !== request) {
            return;
          }
          clearAnnotationModeRequest(tabId);
          removeAnnotationEnabledTab(tabId);
          if (lastAnnotationTabIdRef.current === tabId) {
            setAnnotationSession(null);
            setAnnotationComment("");
            setAnnotationError("Annotation preload did not become ready.");
          }
          void browserApi
            .setBrowserAnnotationMode({
              enabled: false,
              surfaceId: browserSurfaceIdRef.current,
              tabId,
            })
            .catch(() => {});
        }, 1_500);
        request.timer = timer;
        return;
      }
      clearAnnotationModeRequest(tabId);
      annotationEnabledGenerationRef.current.delete(tabId);
      removeAnnotationEnabledTab(tabId);
      setAnnotationSession(null);
      setAnnotationComment("");
    },
    [clearAnnotationModeRequest, removeAnnotationEnabledTab],
  );
  const showNativeBrowserView = async (
    browserApi: BrowserPanelApi,
    tab: BrowserPanelTabState | null = activeTab,
  ) => {
    const viewport = viewportRef.current;
    if (!viewport || !tab) {
      return;
    }
    const bounds = {
      ...browserBoundsFromElement(
        viewport,
        nextBrowserBoundsSequence(boundsSequenceRef),
      ),
      surfaceId: browserSurfaceIdRef.current,
      tabId: tab.id,
    };
    const nextState = await browserApi.showBrowserView(bounds);
    applyBrowserState(nextState);
  };
  const selectBrowserTabForSurfaceIfNeeded = async (
    browserApi: BrowserPanelApi,
  ) => {
    if (!isManagerVariant) {
      return;
    }
    const targetTabId = activeTab?.id ?? null;
    if (!targetTabId || state.activeTabId === targetTabId) {
      return;
    }
    const nextState = await browserApi.selectBrowserTab(targetTabId);
    applyBrowserState(nextState);
  };

  useEffect(() => {
    const browserApi = currentBrowserPanelApi();
    const unsubscribe = browserApi?.subscribeBrowserState((nextState) => {
      applyBrowserState(nextState);
    });

    return () => {
      unsubscribe?.();
    };
  }, []);

  const handleBrowserAnnotationEvent = useCallback(
    (payload: BrowserAnnotationEvent) => {
      if (!activeTab || payload.tabId !== activeTab.id) {
        return;
      }
      const request = annotationModeRequestRef.current.get(payload.tabId);
      if (request && request.generation === null) {
        if (request.pendingEvents.length >= 8) {
          request.pendingEvents.shift();
        }
        request.pendingEvents.push(payload);
        return;
      }
      const enabledGeneration =
        annotationEnabledGenerationRef.current.get(payload.tabId) ?? null;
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
      if (payload.event.type === "selected") {
        const threadId = activeRelatedThreadId;
        if (!threadId) {
          setAnnotationError("Choose a thread before selecting page elements.");
          return;
        }
        const annotationSessionId = `${payload.tabId}:${payload.event.generation}`;
        const key = `${threadId}\u001f${payload.tabId}\u001f${annotationSessionId}`;
        setAnnotationSession((current) => {
          const selection = browserAnnotationSelectionFromEvent(payload.event);
          return {
            key,
            threadId,
            browserTabId: payload.tabId,
            annotationSessionId,
            draftId:
              current?.key === key
                ? current.draftId
                : browserAnnotationBatchId(
                    {
                      threadId,
                      browserTabId: payload.tabId,
                      annotationSessionId,
                    },
                    selection.id,
                  ),
            selections: [selection],
            lastDelivery: null,
          };
        });
        setAnnotationComment(payload.event.comment);
        setAnnotationError(null);
      } else if (payload.event.type === "ready") {
        if (request?.enabled !== true) {
          return;
        }
        clearAnnotationModeRequest(payload.tabId);
        annotationEnabledGenerationRef.current.set(
          payload.tabId,
          payload.event.generation,
        );
        setAnnotationEnabledTabIds((current) => {
          const next = new Set(current);
          next.add(payload.tabId);
          return next;
        });
        setAnnotationSession(null);
        setAnnotationComment("");
      } else if (payload.event.type === "cancelled") {
        clearAnnotationModeRequest(payload.tabId);
        annotationEnabledGenerationRef.current.delete(payload.tabId);
        removeAnnotationEnabledTab(payload.tabId);
        setAnnotationSession(null);
        setAnnotationComment("");
      } else if (payload.event.type === "error") {
        clearAnnotationModeRequest(payload.tabId);
        annotationEnabledGenerationRef.current.delete(payload.tabId);
        removeAnnotationEnabledTab(payload.tabId);
        setAnnotationSession(null);
        setAnnotationComment("");
        setAnnotationError(`Annotation unavailable: ${payload.event.code}`);
      }
    },
    [
      activeRelatedThreadId,
      activeTab,
      clearAnnotationModeRequest,
      removeAnnotationEnabledTab,
    ],
  );
  annotationEventHandlerRef.current = handleBrowserAnnotationEvent;

  useEffect(() => {
    const browserApi = currentBrowserPanelApi();
    const unsubscribe = browserApi?.subscribeBrowserAnnotation?.(
      handleBrowserAnnotationEvent,
    );
    return () => unsubscribe?.();
  }, [handleBrowserAnnotationEvent]);

  useEffect(() => {
    setAnnotationSession(null);
    setAnnotationComment("");
    setAnnotationError(null);
    if (activeTab) {
      void currentBrowserPanelApi()
        ?.setBrowserAnnotationSelections?.({
          surfaceId: browserSurfaceIdRef.current,
          tabId: activeTab.id,
          retainedSelectionIds: [],
          previewSelectionId: null,
        })
        .catch(() => {});
    }
  }, [activeRelatedThreadId, activeTab?.id, activeTab?.url]);

  useEffect(() => {
    const currentTabId = activeTab?.id ?? null;
    const previousTabId = lastAnnotationTabIdRef.current;
    lastAnnotationTabIdRef.current = currentTabId;
    if (
      !previousTabId ||
      previousTabId === currentTabId ||
      (!annotationEnabledTabIdsRef.current.has(previousTabId) &&
        !annotationModeRequestRef.current.has(previousTabId))
    ) {
      return;
    }
    clearAnnotationModeRequest(previousTabId);
    annotationEnabledGenerationRef.current.delete(previousTabId);
    removeAnnotationEnabledTab(previousTabId);
    setAnnotationSession(null);
    setAnnotationComment("");
    void currentBrowserPanelApi()
      ?.setBrowserAnnotationMode?.({
        enabled: false,
        surfaceId: browserSurfaceIdRef.current,
        tabId: previousTabId,
      })
      .catch(() => {});
  }, [activeTab?.id, clearAnnotationModeRequest, removeAnnotationEnabledTab]);

  useEffect(
    () => () => {
      for (const tabId of browserAnnotationTeardownTabIds(
        annotationEnabledTabIdsRef.current,
        annotationModeRequestRef.current.keys(),
      )) {
        clearAnnotationModeRequest(tabId);
        annotationEnabledGenerationRef.current.delete(tabId);
        void currentBrowserPanelApi()
          ?.setBrowserAnnotationMode?.({
            enabled: false,
            surfaceId: browserSurfaceIdRef.current,
            tabId,
          })
          .catch(() => {});
      }
    },
    [clearAnnotationModeRequest],
  );

  useEffect(() => {
    const annotation = reopenAnnotationRequest?.annotation;
    if (
      !annotation ||
      !activeTab ||
      annotation.browserTabId !== activeTab.id ||
      annotation.threadId !== activeRelatedThreadId
    ) {
      return;
    }
    setAnnotationSession({
      key: `${annotation.threadId}\u001f${annotation.browserTabId}\u001f${annotation.annotationSessionId}`,
      threadId: annotation.threadId,
      browserTabId: annotation.browserTabId,
      annotationSessionId: annotation.annotationSessionId,
      draftId: annotation.id,
      selections: annotation.selections,
      lastDelivery: "prompt",
    });
    setAnnotationComment(annotation.comment);
    setOverlayCollapsed(false);
    setAnnotationError(null);
  }, [reopenAnnotationRequest?.token, activeRelatedThreadId, activeTab?.id]);

  useEffect(() => {
    if (activeRelatedThreadId) {
      onRelatedThreadChange?.(activeRelatedThreadId);
    }
  }, [activeRelatedThreadId]);

  const toggleAnnotationMode = async () => {
    if (!activeTab) {
      return;
    }
    setAnnotationError(null);
    try {
      await setAnnotationMode(
        activeTab.id,
        nextBrowserAnnotationMode({
          enabled: annotationEnabled,
          pending: annotationModeRequestRef.current.has(activeTab.id),
        }),
      );
    } catch (error) {
      setAnnotationError(toBrowserError(error));
    }
  };

  const selectRelatedThread = (threadId: string | null) => {
    if (activeTab) {
      setRelatedThreadIdByTab((current) => ({
        ...current,
        [activeTab.id]: threadId,
      }));
    }
    onRelatedThreadChange?.(threadId);
  };

  const createAnnotationDraft = (): BrowserAnnotationDraft | null => {
    if (!activeAnnotationSession || !activeTab) {
      return null;
    }
    const createdAtMs = Date.now();
    return {
      version: 1,
      id: activeAnnotationSession.draftId,
      threadId: activeAnnotationSession.threadId,
      browserTabId: activeAnnotationSession.browserTabId,
      annotationSessionId: activeAnnotationSession.annotationSessionId,
      page: {
        url: (activeTab.url ?? "").slice(0, 2_048),
        title: (activeTab.title ?? "").slice(0, 256),
      },
      selections: activeAnnotationSession.selections.slice(0, 8),
      comment: annotationComment.trim().slice(0, 1_200),
      createdAtMs,
    };
  };

  const syncPageSelections = (
    selections: BrowserAnnotationSelection[],
    previewSelectionId: string | null = null,
  ) => {
    if (!activeTab) {
      return;
    }
    void currentBrowserPanelApi()
      ?.setBrowserAnnotationSelections?.({
        surfaceId: browserSurfaceIdRef.current,
        tabId: activeTab.id,
        retainedSelectionIds: selections.map((selection) => selection.id),
        previewSelectionId,
      })
      .catch((error) => setAnnotationError(toBrowserError(error)));
  };

  const cancelAnnotation = () => {
    if (!activeTab) {
      return;
    }
    setAnnotationError(null);
    void setAnnotationMode(activeTab.id, false).catch((error) =>
      setAnnotationError(toBrowserError(error)),
    );
  };

  const addAnnotationToPrompt = () => {
    const draft = createAnnotationDraft();
    if (!draft || !onAddBrowserAnnotationToPrompt) {
      return;
    }
    onAddBrowserAnnotationToPrompt(draft);
    syncPageSelections([]);
    setAnnotationSession(null);
    setAnnotationComment("");
    setAnnotationError(null);
  };

  const sendAnnotation = async () => {
    const draft = createAnnotationDraft();
    if (!draft || !onSendBrowserAnnotation || annotationSendingRef.current) {
      return;
    }
    annotationSendingRef.current = true;
    setAnnotationSending(true);
    setAnnotationError(null);
    try {
      await onSendBrowserAnnotation(draft);
      syncPageSelections([]);
      setAnnotationSession(null);
      setAnnotationComment("");
    } catch (error) {
      setAnnotationError(toBrowserError(error));
    } finally {
      annotationSendingRef.current = false;
      setAnnotationSending(false);
    }
  };

  useEffect(() => {
    if (
      !active ||
      isManagerVariant ||
      activeBrowserTabId != null ||
      workspaceBrowserTabCreatePendingRef.current
    ) {
      return;
    }
    const browserApi = currentBrowserPanelApi();
    if (!browserApi) {
      setLocalError("In-app browser is unavailable in this environment.");
      return;
    }
    workspaceBrowserTabCreatePendingRef.current = true;
    const existingTabIds = new Set(stateRef.current.tabs.map((tab) => tab.id));
    setLocalError(null);
    void browserApi
      .createBrowserTab({ activate: false })
      .then((nextState) => {
        const normalizedState = applyBrowserState(nextState);
        const createdTab = resolveCreatedWorkspaceBrowserTab(
          normalizedState.tabs,
          existingTabIds,
        );
        if (createdTab) {
          if (active && !nativeOverlayActive && !resizing) {
            void showNativeBrowserView(browserApi, createdTab);
          }
          onWorkspaceBrowserTabBound?.({
            kind: "browser",
            browserTabId: createdTab.id,
            title: createdTab.title,
            url: createdTab.url,
          });
        }
      })
      .catch((commandError) =>
        setLocalError(
          toBrowserError(commandError) || "Could not create a tab.",
        ),
      )
      .finally(() => {
        workspaceBrowserTabCreatePendingRef.current = false;
      });
  }, [
    active,
    activeBrowserTabId,
    isManagerVariant,
    nativeOverlayActive,
    onWorkspaceBrowserTabBound,
    resizing,
  ]);

  useEffect(() => {
    if (!isManagerVariant) {
      return;
    }
    syncAddressFromTab(activeTab);
  }, [activeTab?.id, activeTab?.url, isManagerVariant]);

  useEffect(() => {
    if (
      !isManagerVariant ||
      !managerSelectedBrowserTabId ||
      !renderedTabs.some((tab) => tab.id === state.activeTabId)
    ) {
      return;
    }
    setManagerSelectedBrowserTabId(null);
  }, [
    isManagerVariant,
    managerSelectedBrowserTabId,
    renderedTabs,
    state.activeTabId,
  ]);

  useEffect(() => {
    if (!navigationRequest) {
      return;
    }
    onNavigationRequestHandled?.(navigationRequest.token);
    if (workspaceSelectionMissing) {
      return;
    }
    const normalized = normalizeBrowserUrl(navigationRequest.url);
    if (!normalized.ok) {
      setLocalError(normalized.reason);
      return;
    }
    setAddress(normalized.url);
    lastAddressTabIdRef.current = activeTab?.id ?? null;
    setLocalError(null);
    if (isManagerVariant && managerHasDetachedTabs && !activeTab) {
      return;
    }
    const browserApi = currentBrowserPanelApi();
    if (!browserApi) {
      setLocalError("In-app browser is unavailable in this environment.");
      return;
    }
    void (async () => {
      await selectBrowserTabForSurfaceIfNeeded(browserApi);
      await showNativeBrowserView(browserApi);
      setAddress(normalized.url);
      const nextState = await browserApi.navigateBrowserView({
        target: normalized.url,
        surfaceId: browserSurfaceIdRef.current,
        tabId: activeTab?.id ?? null,
      });
      applyBrowserState(nextState);
    })().catch((navigationError) =>
      setLocalError(toBrowserError(navigationError)),
    );
  }, [
    activeTab,
    isManagerVariant,
    managerHasDetachedTabs,
    navigationRequest,
    onNavigationRequestHandled,
    workspaceSelectionMissing,
  ]);

  useEffect(() => {
    if (
      !active ||
      !isManagerVariant ||
      !focusBrowserTabRequest ||
      focusBrowserTabRequest.token <= lastBrowserTabFocusRequestTokenRef.current
    ) {
      return;
    }
    if (!renderedTabs.some((tab) => tab.id === focusBrowserTabRequest.tabId)) {
      return;
    }
    if (focusBrowserTabRequest.tabId === state.activeTabId) {
      lastBrowserTabFocusRequestTokenRef.current = focusBrowserTabRequest.token;
      return;
    }
    const browserApi = currentBrowserPanelApi();
    if (!browserApi) {
      return;
    }
    lastBrowserTabFocusRequestTokenRef.current = focusBrowserTabRequest.token;
    runCommand(
      (api) => api.selectBrowserTab(focusBrowserTabRequest.tabId),
      "Could not switch tabs.",
    );
  }, [
    active,
    focusBrowserTabRequest,
    isManagerVariant,
    renderedTabs,
    state.activeTabId,
  ]);

  useEffect(() => {
    if (
      !active ||
      !isManagerVariant ||
      !activeTab?.id ||
      activeTab.id === state.activeTabId
    ) {
      return;
    }
    const browserApi = currentBrowserPanelApi();
    if (!browserApi) {
      return;
    }
    runCommand(
      (api) => api.selectBrowserTab(activeTab.id),
      "Could not switch tabs.",
    );
  }, [active, activeTab?.id, isManagerVariant, state.activeTabId]);

  useEffect(() => {
    const viewport = viewportRef.current;
    const browserApi = currentBrowserPanelApi();
    if (!viewport || !browserApi) {
      return undefined;
    }
    const surfaceId = browserSurfaceIdRef.current;

    let boundsUpdateFrame: number | null = null;
    let lastSentBounds: BrowserViewBounds | null = null;
    const shouldHideNativeView =
      !active ||
      !activeTab ||
      nativeOverlayActive ||
      resizing ||
      managerNativeViewBlocked;
    const hideBrowserViewIfOwned = () => {
      void browserApi
        .hideBrowserView({ surfaceId })
        .then((nextState) => applyBrowserState(nextState))
        .catch((error) => setLocalError(toBrowserError(error)));
    };
    const measureBounds = () => ({
      ...browserBoundsFromElement(
        viewport,
        nextBrowserBoundsSequence(boundsSequenceRef),
      ),
      surfaceId,
      tabId: activeTab?.id ?? null,
    });
    const sendBounds = () => {
      const bounds = measureBounds();
      if (browserBoundsMatch(lastSentBounds, bounds)) {
        return;
      }
      lastSentBounds = bounds;
      void browserApi
        .setBrowserViewBounds(bounds)
        .catch((error) => setLocalError(toBrowserError(error)));
    };
    const scheduleBoundsUpdate = () => {
      if (boundsUpdateFrame !== null) {
        return;
      }
      boundsUpdateFrame = window.requestAnimationFrame(() => {
        boundsUpdateFrame = null;
        if (shouldHideNativeView) {
          return;
        }
        sendBounds();
      });
    };
    passiveBoundsCorrectionRef.current = scheduleBoundsUpdate;

    if (shouldHideNativeView) {
      hideBrowserViewIfOwned();
    } else {
      const bounds = measureBounds();
      void browserApi
        .showBrowserView(bounds)
        .then((nextState) => {
          applyBrowserState(nextState);
        })
        .catch((error) => {
          setLocalError(toBrowserError(error));
        });
    }

    scheduleBoundsUpdate();
    const resizeObserver = new ResizeObserver(scheduleBoundsUpdate);
    resizeObserver.observe(viewport);
    window.addEventListener("resize", scheduleBoundsUpdate);

    return () => {
      if (boundsUpdateFrame !== null) {
        window.cancelAnimationFrame(boundsUpdateFrame);
      }
      if (passiveBoundsCorrectionRef.current === scheduleBoundsUpdate) {
        passiveBoundsCorrectionRef.current = null;
      }
      resizeObserver.disconnect();
      window.removeEventListener("resize", scheduleBoundsUpdate);
      void browserApi.hideBrowserView({ surfaceId });
    };
  }, [
    active,
    activeTab?.id,
    managerNativeViewBlocked,
    nativeOverlayActive,
    resizing,
  ]);

  useEffect(() => {
    const browserApi = currentBrowserPanelApi();
    const surfaceId = browserSurfaceIdRef.current;
    const requestId = nativePreviewRequestRef.current + 1;
    nativePreviewRequestRef.current = requestId;

    if (!nativePreviewOverlayActive) {
      const shouldRestoreNativeView = nativePreviewWasActiveRef.current;
      nativePreviewWasActiveRef.current = false;
      setNativeFrozenPreview(null);
      setNativeFrozenPreviewUnavailable(false);
      if (
        shouldRestoreNativeView &&
        browserApi &&
        active &&
        activeTab &&
        !nativeOverlayActive &&
        !resizing &&
        !managerNativeViewBlocked
      ) {
        void showNativeBrowserView(browserApi).catch((error) =>
          setLocalError(toBrowserError(error)),
        );
      }
      return undefined;
    }
    if (
      !browserApi ||
      !active ||
      !activeTab ||
      nativeOverlayActive ||
      resizing ||
      managerNativeViewBlocked
    ) {
      return undefined;
    }

    void (async () => {
      let previewDataUrl: string | null = null;
      try {
        const preview = await browserApi.captureBrowserView({
          surfaceId,
          tabId: activeTab.id,
        });
        previewDataUrl = preview?.dataUrl ?? null;
      } catch {
        previewDataUrl = null;
      }
      if (nativePreviewRequestRef.current !== requestId) {
        return;
      }
      const lastFrozenPreview = lastNativeFrozenPreviewRef.current;
      const frozenPreview =
        previewDataUrl ??
        (lastFrozenPreview?.tabId === activeTab.id
          ? lastFrozenPreview.dataUrl
          : null);
      if (previewDataUrl) {
        lastNativeFrozenPreviewRef.current = {
          dataUrl: previewDataUrl,
          tabId: activeTab.id,
        };
      }
      setNativeFrozenPreview(frozenPreview);
      setNativeFrozenPreviewUnavailable(!frozenPreview);
      const nextState = await browserApi.hideBrowserView({ surfaceId });
      if (nativePreviewRequestRef.current === requestId) {
        nativePreviewWasActiveRef.current = true;
        applyBrowserState(nextState);
        return;
      }
      const restore = nativePreviewRestoreRef.current;
      if (
        !nativePreviewOverlayActiveRef.current &&
        restore.active &&
        restore.activeTab &&
        !restore.nativeOverlayActive &&
        !restore.resizing &&
        !restore.managerNativeViewBlocked
      ) {
        await showNativeBrowserView(browserApi, restore.activeTab);
      }
    })().catch((error) => setLocalError(toBrowserError(error)));

    return () => {
      nativePreviewRequestRef.current += 1;
    };
  }, [
    active,
    activeTab?.id,
    managerNativeViewBlocked,
    nativeOverlayActive,
    nativePreviewOverlayActive,
    resizing,
  ]);

  const navigate = () => {
    if (workspaceSelectionMissing) {
      return;
    }
    const normalized = normalizeBrowserUrl(address);
    if (!normalized.ok) {
      setLocalError(normalized.reason);
      return;
    }
    setAddress(normalized.url);
    lastAddressTabIdRef.current = activeTab?.id ?? null;
    setLocalError(null);
    if (isManagerVariant && managerHasDetachedTabs && !activeTab) {
      return;
    }
    const browserApi = currentBrowserPanelApi();
    if (!browserApi) {
      setLocalError("In-app browser is unavailable in this environment.");
      return;
    }
    void (async () => {
      await selectBrowserTabForSurfaceIfNeeded(browserApi);
      await showNativeBrowserView(browserApi);
      const nextState = await browserApi.navigateBrowserView({
        target: normalized.url,
        surfaceId: browserSurfaceIdRef.current,
        tabId: activeTab?.id ?? null,
      });
      applyBrowserState(nextState);
    })().catch((navigationError) =>
      setLocalError(toBrowserError(navigationError)),
    );
  };

  const runCommand = (
    command: (browserApi: BrowserPanelApi) => Promise<BrowserPanelState>,
    fallbackError: string,
  ) => {
    if (workspaceSelectionMissing) {
      return;
    }
    const browserApi = currentBrowserPanelApi();
    if (!browserApi) {
      setLocalError("In-app browser is unavailable in this environment.");
      return;
    }
    setLocalError(null);
    void (async () => {
      await selectBrowserTabForSurfaceIfNeeded(browserApi);
      return command(browserApi);
    })()
      .then(applyBrowserState)
      .catch((commandError) =>
        setLocalError(toBrowserError(commandError) || fallbackError),
      );
  };
  const activeBrowserCommandTarget = () => ({
    surfaceId: browserSurfaceIdRef.current,
    tabId: activeTab?.id ?? null,
  });
  const openActiveTabDevTools = () => {
    const tab = activeTab;
    const browserApi = currentBrowserPanelApi();
    if (!tab || !browserApi?.openBrowserDevTools || openingDevTools) {
      return;
    }
    setLocalError(null);
    void runBrowserDevToolsCommand({
      openDevTools: browserApi.openBrowserDevTools,
      onPendingChange: setOpeningDevTools,
      pending: browserDevToolsCommandPendingRef,
      selectTabForSurface: () => selectBrowserTabForSurfaceIfNeeded(browserApi),
      showTab: (targetTab) => showNativeBrowserView(browserApi, targetTab),
      surfaceId: browserSurfaceIdRef.current,
      tab,
    })
      .then((nextState) => {
        if (nextState) {
          applyBrowserState(nextState);
        }
      })
      .catch((commandError) =>
        setLocalError(
          toBrowserError(commandError) || "Could not open DevTools.",
        ),
      );
  };
  const devToolsButtonDisabled =
    !activeTab || !hasBrowserDevToolsApi || openingDevTools;

  const createTab = () => {
    const browserApi = currentBrowserPanelApi();
    if (!browserApi) {
      setLocalError("In-app browser is unavailable in this environment.");
      return;
    }
    setLocalError(null);
    runCommand((api) => api.createBrowserTab(), "Could not create a tab.");
  };

  const selectTab = (tabId: string) => {
    if (tabId === state.activeTabId) {
      return;
    }
    runCommand(
      (browserApi) => browserApi.selectBrowserTab(tabId),
      "Could not switch tabs.",
    );
  };

  const closeTab = (tabId: string) => {
    runCommand(
      (browserApi) => browserApi.closeBrowserTab(tabId),
      "Could not close the tab.",
    );
  };

  const browserTabDragPayload = useCallback(
    (tab: BrowserPanelTabState): BrowserWorkspaceTabDescriptor => ({
      kind: "browser",
      browserTabId: tab.id,
      threadId: activeRelatedThreadId,
      title: browserTabLabel(tab),
      url: tab.url,
    }),
    [activeRelatedThreadId],
  );

  return (
    <div
      className={`preview-panel browser-panel ${
        isManagerVariant ? "browser-panel-manager" : "browser-panel-workspace"
      }`}
    >
      {isManagerVariant ? (
        <>
          <header className="panel-content-header browser-header">
            <div className="panel-content-copy">
              <h2>{panelChromeLabels.headerTitle}</h2>
            </div>
            <button
              type="button"
              className="panel-inline-action browser-open-external"
              aria-label="Open browser page externally"
              title="Open externally"
              disabled={!displayUrl || !hasBrowserApi}
              onClick={() => {
                if (!displayUrl) {
                  return;
                }
                runCommand(
                  (browserApi) =>
                    browserApi.openLink(displayUrl).then(() => state),
                  "Could not open the page externally.",
                );
              }}
            >
              <OpenIcon />
            </button>
          </header>

          <div
            className="browser-tab-strip"
            role="tablist"
            aria-label="Browser tabs"
          >
            <div className="browser-tabs">
              {renderedTabs.map((tab) => {
                const isActive = tab.id === activeTab?.id;
                return (
                  <div
                    key={tab.id}
                    className={`browser-tab-shell ${isActive ? "active" : ""}`}
                  >
                    <button
                      type="button"
                      className="browser-tab"
                      draggable={onOpenBrowserTabInWorkspace != null}
                      role="tab"
                      aria-selected={isActive}
                      title={browserTabLabel(tab)}
                      onClick={() => selectTab(tab.id)}
                      onDoubleClick={() =>
                        onOpenBrowserTabInWorkspace?.(
                          browserTabDragPayload(tab),
                        )
                      }
                      onDragStart={(event) =>
                        writeWorkspaceObjectDragData(
                          event.dataTransfer,
                          browserTabDragPayload(tab),
                        )
                      }
                    >
                      <span
                        className={`browser-tab-dot ${tab.loading ? "loading" : ""}`}
                      />
                      <span className="browser-tab-title">
                        {browserTabLabel(tab)}
                      </span>
                    </button>
                    <button
                      type="button"
                      className="browser-tab-close"
                      aria-label={`Close ${browserTabLabel(tab)}`}
                      title="Close tab"
                      onClick={(event) => {
                        event.preventDefault();
                        event.stopPropagation();
                        closeTab(tab.id);
                      }}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" || event.key === " ") {
                          event.preventDefault();
                          event.stopPropagation();
                          closeTab(tab.id);
                        }
                      }}
                    >
                      <XIcon />
                    </button>
                  </div>
                );
              })}
            </div>
            <button
              type="button"
              className="browser-icon-button browser-new-tab-button"
              aria-label="New browser tab"
              title="New tab"
              disabled={!hasBrowserApi}
              onClick={createTab}
            >
              <PlusIcon />
            </button>
          </div>

          {activeTab ? (
            <>
              <form
                className="browser-toolbar"
                onSubmit={(event) => {
                  event.preventDefault();
                  navigate();
                }}
              >
                <button
                  type="button"
                  className="browser-icon-button"
                  aria-label="Go back"
                  title="Back"
                  disabled={!activeTab.canGoBack || !hasBrowserApi}
                  onClick={() =>
                    runCommand(
                      (browserApi) =>
                        browserApi.browserGoBack(activeBrowserCommandTarget()),
                      "Could not go back.",
                    )
                  }
                >
                  <ArrowLeftIcon />
                </button>
                <button
                  type="button"
                  className="browser-icon-button"
                  aria-label="Go forward"
                  title="Forward"
                  disabled={!activeTab.canGoForward || !hasBrowserApi}
                  onClick={() =>
                    runCommand(
                      (browserApi) =>
                        browserApi.browserGoForward(
                          activeBrowserCommandTarget(),
                        ),
                      "Could not go forward.",
                    )
                  }
                >
                  <ArrowRightIcon />
                </button>
                <button
                  type="button"
                  className="browser-icon-button"
                  aria-label={activeTab.loading ? "Stop loading" : "Reload"}
                  title={activeTab.loading ? "Stop" : "Reload"}
                  disabled={!hasBrowserApi}
                  onClick={() =>
                    runCommand(
                      (browserApi) =>
                        activeTab.loading
                          ? browserApi.stopBrowserView(
                              activeBrowserCommandTarget(),
                            )
                          : browserApi.reloadBrowserView(
                              activeBrowserCommandTarget(),
                            ),
                      "Could not update the page.",
                    )
                  }
                >
                  {activeTab.loading ? <StopIcon /> : <RefreshIcon />}
                </button>
                <BrowserDevToolsButton
                  disabled={devToolsButtonDisabled}
                  onClick={openActiveTabDevTools}
                />
                <button
                  type="button"
                  className={`browser-annotation-toggle ${annotationEnabled ? "active" : ""}`}
                  aria-pressed={annotationEnabled}
                  onClick={() => void toggleAnnotationMode()}
                >
                  Annotate
                </button>
                <input
                  aria-label="Browser URL"
                  value={address}
                  placeholder="https://example.com or localhost:5173"
                  onFocus={() => {
                    addressInputFocusedRef.current = true;
                  }}
                  onBlur={handleAddressInputBlur}
                  onChange={(event) => setAddress(event.target.value)}
                />
                <button
                  type="submit"
                  className="browser-go-button"
                  disabled={!hasBrowserApi}
                >
                  Go
                </button>
              </form>

              <BrowserStatusRow
                displayUrl={displayUrl}
                error={error}
                loading={activeTab.loading}
              />
            </>
          ) : null}
        </>
      ) : null}
      {!isManagerVariant && !workspaceSelectionMissing ? (
        <form
          className="browser-toolbar browser-toolbar-workspace"
          onSubmit={(event) => {
            event.preventDefault();
            navigate();
          }}
        >
          <button
            type="button"
            className="browser-icon-button"
            aria-label="Go back"
            title="Back"
            disabled={!activeTab?.canGoBack || !hasBrowserApi}
            onClick={() =>
              runCommand(
                (browserApi) =>
                  browserApi.browserGoBack(activeBrowserCommandTarget()),
                "Could not go back.",
              )
            }
          >
            <ArrowLeftIcon />
          </button>
          <button
            type="button"
            className="browser-icon-button"
            aria-label="Go forward"
            title="Forward"
            disabled={!activeTab?.canGoForward || !hasBrowserApi}
            onClick={() =>
              runCommand(
                (browserApi) =>
                  browserApi.browserGoForward(activeBrowserCommandTarget()),
                "Could not go forward.",
              )
            }
          >
            <ArrowRightIcon />
          </button>
          <button
            type="button"
            className="browser-icon-button"
            aria-label={activeTab?.loading ? "Stop loading" : "Reload"}
            title={activeTab?.loading ? "Stop" : "Reload"}
            disabled={!hasBrowserApi}
            onClick={() =>
              runCommand(
                (browserApi) =>
                  activeTab?.loading
                    ? browserApi.stopBrowserView(activeBrowserCommandTarget())
                    : browserApi.reloadBrowserView(
                        activeBrowserCommandTarget(),
                      ),
                "Could not update the page.",
              )
            }
          >
            {activeTab?.loading ? <StopIcon /> : <RefreshIcon />}
          </button>
          <BrowserDevToolsButton
            disabled={devToolsButtonDisabled}
            onClick={openActiveTabDevTools}
          />
          <button
            type="button"
            className={`browser-annotation-toggle ${annotationEnabled ? "active" : ""}`}
            aria-pressed={annotationEnabled}
            onClick={() => void toggleAnnotationMode()}
          >
            Annotate
          </button>
          <input
            aria-label="Workspace browser URL"
            value={address}
            placeholder={displayUrl || "https://example.com or localhost:5173"}
            onFocus={() => {
              addressInputFocusedRef.current = true;
            }}
            onBlur={handleAddressInputBlur}
            onChange={(event) => setAddress(event.target.value)}
          />
          <button
            type="submit"
            className="browser-go-button"
            disabled={!hasBrowserApi}
          >
            Go
          </button>
        </form>
      ) : null}
      {!isManagerVariant && !workspaceSelectionMissing ? (
        <BrowserStatusRow
          displayUrl={displayUrl}
          error={error}
          loading={activeTab?.loading ?? false}
        />
      ) : null}

      <div
        className={`browser-content-stage ${
          overlayCollapsed ? "overlay-collapsed" : ""
        }`}
      >
        <div ref={viewportRef} className="browser-native-viewport">
          {nativeFrozenPreview ? (
            <img
              alt=""
              aria-hidden="true"
              className="browser-native-frozen-preview"
              src={nativeFrozenPreview}
            />
          ) : nativeFrozenPreviewUnavailable ? (
            <div
              aria-hidden="true"
              className="browser-native-frozen-preview browser-native-frozen-preview-empty"
            >
              <BrowserIcon />
              <span>Browser preview paused</span>
            </div>
          ) : null}
          {managerNativeViewBlocked ? (
            <div className="browser-empty">
              <BrowserIcon />
              <span>Browser content is open in workspace.</span>
            </div>
          ) : workspaceSelectionMissing ? (
            <div className="browser-empty">
              <BrowserIcon />
              <span>Browser tab closed.</span>
            </div>
          ) : !displayUrl && isManagerVariant ? (
            <div className="browser-empty">
              <BrowserIcon />
              <span>Open a page in the right panel.</span>
            </div>
          ) : null}
        </div>
        {activeTab ? (
          overlayCollapsed ? (
            <button
              type="button"
              className="browser-related-thread-pill"
              onClick={() => setOverlayCollapsed(false)}
            >
              Browser Context
              {activeAnnotationSession?.selections.length
                ? ` · ${activeAnnotationSession.selections.length}`
                : ""}
            </button>
          ) : (
            <aside
              className="browser-related-thread"
              aria-label="Browser context"
            >
              <header>
                <div>
                  <strong>Browser Context</strong>
                  <span>For this page and thread</span>
                </div>
                <button
                  type="button"
                  aria-label="Collapse browser context"
                  onClick={() => setOverlayCollapsed(true)}
                >
                  ‹
                </button>
              </header>
              <div className="browser-context-summary">
                <div>
                  <span>Page</span>
                  <strong title={activeTab.title ?? activeTab.url ?? ""}>
                    {activeTab.title ||
                      browserDomain(activeTab.url) ||
                      "Untitled page"}
                  </strong>
                  <small>{browserDomain(activeTab.url) || "No address"}</small>
                </div>
                <div>
                  <span>Thread</span>
                  <strong>
                    {relatedThreadContext?.title ?? "No thread selected"}
                  </strong>
                  {relatedThreadContext ? (
                    <small>{relatedThreadContext.lifecycleLabel}</small>
                  ) : null}
                  {relatedThreadContext ? (
                    <button
                      type="button"
                      onClick={() =>
                        onOpenRelatedThread?.(relatedThreadContext.threadId)
                      }
                    >
                      Open
                    </button>
                  ) : null}
                </div>
              </div>
              {!relatedThreadContext && threads.length > 0 ? (
                <label>
                  <span>Attach thread</span>
                  <select
                    value={activeRelatedThreadId ?? ""}
                    onChange={(event) =>
                      selectRelatedThread(event.currentTarget.value || null)
                    }
                  >
                    <option value="">Choose a thread</option>
                    {threads.map((thread) => (
                      <option key={thread.id} value={thread.id}>
                        {deriveRelatedThreadContext(thread).title}
                      </option>
                    ))}
                  </select>
                </label>
              ) : null}
              <p className="browser-context-activity" aria-live="polite">
                {activeAnnotationSession
                  ? `${activeAnnotationSession.selections.length} selection${
                      activeAnnotationSession.selections.length === 1 ? "" : "s"
                    } in this session${
                      activeAnnotationSession.lastDelivery === "prompt"
                        ? " · Added to prompt"
                        : activeAnnotationSession.lastDelivery === "sent"
                          ? " · Sent"
                          : ""
                    }`
                  : "No selections in this session"}
              </p>
              <p className="browser-context-activity">
                {
                  draftBrowserAnnotations.filter(
                    (annotation) =>
                      annotation.threadId === activeRelatedThreadId &&
                      annotation.browserTabId === activeTab.id,
                  ).length
                }{" "}
                saved in prompt
              </p>
              {relatedThreadContext?.recentActivity ? (
                <p
                  className="browser-context-activity"
                  title={relatedThreadContext.recentActivity}
                >
                  {relatedThreadContext.recentActivity}
                </p>
              ) : null}
              {activeAnnotationSession ? (
                <section
                  className="browser-annotation-composer"
                  aria-label="Browser comment editor"
                >
                  <div className="browser-annotation-heading">
                    <div>
                      <strong>{activeTab.title || "Untitled page"}</strong>
                      <span>
                        {browserDomain(activeTab.url) || "Current page"}
                      </span>
                    </div>
                    <span>{relatedThreadContext?.title ?? "No thread"}</span>
                  </div>
                  <div className="browser-annotation-selections">
                    {activeAnnotationSession.selections.map((selection) => (
                      <span
                        className="browser-annotation-chip"
                        key={selection.id}
                        onMouseEnter={() =>
                          syncPageSelections(
                            activeAnnotationSession.selections,
                            selection.id,
                          )
                        }
                        onMouseLeave={() =>
                          syncPageSelections(
                            activeAnnotationSession.selections,
                            null,
                          )
                        }
                      >
                        <span title={selection.selectorHint}>
                          {selection.summary}
                        </span>
                        <button
                          type="button"
                          aria-label={`Remove ${selection.summary}`}
                          onClick={() =>
                            setAnnotationSession((current) => {
                              if (!current) {
                                return current;
                              }
                              const selections = current.selections.filter(
                                (candidate) => candidate.id !== selection.id,
                              );
                              syncPageSelections(selections);
                              return selections.length > 0
                                ? { ...current, selections }
                                : null;
                            })
                          }
                        >
                          ×
                        </button>
                      </span>
                    ))}
                  </div>
                  <textarea
                    value={annotationComment}
                    placeholder="Add a comment about these selections…"
                    onChange={(event) =>
                      setAnnotationComment(event.target.value)
                    }
                  />
                  <div className="browser-annotation-actions">
                    <button type="button" onClick={cancelAnnotation}>
                      Cancel
                    </button>
                    <button
                      type="button"
                      disabled={!onAddBrowserAnnotationToPrompt}
                      onClick={addAnnotationToPrompt}
                    >
                      Add to prompt
                    </button>
                    <button
                      type="button"
                      className="primary"
                      disabled={
                        !onSendBrowserAnnotation ||
                        annotationSending ||
                        activeAnnotationSession.lastDelivery !== null
                      }
                      onClick={() => void sendAnnotation()}
                    >
                      {annotationSending ? "Sending…" : "Send now"}
                    </button>
                  </div>
                </section>
              ) : null}
              {annotationError ? (
                <p className="browser-related-error">{annotationError}</p>
              ) : null}
            </aside>
          )
        ) : null}
      </div>
    </div>
  );
}

function browserDomain(url: string | null) {
  if (!url) {
    return "";
  }
  try {
    return new URL(url).hostname;
  } catch {
    return url;
  }
}

export function normalizeBrowserPanelState(
  state: BrowserPanelState | BrowserPanelActiveState,
): BrowserPanelState {
  return projectBrowserPanelStateForSurface(state, {
    activeBrowserTabId: null,
    detachedBrowserTabIds: [],
    isManagerVariant: true,
    managerSelectedBrowserTabId: null,
  }).normalizedState;
}

export function shouldClearBrowserLocalError(
  state: BrowserPanelState,
  activeTab: BrowserPanelTabState | null,
) {
  return !state.error && !activeTab?.error;
}

function browserTabsFromActiveState(state: BrowserPanelActiveState) {
  return [
    {
      id: "browser-tab-active",
      url: state.url,
      title: state.title,
      loading: state.loading,
      canGoBack: state.canGoBack,
      canGoForward: state.canGoForward,
      error: state.error,
    },
  ];
}

export function browserTabLabel(tab: BrowserPanelTabState) {
  if (tab.title?.trim()) {
    return tab.title.trim();
  }
  if (!tab.url) {
    return "New tab";
  }
  try {
    const parsed = new URL(tab.url);
    return parsed.host || tab.url;
  } catch {
    return tab.url;
  }
}

export function resolveBrowserPanelChromeLabels(
  activeTab: BrowserPanelTabState | null,
) {
  return {
    headerTitle: "Browser",
    activeTabTitle: activeTab ? browserTabLabel(activeTab) : "New tab",
  };
}

export function resolveCreatedWorkspaceBrowserTab(
  tabs: BrowserPanelTabState[],
  existingTabIds: ReadonlySet<string>,
) {
  if (tabs.length === 0) {
    return null;
  }
  if (existingTabIds.size === 0) {
    return tabs.at(-1) ?? null;
  }
  return tabs.find((tab) => !existingTabIds.has(tab.id)) ?? tabs.at(-1) ?? null;
}

export function browserBoundsFromElement(
  element: HTMLElement,
  sequence?: number,
): BrowserViewBounds {
  const rect = element.getBoundingClientRect();
  return {
    x: Math.max(0, Math.round(rect.left)),
    y: Math.max(0, Math.round(rect.top)),
    width: Math.max(0, Math.round(rect.width)),
    height: Math.max(0, Math.round(rect.height)),
    ...(sequence ? { sequence } : {}),
  };
}

export function nextBrowserBoundsSequence(ref: { current: number }): number {
  const sequence = Math.max(ref.current + 1, Date.now());
  ref.current = sequence;
  return sequence;
}

export function browserBoundsMatch(
  previous: BrowserViewBounds | null,
  next: BrowserViewBounds,
): boolean {
  return (
    previous !== null &&
    previous.x === next.x &&
    previous.y === next.y &&
    previous.width === next.width &&
    previous.height === next.height
  );
}

export function currentBrowserPanelApi(): BrowserPanelApi | null {
  if (typeof window === "undefined") {
    return null;
  }
  const browserApi = window.codexDesktop;
  if (
    !browserApi?.browserGoBack ||
    !browserApi.browserGoForward ||
    !browserApi.captureBrowserView ||
    !browserApi.closeBrowserTab ||
    !browserApi.createBrowserTab ||
    !browserApi.hideBrowserView ||
    !browserApi.navigateBrowserView ||
    !browserApi.openLink ||
    !browserApi.reloadBrowserView ||
    !browserApi.selectBrowserTab ||
    !browserApi.setBrowserViewBounds ||
    !browserApi.showBrowserView ||
    !browserApi.stopBrowserView ||
    !browserApi.subscribeBrowserState
  ) {
    return null;
  }
  return browserApi;
}

function toBrowserError(error: unknown) {
  if (error instanceof Error) {
    return error.message;
  }
  if (typeof error === "string") {
    return error;
  }
  return "Browser action failed.";
}
