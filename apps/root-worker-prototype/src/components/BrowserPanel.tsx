import { en as browserEnglish } from "../i18n/catalogs/browser";
type BrowserErrorKey = "unavailable" | "actionFailed" | "createFailed" | "devToolsFailed"
  | "switchFailed" | "closeFailed" | "externalFailed" | "backFailed" | "forwardFailed" | "updateFailed";
import { useI18n } from "../i18n/react";
import { getTranslator } from "../i18n";
import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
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
import type { BrowserAnnotationDraft } from "../lib/browserAnnotation";
import {
  deriveRelatedThreadContext,
  type RelatedThreadContext,
} from "../lib/relatedThreadContext";
import type { Thread } from "../types";
import {
  writeWorkspaceObjectDragData,
  type WorkspaceObjectDragPayload,
} from "../lib/workspaceObjectDrag";
import { ZoomableImage } from "./ZoomableImage";
import { useBrowserAnnotationController } from "./useBrowserAnnotationController";

type BrowserViewBounds = {
  x: number;
  y: number;
  width: number;
  height: number;
  sequence?: number;
};

export type BrowserPanelTabState = {
  id: string;
  threadId?: string | null;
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

export type BrowserNavigationRequest = {
  threadId: string | null;
  token: number;
  url: string;
};

type BrowserPanelActiveState = Omit<BrowserPanelTabState, "id">;

type BrowserPanelState = BrowserPanelActiveState & {
  revision: number;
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
  Partial<
    Pick<
      Window["codexDesktop"],
      | "closeReviewImagePreview"
      | "openBrowserDevTools"
      | "readReviewImageAsset"
      | "subscribeReviewImagePreview"
    >
  >;

export async function runBrowserNavigationRequest({
  browserApi,
  normalizedUrl,
  surfaceId,
  threadId,
}: {
  browserApi: BrowserPanelApi;
  normalizedUrl: string;
  surfaceId: string;
  threadId: string | null;
}) {
  return browserApi.createBrowserTab({
    target: normalizedUrl,
    activate: true,
    surfaceId,
    threadId,
  });
}

export async function completeBrowserNavigationRequest<T>({
  isCurrent,
  navigate,
  onError,
  onHandled,
  onSuccess,
  requestToken,
}: {
  isCurrent: (requestToken: number) => boolean;
  navigate: () => Promise<T>;
  onError: (error: unknown) => void;
  onHandled: (requestToken: number) => void;
  onSuccess: (result: T) => void;
  requestToken: number;
}) {
  try {
    const result = await navigate();
    if (isCurrent(requestToken)) {
      onSuccess(result);
    }
  } catch (error) {
    if (isCurrent(requestToken)) {
      onError(error);
    }
  } finally {
    onHandled(requestToken);
  }
}

type ReviewImagePreview = {
  tabId: string;
  requestId: string;
  assetHandle: string;
  objectUrl: string;
  alt: string;
  caption: string | null;
  source: string | null;
};

type BrowserDevToolsCommandPending = {
  current: boolean;
};

let browserPanelSurfaceCounter = 0;

function nextBrowserPanelSurfaceId() {
  browserPanelSurfaceCounter += 1;
  return `browser-surface-${browserPanelSurfaceCounter}`;
}

const EMPTY_BROWSER_STATE: BrowserPanelState = {
  revision: 0,
  threadId: null,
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
  const { t: tBrowser } = useI18n("browser");
  return (
    <button
      type="button"
      className="browser-icon-button"
      aria-label={tBrowser("devTools")}
      title={tBrowser("devTools")}
      disabled={disabled}
      onClick={onClick}
    >
      <CodeIcon />
    </button>
  );
}

function BrowserStatusRow({
  error,
}: {
  error: string | null;
}) {
  if (!error) return null;
  return (
    <div className="browser-status-row" role="status">
      <span className="browser-status-dot idle" />
      <span title={error}>{error}</span>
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
  threadId,
}: {
  tabs: BrowserPanelTabState[];
  activeTabId: string | null;
  activeBrowserTabId?: string | null;
  managerSelectedBrowserTabId?: string | null;
  isManagerVariant: boolean;
  detachedBrowserTabIds?: string[];
  // The thread whose tabs the manager panel shows. Omitted keeps every tab
  // (the workspace variant and legacy callers).
  threadId?: string | null;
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
    threadId,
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
  threadId,
}: {
  tabs: BrowserPanelTabState[];
  activeTabId: string | null;
  activeBrowserTabId: string | null;
  managerSelectedBrowserTabId: string | null;
  isManagerVariant: boolean;
  detachedBrowserTabIds: string[];
  threadId?: string | null;
}) {
  const detachedBrowserTabIdSet = new Set(detachedBrowserTabIds);
  // Manager tabs belong to the selected thread: tabs opened by other threads
  // (or with no thread) are never rendered in this thread's panel.
  const threadFilterActive = isManagerVariant && threadId !== undefined;
  const belongsToThread = (tab: BrowserPanelTabState) =>
    !threadFilterActive || (tab.threadId ?? null) === (threadId ?? null);
  const managerHasDetachedTabs =
    isManagerVariant && detachedBrowserTabIdSet.size > 0;
  const renderedTabs: BrowserPanelTabState[] = [];
  const selectedBrowserTabId = isManagerVariant
    ? (managerSelectedBrowserTabId ?? activeTabId)
    : activeBrowserTabId;
  let normalizedActiveTab: BrowserPanelTabState | null = null;
  let surfaceActiveTab: BrowserPanelTabState | null = null;
  let firstRenderedTab: BrowserPanelTabState | null = null;
  for (const tab of tabs) {
    const belongs = belongsToThread(tab);
    const detached = isManagerVariant && detachedBrowserTabIdSet.has(tab.id);
    const visible = belongs && !detached;
    if (tab.id === activeTabId && (!threadFilterActive || visible)) {
      normalizedActiveTab = tab;
    }
    if (visible) {
      renderedTabs.push(tab);
    }
    if (visible && firstRenderedTab === null) {
      firstRenderedTab = tab;
    }
    if (visible && tab.id === selectedBrowserTabId) {
      surfaceActiveTab = tab;
    }
  }
  normalizedActiveTab ??= threadFilterActive
    ? (renderedTabs[0] ?? null)
    : (tabs[0] ?? null);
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
    threadId?: string | null;
  },
) {
  const candidateState = state as Partial<BrowserPanelState> &
    BrowserPanelActiveState;
  const tabs = Array.isArray(candidateState.tabs)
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
      revision:
        typeof candidateState.revision === "number"
          ? candidateState.revision
          : 0,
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
  activeBrowserTabId = null,
  focusBrowserTabRequest,
  detachedBrowserTabIds = [],
  threads = [],
  relatedThreadId = null,
  onRelatedThreadChange,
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
  navigationRequest: BrowserNavigationRequest | null;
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
  onAddBrowserAnnotationToPrompt?: (
    draft: BrowserAnnotationDraft,
  ) => void | Promise<void>;
  onSendBrowserAnnotation?: (draft: BrowserAnnotationDraft) => Promise<void>;
  reopenAnnotationRequest?: {
    annotation: BrowserAnnotationDraft;
    token: number;
  } | null;
  draftBrowserAnnotations?: BrowserAnnotationDraft[];
}) {
  const { t: tBrowser, locale } = useI18n("browser");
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
    threadId: relatedThreadId as string | null,
  });
  const browserSurfaceIdRef = useRef(nextBrowserPanelSurfaceId());
  const lastBrowserTabFocusRequestTokenRef = useRef(0);
  const claimedNavigationRequestTokensRef = useRef(new Set<number>());
  const latestNavigationRequestTokenRef = useRef<number | null>(null);
  const onBrowserTabIdsChangeRef = useRef(onBrowserTabIdsChange);
  const [address, setAddress] = useState("");
  const [managerSelectedBrowserTabId, setManagerSelectedBrowserTabId] =
    useState<string | null>(null);
  const [state, setState] = useState<BrowserPanelState>(EMPTY_BROWSER_STATE);
  const stateRef = useRef<BrowserPanelState>(EMPTY_BROWSER_STATE);
  const lastAppliedBrowserStateRevisionRef = useRef(
    EMPTY_BROWSER_STATE.revision,
  );
  const [localError, setLocalError] = useState<string | { key: BrowserErrorKey } | { urlInput: string } | null>(null);
  const [openingDevTools, setOpeningDevTools] = useState(false);
  const [reviewImagePreview, setReviewImagePreview] =
    useState<ReviewImagePreview | null>(null);
  const reviewImagePreviewRef = useRef<ReviewImagePreview | null>(null);
  const reviewImageRequestEpochRef = useRef(0);
  const reviewImageActiveTabIdRef = useRef<string | null>(null);
  const [nativeFrozenPreview, setNativeFrozenPreview] = useState<string | null>(
    null,
  );
  const [nativeFrozenPreviewUnavailable, setNativeFrozenPreviewUnavailable] =
    useState(false);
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
    threadId: relatedThreadId,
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
        ...(isManagerVariant ? { threadId: relatedThreadId } : {}),
      }),
    [
      activeBrowserTabId,
      detachedBrowserTabIds,
      isManagerVariant,
      managerSelectedBrowserTabId,
      relatedThreadId,
      state.activeTabId,
      tabs,
    ],
  );
  const managerNativeViewBlocked =
    managerActiveTabDetached || (managerHasDetachedTabs && activeTab == null);
  const workspaceSelectionMissing = !isManagerVariant && activeTab == null;
  reviewImageActiveTabIdRef.current = activeTab?.id ?? null;
  nativePreviewRestoreRef.current = {
    active,
    activeTab,
    managerNativeViewBlocked,
    nativeOverlayActive,
    resizing,
  };
  const displayUrl =
    activeTab?.url ??
    (!isManagerVariant && !workspaceSelectionMissing ? state.url : "");
  const localErrorText = typeof localError === "string" ? localError
    : localError && "key" in localError ? tBrowser(localError.key)
      : localError && "urlInput" in localError ? (() => {
        const result = normalizeBrowserUrl(localError.urlInput);
        return result.ok ? null : result.reason;
      })() : null;
  const error = activeTab
    ? (localErrorText ?? activeTab.error ?? state.error)
    : localErrorText;
  const panelChromeLabels = useMemo(
    () => resolveBrowserPanelChromeLabels(activeTab),
    [activeTab, locale],
  );
  const activeRelatedThreadId = activeTab?.threadId ?? null;
  const activeRelatedThread =
    threads.find((thread) => thread.id === activeRelatedThreadId) ?? null;
  const relatedThreadContext = useMemo<RelatedThreadContext | null>(
    () =>
      activeRelatedThread
        ? deriveRelatedThreadContext(activeRelatedThread)
        : null,
    [activeRelatedThread, locale],
  );
  const {
    enabled: annotationEnabled,
    error: annotationError,
    selectionCount: annotationSelectionCount,
    toggle: toggleAnnotationMode,
  } = useBrowserAnnotationController({
    activeRelatedThreadId,
    activeTab,
    browserSurfaceId: browserSurfaceIdRef.current,
    draftBrowserAnnotations,
    formatError: toBrowserError,
    getBrowserApi: currentBrowserPanelApi,
    onAddBrowserAnnotationToPrompt,
    onSendBrowserAnnotation,
    reopenAnnotationRequest,
  });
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
    if (
      !shouldApplyBrowserStateRevision(
        lastAppliedBrowserStateRevisionRef.current,
        nextState.revision,
      )
    ) {
      return stateRef.current;
    }
    lastAppliedBrowserStateRevisionRef.current = nextState.revision;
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
  const applyBrowserCommandError = (
    commandError: unknown,
    commandRevision: number,
    fallbackError: BrowserErrorKey = "actionFailed",
  ) => {
    if (
      shouldApplyBrowserCommandError(
        commandRevision,
        lastAppliedBrowserStateRevisionRef.current,
      )
    ) {
      const raw = commandError instanceof Error ? commandError.message
        : typeof commandError === "string" ? commandError : "";
      setLocalError(raw || { key: fallbackError });
    }
  };
  const showNativeBrowserView = async (
    browserApi: BrowserPanelApi,
    tab: BrowserPanelTabState | null = activeTab,
  ) => {
    const viewport = viewportRef.current;
    if (!viewport) {
      return;
    }
    const bounds = {
      ...browserBoundsFromElement(
        viewport,
        nextBrowserBoundsSequence(boundsSequenceRef),
      ),
      surfaceId: browserSurfaceIdRef.current,
      tabId: tab?.id ?? null,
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

  useEffect(() => {
    const browserApi = currentBrowserPanelApi();
    if (!browserApi?.subscribeReviewImagePreview) {
      return undefined;
    }
    const closeIssuedHandle = (event: {
      tabId: string;
      assetHandle?: string;
      requestId?: string;
    }) => {
      if (
        event.assetHandle &&
        event.requestId &&
        browserApi.closeReviewImagePreview
      ) {
        void browserApi
          .closeReviewImagePreview({
            tabId: event.tabId,
            assetHandle: event.assetHandle,
            requestId: event.requestId,
          })
          .catch(() => {});
      }
    };
    const disposePreview = (preview: ReviewImagePreview | null) => {
      if (!preview) {
        return;
      }
      URL.revokeObjectURL(preview.objectUrl);
      closeIssuedHandle(preview);
      if (reviewImagePreviewRef.current === preview) {
        reviewImagePreviewRef.current = null;
        setReviewImagePreview(null);
      }
    };
    const unsubscribe = browserApi.subscribeReviewImagePreview((event) => {
      // The host channel is window-level, but a handle belongs to the surface
      // that owns the tab. A non-owning panel must never revoke it, or the
      // owning panel's later read is rejected as a stale handle.
      if (
        event.type === "open" &&
        event.surfaceId &&
        event.surfaceId !== browserSurfaceIdRef.current
      ) {
        return;
      }
      if (event.tabId !== reviewImageActiveTabIdRef.current) {
        if (event.type === "open") {
          closeIssuedHandle(event);
        }
        return;
      }
      if (event.type === "invalidate") {
        reviewImageRequestEpochRef.current += 1;
        disposePreview(reviewImagePreviewRef.current);
        return;
      }
      if (
        !event.assetHandle ||
        !event.requestId ||
        !browserApi.readReviewImageAsset
      ) {
        return;
      }
      const requestEpoch = ++reviewImageRequestEpochRef.current;
      const commandRevision = lastAppliedBrowserStateRevisionRef.current;
      void browserApi
        .readReviewImageAsset({
          tabId: event.tabId,
          assetHandle: event.assetHandle,
        })
        .then((asset) => {
          if (
            requestEpoch !== reviewImageRequestEpochRef.current ||
            reviewImageActiveTabIdRef.current !== event.tabId
          ) {
            closeIssuedHandle(event);
            return;
          }
          const blobBytes =
            asset.bytes.buffer instanceof ArrayBuffer
              ? new Uint8Array(
                  asset.bytes.buffer,
                  asset.bytes.byteOffset,
                  asset.bytes.byteLength,
                )
              : Uint8Array.from(asset.bytes);
          const objectUrl = URL.createObjectURL(
            new Blob([blobBytes], { type: asset.mimeType }),
          );
          if (
            requestEpoch !== reviewImageRequestEpochRef.current ||
            reviewImageActiveTabIdRef.current !== event.tabId
          ) {
            URL.revokeObjectURL(objectUrl);
            closeIssuedHandle(event);
            return;
          }
          disposePreview(reviewImagePreviewRef.current);
          const preview = {
            tabId: event.tabId,
            requestId: event.requestId!,
            assetHandle: event.assetHandle!,
            objectUrl,
            alt: event.alt || "Review image",
            caption: event.caption ?? null,
            source: event.source ?? null,
          };
          reviewImagePreviewRef.current = preview;
          setReviewImagePreview(preview);
        })
        .catch((error) => {
          closeIssuedHandle(event);
          if (requestEpoch === reviewImageRequestEpochRef.current) {
            applyBrowserCommandError(error, commandRevision);
          }
        });
    });
    return () => {
      reviewImageRequestEpochRef.current += 1;
      unsubscribe();
      disposePreview(reviewImagePreviewRef.current);
    };
  }, [activeTab?.id]);

  useEffect(() => {
    if (activeRelatedThreadId) {
      onRelatedThreadChange?.(activeRelatedThreadId);
    }
  }, [activeRelatedThreadId]);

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
      setLocalError({ key: "unavailable" });
      return;
    }
    workspaceBrowserTabCreatePendingRef.current = true;
    const existingTabIds = new Set(stateRef.current.tabs.map((tab) => tab.id));
    setLocalError(null);
    const commandRevision = lastAppliedBrowserStateRevisionRef.current;
    void browserApi
      .createBrowserTab({
        activate: false,
        threadId: relatedThreadId,
      })
      .then((nextState) => {
        const normalizedState = applyBrowserState(nextState);
        const createdTab = resolveCreatedWorkspaceBrowserTab(
          normalizedState.tabs,
          existingTabIds,
        );
        if (createdTab) {
          if (active && !nativeOverlayActive && !resizing) {
            const showRevision = lastAppliedBrowserStateRevisionRef.current;
            void showNativeBrowserView(browserApi, createdTab).catch((error) =>
              applyBrowserCommandError(error, showRevision),
            );
          }
          onWorkspaceBrowserTabBound?.({
            kind: "browser",
            browserTabId: createdTab.id,
            threadId: createdTab.threadId,
            title: createdTab.title,
            url: createdTab.url,
          });
        }
      })
      .catch((commandError) =>
        applyBrowserCommandError(
          commandError,
          commandRevision,
          "createFailed",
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

  useLayoutEffect(() => {
    latestNavigationRequestTokenRef.current = navigationRequest?.token ?? null;
  }, [navigationRequest]);

  useEffect(() => {
    if (!navigationRequest) {
      claimedNavigationRequestTokensRef.current.clear();
      return;
    }
    if (
      claimedNavigationRequestTokensRef.current.has(navigationRequest.token)
    ) {
      return;
    }
    claimedNavigationRequestTokensRef.current.add(navigationRequest.token);
    const normalized = normalizeBrowserUrl(navigationRequest.url);
    if (!normalized.ok) {
      setLocalError({ urlInput: navigationRequest.url });
      onNavigationRequestHandled?.(navigationRequest.token);
      return;
    }
    setAddress(normalized.url);
    lastAddressTabIdRef.current = activeTab?.id ?? null;
    setLocalError(null);
    const commandRevision = lastAppliedBrowserStateRevisionRef.current;
    const browserApi = currentBrowserPanelApi();
    if (!browserApi) {
      setLocalError({ key: "unavailable" });
      onNavigationRequestHandled?.(navigationRequest.token);
      return;
    }
    const requestToken = navigationRequest.token;
    void completeBrowserNavigationRequest({
      requestToken,
      isCurrent: (token) => latestNavigationRequestTokenRef.current === token,
      navigate: () =>
        runBrowserNavigationRequest({
          browserApi,
          normalizedUrl: normalized.url,
          surfaceId: browserSurfaceIdRef.current,
          threadId: navigationRequest.threadId,
        }),
      onSuccess: (nextState) => {
        setAddress(normalized.url);
        applyBrowserState(nextState);
      },
      onError: (navigationError) =>
        applyBrowserCommandError(navigationError, commandRevision),
      onHandled: (token) => onNavigationRequestHandled?.(token),
    });
  }, [activeTab, navigationRequest, onNavigationRequestHandled]);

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
      "switchFailed",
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
      "switchFailed",
    );
  }, [active, activeTab?.id, isManagerVariant, state.activeTabId]);

  useLayoutEffect(() => {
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
      workspaceSelectionMissing ||
      nativeOverlayActive ||
      reviewImagePreview !== null ||
      resizing ||
      managerNativeViewBlocked ||
      // In the manager variant a thread's visible tabs can all be closed while
      // the window-level panel still owns tabs belonging to other threads (or
      // no thread). Never show those tabs' native view in this surface: without
      // a surface tab the host falls back to the panel's active tab and paints
      // that page over the empty state.
      activeTab == null;
    const hideBrowserViewIfOwned = () => {
      const commandRevision = lastAppliedBrowserStateRevisionRef.current;
      void browserApi
        .hideBrowserView({ surfaceId })
        .then((nextState) => applyBrowserState(nextState))
        .catch((error) => applyBrowserCommandError(error, commandRevision));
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
      const commandRevision = lastAppliedBrowserStateRevisionRef.current;
      void browserApi
        .setBrowserViewBounds(bounds)
        .catch((error) => applyBrowserCommandError(error, commandRevision));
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
      const commandRevision = lastAppliedBrowserStateRevisionRef.current;
      void browserApi
        .showBrowserView(bounds)
        .then((nextState) => {
          applyBrowserState(nextState);
        })
        .catch((error) => applyBrowserCommandError(error, commandRevision));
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
      const commandRevision = lastAppliedBrowserStateRevisionRef.current;
      void browserApi
        .hideBrowserView({ surfaceId })
        .catch((error) => applyBrowserCommandError(error, commandRevision));
    };
  }, [
    active,
    activeTab?.id,
    managerNativeViewBlocked,
    nativeOverlayActive,
    reviewImagePreview,
    resizing,
  ]);

  useEffect(() => {
    const browserApi = currentBrowserPanelApi();
    const surfaceId = browserSurfaceIdRef.current;
    const requestId = nativePreviewRequestRef.current + 1;
    nativePreviewRequestRef.current = requestId;
    const commandRevision = lastAppliedBrowserStateRevisionRef.current;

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
        void showNativeBrowserView(browserApi).catch((error) => {
          if (nativePreviewRequestRef.current === requestId) {
            applyBrowserCommandError(error, commandRevision);
          }
        });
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
    })().catch((error) => {
      if (nativePreviewRequestRef.current === requestId) {
        applyBrowserCommandError(error, commandRevision);
      }
    });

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
      setLocalError({ urlInput: address });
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
      setLocalError({ key: "unavailable" });
      return;
    }
    const commandRevision = lastAppliedBrowserStateRevisionRef.current;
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
      applyBrowserCommandError(navigationError, commandRevision),
    );
  };

  const runCommand = (
    command: (browserApi: BrowserPanelApi) => Promise<BrowserPanelState>,
    fallbackError: BrowserErrorKey,
  ) => {
    if (workspaceSelectionMissing) {
      return;
    }
    const browserApi = currentBrowserPanelApi();
    if (!browserApi) {
      setLocalError({ key: "unavailable" });
      return;
    }
    setLocalError(null);
    const commandRevision = lastAppliedBrowserStateRevisionRef.current;
    void (async () => {
      await selectBrowserTabForSurfaceIfNeeded(browserApi);
      return command(browserApi);
    })()
      .then(applyBrowserState)
      .catch((commandError) =>
        applyBrowserCommandError(commandError, commandRevision, fallbackError),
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
    const commandRevision = lastAppliedBrowserStateRevisionRef.current;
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
        applyBrowserCommandError(
          commandError,
          commandRevision,
          "devToolsFailed",
        ),
      );
  };
  const devToolsButtonDisabled =
    !activeTab || !hasBrowserDevToolsApi || openingDevTools;

  const createTab = () => {
    const browserApi = currentBrowserPanelApi();
    if (!browserApi) {
      setLocalError({ key: "unavailable" });
      return;
    }
    setLocalError(null);
    runCommand(
      (api) => api.createBrowserTab({ threadId: relatedThreadId }),
      "createFailed",
    );
  };

  const selectTab = (tabId: string) => {
    if (tabId === state.activeTabId) {
      return;
    }
    runCommand(
      (browserApi) => browserApi.selectBrowserTab(tabId),
      "switchFailed",
    );
  };

  const closeTab = (tabId: string) => {
    runCommand(
      (browserApi) => browserApi.closeBrowserTab(tabId),
      "closeFailed",
    );
  };

  const browserTabDragPayload = useCallback(
    (tab: BrowserPanelTabState): BrowserWorkspaceTabDescriptor => ({
      kind: "browser",
      browserTabId: tab.id,
      threadId: tab.threadId ?? null,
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
              aria-label={tBrowser("openExternalPage")}
              title={tBrowser("openExternal")}
              disabled={!displayUrl || !hasBrowserApi}
              onClick={() => {
                if (!displayUrl) {
                  return;
                }
                runCommand(
                  (browserApi) =>
                    browserApi.openLink(displayUrl).then(() => state),
                  "externalFailed",
                );
              }}
            >
              <OpenIcon />
            </button>
          </header>

          <div
            className="browser-tab-strip"
            role="tablist"
            aria-label={tBrowser("tabs")}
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
                      aria-label={getTranslator("browser")("closeNamedTab", { title: browserTabLabel(tab) })}
                      title={getTranslator("browser")("closeTab")}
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
              <button
                type="button"
                className="browser-icon-button browser-new-tab-button workspace-tab-add-button"
                aria-label={tBrowser("newBrowserTab")}
                title={tBrowser("newTab")}
                disabled={!hasBrowserApi}
                onClick={createTab}
              >
                <PlusIcon />
              </button>
            </div>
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
                  aria-label={tBrowser("goBack")}
                  title={tBrowser("back")}
                  disabled={!activeTab.canGoBack || !hasBrowserApi}
                  onClick={() =>
                    runCommand(
                      (browserApi) =>
                        browserApi.browserGoBack(activeBrowserCommandTarget()),
                      "backFailed",
                    )
                  }
                >
                  <ArrowLeftIcon />
                </button>
                <button
                  type="button"
                  className="browser-icon-button"
                  aria-label={tBrowser("goForward")}
                  title={tBrowser("forward")}
                  disabled={!activeTab.canGoForward || !hasBrowserApi}
                  onClick={() =>
                    runCommand(
                      (browserApi) =>
                        browserApi.browserGoForward(
                          activeBrowserCommandTarget(),
                        ),
                      "forwardFailed",
                    )
                  }
                >
                  <ArrowRightIcon />
                </button>
                <button
                  type="button"
                  className="browser-icon-button"
                  aria-label={activeTab.loading ? tBrowser("stopLoading") : tBrowser("reload")}
                  title={activeTab.loading ? tBrowser("stop") : tBrowser("reload")}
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
                      "updateFailed",
                    )
                  }
                >
                  {activeTab.loading ? <StopIcon /> : <RefreshIcon />}
                </button>
                <BrowserDevToolsButton
                  disabled={devToolsButtonDisabled}
                  onClick={openActiveTabDevTools}
                />
                <input
                  aria-label={tBrowser("url")}
                  value={address}
                  placeholder={tBrowser("urlPlaceholder")}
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
                  {tBrowser("go")}
                </button>
                <button
                  type="button"
                  className={`browser-annotation-toggle ${annotationEnabled ? "active" : ""}`}
                  aria-pressed={annotationEnabled}
                  onClick={() => void toggleAnnotationMode()}
                >
                  {tBrowser("annotate")}
                </button>
              </form>

              <BrowserStatusRow
                error={error}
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
            aria-label={tBrowser("goBack")}
            title={tBrowser("back")}
            disabled={!activeTab?.canGoBack || !hasBrowserApi}
            onClick={() =>
              runCommand(
                (browserApi) =>
                  browserApi.browserGoBack(activeBrowserCommandTarget()),
                "backFailed",
              )
            }
          >
            <ArrowLeftIcon />
          </button>
          <button
            type="button"
            className="browser-icon-button"
            aria-label={tBrowser("goForward")}
            title={tBrowser("forward")}
            disabled={!activeTab?.canGoForward || !hasBrowserApi}
            onClick={() =>
              runCommand(
                (browserApi) =>
                  browserApi.browserGoForward(activeBrowserCommandTarget()),
                "forwardFailed",
              )
            }
          >
            <ArrowRightIcon />
          </button>
          <button
            type="button"
            className="browser-icon-button"
            aria-label={activeTab?.loading ? tBrowser("stopLoading") : tBrowser("reload")}
            title={activeTab?.loading ? tBrowser("stop") : tBrowser("reload")}
            disabled={!hasBrowserApi}
            onClick={() =>
              runCommand(
                (browserApi) =>
                  activeTab?.loading
                    ? browserApi.stopBrowserView(activeBrowserCommandTarget())
                    : browserApi.reloadBrowserView(
                        activeBrowserCommandTarget(),
                      ),
                "updateFailed",
              )
            }
          >
            {activeTab?.loading ? <StopIcon /> : <RefreshIcon />}
          </button>
          <BrowserDevToolsButton
            disabled={devToolsButtonDisabled}
            onClick={openActiveTabDevTools}
          />
          <input
            aria-label={tBrowser("workspaceUrl")}
            value={address}
            placeholder={displayUrl || tBrowser("urlPlaceholder")}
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
            {tBrowser("go")}
          </button>
          <button
            type="button"
            className={`browser-annotation-toggle ${annotationEnabled ? "active" : ""}`}
            aria-pressed={annotationEnabled}
            onClick={() => void toggleAnnotationMode()}
          >
            {tBrowser("annotate")}
          </button>
        </form>
      ) : null}
      {!isManagerVariant && !workspaceSelectionMissing ? (
        <BrowserStatusRow
          error={error}
        />
      ) : null}
      {activeTab ? (
        <div
          className="browser-thread-binding"
          data-thread-id={activeRelatedThreadId ?? ""}
        >
          {tBrowser("threadBinding", { title: relatedThreadContext?.title ?? tBrowser("noThread") })}
        </div>
      ) : null}
      {annotationEnabled || annotationError ? (
        <div
          className={`browser-annotation-status ${
            annotationError ? "error" : ""
          }`}
          role={annotationError ? "alert" : "status"}
        >
          {annotationError ??
            (annotationSelectionCount !== null
              ? tBrowser("selected", { count: annotationSelectionCount })
              : tBrowser("selecting"))}
        </div>
      ) : null}

      <div className="browser-content-stage">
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
              <span>{tBrowser("paused")}</span>
            </div>
          ) : null}
          {!activeTab && error ? (
            <div className="browser-empty" role="alert">
              <BrowserIcon />
              <span>{error}</span>
            </div>
          ) : managerNativeViewBlocked ? (
            <div className="browser-empty">
              <BrowserIcon />
              <span>{tBrowser("inWorkspace")}</span>
            </div>
          ) : workspaceSelectionMissing ? (
            <div className="browser-empty">
              <BrowserIcon />
              <span>{tBrowser("tabClosed")}</span>
            </div>
          ) : !displayUrl && isManagerVariant ? (
            <div className="browser-empty">
              <BrowserIcon />
              <span>{tBrowser("openPage")}</span>
            </div>
          ) : null}
        </div>
      </div>
      {reviewImagePreview ? (
        <ZoomableImage
          src={reviewImagePreview.objectUrl}
          alt={reviewImagePreview.alt}
          caption={[reviewImagePreview.caption, reviewImagePreview.source]
            .filter(Boolean)
            .join(" · ")}
          hideTrigger
          open
          onOpenChange={(open) => {
            if (open) {
              return;
            }
            const preview = reviewImagePreview;
            reviewImageRequestEpochRef.current += 1;
            const closeRequestEpoch = reviewImageRequestEpochRef.current;
            const commandRevision = lastAppliedBrowserStateRevisionRef.current;
            URL.revokeObjectURL(preview.objectUrl);
            reviewImagePreviewRef.current = null;
            setReviewImagePreview(null);
            void currentBrowserPanelApi()
              ?.closeReviewImagePreview?.({
                tabId: preview.tabId,
                assetHandle: preview.assetHandle,
                requestId: preview.requestId,
              })
              .catch((error) => {
                if (reviewImageRequestEpochRef.current === closeRequestEpoch) {
                  applyBrowserCommandError(error, commandRevision);
                }
              });
          }}
        />
      ) : null}
    </div>
  );
}

// Test seam: exported for RightPanel.test.tsx. Production never calls this
// wrapper; the panel always projects through projectBrowserPanelStateForSurface.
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

export function shouldApplyBrowserStateRevision(
  lastAppliedRevision: number,
  nextRevision: number,
) {
  return nextRevision >= lastAppliedRevision;
}

export function shouldApplyBrowserCommandError(
  commandRevision: number,
  lastAppliedRevision: number,
) {
  return commandRevision >= lastAppliedRevision;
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
      threadId: state.threadId,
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
    return getTranslator("browser")("newTab");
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
    headerTitle: getTranslator("browser")("browser"),
    activeTabTitle: activeTab ? browserTabLabel(activeTab) : getTranslator("browser")("newTab"),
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
  return browserEnglish.actionFailed;
}
