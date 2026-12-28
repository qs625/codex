import {
  type ChangeEvent,
  type ClipboardEvent,
  type CSSProperties,
  type ComponentProps,
  type DragEvent,
  type LazyExoticComponent,
  type PointerEvent,
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  beginClientOperation, clientPhaseStart, endClientPhase, finishClientOperation,
  endClientReadRpc,
  isCurrentClientRead, isClientOperationCommit,
  CLIENT_OUTPUT_TRACE_ENABLED, traceClientOutput,
  outputSummary, outputWitness, type OutputWitness,
  type ClientPerformanceOperation,
} from "./lib/clientPerformance";

import {
  buildBlankChatThreadDraft,
  ConversationPanel,
  SidebarPanel,
} from "./components/Panels";
import { type GitDiffPreviewState } from "./components/RightPanel";
import type { RetryRowState } from "./components/RetryStatusCard";
import { recordedFileChangePreview } from "./components/useGitDiffPreviewController";
import type { OpenRecordedPatch } from "./components/FileChangeRow";
import { canRetainRecordedPatchOrigin, restoreRecordedPatchOrigin } from "./lib/recordedPatchReturn";
import { dropRecordedPatchStatesForThreads } from "./lib/recordedFileChange";
import {
  BrowserPanel,
  type BrowserWorkspaceTabDescriptor,
} from "./components/BrowserPanel";
import { registerAppErrorDiagnosticContextProvider } from "./components/AppErrorBoundary";
import { useAppAnnotationController } from "./components/AppAnnotation";
import { AppPreferences } from "./components/AppPreferences";
import { AuthFailureBanner } from "./components/AuthFailureBanner";
import { useCloudAgentSnapshot } from "./lib/useCloudAgentSnapshot";
import { CloudAgentSidebarGroup } from "./components/CloudAgentSidebar";
import "./components/CloudAgentConsole.css";
import { createCloudAgentBridgeApi } from "./lib/cloudAgentBridge";
import { resumeCloudThreadFlow } from "./lib/cloudAgentResume";
import { CloudSpawnPoller } from "./components/CloudSpawnPoller";
import {
  broadcastCloudAuthChanged,
  refreshCloudAuthStatus,
  setCloudAuthStatus,
  useCloudAuthStatus,
} from "./lib/useCloudAuthStatus";
import { requestCloudLogin } from "./lib/cloudLogin";
import { isWebRuntime } from "./lib/runtimeMode";
import {
  cloudThreadDisplayName,
  cloudThreadIdSet,
  excludeCloudThreads,
  isCloudRowPending,
  isCloudThreadInactive,
  resolveComposerModelCatalogThreadId,
  resolveCloudThreadRowState,
} from "./lib/cloudThreadConnection";
import { useCloudThreadConnections } from "./lib/useCloudThreadConnections";
import {
  buildCloudThreadPlaceholder,
  cloudRowAgentPath,
} from "./lib/cloudThreadConversation";
import {
  findCloudRowByIdOrSpawnId,
  resolveCloudThreadOpenPlan,
} from "./lib/cloudThreadOpen";
import { CloudThreadStatusBar } from "./components/CloudThreadStatusBar";
import { useI18n } from "./i18n/react";
import type { MessageKey } from "./i18n";
import type { AppProductError } from "./i18n/catalogs/app";
import { appErrorText, appText, en as appEnglish } from "./i18n/catalogs/app";
import { useApprovalRequestController } from "./components/useApprovalRequestController";
import { useUserInputRequestController } from "./components/useUserInputRequestController";
import { useFilePreviewController } from "./components/useFilePreviewController";
import { useFileTreeController } from "./components/useFileTreeController";
import { usePanelResizeController } from "./components/usePanelResizeController";
import { useProjectResourcesController } from "./components/useProjectResourcesController";
import { useRunConfigController } from "./components/useRunConfigController";
import { useSelfCommandController } from "./components/useSelfCommandController";
import { useThreadGoalController } from "./components/useThreadGoalController";
import {
  isSelfCommandShortcut,
  SelfCommandDialog,
} from "./components/SelfCommandDialog";
import { TerminalPanel } from "./components/TerminalPanel";
import { AnnotationInputInspector } from "./components/AnnotationInputInspector";
import type { ConfigWorkspaceHandle } from "./components/ConfigWorkspace";
import {
  BrowserIcon,
  DocumentIcon,
  PlusIcon,
  RobotIcon,
  TerminalIcon,
  XIcon,
} from "./components/icons";
import {
  annotationOnlyComposerDraft,
  clearComposerDraft,
  consumeSubmittedComposerDraft,
  getComposerDraft,
  hasComposerContent,
  isClearComposerCommand,
  isCompactComposerCommand,
  parseGoalComposerCommand,
  removeConversationAnnotationSnapshot,
  updateComposerDraft,
  type ComposerDraft,
  type ComposerDraftsByThreadId,
} from "./lib/composerDraft";
import { buildConversationState } from "./lib/conversation";
import {
  collectInitContextSnapshots,
  contextSectionPreferenceId,
  readInitContextPreferences,
  resolveContextSectionIndex,
  resolveSelectedInitContextItem,
  resolveBlankThreadInitContextItem,
  storeInitContextPreferences,
  type ContextInspectorMode,
} from "./lib/contextInspector";
import { filterConversationCellsForDisplay } from "./lib/conversationPresentation";
import { foldConversationActivity } from "./lib/conversationActivityFold";
import {
  isConversationNearBottom,
  shouldTrackConversationScroll,
  type ConversationScrollMemory,
} from "./lib/conversationScroll";
import {
  shouldRestoreProjectFilePreview,
} from "./lib/filePreviewMemory";
import {
  checkComposerImageBatch,
  readImageBlob,
  revokeComposerImage,
} from "./lib/images";
import { revokeComposerFile, selectedComposerFile } from "./lib/composerFiles";
import type { OpenUserLink } from "./lib/markdown";
import {
  editConversationAnnotationDraftComment,
  isAppDomAnnotationDraft,
  upsertConversationAnnotationDraft,
  type AppDomAnnotationDraft,
  type BrowserAnnotationDraft,
  type ConversationAnnotationDraft,
} from "./lib/browserAnnotation";
import {
  readStoredRightPanelView,
  readStoredRightPanelThreadStates,
  rightPanelThreadStorageKey,
  resolveRightPanelCollapsed,
  resolveRightPanelViewForRuntime,
  storeRightPanelThreadStates,
  type RightPanelThreadState,
  type RightPanelThreadStates,
} from "./lib/rightPanelView";
import {
  findInspectableToolItem,
  selectInspectableToolTransactionIds,
  shouldPruneToolInspectorSelection,
} from "./lib/toolInspector";
import type { MonitorSummary } from "./lib/threadAnalysis";
import {
  isSafeRendererRecoverySearch,
  pickRendererRetryThread,
  rendererContextThreadId,
} from "./lib/rendererRecovery";
import {
  hasWorkspaceObjectDragData,
  readWorkspaceObjectDragData,
  writeWorkspaceObjectDragData,
  type WorkspaceObjectDragPayload,
} from "./lib/workspaceObjectDrag";
import { isAppServerRecovering } from "./lib/appServerRecovery";
import { runtimeText } from "./i18n/catalogs/runtime";
import {
  applyRunConfigSelectionToThread,
  type ThreadRunConfigSelection,
} from "./lib/sendMessagePayload";
import {
  beginThreadMessageSubmission,
  createThreadMessageSubmissionGate,
  submitThreadMessage,
} from "./lib/sendMessageFlow";
import type { ComposerSlashCommandId } from "./lib/slashMenu";
import {
  clearDismissedAuthFailureReason,
  dismissAuthFailureNotice,
  isAuthFailureNoticeVisible,
  readDismissedAuthFailureReason,
} from "./lib/authFailureNotice";
import { isThreadNotFoundError, toErrorMessage, UiError } from "./lib/shared";
import { maybeNotifyProjectThreadCompleted } from "./lib/systemNotification";
import { isChatCompatCwd } from "./lib/chatCompat";
import {
  compactCompletionConvergenceAction,
  decideThreadSelectionAction,
  isSelectedThreadLoading,
  nextThreadReadRequestId,
  resolveThreadReadSnapshotDecision,
  shouldFinalizeThreadReadRequest,
} from "./lib/threadSelectionPolicy";
import { createThreadSubscriptionCoordinator } from "./lib/threadHydrationGate";
import {
  addStoppingThreadId,
  removeStoppingThreadId,
  removeStoppingThreadIds,
} from "./lib/stoppingThreads";
import {
  applyRetryAttempt,
  clearRetryRowForThread,
  latestCompactCellId,
  shouldAcceptRetryAttemptForActiveTurn,
  type RetryRowAnchor,
} from "./lib/retryRowState";
import {
  appendAgentDelta,
  appendCommandExecutionDelta,
  acceptAuthoritativeThreadSnapshot,
  applyOrQueueInitializedThreadUpdate,
  applyPendingThreadUpdates,
  buildLocalAgentSidebar,
  buildSidebarNavigationIndex,
  buildSidebarStructureKey,
  canReclaimIdleThreadTurns,
  getAgentRoleLabel,
  getThreadItemNotificationSyntheticTurnStatus,
  getThreadSubtreeIds,
  getThreadSubtreeIdsChildrenFirst,
  getThreadItemNotificationTargetThreadIds,
  getThreadDepth,
  getInterruptibleTurn,
  getThreadLabel,
  getThreadPath,
  getThreadPresenceLabel,
  isCompletedFinalLifecycleStatus,
  isActiveTurnMismatchError,
  isRootThread,
  isSubagentThread,
  markThreadCommandExecutionRunning,
  normalizeProjectCwd,
  normalizeThreadSnapshot,
  pickBootstrapInitialLocalThread,
  pickInitialLocalThread,
  pendingInputEqual,
  queuePendingThreadUpdate,
  reclaimThreadTurns,
  retractThreadItems,
  resolveSelectedThread,
  type SelectedThreadHint,
  selectThreadTreeSession,
  threadSidebarSelectionReveal,
  threadDisplayStatusClass,
  threadStatusClass,
  updateThreadItemNotification,
  updateThreadLifecycleStatusFromNotification,
  updateThreadSkills,
  updateThreadTurnNotification,
  updateThreadTurnSnapshot,
  upsertThread,
  upsertThreadSubscriptionMetadataPreservingTurns,
  type ThreadUpdate,
} from "./lib/thread";
import {
  collapsedThreadIdsFromPreferences,
  emptyThreadTreeSelectionRevealState,
  expandedThreadIdsFromPreferences,
  readThreadTreeExpansionPreferences,
  reconcileThreadTreeExpansionPreferences,
  reconcileThreadTreeSelectionReveal,
  removeThreadTreeExpansionPreferences,
  removeThreadTreeSelectionRevealIds,
  setThreadTreeExpansionPreference,
  storeThreadTreeExpansionPreferences,
  suppressThreadTreeSelectionReveal,
} from "./lib/threadTreeExpansionPreferences";
import {
  applyStoredWorkspaceTabOrder,
  closeWorkspaceTabById,
  readStoredWorkspaceTabOrder,
  reorderWorkspaceTabs,
  resolveActiveWorkspaceTabId,
  storeWorkspaceTabOrder,
  syncConversationWorkspaceTabs,
  upsertWorkspaceTab,
  type WorkspaceObjectTab,
  type WorkspaceTabDropPlacement,
} from "./lib/workspaceTabs";
import type {
  BootstrapResponse,
  ConversationCell,
  AppServerErrorNotification,
  AppServerRetryAttemptNotification,
  AuthFailure,
  ComposerImage,
  ComposerFile,
  DraftSkill,
  FilePanelView,
  FilePreview,
  NewThreadDraft,
  NotificationEnvelope,
  RightPanelView,
  Thread,
  ThreadContextUsage,
  CacheUsageSnapshot,
  ThreadGoal,
  ThreadItem,
  ThreadSkill,
  ThreadTokenUsage,
  ThreadUsage,
  SidebarTab,
  Turn,
} from "./types";

const RIGHT_PANEL_COLLAPSED_WIDTH = 46;
const THREAD_SUBSCRIPTION_IDLE_UNSUBSCRIBE_MS = 10 * 60 * 1000;
const SELECTED_THREAD_STORAGE_KEY = "morpheus.rootWorker.selectedThreadId";
const EMPTY_GIT_DIFF_PREVIEW: GitDiffPreviewState = {
  loading: false,
  diff: null,
  error: null,
};
const PANEL_RESIZER_WIDTH = 4;

type LazyRightPanelExport =
  | "FilePreviewPanel"
  | "GitDiffPreviewPanel"
  | "RightPanel";

function lazyRightPanelComponent<ExportName extends LazyRightPanelExport>(
  exportName: ExportName,
): LazyExoticComponent<
  (typeof import("./components/RightPanel"))[ExportName]
>;
function lazyRightPanelComponent(exportName: LazyRightPanelExport) {
  return lazy(async () => {
    const module = await import("./components/RightPanel");
    return {
      default: module[exportName],
    };
  });
}

const FilePreviewPanel = lazyRightPanelComponent("FilePreviewPanel");
const GitDiffPreviewPanel = lazyRightPanelComponent("GitDiffPreviewPanel");
const RightPanel = lazyRightPanelComponent("RightPanel");

// The config workspace (and its QR-code dependency) is only mounted when the
// user opens the Config tab, so it must not sit on the first-paint critical
// path. It stays a dynamic import like the right panel above.
const ConfigWorkspace = lazy(async () => {
  const module = await import("./components/ConfigWorkspace");
  return { default: module.ConfigWorkspace };
});

// The sidebar cloud "+" dialog loads the create wizard on demand.
const CloudAgentCreateDialog = lazy(async () => {
  const module = await import("./components/CloudAgentCreateDialog");
  return { default: module.CloudAgentCreateDialog };
});

// The tool inspector only mounts after the user opens a specific tool result,
// so it must not be part of the first-paint chunk.
const ToolInspectorPanel = lazy(async () => {
  const module = await import("./components/ToolInspector");
  return { default: module.ToolInspectorPanel };
});


function conversationWorkspaceTabId(threadId: string) {
  return `conversation:${threadId}`;
}

function fileWorkspaceTabId(rootId: string | null, path: string) {
  return `file:${rootId ?? "workspace"}:${path}`;
}

function browserWorkspaceTabId(tabId: string | null = null) {
  return `browser:${tabId ?? "active"}`;
}

function terminalWorkspaceTabId(tabId: string | null = null) {
  return `terminal:${tabId ?? "active"}`;
}

function gitDiffWorkspaceTabId(targetId: string) {
  return `diff:${targetId}`;
}

function workspaceTabForThread(
  thread: Thread,
  cloudRows?: ReadonlyMap<string, { threadId: string; name: string }>,
): WorkspaceObjectTab {
  const title = getThreadLabel(thread);
  const resolvedTitle =
    cloudThreadDisplayName(cloudRows?.get(thread.id), title) ?? title;
  return {
    id: conversationWorkspaceTabId(thread.id),
    kind: "conversation",
    title: resolvedTitle,
    subtitle: isRootThread(thread)
      ? getAgentRoleLabel(thread)
      : getThreadPresenceLabel(thread),
    threadId: thread.id,
  };
}

// Metadata-only fingerprint of the conversation tab a thread would produce.
// Streaming turn/token updates never change these fields, so the workspace-tab
// sync effect can skip rebuilding its per-thread map on every token.
function workspaceTabThreadKey(
  thread: Thread,
  cloudRows?: ReadonlyMap<string, { threadId: string; name: string }>,
): string {
  const tab = workspaceTabForThread(thread, cloudRows);
  return JSON.stringify([
    tab.id,
    tab.title,
    tab.subtitle ?? null,
    tab.threadId ?? null,
  ]);
}

function workspaceTabForFile(
  preview: FilePreview,
  rootId: string | null,
): WorkspaceObjectTab {
  const displayPath = preview.displayPath || preview.path;
  return {
    id: fileWorkspaceTabId(rootId, preview.path),
    kind: "file",
    title: displayPath.split("/").filter(Boolean).at(-1) ?? displayPath,
    subtitle: displayPath,
    rootId,
    path: preview.path,
  };
}

function workspaceTabForBrowser(
  tab: BrowserWorkspaceTabDescriptor | null = null,
  threadId: string | null = null,
): WorkspaceObjectTab {
  return {
    id: browserWorkspaceTabId(tab?.browserTabId ?? null),
    kind: "browser",
    title: tab?.title?.trim() || "Browser",
    subtitle: tab?.url ?? null,
    browserTabId: tab?.browserTabId ?? null,
    url: tab?.url ?? null,
    threadId: tab ? (tab.threadId ?? null) : threadId,
  };
}

function workspaceTabForTerminal(
  tab: Extract<WorkspaceObjectDragPayload, { kind: "terminal" }> | null,
  thread: Thread | null,
): WorkspaceObjectTab {
  return {
    id: terminalWorkspaceTabId(tab?.terminalTabId ?? null),
    kind: "terminal",
    title: "Terminal",
    subtitle: tab?.cwd ?? (thread ? getThreadPath(thread) : null),
    terminalTabId: tab?.terminalTabId ?? null,
    terminalSessionId: tab?.sessionId ?? null,
    threadId: tab?.threadId ?? thread?.id ?? null,
    cwd: tab?.cwd ?? null,
    status: tab?.status ?? null,
  };
}

function workspaceTabForGitDiff(
  state: GitDiffPreviewState,
): WorkspaceObjectTab | null {
  if (!state.targetId) {
    return null;
  }
  const path = state.diff?.path ?? null;
  const fallbackTitle =
    path?.split("/").filter(Boolean).at(-1) ?? state.title ?? "Diff";
  return {
    id: gitDiffWorkspaceTabId(state.targetId),
    kind: "diff",
    title: (state.title ?? fallbackTitle).trim() || "Diff",
    subtitle: state.subtitle ?? path ?? null,
    gitDiffTargetId: state.targetId,
    path,
    status: state.diff?.status ?? null,
  };
}

function workspaceObjectDragPayloadForTab(
  tab: WorkspaceObjectTab,
): WorkspaceObjectDragPayload | null {
  if (tab.kind === "browser" && tab.browserTabId) {
    return {
      kind: "browser",
      browserTabId: tab.browserTabId,
      threadId: tab.threadId ?? null,
      title: tab.title,
      url: tab.url ?? tab.subtitle ?? null,
    };
  }
  if (tab.kind === "terminal" && tab.terminalTabId) {
    return {
      kind: "terminal",
      terminalTabId: tab.terminalTabId,
      sessionId: tab.terminalSessionId ?? null,
      threadId: tab.threadId ?? null,
      title: tab.title,
      cwd: tab.cwd ?? tab.subtitle ?? null,
      status: tab.status ?? null,
    };
  }
  return null;
}

function getWorkspaceTabThread(
  tab: WorkspaceObjectTab,
  threads: readonly Thread[],
) {
  if (tab.kind !== "conversation" || !tab.threadId) {
    return null;
  }
  return threads.find((thread) => thread.id === tab.threadId) ?? null;
}

function withoutId(current: Set<string>, id: string): Set<string> {
  const next = new Set(current);
  next.delete(id);
  return next;
}

function cloudFailureMessage({
  code,
  status,
  message,
  tCloud,
  loginRequiredKey,
  notFoundKey,
  failedKey,
}: {
  code: string;
  status?: unknown;
  message: string;
  tCloud: (key: MessageKey<"cloudAgent">) => string;
  loginRequiredKey: MessageKey<"cloudAgent">;
  notFoundKey: MessageKey<"cloudAgent">;
  failedKey: MessageKey<"cloudAgent">;
}) {
  const key =
    code === "login_required" || code === "unauthorized"
      ? loginRequiredKey
      : code === "not_found" || status === 404
        ? notFoundKey
        : null;
  return key ? tCloud(key) : message || tCloud(failedKey);
}

function App() {
  const clientOperationRef = useRef<ClientPerformanceOperation | null>(null);
  const clientProjectedThreadRef = useRef<Thread | null>(null);
  const { t, locale } = useI18n("app");
  const { t: tCloud } = useI18n("cloudAgent");
  const [workspace, setWorkspace] = useState("");
  const [clientVersion, setClientVersion] = useState<string | null>(null);
  const [threads, setThreads] = useState<Thread[]>([]);
  const [deletingThreadIds, setDeletingThreadIds] = useState<Set<string>>(
    () => new Set(),
  );
  const [selectedThreadId, setSelectedThreadId] = useState<string | null>(null);
  const [selfThreadId, setSelfThreadId] = useState<string | null>(null);
  const [composerDraftsByThreadId, setComposerDraftsByThreadId] =
    useState<ComposerDraftsByThreadId>({});
  const [isSending, setIsSending] = useState(false);
  const [pendingComposerSubmission, setPendingComposerSubmission] = useState<{
    threadId: string;
    draft: ComposerDraft;
  } | null>(null);
  const [stoppingThreadIds, setStoppingThreadIds] = useState<Set<string>>(
    () => new Set(),
  );
  const [retryByThread, setRetryByThread] = useState<
    Record<string, RetryRowState>
  >({});
  const [isLoadingThread, setIsLoadingThread] = useState(false);
  const [isSelectedThreadHydrationStale, setIsSelectedThreadHydrationStale] =
    useState(false);
  const [threadSelectionActivation, setThreadSelectionActivation] = useState(0);
  const [isCreatingChatThread, setIsCreatingChatThread] = useState(false);
  const configWorkspaceRef = useRef<ConfigWorkspaceHandle>(null);
  const cloudAgentApiRef = useRef(createCloudAgentBridgeApi());
  const cloudAgentApi = cloudAgentApiRef.current;
  const [cloudAgentCreateDialogOpen, setCloudAgentCreateDialogOpen] =
    useState(false);
  const [sidebarTab, setSidebarTab] = useState<SidebarTab>(() =>
    isWebRuntime() ? "cloud" : "local",
  );
  // The list is also re-read periodically while the cloud sidebar is open (or
  // the window is focused) so instances created elsewhere (e.g. a Lark
  // message) show up without remounting the shell.
  // The web client is cloud-only: no local tree, no local tab.
  const webRuntime = isWebRuntime();
  const effectiveSidebarTab: SidebarTab = webRuntime ? "cloud" : sidebarTab;
  const cloudAgentSnapshot = useCloudAgentSnapshot(cloudAgentApi, {
    sidebarVisible: effectiveSidebarTab === "cloud",
  });
  // Async spawns answered with `pending`: poll the single-instance route until
  // the row settles, then reload the list. The shell owns this so it survives
  // the wizard/console closing.
  const [pendingCloudSpawnIds, setPendingCloudSpawnIds] = useState<
    Set<string>
  >(() => new Set());
  const cloudAgentSnapshotReloadRef = useRef(cloudAgentSnapshot.reload);
  cloudAgentSnapshotReloadRef.current = cloudAgentSnapshot.reload;
  const finishPendingCloudSpawn = useCallback((threadId: string) => {
    setPendingCloudSpawnIds((current) => {
      if (!current.has(threadId)) {
        return current;
      }
      return withoutId(current, threadId);
    });
    // running / failed (settled), or polling gave up (timeout / error):
    // reload the list once so the row shows its current state, the real
    // thread id or the error text.
    void cloudAgentSnapshotReloadRef.current();
  }, []);
  const trackPendingCloudSpawn = useCallback((threadId: string) => {
    const id = threadId.trim();
    if (!id) {
      return;
    }
    setPendingCloudSpawnIds((current) =>
      current.has(id) ? current : new Set([...current, id]),
    );
  }, []);
  // Pending rows created before this window mounted (or in another window)
  // are picked up from the list, addressed by their placeholder spawnId (which
  // equals threadId while pending). A row is polled once per page session.
  const attemptedCloudSpawnIdsRef = useRef<Set<string>>(new Set());
  useEffect(() => {
    const ids: string[] = [];
    for (const row of cloudAgentSnapshot.rows) {
      if (!isCloudRowPending(row)) {
        continue;
      }
      const id = (row.spawnId || row.threadId).trim();
      if (!id || attemptedCloudSpawnIdsRef.current.has(id)) {
        continue;
      }
      ids.push(id);
    }
    if (ids.length === 0) {
      return;
    }
    for (const id of ids) {
      attemptedCloudSpawnIdsRef.current.add(id);
    }
    setPendingCloudSpawnIds((current) => {
      let next: Set<string> | null = null;
      for (const id of ids) {
        if (!current.has(id)) {
          if (!next) {
            next = new Set(current);
          }
          next.add(id);
        }
      }
      return next ?? current;
    });
  }, [cloudAgentSnapshot.rows]);
  const cloudAuth = useCloudAuthStatus();
  const cloudThreadConnections = useCloudThreadConnections();
  const cloudThreadConnectionsRef = useRef(cloudThreadConnections);
  cloudThreadConnectionsRef.current = cloudThreadConnections;
  const [cloudThreadLoginPending, setCloudThreadLoginPending] = useState(false);
  const [cloudDeletingThreadIds, setCloudDeletingThreadIds] = useState<
    Set<string>
  >(() => new Set());
  const cloudDeletingThreadIdsRef = useRef<Set<string>>(new Set());
  cloudDeletingThreadIdsRef.current = cloudDeletingThreadIds;
  const [cloudDeleteError, setCloudDeleteError] = useState<{
    threadId: string;
    message: string;
  } | null>(null);
  // Cloud thread ids are remembered once seen so a thread keeps its cloud
  // identity (and stays out of the local tree) even after the list is cleared
  // on logout or a transient list failure.
  const [knownCloudThreadIds, setKnownCloudThreadIds] = useState<Set<string>>(
    () => new Set(),
  );
  const derivedCloudThreadIds = useMemo(
    () =>
      cloudThreadIdSet(
        cloudAgentSnapshot.rows,
        cloudThreadConnections.connectedThreadIds,
      ),
    [cloudAgentSnapshot.rows, cloudThreadConnections.connectedThreadIds],
  );
  useEffect(() => {
    if (derivedCloudThreadIds.size === 0) {
      return;
    }
    setKnownCloudThreadIds((current) => {
      let changed = false;
      for (const id of derivedCloudThreadIds) {
        if (!current.has(id)) {
          changed = true;
          break;
        }
      }
      if (!changed) {
        return current;
      }
      const next = new Set(current);
      for (const id of derivedCloudThreadIds) {
        next.add(id);
      }
      return next;
    });
  }, [derivedCloudThreadIds]);
  const cloudThreadIds = useMemo(() => {
    if (derivedCloudThreadIds.size === 0) {
      return knownCloudThreadIds;
    }
    if (knownCloudThreadIds.size === 0) {
      return derivedCloudThreadIds;
    }
    let merged: Set<string> | null = null;
    for (const id of derivedCloudThreadIds) {
      if (!knownCloudThreadIds.has(id)) {
        if (!merged) {
          merged = new Set(knownCloudThreadIds);
        }
        merged.add(id);
      }
    }
    return merged ?? knownCloudThreadIds;
  }, [derivedCloudThreadIds, knownCloudThreadIds]);
  const cloudThreadIdsRef = useRef<Set<string>>(cloudThreadIds);
  cloudThreadIdsRef.current = cloudThreadIds;
  const cloudRowById = useMemo(
    () => new Map(cloudAgentSnapshot.rows.map((row) => [row.threadId, row])),
    [cloudAgentSnapshot.rows],
  );
  // Pending spawns are addressed by their creation-time placeholder id until
  // the control service promotes the row to the real thread id; this maps the
  // placeholder back to the current row.
  const cloudRowBySpawnId = useMemo(() => {
    const map = new Map<string, (typeof cloudAgentSnapshot.rows)[number]>();
    for (const row of cloudAgentSnapshot.rows) {
      if (row.spawnId) {
        map.set(row.spawnId, row);
      }
    }
    return map;
  }, [cloudAgentSnapshot.rows]);
  const cloudRowByIdRef = useRef(cloudRowById);
  cloudRowByIdRef.current = cloudRowById;
  const cloudRowBySpawnIdRef = useRef(cloudRowBySpawnId);
  cloudRowBySpawnIdRef.current = cloudRowBySpawnId;
  // The control service owns each cloud instance's canonical path. Mirror it
  // into the shared thread as the client agent path so the composer placeholder
  // and workspace tab address the real instance (never the `/root` fallback).
  // The remote `thread/read` snapshot carries no agentPath, so this also
  // repairs a thread after it has been hydrated.
  useEffect(() => {
    const paths = new Map<string, string>();
    for (const row of cloudAgentSnapshot.rows) {
      const agentPath = cloudRowAgentPath(row);
      if (agentPath) {
        paths.set(row.threadId, agentPath);
      }
    }
    if (paths.size === 0) {
      return;
    }
    setThreads((current) => {
      let changed = false;
      const next = current.map((thread) => {
        const agentPath = paths.get(thread.id);
        if (!agentPath || thread.agentPath === agentPath) {
          return thread;
        }
        changed = true;
        return { ...thread, agentPath };
      });
      return changed ? next : current;
    });
  }, [cloudAgentSnapshot.rows]);
  const cloudAuthRef = useRef(cloudAuth);
  cloudAuthRef.current = cloudAuth;
  // Explicit user-triggered rebuild of a stopped cloud instance. The client
  // never auto-resumes (sandbox quota): the status bar's button drives this.
  const [cloudResumingThreadIds, setCloudResumingThreadIds] = useState<
    Set<string>
  >(() => new Set());
  const cloudResumingThreadIdsRef = useRef<Set<string>>(new Set());
  cloudResumingThreadIdsRef.current = cloudResumingThreadIds;
  const [cloudResumeError, setCloudResumeError] = useState<{
    threadId: string;
    message: string;
  } | null>(null);
  const pendingOpenCloudThreadIdRef = useRef<string | null>(null);
  const selectedCloudRow = selectedThreadId
    ? findCloudRowByIdOrSpawnId(
        selectedThreadId,
        cloudRowById,
        cloudRowBySpawnId,
      )
    : null;
  // A pending spawn's id is a control-plane placeholder: it is not connectable
  // yet and the row's id changes to the real thread id once the sandbox is up.
  const selectedCloudThread = Boolean(
    selectedThreadId && cloudThreadIds.has(selectedThreadId),
  );
  // One derivation for the selected cloud thread: the connection lookup and
  // its row state drive the composer lock, the blocked reason, the catalog
  // source and the status bar, so they can never disagree.
  const selectedCloudConnectionState = useMemo(() => {
    if (!selectedCloudThread || !selectedThreadId) {
      return null;
    }
    const connection = cloudThreadConnections.connectionFor(selectedThreadId);
    const state = resolveCloudThreadRowState({
      row: selectedCloudRow,
      connection,
      loggedIn: cloudAuth.state === "loggedIn",
    });
    return { connection, state };
  }, [
    cloudAuth.state,
    cloudThreadConnections,
    selectedCloudRow,
    selectedCloudThread,
    selectedThreadId,
  ]);
  const selectedCloudComposerBlocked = selectedCloudConnectionState
    ? !selectedCloudConnectionState.state.canSend
    : false;
  const selectedCloudComposerBlockedReason = useMemo(() => {
    if (!selectedCloudConnectionState) {
      return null;
    }
    if (cloudAuth.state !== "loggedIn") {
      return tCloud("cloudThreadLoginRequired");
    }
    const { state } = selectedCloudConnectionState;
    if (state.readOnly) {
      return tCloud("cloudThreadStoppedHint");
    }
    if (state.creating) {
      return tCloud("cloudThreadCreatingHint");
    }
    if (state.connection.status === "connecting") {
      return tCloud("cloudThreadSendBlockedConnecting");
    }
    if (state.connection.status === "disconnected") {
      return tCloud("cloudThreadSendBlockedDisconnected");
    }
    if (state.connection.status === "failed") {
      return tCloud("cloudThreadSendBlockedFailed");
    }
    return tCloud("cloudThreadSendBlockedUnconnected");
  }, [
    cloudAuth.state,
    selectedCloudConnectionState,
    tCloud,
  ]);
  const selectedCloudConnectionStatus =
    selectedCloudConnectionState?.connection?.status;
  // The composer's model picker must read the catalog of the app-server that
  // owns the selected thread: local threads use the local app-server, a
  // connected cloud thread uses its remote sandbox, and a cloud thread that is
  // not connected yet has no catalog to read (null clears the picker instead of
  // showing the local models).
  const listModelsThreadId = resolveComposerModelCatalogThreadId({
    selectedThreadId,
    isCloudThread: selectedCloudThread,
    state: selectedCloudConnectionState?.state,
  });
  useEffect(() => {
    if (selectedCloudConnectionStatus === "connected") {
      setThreadSelectionActivation((current) => current + 1);
    }
  }, [selectedCloudConnectionStatus, selectedThreadId]);
  const previousCloudAuthStateRef = useRef(cloudAuth.state);
  useEffect(() => {
    const previous = previousCloudAuthStateRef.current;
    previousCloudAuthStateRef.current = cloudAuth.state;
    if (previous === "loggedIn" && cloudAuth.state !== "loggedIn") {
      void cloudThreadConnectionsRef.current.disconnectAll();
    } else if (previous !== "loggedIn" && cloudAuth.state === "loggedIn") {
      void cloudThreadConnectionsRef.current.refreshStatus();
    }
  }, [cloudAuth.state]);
  const [errorState, setError] = useState<string | AppProductError | UiError | null>(null);
  const error = appErrorText(errorState);
  const [threadTreeExpansionPreferences, setThreadTreeExpansionPreferences] =
    useState(readThreadTreeExpansionPreferences);
  const [threadTreeSelectionReveal, setThreadTreeSelectionReveal] = useState(
    emptyThreadTreeSelectionRevealState,
  );
  const [pendingThreadConfig, setPendingThreadConfig] = useState<{ threadId: string } | null>(null);
  // Every thread remembers its own right-panel view and collapsed state; the
  // legacy single stored view only seeds threads that have no state yet.
  const [rightPanelThreadStates, setRightPanelThreadStates] =
    useState<RightPanelThreadStates>(readStoredRightPanelThreadStates);
  const [defaultRightPanelView] = useState<RightPanelView>(
    readStoredRightPanelView,
  );
  const rightPanelThreadKey = rightPanelThreadStorageKey(selectedThreadId);
  const rightPanelThreadKeyRef = useRef(rightPanelThreadKey);
  rightPanelThreadKeyRef.current = rightPanelThreadKey;
  const rightPanelThreadState = rightPanelThreadStates[rightPanelThreadKey];
  const rightPanelView = resolveRightPanelViewForRuntime(
    rightPanelThreadState?.view ?? defaultRightPanelView,
    webRuntime,
  );
  const isRightPanelCollapsed =
    rightPanelThreadState?.collapsed ?? false;
  const isConfigWorkspaceTabActiveRef = useRef(false);
  function updateRightPanelThreadState(
    update: (current: RightPanelThreadState) => RightPanelThreadState,
  ) {
    const key = rightPanelThreadKeyRef.current;
    setRightPanelThreadStates((current) => ({
      ...current,
      [key]: update(
        current[key] ?? { view: defaultRightPanelView, collapsed: false },
      ),
    }));
  }
  function setRightPanelView(view: RightPanelView) {
    updateRightPanelThreadState((current) => ({
      ...current,
      view: resolveRightPanelViewForRuntime(view, webRuntime),
    }));
  }
  function setIsRightPanelCollapsed(collapsed: boolean) {
    if (isConfigWorkspaceTabActiveRef.current) {
      return;
    }
    updateRightPanelThreadState((current) => ({ ...current, collapsed }));
  }
  const [initContextPreferencesByThread, setInitContextPreferencesByThread] =
    useState(readInitContextPreferences);
  const [toolInspectorSelection, setToolInspectorSelection] = useState<{
    threadId: string;
    itemId: string;
  } | null>(null);
  const toolInspectorTriggerRef = useRef<HTMLElement | null>(null);
  const [annotationInspectorSelection, setAnnotationInspectorSelection] =
    useState<{ threadId: string; entryId: string } | null>(null);
  const annotationInspectorTriggerRef = useRef<HTMLElement | null>(null);
  const [activeWorkspaceTabId, setActiveWorkspaceTabId] = useState<
    string | null
  >(null);
  const [workspaceTabs, setWorkspaceTabs] = useState<WorkspaceObjectTab[]>([]);
  const [workspaceAddMenuOpen, setWorkspaceAddMenuOpen] = useState(false);
  const [workspaceAddMenuPosition, setWorkspaceAddMenuPosition] = useState<{
    left: number;
    top: number;
  } | null>(null);
  const [draggedWorkspaceTab, setDraggedWorkspaceTab] = useState<string | null>(
    null,
  );
  const [closingWorkspaceBrowserTabIds, setClosingWorkspaceBrowserTabIds] =
    useState<string[]>([]);
  const [closedWorkspaceBrowserTabIds, setClosedWorkspaceBrowserTabIds] =
    useState<string[]>([]);
  const [closingWorkspaceTerminalTabIds, setClosingWorkspaceTerminalTabIds] =
    useState<string[]>([]);
  const [
    rightPanelBrowserTabFocusRequest,
    setRightPanelBrowserTabFocusRequest,
  ] = useState<{ tabId: string; token: number } | null>(null);
  const [browserAnnotationReopenRequest, setBrowserAnnotationReopenRequest] =
    useState<{ annotation: BrowserAnnotationDraft; token: number } | null>(
      null,
    );
  const [appAnnotationReopenRequest, setAppAnnotationReopenRequest] =
    useState<{ annotation: ConversationAnnotationDraft; token: number } | null>(
      null,
    );
  const [
    appAnnotationConfirmedConsumption,
    setAppAnnotationConfirmedConsumption,
  ] = useState<{
    annotations: AppDomAnnotationDraft[];
    token: number;
  } | null>(null);
  const [
    rightPanelTerminalTabFocusRequest,
    setRightPanelTerminalTabFocusRequest,
  ] = useState<{ tabId: string; token: number } | null>(null);
  const workspaceTabsRef = useRef<WorkspaceObjectTab[]>([]);
  const storedWorkspaceTabOrderRef = useRef(readStoredWorkspaceTabOrder());
  const [isAppServerRestarting, setIsAppServerRestarting] = useState(false);
  const [authFailure, setAuthFailure] = useState<AuthFailure | null>(null);
  const authFailureRef = useRef<AuthFailure | null>(null);
  const authFailureReadSequenceRef = useRef(0);
  const [dismissedAuthFailureReason, setDismissedAuthFailureReason] = useState<
    string | null
  >(() => readDismissedAuthFailureReason(readSessionStorage()));
  const [browserNavigationRequest, setBrowserNavigationRequest] = useState<{
    threadId: string | null;
    url: string;
    token: number;
  } | null>(null);
  const browserNavigationRequestTokenRef = useRef(0);
  const [terminalPanelFocusRequestToken, setTerminalPanelFocusRequestToken] =
    useState(0);
  const [focusedConversationItem, setFocusedConversationItem] = useState<{
    threadId: string;
    itemId: string;
    token: number;
  } | null>(null);
  const [gitDiffWorkspaceStateById, setGitDiffWorkspaceStateById] = useState<
    Record<string, GitDiffPreviewState>
  >({});
  const [filePanelView, setFilePanelView] = useState<FilePanelView>("preview");
  const imageInputRef = useRef<HTMLInputElement | null>(null);
  const filePickerThreadIdRef = useRef<string | null>(null);
  const conversationScrollRef = useRef<HTMLDivElement | null>(null);
  const conversationScrollMemoryRef = useRef<
    Map<string, ConversationScrollMemory>
  >(new Map());
  const shouldStickConversationToBottomRef = useRef(true);
  const patchReturnRef = useRef<{ tabId: string; targetId: string; threadId: string; itemId: string; path: string; index: number; scrollTop: number; trigger: HTMLElement } | null>(null);
  const conversationStateRef = useRef<ReturnType<
    typeof buildConversationState
  > | null>(null);
  // Latest displayed cells, read by the stream handler to anchor the inline
  // retry row to the last cell that existed when the retry began.
  const conversationCellsRef = useRef<ConversationCell[]>([]);
  const threadsRef = useRef<Thread[]>([]);
  const composerDraftsRef = useRef<ComposerDraftsByThreadId>({});
  const isAppMountedRef = useRef(true);
  const selectedThreadIdRef = useRef<string | null>(null);
  const liveThreadIdsRef = useRef<Set<string>>(new Set());
  const loadedThreadIdsRef = useRef<Set<string>>(new Set());
  const staleThreadHydrationIdsRef = useRef<Set<string>>(new Set());
  const hydratedCompactionIdsByThreadIdRef = useRef<
    Map<string, Set<string>>
  >(new Map());
  const subscribedThreadIdsRef = useRef<Set<string>>(new Set());
  // Tracks in-flight `loadThread` hydrations so `ensureThreadSubscribed` can
  // reuse the same `thread/read` instead of issuing a second, serialized read.
  const threadSubscriptionRef = useRef(
    createThreadSubscriptionCoordinator({
      isSubscribed: (threadId) =>
        subscribedThreadIdsRef.current.has(threadId),
      subscribeThread: (threadId) =>
        window.codexDesktop.subscribeThread(threadId),
      lifecycleStatus: (threadId) =>
        threadsRef.current.find((candidate) => candidate.id === threadId)
          ?.lifecycleStatus,
      onSubscribed: (threadId, thread, lifecycleAtStart) => {
        markThreadSubscribed(threadId);
        if (!thread) {
          return;
        }
        setThreads((current) =>
          upsertThreadMetadata(
            current,
            thread as Thread,
            lifecycleAtStart as Thread["lifecycleStatus"] | undefined,
          ),
        );
      },
      onError: (subscribeError) =>
        setError(toErrorMessage(subscribeError)),
    }),
  );
  const unsubscribeThreadTimersRef = useRef<
    Map<string, ReturnType<typeof setTimeout>>
  >(new Map());
  const previousSelectedThreadIdRef = useRef<string | null>(null);
  const selectionReadGenerationRef = useRef<number | null>(null);
  const loadingThreadIdsRef = useRef<Set<string>>(new Set());
  const loadThreadRequestIdsByThreadIdRef = useRef<Map<string, number>>(
    new Map(),
  );
  const threadReadRequestCountersByThreadIdRef = useRef<Map<string, number>>(
    new Map(),
  );
  const selectedThreadGenerationRef = useRef(0);
  const pendingThreadUpdatesRef = useRef(new Map<string, ThreadUpdate[]>());
  const projectCompletionNotifiedThreadIdsRef = useRef<Set<string>>(new Set());
  const workspaceAddButtonRef = useRef<HTMLButtonElement | null>(null);
  const workspaceAddMenuRef = useRef<HTMLDivElement | null>(null);
  const threadMessageSubmissionGateRef = useRef(
    createThreadMessageSubmissionGate(),
  );
  threadsRef.current = threads;
  workspaceTabsRef.current = workspaceTabs;
  const cloudThreadStatusByThreadId = useMemo(() => {
    const statusByThreadId = new Map<string, string>();
    for (const thread of threads) {
      if (
        !cloudThreadIds.has(thread.id) ||
        !loadedThreadIdsRef.current.has(thread.id)
      ) {
        continue;
      }
      statusByThreadId.set(
        thread.id,
        threadStatusClass(thread.lifecycleStatus),
      );
    }
    return statusByThreadId;
  }, [cloudThreadIds, threads]);

  useEffect(() => {
    void loadBootstrap();
  }, []);

  useEffect(() => {
    void refreshAuthFailure();
  }, []);

  useEffect(() => {
    const isMac = navigator.platform.toLowerCase().includes("mac");
    document.body.classList.toggle("macos-window-chrome", isMac);
    return () => {
      document.body.classList.remove("macos-window-chrome");
    };
  }, []);

  useEffect(() => {
    storeRightPanelThreadStates(rightPanelThreadStates);
  }, [rightPanelThreadStates]);

  useEffect(() => {
    storeInitContextPreferences(initContextPreferencesByThread);
  }, [initContextPreferencesByThread]);

  const selectedComposerDraft = getComposerDraft(
    composerDraftsByThreadId,
    selectedThreadId,
  );
  const selfComposerDraft = getComposerDraft(
    composerDraftsByThreadId,
    selfThreadId,
  );
  const browserAnnotationDrafts = useMemo(
    () =>
      Object.values(composerDraftsByThreadId).flatMap(
        (draft) =>
          draft.annotations?.filter(
            (annotation): annotation is BrowserAnnotationDraft =>
              annotation.source.type === "browser_dom",
          ) ?? [],
      ),
    [composerDraftsByThreadId],
  );
  // Cached index hint so resolving the selected thread is O(1) on the common
  // path (a streaming token on another thread yields a new array but keeps this
  // thread's identity and position). The hint is validated against the actual
  // array each call, so reorders/inserts/removes fall back to a full scan and
  // never return stale data.
  const selectedThreadHintRef = useRef<SelectedThreadHint>({
    id: null,
    index: -1,
  });
  const selectedThread = useMemo(() => {
    const resolved = resolveSelectedThread(
      threads,
      selectedThreadId,
      selectedThreadHintRef.current,
    );
    selectedThreadHintRef.current = resolved.hint;
    return resolved.thread;
  }, [selectedThreadId, threads]);
  const selectedThreadWorkspaceTabId = selectedThread
    ? conversationWorkspaceTabId(selectedThread.id)
    : null;
  // Local project cwd for the selected thread: a cloud thread lives in a
  // sandbox, so its (empty) local cwd must not drive local project resources.
  const selectedLocalProjectCwd = selectedCloudThread
    ? null
    : (selectedThread?.cwd ?? null);
  const visibleWorkspaceTabId = resolveActiveWorkspaceTabId(
    workspaceTabs,
    activeWorkspaceTabId,
    selectedThreadWorkspaceTabId,
  );
  const activeWorkspaceTab =
    workspaceTabs.find((tab) => tab.id === visibleWorkspaceTabId) ?? null;
  const isConfigWorkspaceTabActive = activeWorkspaceTab?.kind === "config";
  // Written after commit so the render phase stays pure; `setIsRightPanelCollapsed`
  // only runs from handlers and effects, which always see the committed value.
  useLayoutEffect(() => {
    isConfigWorkspaceTabActiveRef.current = isConfigWorkspaceTabActive;
  }, [isConfigWorkspaceTabActive]);
  // Every right-panel view is bound to the selected thread; with no thread
  // selected the panel folds to its rail and thread-scoped views stay hidden.
  const effectiveRightPanelCollapsed = resolveRightPanelCollapsed(
    isRightPanelCollapsed,
    selectedThread !== null,
    isConfigWorkspaceTabActive,
  );
  const {
    availableSkills,
    refreshSkills: refreshAvailableSkills,
  } = useProjectResourcesController({
    cwd: selectedLocalProjectCwd,
    onInitialError: (resourceError) => setError(toErrorMessage(resourceError)),
    selectionKey: selectedThreadId,
  });
  const {
    close: closeSelfCommand,
    error: selfCommandError,
    isOpen: isSelfCommandOpen,
    isSubmitting: isSelfCommandSubmitting,
    open: openSelfCommand,
    project: selfCommandProject,
    setText: setSelfCommandText,
    submit: submitSelfCommand,
    text: selfCommandText,
    unavailableMessage: selfCommandUnavailableMessage,
  } = useSelfCommandController({
    formatError: toErrorMessage,
    onThreadStarted: (payload) => {
      const thread = payload as Thread;
      markThreadLoaded(thread.id);
      markThreadSubscribed(thread.id);
      setThreads((current) => upsertThreadWithPending(current, thread));
      setSelectedThreadId(thread.id);
    },
  });
  const {
    beginResize,
    isRightPanelResizing,
    rightPanelWidth,
    sidebarWidth,
  } = usePanelResizeController();
  useEffect(() => {
    if (selectedThreadId) {
      openConversationWorkspaceTab(selectedThreadId);
    }
  }, [selectedThreadId]);

  useEffect(() => {
    if (!workspaceAddMenuOpen) {
      return;
    }

    function closeWorkspaceAddMenuOnPointerDown(
      event: globalThis.PointerEvent,
    ) {
      const target = event.target;
      if (!(target instanceof Node)) {
        return;
      }
      if (
        workspaceAddButtonRef.current?.contains(target) ||
        workspaceAddMenuRef.current?.contains(target)
      ) {
        return;
      }
      setWorkspaceAddMenuOpen(false);
    }

    function closeWorkspaceAddMenuOnKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setWorkspaceAddMenuOpen(false);
      }
    }

    function closeWorkspaceAddMenuOnViewportChange() {
      setWorkspaceAddMenuOpen(false);
    }

    document.addEventListener(
      "pointerdown",
      closeWorkspaceAddMenuOnPointerDown,
      true,
    );
    document.addEventListener("keydown", closeWorkspaceAddMenuOnKeyDown);
    window.addEventListener("resize", closeWorkspaceAddMenuOnViewportChange);
    return () => {
      document.removeEventListener(
        "pointerdown",
        closeWorkspaceAddMenuOnPointerDown,
        true,
      );
      document.removeEventListener("keydown", closeWorkspaceAddMenuOnKeyDown);
      window.removeEventListener(
        "resize",
        closeWorkspaceAddMenuOnViewportChange,
      );
    };
  }, [workspaceAddMenuOpen]);

  // Conversation workspace tabs are derived from thread metadata only, never
  // turn content. Key the sync effect on that metadata fingerprint so a
  // streaming token (which only changes turn content) does not rebuild the
  // 350+ entry map and re-run setWorkspaceTabs on every batch.
  const workspaceTabThreadsKey = useMemo(
    () =>
      threads
        .map((thread) => workspaceTabThreadKey(thread, cloudRowById))
        .join("\u0001"),
    [threads, cloudRowById],
  );
  useEffect(() => {
    const tabsByThreadId = new Map(
      threads.map((thread) => [
        thread.id,
        workspaceTabForThread(thread, cloudRowById),
      ]),
    );
    setWorkspaceTabs(
      (current) =>
        syncConversationWorkspaceTabs(
          current,
          tabsByThreadId,
        ) as WorkspaceObjectTab[],
    );
    // `threads` is intentionally read through `workspaceTabThreadsKey`; when
    // only turn content changed the key is unchanged and this effect is
    // skipped. `locale` re-runs it so localized labels refresh.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [workspaceTabThreadsKey, locale]);
  const threadTitles = useMemo(
    () =>
      new Map(
        threads.map((thread) => {
          const title = getThreadLabel(thread);
          return [
            thread.id,
            cloudThreadDisplayName(cloudRowById.get(thread.id), title) ?? title,
          ];
        }),
      ),
    [threads, cloudRowById],
  );

  useEffect(() => {
    setActiveWorkspaceTabId((current) => {
      return resolveActiveWorkspaceTabId(
        workspaceTabs,
        current,
        selectedThreadWorkspaceTabId,
      );
    });
  }, [selectedThreadWorkspaceTabId, workspaceTabs]);

  useEffect(() => {
    composerDraftsRef.current = composerDraftsByThreadId;
  }, [composerDraftsByThreadId]);

  useEffect(() => {
    return () => {
      for (const draft of Object.values(composerDraftsRef.current)) {
        for (const image of draft.images) {
          revokeComposerImage(image);
        }
        for (const file of draft.files ?? []) revokeComposerFile(file);
      }
    };
  }, []);

  function syncSelectedThreadLoading() {
    const selectedThreadId = selectedThreadIdRef.current;
    setIsLoadingThread(
      isSelectedThreadLoading(selectedThreadId, loadingThreadIdsRef.current),
    );
    setIsSelectedThreadHydrationStale(
      selectedThreadId !== null &&
        staleThreadHydrationIdsRef.current.has(selectedThreadId),
    );
  }

  useLayoutEffect(() => {
    outputSummary?.selection(selectedThreadId);
    if (selectedThreadIdRef.current !== selectedThreadId) {
      selectedThreadGenerationRef.current += 1;
      // The conversation list restores the incoming thread from its own
      // memory; keep the live stick flag in sync so new cells follow only for
      // threads that were left at the bottom (or have no memory yet).
      shouldStickConversationToBottomRef.current =
        conversationScrollMemoryRef.current.get(selectedThreadId ?? "")
          ?.shouldStick ?? true;
    }
    selectedThreadIdRef.current = selectedThreadId;
  }, [selectedThreadId]);

  useEffect(() => {
    const previousSelectedThreadId = previousSelectedThreadIdRef.current;
    previousSelectedThreadIdRef.current = selectedThreadId;
    if (
      previousSelectedThreadId &&
      previousSelectedThreadId !== selectedThreadId
    ) {
      scheduleThreadIdleUnsubscribe(previousSelectedThreadId);
    }
    if (selectedThreadId) {
      clearThreadUnsubscribeTimer(selectedThreadId);
    }
    syncSelectedThreadLoading();
  }, [selectedThread?.cwd, selectedThreadId]);

  const {
    clearThread: clearThreadApprovalRequests,
    handleResolved: handleApprovalRequestResolved,
    handleServerRequest: handleApprovalServerRequest,
    hasPendingForThread: hasPendingApprovalRequestForThread,
    removeThreads: removeApprovalRequestThreads,
    respond: respondToApprovalRequest,
    selectedRequests: selectedApprovalRequests,
  } = useApprovalRequestController({
    clearGlobalError: () => setError(null),
    onRequestsCommitted: reconcileRequestsCommitted,
    reportGlobalError: setError,
    selectedThreadId,
  });

  const {
    cancel: cancelUserInputRequest,
    hasPendingForThread: hasPendingUserInputRequestForThread,
    removeThreads: removeUserInputRequestThreads,
    respond: respondToUserInputRequest,
    selectedRequests: selectedUserInputRequests,
  } = useUserInputRequestController({
    clearGlobalError: () => setError(null),
    onRequestsCommitted: reconcileRequestsCommitted,
    selectedThreadId,
  });

  /// Any server request the user still has to answer (approval or user input)
  /// keeps its thread subscribed and its turns resident.
  function hasPendingRequestForThread(threadId: string) {
    return (
      hasPendingApprovalRequestForThread(threadId) ||
      hasPendingUserInputRequestForThread(threadId)
    );
  }

  function reconcileRequestsCommitted(
    hasPendingForThread: (threadId: string) => boolean,
  ) {
    for (const threadId of subscribedThreadIdsRef.current) {
      if (threadId === selectedThreadIdRef.current) {
        continue;
      }
      if (
        hasPendingForThread(threadId) ||
        hasPendingRequestForThread(threadId)
      ) {
        clearThreadUnsubscribeTimer(threadId);
      } else {
        scheduleThreadIdleUnsubscribe(threadId);
      }
    }
  }

  useEffect(() => {
    isAppMountedRef.current = true;
    return () => {
      isAppMountedRef.current = false;
      for (const timer of unsubscribeThreadTimersRef.current.values()) {
        clearTimeout(timer);
      }
      unsubscribeThreadTimersRef.current.clear();
      threadSubscriptionRef.current.dropAllHydrations();
    };
  }, []);

  useEffect(() => {
    if (!selectedThreadId) {
      selectionReadGenerationRef.current = null;
      return;
    }
    const selectionGeneration = selectedThreadGenerationRef.current;
    const selectionChanged =
      selectionReadGenerationRef.current !== selectionGeneration;
    const action = cloudThreadHydrationAllowed(selectedThreadId)
      ? decideThreadSelectionAction({
          selectedThreadId,
          hasLocalThread: threads.some((thread) => thread.id === selectedThreadId),
          isLoaded: loadedThreadIdsRef.current.has(selectedThreadId),
          isSubscribed: subscribedThreadIdsRef.current.has(selectedThreadId),
          isLoading: loadingThreadIdsRef.current.has(selectedThreadId),
          hasLiveCache: liveThreadIdsRef.current.has(selectedThreadId),
          isHydrationStale:
            staleThreadHydrationIdsRef.current.has(selectedThreadId),
          selectionChanged,
        })
      : "none";
    if (selectionChanged) {
      selectionReadGenerationRef.current = selectionGeneration;
    }
    if (action === "readAndSubscribe") {
      void loadThread(selectedThreadId, selectionGeneration);
      return;
    }
    // Nothing is loading for this selection, so any hydration marker left over
    // from `prepareThreadSelectionHydration` will never be consumed. Drop it so
    // a waiting subscription falls back to a real subscribe instead of hanging.
    if (!loadingThreadIdsRef.current.has(selectedThreadId)) {
      threadSubscriptionRef.current.dropHydration(selectedThreadId);
    }
    syncSelectedThreadLoading();
  }, [selectedThreadId, threadSelectionActivation, threads]);

  const {
    action: selectedThreadGoalAction,
    clear: clearCurrentThreadGoal,
    error: selectedThreadGoalError,
    goal: selectedThreadGoal,
    handleCleared: handleThreadGoalCleared,
    handleUpdated: handleThreadGoalUpdated,
    pause: pauseCurrentThreadGoal,
    resume: resumeCurrentThreadGoal,
    runCommand: runCurrentThreadGoalCommand,
  } = useThreadGoalController({
    captureComposerDraftCleanup: (threadId) => {
      const snapshot = getComposerDraft(composerDraftsRef.current, threadId);
      return () => consumeSubmittedComposerDraftForThread(threadId, snapshot);
    },
    clearGlobalError: () => setError(null),
    selectedThreadId,
  });

  useEffect(() => {
    if (selectedThreadId) {
      writeStoredSelectedThreadId(selectedThreadId);
    }
    const rendererThreadId = rendererContextThreadId(
      window.location.search,
      selectedThreadId,
    );
    void window.codexDesktop
      ?.reportRendererContext({
        threadId: rendererThreadId,
      })
      .catch(() => {});
  }, [selectedThreadId]);

  const {
    isPending: isRunConfigUpdatePending,
    isSelectedApplying: isApplyingSelectedRunConfig,
    models: runModels,
    modelsError: runModelsError,
    modelsLoading: runModelsLoading,
    refreshModels: refreshRunModels,
    removeThreads: removeRunConfigThreads,
    selectedModelContextWindow,
    threadForSubmit: threadWithRunConfigForSubmit,
    updateSelected: updateSelectedThreadRunConfig,
  } = useRunConfigController({
    applyThreadSelection: updateThreadRunConfigLocally,
    clearGlobalError: () => setError(null),
    listModelsThreadId,
    reportGlobalError: setError,
    selectedThread,
    selectedThreadId,
  });

  useEffect(() => {
    const unsubscribe = window.codexDesktop.subscribe((payload) => {
      handleStreamEvent(payload as NotificationEnvelope);
    });
    return unsubscribe;
    // Only the selected thread id is read from render state; the handler
    // reaches every other live fact through refs, so a thread object update
    // (cwd unchanged) no longer tears down and re-adds the subscription.
  }, [selectedThreadId]);

  const {
    entriesByPath: fileTreeEntriesByPath,
    errorsByPath: fileTreeErrorsByPath,
    expandedDirectories: expandedTreeDirectories,
    loadingPath: fileTreeLoadingPath,
    ensureDirectoryLoaded: ensureFileTreeDirectoryLoaded,
    toggleDirectory: handleToggleTreeDirectory,
  } = useFileTreeController({
    collapsed: effectiveRightPanelCollapsed,
    cwd: selectedLocalProjectCwd,
    formatError: toErrorMessage,
    previewActive: rightPanelView === "preview",
    threadId: selectedThreadId,
  });

  const conversationCells = useMemo(() => {
    const operation = clientOperationRef.current;
    const measurement = operation?.threadId === selectedThread?.id ? operation : null;
    const started = clientPhaseStart(measurement);
    const nextConversationState = buildConversationState(
      selectedThread,
      conversationStateRef.current,
      measurement,
    );
    // Reuse the previous fold cells only for the same thread: a thread switch
    // must never carry another thread's fold objects or expanded state.
    const previousCells =
      conversationStateRef.current?.threadId === nextConversationState.threadId
        ? conversationCellsRef.current
        : null;
    conversationStateRef.current = nextConversationState;
    const cells = foldConversationActivity(
      filterConversationCellsForDisplay(nextConversationState.cells),
      {
        threadStreaming: selectedThread?.lifecycleStatus.type === "active",
        previousCells,
      },
    );
    conversationCellsRef.current = cells;
    endClientPhase(measurement, "projectionMs", started);
    if (measurement) {
      measurement.cellCount = cells.length;
      clientProjectedThreadRef.current = selectedThread;
    }
    return cells;
  }, [selectedThread, locale]);
  useLayoutEffect(() => {
    if (isClientOperationCommit(clientOperationRef.current, clientProjectedThreadRef.current, selectedThread)) {
      finishClientOperation(clientOperationRef.current, "react_layout_commit");
      clientOperationRef.current = null;
      clientProjectedThreadRef.current = null;
    }
  });
  useEffect(() => () => {
    finishClientOperation(clientOperationRef.current, "unmounted");
  }, []);
  useEffect(() => {
    setToolInspectorSelection(null);
    toolInspectorTriggerRef.current = null;
    setAnnotationInspectorSelection(null);
    annotationInspectorTriggerRef.current = null;
    setFocusedConversationItem(null);
  }, [selectedThreadId]);
  // Settled/exhausted retry rows are session-only history: drop them on thread
  // switch so they do not reappear when returning to the thread. Active
  // waiting/stopping rows are live and kept.
  useEffect(() => {
    setRetryByThread((current) => {
      let changed = false;
      const next: Record<string, RetryRowState> = {};
      for (const [threadId, row] of Object.entries(current)) {
        if (row.phase === "settled" || row.phase === "exhausted") {
          changed = true;
          continue;
        }
        next[threadId] = row;
      }
      return changed ? next : current;
    });
  }, [selectedThreadId]);
  const initContextSnapshots = useMemo(
    () => collectInitContextSnapshots(selectedThread),
    [selectedThread],
  );
  const selectedInitContextPreference = selectedThreadId
    ? (initContextPreferencesByThread[selectedThreadId] ?? null)
    : null;
  const selectedInitContextSnapshotId =
    selectedThread?.effectiveInitContext?.id ?? null;
  const selectedBlankInitContextItem = resolveBlankThreadInitContextItem(
    initContextSnapshots,
    selectedInitContextSnapshotId,
  );
  // Only a blank thread (no transcript rows) may expose its live
  // initialization snapshot before an effective identity exists; the
  // transcript row and the right panel resolve the same item, while threads
  // with an effective identity or history still reject older snapshots.
  const blankThreadInitContextItem =
    conversationCells.length === 0 ? selectedBlankInitContextItem : null;
  const selectedInjectedContextItem =
    resolveSelectedInitContextItem(
      initContextSnapshots,
      selectedInitContextSnapshotId,
    ) ?? blankThreadInitContextItem;
  const selectedInitContextSectionIndex = selectedInjectedContextItem
    ? resolveContextSectionIndex(
        selectedInjectedContextItem,
        selectedInitContextPreference?.sectionId ?? null,
      )
    : null;
  const selectedToolInspectorItem = useMemo(() => {
    if (
      !selectedThread ||
      !toolInspectorSelection ||
      toolInspectorSelection.threadId !== selectedThread.id
    ) {
      return null;
    }
    return findInspectableToolItem(
      selectedThread,
      toolInspectorSelection.itemId,
    );
  }, [selectedThread, toolInspectorSelection]);
  // A tool inspector is open exactly when the selected thread still has the
  // inspected item. One derived flag replaces a second open/closed state that
  // could disagree with the selection.
  const isToolInspectorOpen = selectedToolInspectorItem != null;
  const selectedAnnotationInspectorEntry = useMemo(() => {
    if (
      !selectedThread ||
      !annotationInspectorSelection ||
      annotationInspectorSelection.threadId !== selectedThread.id
    ) {
      return null;
    }
    return (
      conversationCells
        .flatMap((cell) => cell.entries)
        .find(
          (entry) =>
            entry.id === annotationInspectorSelection.entryId &&
            entry.annotation != null,
        ) ?? null
    );
  }, [annotationInspectorSelection, conversationCells, selectedThread]);
  const inspectableToolTransactionIdsRef = useRef<ReadonlySet<string>>(
    new Set(),
  );
  const inspectableToolTransactionIds = useMemo(() => {
    const next = selectInspectableToolTransactionIds(
      selectedThread,
      conversationCells,
      inspectableToolTransactionIdsRef.current,
    );
    inspectableToolTransactionIdsRef.current = next;
    return next;
  }, [conversationCells, selectedThread]);

  useEffect(() => {
    if (!toolInspectorSelection) {
      return;
    }
    if (
      !selectedThread ||
      toolInspectorSelection.threadId !== selectedThread.id
    ) {
      return;
    }
    if (
      shouldPruneToolInspectorSelection({
        itemExists: Boolean(selectedToolInspectorItem),
        selectedThreadId: selectedThread.id,
        selectionThreadId: toolInspectorSelection.threadId,
      })
    ) {
      setToolInspectorSelection(null);
      toolInspectorTriggerRef.current = null;
    }
  }, [
    selectedThread,
    selectedToolInspectorItem,
    toolInspectorSelection,
  ]);
  useLayoutEffect(() => {
    const container = conversationScrollRef.current;
    if (!container || !shouldStickConversationToBottomRef.current) {
      return;
    }
    container.scrollTop = container.scrollHeight;
  }, [conversationCells, isLoadingThread, selectedThreadId]);

  const selectedTreeSession = useMemo(
    () => selectThreadTreeSession(threads, selectedThreadId),
    [selectedThreadId, threads],
  );
  const selectedTreeRootId = selectedTreeSession.rootId;
  const {
    browserPreviewResult,
    error: previewError,
    load: loadPreview,
    loading: isLoadingPreview,
    navigateHistory: navigateSymbolHistory,
    navigateToSymbol: handleNavigateToSymbol,
    openExternal: openFilePreviewExternally,
    preview: filePreview,
    read: readFilePreview,
    updateAfterSave: updateFilePreviewAfterSave,
  } = useFilePreviewController({
    restoreActive: shouldRestoreProjectFilePreview(
      rightPanelView,
      filePanelView,
    ),
    rootId: selectedTreeRootId,
    threadId: selectedThreadId,
  });

  // The window-level shortcut handlers are registered once (an empty dep list)
  // instead of being removed and re-added on every render. They read the
  // latest closures through refs so behavior stays identical.
  const windowShortcutHandlersRef = useRef({
    navigateSymbolHistory,
    openSelfCommand,
  });
  windowShortcutHandlersRef.current = {
    navigateSymbolHistory,
    openSelfCommand,
  };

  useEffect(() => {
    function handleWindowKeyDown(event: KeyboardEvent) {
      if (event.defaultPrevented) {
        return;
      }

      if (isSelfCommandShortcut(event)) {
        event.preventDefault();
        void windowShortcutHandlersRef.current.openSelfCommand();
        return;
      }

      if (event.metaKey && event.key === "[") {
        event.preventDefault();
        void windowShortcutHandlersRef.current.navigateSymbolHistory("back");
        return;
      }

      if (event.metaKey && event.key === "]") {
        event.preventDefault();
        void windowShortcutHandlersRef.current.navigateSymbolHistory("forward");
      }
    }

    function handleWindowMouseDown(event: MouseEvent) {
      if (event.button === 3) {
        event.preventDefault();
        void windowShortcutHandlersRef.current.navigateSymbolHistory("back");
        return;
      }

      if (event.button === 4) {
        event.preventDefault();
        void windowShortcutHandlersRef.current.navigateSymbolHistory("forward");
      }
    }

    window.addEventListener("keydown", handleWindowKeyDown);
    window.addEventListener("mousedown", handleWindowMouseDown);

    return () => {
      window.removeEventListener("keydown", handleWindowKeyDown);
      window.removeEventListener("mousedown", handleWindowMouseDown);
    };
  }, []);

  const sessionThreads = selectedTreeSession.threads;
  // The sidebar tree only depends on per-thread structure (labels, ordering,
  // status, parentage, grouping) — never on turn content. Key on exactly those
  // fields so a snapshot that only updates conversation turns keeps the same
  // key and the (expensive) sidebar tree is reused instead of re-rendered.
  // Cloud threads share the conversation panel but never appear in the local
  // tree: the local sidebar is built from a filtered copy.
  const localSidebarThreads = useMemo(
    () => excludeCloudThreads(threads, cloudThreadIds),
    [threads, cloudThreadIds],
  );
  const sidebarStructureKey = useMemo(
    () => localSidebarThreads.map(buildSidebarStructureKey).join("\u0001"),
    [localSidebarThreads],
  );
  const localSidebar = useMemo(
    () => buildLocalAgentSidebar(localSidebarThreads),
    // `localSidebarThreads` is intentionally read through `sidebarStructureKey`:
    // when only turn content changed, the key is unchanged and the previous
    // sidebar is reused. `locale` re-runs the build so localized labels refresh.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [sidebarStructureKey, locale],
  );
  const sidebarNavigationIndex = useMemo(
    () => buildSidebarNavigationIndex(localSidebar, threads),
    // Only thread structure (ids/parentage) feeds the navigation index; keying
    // on `sidebarStructureKey` keeps it (and the collapse/selection sets it
    // drives) stable across turn-content-only snapshots, so the memoized
    // sidebar tree can skip re-rendering.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [localSidebar, sidebarStructureKey],
  );
  const expandableThreadIds = sidebarNavigationIndex.expandableThreadIds;
  const collapsedSet = useMemo(() => {
    return collapsedThreadIdsFromPreferences(
      expandableThreadIds,
      threadTreeExpansionPreferences,
      new Set(threadTreeSelectionReveal.revealedThreadIds),
    );
  }, [
    expandableThreadIds,
    threadTreeSelectionReveal.revealedThreadIds,
    threadTreeExpansionPreferences,
  ]);

  useEffect(() => {
    const explicitlyExpandedThreadIds = expandedThreadIdsFromPreferences(
      threadTreeExpansionPreferences,
    );
    const reveal = selectedThreadId
      ? threadSidebarSelectionReveal({
          navigationIndex: sidebarNavigationIndex,
          threadId: selectedThreadId,
        })
      : { threadIds: [] };
    setThreadTreeSelectionReveal((current) =>
      reconcileThreadTreeSelectionReveal({
        state: current,
        selectedThreadId,
        threadIds: reveal.threadIds,
        explicitlyExpandedThreadIds,
      }),
    );
  }, [
    sidebarNavigationIndex,
    selectedThreadId,
    threadTreeExpansionPreferences,
  ]);

  async function loadBootstrap() {
    try {
      const payload =
        (await window.codexDesktop.bootstrap()) as BootstrapResponse;
      setWorkspace(payload.workspace);
      setClientVersion(payload.clientVersion ?? null);
      const normalizedThreads = payload.threads.map(normalizeThreadSnapshot);
      setSelfThreadId(payload.selfProjectThreadId ?? null);
      setThreadTreeExpansionPreferences((current) => {
        const next = reconcileThreadTreeExpansionPreferences(
          current,
          new Set(normalizedThreads.map((thread) => thread.id)),
        );
        storeThreadTreeExpansionPreferences(next);
        return next;
      });
      setThreads(normalizedThreads.map(applyQueuedThreadUpdates));
      const excludedInitialThreadIds = payload.materializedSelfThreadId
        ? new Set([payload.materializedSelfThreadId])
        : undefined;
      if (isSafeRendererRecoverySearch(window.location.search)) {
        setSelectedThreadId(null);
        return;
      }
      const rendererRetryThread = pickRendererRetryThread(
        normalizedThreads,
        window.location.search,
      );
      if (rendererRetryThread) {
        prepareThreadSelectionHydration(rendererRetryThread.id);
        setSelectedThreadId(rendererRetryThread.id);
        return;
      }
      const preferredProjectThread = pickBootstrapInitialLocalThread(
        normalizedThreads,
        {
          rememberedThreadId: readStoredSelectedThreadId(),
          excludedThreadIds: excludedInitialThreadIds,
        },
      );
      if (preferredProjectThread) {
        prepareThreadSelectionHydration(preferredProjectThread.id);
        setSelectedThreadId(preferredProjectThread.id);
        return;
      }
      setSelectedThreadId(null);
    } catch (loadError) {
      setError(toErrorMessage(loadError));
    }
  }

  // Read the account only to learn about a permanent credential failure. The
  // app shell does not otherwise track auth; Settings remains the authority for
  // signing in. A failure that clears (successful re-login) drops the dismissal
  // so a later invalidation surfaces again; staying signed in with no failure
  // never touches the dismissal.
  async function refreshAuthFailure() {
    const sequence = ++authFailureReadSequenceRef.current;
    try {
      const response = (await window.codexDesktop.readAccount({
        refreshToken: false,
      })) as { authFailure?: AuthFailure | null } | null;
      // Ignore a stale response (e.g. the mount read resolving after an
      // `account/updated` read) so it cannot resurrect a cleared failure.
      if (sequence !== authFailureReadSequenceRef.current) {
        return;
      }
      const failure = response?.authFailure ?? null;
      // A previously reported failure that has now cleared means the user
      // signed in successfully; drop the dismissal so a later invalidation
      // surfaces again. Staying signed in with no failure leaves it untouched.
      if (!failure && authFailureRef.current) {
        setDismissedAuthFailureReason(
          clearDismissedAuthFailureReason(readSessionStorage()),
        );
      }
      authFailureRef.current = failure;
      setAuthFailure(failure);
    } catch {
      // A failed account read is not itself an auth failure; leave any prior
      // state untouched rather than raising a spurious notice.
    }
  }

  function dismissAuthNotice() {
    if (!authFailure) {
      return;
    }
    setDismissedAuthFailureReason(
      dismissAuthFailureNotice(authFailure, readSessionStorage()),
    );
  }

  function markThreadLoaded(threadId: string) {
    loadedThreadIdsRef.current.add(threadId);
    // An applied thread/read snapshot is the authoritative cache baseline.
    markThreadLive(threadId);
    staleThreadHydrationIdsRef.current.delete(threadId);
  }

  function markThreadSubscribed(threadId: string) {
    subscribedThreadIdsRef.current.add(threadId);
    clearThreadUnsubscribeTimer(threadId);
    if (threadId !== selectedThreadIdRef.current) {
      scheduleThreadIdleUnsubscribe(threadId);
    }
  }

  function clearThreadUnsubscribeTimer(threadId: string) {
    const timer = unsubscribeThreadTimersRef.current.get(threadId);
    if (!timer) {
      return;
    }
    clearTimeout(timer);
    unsubscribeThreadTimersRef.current.delete(threadId);
  }

  function clearAllThreadUnsubscribeTimers() {
    for (const timer of unsubscribeThreadTimersRef.current.values()) {
      clearTimeout(timer);
    }
    unsubscribeThreadTimersRef.current.clear();
  }

  // Drop a non-selected, idle thread's in-memory turns after its subscription is
  // released, so a long-lived renderer does not retain every opened thread's full
  // history. The thread stays in the sidebar (metadata untouched); re-selecting
  // it clears `loadedThreadIdsRef` membership and the live-cache marker, so
  // `decideThreadSelectionAction` returns `readAndSubscribe` and the existing
  // cold-load path re-hydrates turns.
  //
  // Only `turns` are dropped. `activeCommandItems` / `activeSubscriptionItems` /
  // stats / metadata are preserved, so a running command's aggregated output
  // stays live while finished turn history is freed.
  function reclaimIdleThreadTurns(threadId: string) {
    if (threadId === selectedThreadIdRef.current) {
      return;
    }
    const thread = threadsRef.current.find((candidate) => candidate.id === threadId) ?? null;
    const reclaimable = canReclaimIdleThreadTurns({
      thread,
      selectedThreadId: selectedThreadIdRef.current,
      hasPendingApproval: hasPendingApprovalRequestForThread(threadId),
      hasPendingUserInput: hasPendingUserInputRequestForThread(threadId),
      hasQueuedUpdate: (pendingThreadUpdatesRef.current.get(threadId)?.length ?? 0) > 0,
    });
    if (!reclaimable) {
      return;
    }
    // Removing the loaded/live markers is what makes re-selection re-read; the
    // stale marker makes the read path treat the (now empty) local snapshot as
    // needing hydration rather than showing an empty conversation.
    loadedThreadIdsRef.current.delete(threadId);
    liveThreadIdsRef.current.delete(threadId);
    staleThreadHydrationIdsRef.current.add(threadId);
    hydratedCompactionIdsByThreadIdRef.current.delete(threadId);
    // Re-check in-flight inside the updater: an `applyTurn` that lands between
    // the guard above and this commit would otherwise have its in-flight turn
    // wiped by `turns: []`. If that happens, leave the turns in place (the
    // markers are already cleared, so the next selection still re-hydrates).
    setThreads((current) =>
      current.map((candidate) => {
        if (candidate.id !== threadId) {
          return candidate;
        }
        if (
          candidate.lifecycleStatus.type === "active" ||
          candidate.turns.some(
            (turn) =>
              (turn.status === "running" || turn.status === "inProgress") &&
              turn.completedAt == null,
          )
        ) {
          return candidate;
        }
        return reclaimThreadTurns(candidate);
      }),
    );
  }

  function scheduleThreadIdleUnsubscribe(threadId: string) {
    if (
      cloudThreadIdsRef.current.has(threadId) ||
      threadId === selectedThreadIdRef.current ||
      !subscribedThreadIdsRef.current.has(threadId) ||
      hasPendingRequestForThread(threadId) ||
      unsubscribeThreadTimersRef.current.has(threadId)
    ) {
      return;
    }
    const timer = setTimeout(() => {
      unsubscribeThreadTimersRef.current.delete(threadId);
      if (
        threadId === selectedThreadIdRef.current ||
        !subscribedThreadIdsRef.current.has(threadId) ||
        hasPendingRequestForThread(threadId)
      ) {
        return;
      }
      subscribedThreadIdsRef.current.delete(threadId);
      void window.codexDesktop
        .unsubscribeThread(threadId)
        .then(() => {
          subscribedThreadIdsRef.current.delete(threadId);
          if (selectedThreadIdRef.current === threadId) {
            prepareThreadSelectionHydration(threadId);
            return;
          }
          reclaimIdleThreadTurns(threadId);
        })
        .catch((unsubscribeError) => {
          setError(toErrorMessage(unsubscribeError));
          subscribedThreadIdsRef.current.delete(threadId);
          void ensureThreadSubscribed(threadId).then((isSubscribed) => {
            if (
              isSubscribed &&
              selectedThreadIdRef.current !== threadId &&
              !hasPendingRequestForThread(threadId)
            ) {
              scheduleThreadIdleUnsubscribe(threadId);
            }
          });
        });
    }, THREAD_SUBSCRIPTION_IDLE_UNSUBSCRIBE_MS);
    unsubscribeThreadTimersRef.current.set(threadId, timer);
  }

  async function ensureThreadSubscribed(threadId: string) {
    if (
      cloudThreadIdsRef.current.has(threadId) &&
      !cloudThreadHydrationAllowed(threadId)
    ) {
      return false;
    }
    // A `loadThread` read for this thread may already be pending. That read
    // includes turns and, for a live thread, establishes the conversation
    // listener, so it also satisfies the subscription need. Waiting on it
    // avoids a second `thread/read` queued behind the first through the
    // server's per-thread startup_resume_lock. If the hydration turns out not
    // to subscribe (stale, superseded, failed, or removed), the coordinator
    // falls back to the real subscription RPC.
    return threadSubscriptionRef.current.ensureSubscribed(threadId);
  }

  function updateThreadLocally(
    threadId: string,
    update: (thread: Thread) => Thread,
  ) {
    setThreads((current) => {
      let foundThread = false;
      const next = current.map((thread) => {
        if (thread.id !== threadId) {
          return thread;
        }
        foundThread = true;
        return update(thread);
      });
      if (!foundThread) {
        queuePendingThreadUpdate(
          pendingThreadUpdatesRef.current,
          threadId,
          update,
        );
        return current;
      }
      return next;
    });
  }

  function updateInitializedThreadLocally(
    threadId: string,
    update: (thread: Thread) => Thread,
  ) {
    setThreads((current) =>
      applyOrQueueInitializedThreadUpdate(
        current,
        loadedThreadIdsRef.current,
        pendingThreadUpdatesRef.current,
        threadId,
        update,
      ),
    );
  }

  /// Refresh only the live queued-input projection from a metadata read.
  ///
  /// Deliberately not `loadThread`: that path hydrates the whole conversation
  /// and is reserved for selection/compaction. This runs after a turn ends or
  /// after queueing one message, and never polls.
  async function refreshQueuedInputSnapshot(threadId: string, force = false) {
    // Only threads that currently project a queue can change it after a turn
    // ends; a normal turn with no queue costs no extra `thread/read`. Queueing
    // a message forces the read because the first item may not be projected yet.
    if (!force) {
      const current = threadsRef.current.find((thread) => thread.id === threadId);
      if (!current?.pendingInput) {
        return;
      }
    }
    try {
      const payload = (await window.codexDesktop.readThread(threadId, false)) as {
        thread: Thread;
      };
      const nextPendingInput = payload.thread?.pendingInput ?? null;
      updateInitializedThreadLocally(threadId, (thread) =>
        pendingInputEqual(thread.pendingInput ?? null, nextPendingInput)
          ? thread
          : { ...thread, pendingInput: nextPendingInput },
      );
    } catch {
      // A failed refresh leaves the last snapshot in place; the next turn end
      // retries it.
    }
  }

  function readOutputItem(thread: Thread, turnId: string, itemId: string) {
    const item = thread.turns.find((turn) => turn.id === turnId)?.items.find((candidate) => candidate.id === itemId);
    return item?.type === "agentMessage" ? item as typeof item & { [outputWitness]?: OutputWitness } : null;
  }
  function tagOutputItem(thread: Thread, turnId: string, itemId: string, witness: OutputWitness): Thread {
    const item = readOutputItem(thread, turnId, itemId);
    if (!item) return thread;
    return { ...thread, turns: thread.turns.map((turn) => turn.id !== turnId ? turn : {
      ...turn, items: turn.items.map((candidate) => candidate !== item ? candidate : { ...item, [outputWitness]: witness }),
    }) };
  }
  const observedOutputId = outputSummary?.active();
  const observedItem = observedOutputId && selectedThread?.id === observedOutputId.threadId
    ? readOutputItem(selectedThread, observedOutputId.turnId, observedOutputId.itemId)
    : null;
  const observedOutput = observedItem?.[outputWitness];
  useLayoutEffect(() => {
    if (observedOutput) outputSummary?.observe(observedOutput);
  }, [observedOutput]);

  function replaceThreadWithPending(current: Thread[], thread: Thread, measurement: ClientPerformanceOperation | null = null) {
    const started = clientPhaseStart(measurement);
    const existing =
      current.find((candidate) => candidate.id === thread.id) ?? null;
    const nextThread = acceptAuthoritativeThreadSnapshot(
      existing,
      thread,
      pendingThreadUpdatesRef.current,
    );
    endClientPhase(measurement, "mergeNormalizeMs", started);
    return existing
      ? current.map((candidate) =>
          candidate.id === thread.id ? nextThread : candidate,
        )
      : [...current, nextThread];
  }

  function upsertThreadWithPending(current: Thread[], thread: Thread) {
    return upsertThread(current, applyQueuedThreadUpdates(thread));
  }

  function upsertThreadMetadata(
    current: Thread[],
    thread: Thread,
    lifecycleStatusAtRequestStart: Thread["lifecycleStatus"] | undefined,
  ) {
    const existing = current.find((candidate) => candidate.id === thread.id);
    if (!existing) {
      return upsertThreadWithPending(current, thread);
    }
    return upsertThreadSubscriptionMetadataPreservingTurns(
      current,
      thread,
      lifecycleStatusAtRequestStart,
    );
  }

  function markThreadLive(threadId: string) {
    liveThreadIdsRef.current.add(threadId);
  }

  function applyQueuedThreadUpdates(thread: Thread) {
    return applyPendingThreadUpdates(thread, pendingThreadUpdatesRef.current);
  }

  function convergeSelectedThreadAfterCompaction({
    threadId,
    method,
    item,
  }: {
    threadId: string;
    method: "item/started" | "item/completed";
    item: ThreadItem;
  }) {
    const seenCompactionIds =
      hydratedCompactionIdsByThreadIdRef.current.get(threadId);
    const action = compactCompletionConvergenceAction({
      selectedThreadId: selectedThreadIdRef.current,
      threadId,
      method,
      itemType: item.type,
      itemId: item.id,
      seenCompactionIds,
    });
    if (action === "none") {
      return;
    }
    if (seenCompactionIds) {
      seenCompactionIds.add(item.id);
    } else {
      hydratedCompactionIdsByThreadIdRef.current.set(
        threadId,
        new Set([item.id]),
      );
    }
    staleThreadHydrationIdsRef.current.add(threadId);
    syncSelectedThreadLoading();
    if (action === "markStale") {
      return;
    }
    if (loadingThreadIdsRef.current.has(threadId)) {
      return;
    }
    void loadThread(threadId);
  }

  function updateSelectedComposerDraft(
    update: (draft: ComposerDraft) => ComposerDraft,
  ) {
    replaceComposerDrafts((current) =>
      updateComposerDraft(current, selectedThreadId, update),
    );
  }

  function updateComposerDraftForThread(
    threadId: string,
    update: (draft: ComposerDraft) => ComposerDraft,
  ) {
    replaceComposerDrafts((current) =>
      updateComposerDraft(current, threadId, update),
    );
  }

  function replaceComposerDrafts(
    update: (current: ComposerDraftsByThreadId) => ComposerDraftsByThreadId,
  ) {
    const next = update(composerDraftsRef.current);
    composerDraftsRef.current = next;
    setComposerDraftsByThreadId(next);
  }

  function consumeSubmittedComposerDraftForThread(
    threadId: string,
    submittedDraft: ComposerDraft,
  ) {
    let consumedImages: ComposerImage[] = [];
    let consumedFiles: ComposerFile[] = [];
    let consumedAppAnnotations: AppDomAnnotationDraft[] = [];
    replaceComposerDrafts((current) => {
      const consumption = consumeSubmittedComposerDraft(
        current,
        threadId,
        submittedDraft,
      );
      consumedImages = consumption.consumedImages;
      consumedFiles = consumption.consumedFiles;
      consumedAppAnnotations = consumption.consumedAnnotations.filter(
        (annotation): annotation is AppDomAnnotationDraft =>
          annotation.source.type === "app_dom",
      );
      return consumption.draftsByThreadId;
    });
    for (const image of consumedImages) {
      revokeComposerImage(image);
    }
    for (const file of consumedFiles) revokeComposerFile(file);
    if (consumedAppAnnotations.length > 0) {
      setAppAnnotationConfirmedConsumption((current) => ({
        annotations: consumedAppAnnotations,
        token: (current?.token ?? 0) + 1,
      }));
    }
  }

  function consumeMatchingAnnotationSnapshot(
    threadId: string,
    annotation: ConversationAnnotationDraft,
  ) {
    replaceComposerDrafts((current) =>
      removeConversationAnnotationSnapshot(current, threadId, annotation),
    );
  }

  function clearComposerDraftsForThreads(threadIds: Iterable<string>) {
    replaceComposerDrafts((current) => {
      let next = current;
      for (const threadId of threadIds) {
        const draft = next[threadId];
        if (draft) {
          for (const image of draft.images) {
            revokeComposerImage(image);
          }
          for (const file of draft.files ?? []) revokeComposerFile(file);
        }
        next = clearComposerDraft(next, threadId);
      }
      return next;
    });
  }

  function removeThreadLocally(
    threadIds: Iterable<string>,
    options: { pickSelection?: (remaining: Thread[]) => string | null } = {},
  ) {
    const threadIdSet = new Set(threadIds);
    for (const threadId of threadIdSet) {
      threadSubscriptionRef.current.forget(threadId);
    }
    setThreadTreeExpansionPreferences((current) => {
      const next = removeThreadTreeExpansionPreferences(current, threadIdSet);
      storeThreadTreeExpansionPreferences(next);
      return next;
    });
    setThreadTreeSelectionReveal((current) =>
      removeThreadTreeSelectionRevealIds(current, threadIdSet),
    );
    setDeletingThreadIds((current) => {
      const next = new Set(current);
      for (const threadId of threadIdSet) {
        next.delete(threadId);
      }
      return next;
    });
    setStoppingThreadIds((current) =>
      removeStoppingThreadIds(current, threadIdSet),
    );
    for (const threadId of threadIdSet) {
      loadedThreadIdsRef.current.delete(threadId);
      staleThreadHydrationIdsRef.current.delete(threadId);
      hydratedCompactionIdsByThreadIdRef.current.delete(threadId);
      subscribedThreadIdsRef.current.delete(threadId);
      liveThreadIdsRef.current.delete(threadId);
      clearThreadUnsubscribeTimer(threadId);
      loadingThreadIdsRef.current.delete(threadId);
      loadThreadRequestIdsByThreadIdRef.current.delete(threadId);
      threadReadRequestCountersByThreadIdRef.current.delete(threadId);
      removeRunConfigThreads([threadId]);
      projectCompletionNotifiedThreadIdsRef.current.delete(threadId);
      conversationScrollMemoryRef.current.delete(threadId);
      attemptedCloudSpawnIdsRef.current.delete(threadId);
      setCloudResumeError((current) =>
        current?.threadId === threadId ? null : current,
      );
    }
    clearComposerDraftsForThreads(threadIdSet);
    for (const threadId of threadIdSet) {
      pendingThreadUpdatesRef.current.delete(threadId);
    }
    removeApprovalRequestThreads(threadIdSet);
    removeUserInputRequestThreads(threadIdSet);
    setGitDiffWorkspaceStateById((current) =>
      dropRecordedPatchStatesForThreads(current, threadIdSet),
    );
    setThreads((current) => {
      const next = current.filter((thread) => !threadIdSet.has(thread.id));
      const pickSelection = options.pickSelection;
      setSelectedThreadId((selected) =>
        selected && threadIdSet.has(selected)
          ? pickSelection
            ? pickSelection(next)
            : (pickInitialLocalThread(next)?.id ?? null)
          : selected,
      );
      return next;
    });
  }

  function updateThreadLifecycleStatusLocally(
    threadId: string,
    lifecycleStatus: Thread["lifecycleStatus"],
  ) {
    updateThreadLocally(threadId, (thread) =>
      updateThreadLifecycleStatusFromNotification(thread, lifecycleStatus),
    );
  }

  function updateThreadNameLocally(threadId: string, name: Thread["name"]) {
    updateThreadLocally(threadId, (thread) => ({ ...thread, name }));
  }

  // Client-owned identity attached after `spawn_agent` (the server no longer
  // sends agent paths). Updates the tree/task scope without a full reload.
  function updateThreadIdentityLocally(
    threadId: string,
    agentPath: string | null,
    parentThreadId: string | null,
  ) {
    updateThreadLocally(threadId, (thread) => ({
      ...thread,
      agentPath,
      agentParentThreadId: parentThreadId,
    }));
  }

  function updateThreadRunConfigLocally(
    threadId: string,
    selection: ThreadRunConfigSelection,
  ) {
    updateThreadLocally(threadId, (thread) =>
      applyRunConfigSelectionToThread(thread, selection),
    );
  }

  function updateThreadSkillsLocally(threadId: string, skills: ThreadSkill[]) {
    updateThreadLocally(threadId, (thread) =>
      updateThreadSkills(thread, skills),
    );
  }

  function updateThreadUsageLocally(
    threadId: string,
    threadUsage: ThreadUsage,
  ) {
    updateThreadLocally(threadId, (thread) => {
      const tokenUsage =
        threadUsage.tokenUsage ??
        thread.threadUsage?.tokenUsage ??
        thread.tokenUsage ??
        null;
      const contextUsage =
        threadUsage.contextUsage ??
        thread.threadUsage?.contextUsage ??
        thread.contextUsage ??
        null;
      return {
        ...thread,
        threadUsage: { tokenUsage, contextUsage },
        tokenUsage,
        contextUsage,
      };
    });
  }

  async function loadThread(
    threadId: string,
    selectionGeneration = selectedThreadGenerationRef.current,
  ) {
    const requestId = nextThreadReadRequestId(
      threadReadRequestCountersByThreadIdRef.current,
      threadId,
    );
    threadReadRequestCountersByThreadIdRef.current.set(threadId, requestId);
    loadThreadRequestIdsByThreadIdRef.current.set(threadId, requestId);
    staleThreadHydrationIdsRef.current.add(threadId);
    loadingThreadIdsRef.current.add(threadId);
    syncSelectedThreadLoading();
    setError(null);
    // Start the operation before the RPC so `readRpcMs` can capture the
    // round-trip (including backend work). The RPC phase is closed below on
    // every exit path, re-anchoring `started` so the remaining fields still
    // express only local snapshot processing.
    const measurement = beginClientOperation("snapshot", threadId, requestId);
    let rpcStarted: number | null = measurement ? performance.now() : null;
    try {
      // Announce this hydration synchronously, before React runs the child
      // panel effects that request a subscription, so they can reuse this read
      // instead of issuing a second `thread/read`. Kept inside `try` so the
      // marker is always released by `finally`.
      threadSubscriptionRef.current.beginHydration(threadId);
      const payload = (await window.codexDesktop.readThread(threadId)) as {
        thread: Thread;
        effectiveInitContext?: Thread["effectiveInitContext"];
      };
      endClientReadRpc(measurement, rpcStarted);
      rpcStarted = null;
      payload.thread.effectiveInitContext =
        payload.effectiveInitContext ?? null;
      markThreadSubscribed(threadId);
      const snapshotDecision = resolveThreadReadSnapshotDecision({
        threadId,
        selectedThreadId: selectedThreadIdRef.current,
        requestId,
        latestRequestId:
          loadThreadRequestIdsByThreadIdRef.current.get(threadId) ?? null,
        selectionGeneration,
        currentSelectionGeneration: selectedThreadGenerationRef.current,
      });
      if (snapshotDecision !== "apply") {
        finishClientOperation(measurement, "skipped");
        return;
      }
      markThreadLoaded(threadId);
      outputSummary?.invalidate(threadId);
      if (measurement) {
        finishClientOperation(clientOperationRef.current, "superseded");
        clientOperationRef.current = measurement;
        clientProjectedThreadRef.current = null;
      }
      // Live updates that arrived while the read was in flight are merged
      // monotonically (`acceptAuthoritativeThreadSnapshot` -> mergeThreadSnapshot
      // keeps newer live items, turn statuses and compact lineage), so an
      // active thread always converges instead of retrying and failing.
      setThreads((current) =>
        replaceThreadWithPending(current, payload.thread, measurement),
      );
    } catch (loadError) {
      endClientReadRpc(measurement, rpcStarted);
      rpcStarted = null;
      finishClientOperation(measurement, "error");
      const latestRequestId =
        loadThreadRequestIdsByThreadIdRef.current.get(threadId) ?? null;
      if (isCurrentClientRead(threadId, requestId, selectionGeneration,
          selectedThreadIdRef.current, latestRequestId, selectedThreadGenerationRef.current) &&
          clientOperationRef.current?.kind === "switch" &&
          clientOperationRef.current.threadId === threadId) {
        finishClientOperation(clientOperationRef.current, "error");
        clientOperationRef.current = null;
      }
      if (
        selectedThreadIdRef.current !== threadId ||
        latestRequestId !== requestId
      ) {
        return;
      }
      const message = toErrorMessage(loadError);
      if (isThreadNotFoundError(message)) {
        removeThreadLocally([threadId]);
      }
      setError(message);
    } finally {
      threadSubscriptionRef.current.finishHydration(threadId);
      const latestRequestId =
        loadThreadRequestIdsByThreadIdRef.current.get(threadId) ?? null;
      if (
        shouldFinalizeThreadReadRequest({
          requestId,
          latestRequestId,
        })
      ) {
        loadingThreadIdsRef.current.delete(threadId);
        loadThreadRequestIdsByThreadIdRef.current.delete(threadId);
      }
      if (isAppMountedRef.current) {
        syncSelectedThreadLoading();
      }
    }
  }

  async function submitNewThreadDraft(draft: NewThreadDraft) {
    const threadCwd = normalizeProjectCwd(draft.projectPath);
    if (!threadCwd) {
      setError({ messageKey: "workspaceRequired" });
      return;
    }
    await createProjectThread(
      draft.taskName || "Project chat",
      threadCwd,
      draft,
    );
  }

  async function createBlankChatThread() {
    if (isCreatingChatThread) {
      return;
    }
    setIsCreatingChatThread(true);
    try {
      await createProjectThread("Chat", undefined, buildBlankChatThreadDraft());
    } finally {
      setIsCreatingChatThread(false);
    }
  }

  async function createProjectThread(
    name = "Project chat",
    cwd?: string,
    draft?: NewThreadDraft,
  ) {
    const projectCwd = normalizeProjectCwd(cwd);
    if (draft?.mode !== "chat" && !projectCwd) {
      setError({ messageKey: "workspaceRequired" });
      return;
    }
    setError(null);
    try {
      const payload = (await window.codexDesktop.createThread({
        ...(projectCwd ? { cwd: projectCwd } : {}),
        threadMode: draft?.mode === "chat" ? "chat" : "project",
        name,
        threadProvider: draft?.threadProvider,
        model: draft?.model,
        modelProvider: draft?.modelProvider,
        reasoningEffort: draft?.reasoningEffort,
        serviceTier: draft?.serviceTier,
      })) as { thread: Thread };
      markThreadLoaded(payload.thread.id);
      markThreadSubscribed(payload.thread.id);
      setThreads((current) => upsertThreadWithPending(current, payload.thread));
      setSelectedThreadId(payload.thread.id);
    } catch (createError) {
      setError(toErrorMessage(createError));
    }
  }

  async function clearCurrentRootSession() {
    if (!selectedTreeRootId) {
      return;
    }

    const rootThread =
      threads.find((thread) => thread.id === selectedTreeRootId) ?? null;
    const replacementName =
      rootThread?.name ?? rootThread?.agentNickname ?? "root";
    const threadIdsToArchive = [...sessionThreads]
      .sort((left, right) => {
        const leftDepth = getThreadDepth(threads, left.id);
        const rightDepth = getThreadDepth(threads, right.id);
        return rightDepth - leftDepth;
      })
      .map((thread) => thread.id);

    setError(null);
    setIsSending(true);
    try {
      for (const threadId of threadIdsToArchive) {
        await window.codexDesktop.archiveThread(threadId);
      }
      setThreads((current) =>
        current.filter((thread) => !threadIdsToArchive.includes(thread.id)),
      );
      setSelectedThreadId(null);
      clearComposerDraftsForThreads(threadIdsToArchive);
      const replacementProjectCwd = isChatCompatCwd(rootThread?.cwd)
        ? null
        : normalizeProjectCwd(rootThread?.cwd);
      await createProjectThread(
        replacementName,
        replacementProjectCwd ?? undefined,
        replacementProjectCwd ? undefined : buildBlankChatThreadDraft(),
      );
    } catch (clearError) {
      setError(toErrorMessage(clearError));
    } finally {
      setIsSending(false);
    }
  }

  async function sendMessage() {
    await sendComposerMessage({ queueForNextTurn: false });
  }

  /// Queue the composer draft for the next turn instead of steering/starting.
  /// Used while the active turn is in a retry wait; the backend keeps the item
  /// in the idle next-turn queue and the composer shows it as "queued".
  async function queueMessageForNextTurn() {
    await sendComposerMessage({ queueForNextTurn: true });
  }

  async function sendComposerMessage({
    queueForNextTurn,
  }: {
    queueForNextTurn: boolean;
  }) {
    const threadId = selectedThreadId;
    if (threadId && cloudThreadIdsRef.current.has(threadId)) {
      const row = findCloudRowByIdOrSpawnId(
        threadId,
        cloudRowByIdRef.current,
        cloudRowBySpawnIdRef.current,
      );
      const connection = cloudThreadConnectionsRef.current.connectionFor(threadId);
      const cloudState = resolveCloudThreadRowState({
        row,
        connection,
        loggedIn: cloudAuthRef.current.state === "loggedIn",
      });
      if (!cloudState.canSend) {
        return;
      }
    }
    const draftToSend = getComposerDraft(composerDraftsRef.current, threadId);
    if (
      !threadId ||
      !hasComposerContent(draftToSend)
    ) {
      return;
    }
    if (isRunConfigUpdatePending(threadId)) {
      return;
    }
    // Sending is an explicit request to see the new turn: follow the tail even
    // if this thread was previously left mid-conversation.
    const sendMemory = conversationScrollMemoryRef.current.get(threadId);
    conversationScrollMemoryRef.current.set(threadId, {
      scrollTop: sendMemory?.scrollTop ?? 0,
      shouldStick: true,
    });
    shouldStickConversationToBottomRef.current = true;
    if (isClearComposerCommand(draftToSend)) {
      await clearCurrentRootSession();
      return;
    }
    if (isCompactComposerCommand(draftToSend)) {
      setRetryByThread((current) => clearRetryRowForThread(current, threadId));
      setIsSending(true);
      setError(null);
      try {
        await window.codexDesktop.compactThread(threadId);
        consumeSubmittedComposerDraftForThread(threadId, draftToSend);
      } catch (compactError) {
        setError(toErrorMessage(compactError));
      } finally {
        setIsSending(false);
      }
      return;
    }
    const goalCommand = parseGoalComposerCommand(draftToSend);
    if (goalCommand) {
      await runCurrentThreadGoalCommand(goalCommand);
      return;
    }
    const submission = submitComposerDraftToThread({
      draft: draftToSend,
      thread: selectedThread,
      threadId,
      consumeDraft: consumeSubmittedComposerDraftForThread,
      queueForNextTurn,
      // turn/steer requires a non-empty precondition; the queue path validates
      // it against the active turn like the steer path does.
      expectedTurnId: queueForNextTurn
        ? getInterruptibleTurn(selectedThread)?.id ?? null
        : null,
    });
    if (!submission.accepted) {
      return;
    }
    setIsSending(true);
    setError(null);
    try {
      await submission.completion;
      if (queueForNextTurn) {
        // Re-read once so the composer's queued strip reflects the backend
        // snapshot (stable ids + enqueue time). No polling.
        void refreshQueuedInputSnapshot(threadId, /*force*/ true);
      }
    } catch (sendError) {
      setError(sendError instanceof UiError ? sendError : toErrorMessage(sendError));
    } finally {
      setIsSending(false);
    }
  }

  function submitComposerDraftToThread({
    draft,
    thread,
    threadId,
    consumeDraft,
    queueForNextTurn,
    expectedTurnId,
  }: {
    draft: ComposerDraft;
    thread: Thread | null;
    threadId: string;
    consumeDraft: (threadId: string, draft: ComposerDraft) => void;
    queueForNextTurn?: boolean;
    expectedTurnId?: string | null;
  }) {
    const submissionGate = threadMessageSubmissionGateRef.current;
    const attempt = beginThreadMessageSubmission(submissionGate, draft);
    if (!attempt) {
      return { accepted: false } as const;
    }
    const threadForSend = threadWithRunConfigForSubmit(threadId, thread);
    setPendingComposerSubmission({ threadId, draft });
    const completion = submitThreadMessage({
      attempt,
      thread: threadForSend,
      threadId,
      submissionGate,
      sendMessage: async (payload) =>
        (await window.codexDesktop.sendMessage(payload)) as {
          turn?: Turn | null;
        },
      applyTurn: (targetThreadId, turn) => {
        updateInitializedThreadLocally(targetThreadId, (currentThread) =>
          updateThreadTurnSnapshot(currentThread, turn),
        );
      },
      consumeDraft,
      queueForNextTurn,
      expectedTurnId,
    }).finally(() => {
      setPendingComposerSubmission((current) =>
        current?.draft === draft ? null : current,
      );
    });
    return {
      accepted: true,
      completion,
    } as const;
  }

  // Send a plain user message without touching the user's composer draft.
  // Used after a project task is created; failure is surfaced by the caller
  // (the board keeps the task and offers a retry).
  async function sendProjectTaskMessage(text: string) {
    const draft: ComposerDraft = { text, skills: [], images: [] };
    await sendDraftToThread({
      draft,
      threadId: selectedThreadIdRef.current,
      // This draft was never in the composer, so there is nothing to consume.
      consumeDraft: () => {},
    });
  }

  async function sendDraftToThread({
    draft,
    threadId,
    consumeDraft,
  }: {
    draft: ComposerDraft;
    threadId: string | null;
    consumeDraft: (threadId: string, draft: ComposerDraft) => void;
  }) {
    if (!threadId) {
      throw new UiError(appEnglish.relatedThread, () => appText()("relatedThread"));
    }
    const targetThread =
      threadsRef.current.find((thread) => thread.id === threadId) ?? null;
    if (!targetThread) {
      throw new UiError(appEnglish.relatedThread, () => appText()("relatedThread"));
    }
    if (isRunConfigUpdatePending(threadId)) {
      throw new UiError(appEnglish.configUpdating, () => appText()("configUpdating"));
    }
    await ensureThreadSubscribed(threadId);
    const submission = submitComposerDraftToThread({
      draft,
      thread: targetThread,
      threadId,
      consumeDraft,
    });
    if (!submission.accepted) {
      throw new UiError(appEnglish.alreadySending, () => appText()("alreadySending"));
    }
    await submission.completion;
  }

  function addAnnotationToPrompt(annotation: ConversationAnnotationDraft) {
    updateComposerDraftForThread(annotation.threadId, (draft) => {
      const annotations = draft.annotations ?? [];
      return {
        ...draft,
        annotations: upsertConversationAnnotationDraft(
          annotations,
          annotation,
        ),
      };
    });
  }

  function removeDraftAnnotation(annotation: ConversationAnnotationDraft) {
    updateComposerDraftForThread(annotation.threadId, (draft) => ({
      ...draft,
      annotations: (draft.annotations ?? []).filter(
        (candidate) => candidate.id !== annotation.id,
      ),
    }));
  }

  function editDraftAnnotationComment(
    annotation: ConversationAnnotationDraft,
    comment: string,
  ) {
    updateComposerDraftForThread(annotation.threadId, (draft) => ({
      ...draft,
      annotations: editConversationAnnotationDraftComment(
        draft.annotations ?? [],
        annotation.id,
        comment,
      ),
    }));
  }

  function reopenDraftAnnotation(annotation: ConversationAnnotationDraft) {
    if (isAppDomAnnotationDraft(annotation)) {
      setAppAnnotationReopenRequest((current) => ({
        annotation,
        token: (current?.token ?? 0) + 1,
      }));
      return;
    }
    const workspaceTab = workspaceTabsRef.current.find(
      (tab) =>
        tab.kind === "browser" &&
        tab.browserTabId === annotation.source.browserTabId,
    );
    if (workspaceTab) {
      setActiveWorkspaceTabId(workspaceTab.id);
    } else {
      setRightPanelView("browser");
      setIsRightPanelCollapsed(false);
      setRightPanelBrowserTabFocusRequest((current) => ({
        tabId: annotation.source.browserTabId,
        token: (current?.token ?? 0) + 1,
      }));
    }
    setBrowserAnnotationReopenRequest((current) => ({
      annotation,
      token: (current?.token ?? 0) + 1,
    }));
  }

  async function sendConversationAnnotation(
    annotation: ConversationAnnotationDraft,
  ) {
    const draft = annotationOnlyComposerDraft(annotation);
    await sendDraftToThread({
      draft,
      threadId: annotation.threadId,
      consumeDraft: (targetThreadId) =>
        consumeMatchingAnnotationSnapshot(targetThreadId, annotation),
    });
  }

  function runComposerSlashCommand(commandId: ComposerSlashCommandId) {
    switch (commandId) {
      case "clear":
        void clearCurrentRootSession();
        return;
      case "goalCreate":
      case "goalPause":
      case "goalResume":
      case "goalCancel":
        return;
    }
  }

  async function interruptCurrentTurn() {
    if (!selectedThreadId || stoppingThreadIds.has(selectedThreadId)) {
      return;
    }

    const thread =
      threadsRef.current.find(
        (candidate) => candidate.id === selectedThreadId,
      ) ?? selectedThread;
    const currentTurn = getInterruptibleTurn(thread);
    if (!currentTurn) {
      return;
    }

    const stoppingThreadId = selectedThreadId;
    setRetryByThread((current) => {
      const card = current[stoppingThreadId];
      if (!card) return current;
      return {
        ...current,
        [stoppingThreadId]: {
          ...card,
          phase: "stopping",
          stoppingAtMs: Date.now(),
        },
      };
    });
    setStoppingThreadIds((current) =>
      addStoppingThreadId(current, stoppingThreadId),
    );
    setError(null);
    try {
      await window.codexDesktop.interruptTurn({
        threadId: selectedThreadId,
        turnId: currentTurn.id,
      });
    } catch (interruptError) {
      const message = toErrorMessage(interruptError);
      if (isActiveTurnMismatchError(message)) {
        void loadThread(selectedThreadId);
        setError({ messageKey: "turnChanged" });
      } else {
        setError(message);
      }
      // The Stop request failed; the retry is still in flight, so restore the
      // card to a stoppable waiting state (story 8) rather than Interrupted.
      setRetryByThread((current) => {
        const card = current[stoppingThreadId];
        if (!card || card.phase !== "stopping") return current;
        return {
          ...current,
          [stoppingThreadId]: { ...card, phase: "cancelFailed" },
        };
      });
      setStoppingThreadIds((current) =>
        removeStoppingThreadId(current, stoppingThreadId),
      );
    }
  }

  function openFilePicker() {
    filePickerThreadIdRef.current = selectedThreadIdRef.current;
    if (!filePickerThreadIdRef.current || !imageInputRef.current) return;
    imageInputRef.current.value = "";
    imageInputRef.current.click();
  }

  function handleFileSelection(event: ChangeEvent<HTMLInputElement>) {
    const threadId = filePickerThreadIdRef.current;
    filePickerThreadIdRef.current = null;
    const selected = Array.from(event.target.files ?? []);
    event.target.value = "";
    if (!threadId || !selected.length ||
      !threadsRef.current.some((thread) => thread.id === threadId)) return;
    const files = selected.map(selectedComposerFile);
    updateComposerDraftForThread(threadId, (draft) => ({
      ...draft,
      files: [...(draft.files ?? []), ...files],
    }));
  }

  function removeDraftFile(fileId: string) {
    updateSelectedComposerDraft((draft) => {
      const removed = draft.files?.find((file) => file.id === fileId);
      if (removed) revokeComposerFile(removed);
      return { ...draft, files: (draft.files ?? []).filter((file) => file.id !== fileId) };
    });
  }

  function removeDraftImage(imageId: string) {
    updateSelectedComposerDraft((draft) => {
      const next = draft.images.filter((image) => image.id !== imageId);
      const removed = draft.images.find((image) => image.id === imageId);
      if (removed) {
        revokeComposerImage(removed);
      }
      return { ...draft, images: next };
    });
  }

  function addDraftSkill(skill: DraftSkill) {
    updateSelectedComposerDraft((draft) =>
      draft.skills.some((candidate) => candidate.path === skill.path)
        ? draft
        : { ...draft, skills: [...draft.skills, skill] },
    );
  }

  function handleDraftChange(value: string) {
    updateSelectedComposerDraft((draft) => ({ ...draft, text: value }));
  }

  function removeDraftSkill(path: string) {
    updateSelectedComposerDraft((draft) => ({
      ...draft,
      skills: draft.skills.filter((skill) => skill.path !== path),
    }));
  }

  async function handleComposerPaste(
    event: ClipboardEvent<HTMLTextAreaElement>,
  ) {
    const imageFiles = Array.from(event.clipboardData.items)
      .filter((item) => item.type.startsWith("image/"))
      .map((item) => item.getAsFile())
      .filter((file): file is File => file !== null);

    if (imageFiles.length === 0) {
      return;
    }

    event.preventDefault();

    try {
      const settled = await Promise.allSettled(
        imageFiles.map((file, index) =>
          readImageBlob(file, file.name || `pasted-image-${index + 1}.png`),
        ),
      );
      const images: ComposerImage[] = [];
      let failed: PromiseRejectedResult | null = null;
      for (const result of settled) {
        if (result.status === "fulfilled") images.push(result.value);
        else failed ??= result;
      }
      if (failed) {
        for (const image of images) revokeComposerImage(image);
        throw failed.reason;
      }
      try {
        checkComposerImageBatch(
          getComposerDraft(composerDraftsRef.current, selectedThreadId).images,
          images,
        );
      } catch (batchError) {
        for (const image of images) revokeComposerImage(image);
        throw batchError;
      }
      updateSelectedComposerDraft((draft) => ({
        ...draft,
        images: [...draft.images, ...images],
      }));
    } catch (loadError) {
      setError(loadError instanceof UiError ? loadError : toErrorMessage(loadError));
    }
  }

  async function archiveThread(threadId: string) {
    setError(null);
    const threadIds = getThreadSubtreeIds(threads, threadId);
    try {
      const thread = threads.find((candidate) => candidate.id === threadId);
      if (thread && isRootThread(thread)) {
        setError({ messageKey: "rootDelete" });
        return;
      }
      const deleteAgent = window.codexDesktop.deleteAgent;
      if (typeof deleteAgent !== "function") {
        setError({ messageKey: "deleteUnavailable" });
        return;
      }
      setDeletingThreadIds((current) => new Set([...current, ...threadIds]));
      const response = await deleteAgent(threadId);
      removeThreadLocally(
        new Set([...threadIds, ...response.deletedThreadIds]),
      );
    } catch (archiveError) {
      setDeletingThreadIds((current) => {
        const next = new Set(current);
        for (const deletingThreadId of threadIds) {
          next.delete(deletingThreadId);
        }
        return next;
      });
      setError(toErrorMessage(archiveError));
    }
  }

  async function archiveRootThread(threadId: string) {
    setError(null);
    try {
      const archive = window.codexDesktop.archiveThread;
      if (typeof archive !== "function") {
        setError({ messageKey: "archiveUnavailable" });
        return;
      }
      const threadIdsToArchive = getThreadSubtreeIdsChildrenFirst(
        threads,
        threadId,
      );
      for (const archivedThreadId of threadIdsToArchive) {
        await archive(archivedThreadId);
      }
      removeThreadLocally(threadIdsToArchive);
    } catch (archiveError) {
      setError(toErrorMessage(archiveError));
    }
  }

  async function archiveChatThread(threadId: string) {
    setError(null);
    try {
      const chatThreadIds = new Set(
        localSidebar.chats.map((node) => node.threadId),
      );
      if (!chatThreadIds.has(threadId)) {
        setError({ messageKey: "chatDelete" });
        return;
      }
      const archive = window.codexDesktop.archiveThread;
      if (typeof archive !== "function") {
        setError({ messageKey: "archiveUnavailable" });
        return;
      }
      await archive(threadId);
      removeThreadLocally(getThreadSubtreeIds(threads, threadId));
    } catch (archiveError) {
      setError(toErrorMessage(archiveError));
    }
  }

  function toggleTreeNode(threadId: string) {
    const shouldExpand = collapsedSet.has(threadId);
    setThreadTreeSelectionReveal((current) =>
      suppressThreadTreeSelectionReveal(current, threadId),
    );
    setThreadTreeExpansionPreferences((current) => {
      const next = setThreadTreeExpansionPreference(
        current,
        threadId,
        shouldExpand,
      );
      storeThreadTreeExpansionPreferences(next);
      return next;
    });
  }

  function selectThread(threadId: string) {
    if (threadId !== selectedThreadIdRef.current) {
      finishClientOperation(clientOperationRef.current, "superseded");
      clientOperationRef.current = beginClientOperation("switch", threadId);
      clientProjectedThreadRef.current = null;
    }
    openConversationWorkspaceTab(threadId);
    prepareThreadSelectionHydration(threadId);
    setSelectedThreadId(threadId);
  }

  // --- Cloud threads -------------------------------------------------------
  //
  // A cloud thread is just another conversation once the main process has a
  // remote app-server connection for it. Clicking a cloud row (sidebar or
  // console list) opens that conversation workspace tab; signing in is an
  // explicit user action and connecting is the only thing that touches the
  // control service.

  function ensureCloudThreadPlaceholder(threadId: string): boolean {
    const existing = threadsRef.current.find((thread) => thread.id === threadId);
    if (existing) {
      return true;
    }
    const row = findCloudRowByIdOrSpawnId(
      threadId,
      cloudRowByIdRef.current,
      cloudRowBySpawnIdRef.current,
    );
    if (!row) {
      return false;
    }
    const placeholder = buildCloudThreadPlaceholder({
      threadId,
      name: cloudThreadDisplayName(row, null),
      agentPath: cloudRowAgentPath(row),
    });
    // Register the placeholder synchronously so the very next selection effect
    // sees the thread in the shared `threads` array.
    const next = upsertThreadWithPending(threadsRef.current, placeholder);
    threadsRef.current = next;
    setThreads(next);
    return true;
  }

  function openCloudThreadConversation(threadId: string) {
    if (!cloudThreadIdsRef.current.has(threadId)) {
      return;
    }
    ensureCloudThreadPlaceholder(threadId);
    // A cloud thread never uses the local hydration placeholder: the remote
    // read is driven by the connection state. Reset any stale selection
    // markers left over from the previously selected local thread.
    if (selectedThreadIdRef.current !== threadId) {
      selectedThreadGenerationRef.current += 1;
      threadSubscriptionRef.current.dropOtherHydrations(threadId);
      setIsSelectedThreadHydrationStale(false);
      setIsLoadingThread(false);
      setThreadSelectionActivation((current) => current + 1);
    }
    openConversationWorkspaceTab(threadId);
    setSelectedThreadId(threadId);
    setSidebarTab("cloud");
  }

  async function connectCloudThreadForConversation(threadId: string) {
    if (!threadId) {
      return;
    }
    const currentRow = findCloudRowByIdOrSpawnId(
      threadId,
      cloudRowByIdRef.current,
      cloudRowBySpawnIdRef.current,
    );
    if (isCloudThreadInactive(currentRow)) {
      // Provisioning, stopped, or failed: there is no sandbox app-server to
      // connect to. Pending rows wait for provisioning; stopped/failed rows
      // already show the explicit rebuild action instead of a connect retry.
      return;
    }
    const before = cloudThreadConnectionsRef.current.connectionFor(threadId);
    const reconnecting =
      before?.status === "disconnected" || before?.status === "failed";
    const outcome = await cloudThreadConnectionsRef.current.connect(threadId);
    if (!outcome.ok) {
      // A sandbox may have been reclaimed while the list still showed the row
      // as running. Refresh once so a stopped instance surfaces its explicit
      // rebuild action instead of leaving the user stuck on "retry connection".
      try {
        await cloudAgentSnapshotReloadRef.current();
      } catch {
        // Best-effort refresh; keep the typed connect failure visible.
      }
      return;
    }
    const row = findCloudRowByIdOrSpawnId(
      threadId,
      cloudRowByIdRef.current,
      cloudRowBySpawnIdRef.current,
    );
    if (isCloudThreadInactive(row)) {
      // A stopped instance has no sandbox app-server to connect to. Do not
      // attempt a read; the status bar offers an explicit rebuild instead.
      return;
    }
    if (reconnecting) {
      // Turns may have advanced while the socket was down; drop the loaded
      // markers so the shared selection effect re-reads the authoritative
      // remote history instead of showing a stale snapshot.
      loadedThreadIdsRef.current.delete(threadId);
      liveThreadIdsRef.current.delete(threadId);
      staleThreadHydrationIdsRef.current.add(threadId);
    }
    // The shared selection effect hydrates the remote thread through the
    // unified `thread/read` path (which routes by thread id in main).
    setThreadSelectionActivation((current) => current + 1);
  }

  /// Explicitly rebuilds the sandbox of a stopped cloud instance and then
  /// connects the conversation to the new sandbox app-server. The user drives
  /// this from the status bar; nothing here retries automatically.
  async function resumeCloudThread(threadId: string) {
    const id = threadId.trim();
    if (!id || cloudResumingThreadIdsRef.current.has(id)) {
      return;
    }
    setCloudResumeError(null);
    setCloudResumingThreadIds((current) => new Set([...current, id]));
    const outcome = await resumeCloudThreadFlow({
      api: cloudAgentApiRef.current,
      threadId: id,
      reloadRows: () => cloudAgentSnapshotReloadRef.current(),
      beforeConnect: () => {
        // A rebuilt sandbox is a fresh app-server: drop any stale snapshot
        // markers so the shared selection effect re-reads the remote thread.
        loadedThreadIdsRef.current.delete(id);
        liveThreadIdsRef.current.delete(id);
        staleThreadHydrationIdsRef.current.add(id);
        setThreadSelectionActivation((current) => current + 1);
      },
      connect: (targetId) => cloudThreadConnectionsRef.current.connect(targetId),
    });
    setCloudResumingThreadIds((current) => withoutId(current, id));
    switch (outcome.kind) {
      case "connected":
        return;
      case "request_failed": {
        const code = outcome.failure.code ?? "";
        const status = "status" in outcome.failure ? outcome.failure.status : undefined;
        const message = cloudFailureMessage({
          code,
          status,
          message: outcome.failure.message,
          tCloud,
          loginRequiredKey: "cloudThreadResumeLoginRequired",
          notFoundKey: "cloudThreadResumeNotFound",
          failedKey: "cloudThreadResumeFailed",
        });
        setCloudResumeError({ threadId: id, message });
        return;
      }
      case "resume_failed":
        setCloudResumeError({
          threadId: id,
          message: outcome.errorMessage || tCloud("cloudThreadResumeFailed"),
        });
        return;
      case "timeout":
      case "poll_failed":
        setCloudResumeError({ threadId: id, message: tCloud("cloudThreadResumeFailed") });
        return;
      case "connect_failed": {
        const code = outcome.code ?? "connect_failed";
        setCloudResumeError({
          threadId: id,
          message:
            code === "login_required" || code === "unauthorized"
              ? tCloud("cloudThreadResumeLoginRequired")
              : tCloud("cloudThreadResumeFailed"),
        });
        return;
      }
    }
  }

  function openCloudThread(threadId: string) {
    if (!threadId) {
      return;
    }
    openCloudThreadConversation(threadId);
    const row = findCloudRowByIdOrSpawnId(
      threadId,
      cloudRowByIdRef.current,
      cloudRowBySpawnIdRef.current,
    );
    const connection = cloudThreadConnectionsRef.current.connectionFor(threadId);
    const plan = resolveCloudThreadOpenPlan({
      row,
      loggedIn: cloudAuthRef.current.state === "loggedIn",
      connectionStatus: connection?.status,
      loaded: loadedThreadIdsRef.current.has(threadId),
    });
    if (plan.trackPendingSpawn) {
      // A pending row is a creation-time placeholder that has no sandbox yet.
      // Keep it polled so promotion to the real thread id is noticed even when
      // the row was created outside this window (e.g. from a Lark message).
      trackPendingCloudSpawn((row?.spawnId || threadId).trim());
    }
    if (plan.connect) {
      void connectCloudThreadForConversation(threadId);
    }
  }

  // A pending spawn's placeholder id becomes the real thread id once the row
  // is promoted. If the user selected the placeholder (a creation target that
  // was opened before it settled), move the selection and its tab over.
  useEffect(() => {
    if (!selectedThreadId) {
      return;
    }
    const row = cloudRowBySpawnId.get(selectedThreadId);
    if (!row || row.threadId === selectedThreadId) {
      return;
    }
    if (row.status !== "running") {
      return;
    }
    // The placeholder id was promoted to the real thread id: move the tab and
    // selection over and start connecting the sandbox app-server.
    const placeholderId = selectedThreadId;
    openCloudThread(row.threadId);
    // Drop the placeholder conversation so the dead placeholder id cannot
    // linger as a local thread once the row no longer carries it. The
    // workspace tab for it is pruned by the thread/tab sync effect.
    removeThreadLocally([placeholderId]);
    setKnownCloudThreadIds((current) =>
      current.has(placeholderId) ? withoutId(current, placeholderId) : current,
    );
  }, [cloudRowBySpawnId, selectedThreadId]);

  // A freshly created cloud instance only becomes clickable after the list
  // refresh lands and, for an async spawn, after the row leaves pending (its
  // id changes from the placeholder spawnId to the real thread id).
  useEffect(() => {
    const pendingId = pendingOpenCloudThreadIdRef.current;
    if (!pendingId) {
      return;
    }
    const row = cloudRowById.get(pendingId) ?? cloudRowBySpawnId.get(pendingId);
    if (!row) {
      return;
    }
    // Keep waiting while the sandbox is provisioning; a failed spawn leaves
    // the row read-only and never auto-connects.
    if (row.status === "pending" || row.status === "failed") {
      return;
    }
    pendingOpenCloudThreadIdRef.current = null;
    openCloudThread(row.threadId);
  }, [cloudRowById, cloudRowBySpawnId]);

  async function loginCloudThread() {
    if (cloudThreadLoginPending) {
      return;
    }
    setCloudThreadLoginPending(true);
    setError(null);
    try {
      if (webRuntime) {
        // The browser signs in through the control plane's /login route and
        // comes back to the app; there is no in-page login result to apply.
        await requestCloudLogin();
        return;
      }
      const outcome = await requestCloudLogin();
      if (!outcome.ok) {
        setError(outcome.message);
        return;
      }
      setCloudAuthStatus({ state: "loggedIn", username: outcome.username });
      broadcastCloudAuthChanged();
      await cloudThreadConnectionsRef.current.refreshStatus();
      const threadId = selectedThreadIdRef.current;
      if (threadId && cloudThreadIdsRef.current.has(threadId)) {
        const row = findCloudRowByIdOrSpawnId(
          threadId,
          cloudRowByIdRef.current,
          cloudRowBySpawnIdRef.current,
        );
        if (!isCloudThreadInactive(row)) {
          void connectCloudThreadForConversation(threadId);
        }
      }
    } finally {
      setCloudThreadLoginPending(false);
    }
  }

  /// Deletes one cloud instance through the control service (owner-checked
  /// server-side). On success the thread is disconnected, its conversation tab
  /// is closed, and the list is refreshed. 401 -> sign-in prompt, 404 -> not
  /// found/not owned; never retried automatically.
  async function deleteCloudThread(threadId: string) {
    const id = threadId.trim();
    if (!id || cloudDeletingThreadIdsRef.current.has(id)) {
      return;
    }
    setCloudDeleteError(null);
    setCloudDeletingThreadIds((current) => new Set([...current, id]));
    let result;
    try {
      result = await cloudAgentApiRef.current.deleteInstance(id);
    } catch {
      result = { ok: false, code: "delete_failed", message: "" } as const;
    }
    if (!result.ok) {
      const code = result.code ?? "";
      const status = "status" in result ? result.status : undefined;
      const message = cloudFailureMessage({
        code,
        status,
        message: result.message,
        tCloud,
        loginRequiredKey: "deleteLoginRequired",
        notFoundKey: "deleteNotFound",
        failedKey: "deleteFailed",
      });
      setCloudDeletingThreadIds((current) => withoutId(current, id));
      setCloudDeleteError({ threadId: id, message });
      return;
    }
    // Disconnect first so the remote socket stops before the row disappears.
    await cloudThreadConnectionsRef.current.disconnect(id);
    setKnownCloudThreadIds((current) => {
      if (!current.has(id)) {
        return current;
      }
      return withoutId(current, id);
    });
    const cloudIdsAfterDelete = new Set(cloudThreadIdsRef.current);
    cloudIdsAfterDelete.delete(id);
    removeThreadLocally([id], {
      pickSelection: (remaining) =>
        pickInitialLocalThread(
          remaining.filter((thread) => !cloudIdsAfterDelete.has(thread.id)),
        )?.id ?? null,
    });
    const tabId = conversationWorkspaceTabId(id);
    if (workspaceTabsRef.current.some((tab) => tab.id === tabId)) {
      closeWorkspaceTab(tabId);
    }
    setCloudDeletingThreadIds((current) => withoutId(current, id));
    cloudAgentSnapshot.reload();
  }

  /// A cloud thread is only hydrated from its remote app-server once the main
  /// process holds a connection for it. Before that (signed out, connecting,
  /// disconnected, or a read-only stopped/failed instance) the shared
  /// conversation panel must not issue a local `thread/read`.
  function cloudThreadHydrationAllowed(threadId: string): boolean {
    if (!cloudThreadIdsRef.current.has(threadId)) {
      return true;
    }
    const row = findCloudRowByIdOrSpawnId(
      threadId,
      cloudRowByIdRef.current,
      cloudRowBySpawnIdRef.current,
    );
    if (isCloudThreadInactive(row)) {
      return false;
    }
    const connection = cloudThreadConnectionsRef.current.connectionFor(threadId);
    return connection?.status === "connected";
  }

  function prepareThreadSelectionHydration(threadId: string) {
    selectedThreadGenerationRef.current += 1;
    // Selections that moved on cannot have their hydration reused by the new
    // thread; release them so waiting subscriptions do not block on a read
    // whose snapshot will be discarded.
    threadSubscriptionRef.current.dropOtherHydrations(threadId);
    const requiresHydration =
      cloudThreadHydrationAllowed(threadId) &&
      decideThreadSelectionAction({
        selectedThreadId: threadId,
        hasLocalThread: threads.some((thread) => thread.id === threadId),
        isLoaded: loadedThreadIdsRef.current.has(threadId),
        isSubscribed: subscribedThreadIdsRef.current.has(threadId),
        isLoading: loadingThreadIdsRef.current.has(threadId),
        hasLiveCache: liveThreadIdsRef.current.has(threadId),
        isHydrationStale: staleThreadHydrationIdsRef.current.has(threadId),
        selectionChanged: true,
      }) === "readAndSubscribe";
    if (requiresHydration) {
      staleThreadHydrationIdsRef.current.add(threadId);
      loadingThreadIdsRef.current.add(threadId);
      // Reserve the upcoming hydration synchronously, before React runs the
      // child panel effects that request a subscription. Without this the
      // browser panel's `onRelatedThreadChange` can fire first and issue a
      // second `thread/read`. `loadThread` takes the reservation over.
      threadSubscriptionRef.current.reserveHydration(threadId);
    } else {
      staleThreadHydrationIdsRef.current.delete(threadId);
      loadingThreadIdsRef.current.delete(threadId);
      threadSubscriptionRef.current.dropHydration(threadId);
    }
    setIsSelectedThreadHydrationStale(requiresHydration);
    setIsLoadingThread(requiresHydration);
    setThreadSelectionActivation((current) => current + 1);
  }

  function handleServerRequest(request: {
    id: string | number;
    method: string;
    params?: unknown;
  }) {
    const acceptedRequest = handleApprovalServerRequest(request);
    if (!acceptedRequest) {
      return;
    }
    markThreadLive(acceptedRequest.threadId);
    if (!selectedThreadIdRef.current) {
      setSelectedThreadId(acceptedRequest.threadId);
    }
  }

  // Anchor the inline retry row to the last displayed cell AND entry of the
  // selected thread at retry time, so it lands between the pre-retry item and
  // any recovered content. The entry id is required because the anchor cell
  // keeps absorbing later entries (consecutive tools of one turn merge into it).
  // The retrying turn + newest compaction are recorded as order-verified
  // fallbacks for when the anchor entry is later pruned from the projection.
  // Non-selected threads have no visible cells to anchor to.
  function currentConversationAnchor(
    threadId: string,
    turnId: string,
  ): RetryRowAnchor | null {
    if (threadId !== selectedThreadIdRef.current) {
      return null;
    }
    const cells = conversationCellsRef.current;
    const lastCell = cells[cells.length - 1];
    const lastEntry = lastCell?.entries[lastCell.entries.length - 1];
    if (lastCell && lastEntry) {
      return {
        cellId: lastCell.id,
        entryId: lastEntry.id,
        turnId,
        compactId: latestCompactCellId(cells),
      };
    }
    return null;
  }

  function handleStreamEvent(payload: NotificationEnvelope) {
    try {
      if (payload.type === "status" && payload.status) {
        setIsAppServerRestarting(isAppServerRecovering(payload.status));
        if (!payload.status.connected) {
          outputSummary?.invalidate();
          clearAllThreadUnsubscribeTimers();
          for (const threadId of [...subscribedThreadIdsRef.current]) {
            if (!cloudThreadIdsRef.current.has(threadId)) {
              subscribedThreadIdsRef.current.delete(threadId);
            }
          }
          return;
        }
        if (!selectedThreadId) {
          return;
        }
        const action = cloudThreadHydrationAllowed(selectedThreadId)
          ? decideThreadSelectionAction({
              selectedThreadId,
              hasLocalThread: threadsRef.current.some(
                (thread) => thread.id === selectedThreadId,
              ),
              isLoaded: loadedThreadIdsRef.current.has(selectedThreadId),
              isSubscribed: subscribedThreadIdsRef.current.has(selectedThreadId),
              isLoading: loadingThreadIdsRef.current.has(selectedThreadId),
              hasLiveCache: liveThreadIdsRef.current.has(selectedThreadId),
              isHydrationStale:
                staleThreadHydrationIdsRef.current.has(selectedThreadId),
              selectionChanged: false,
            })
          : "none";
        if (action === "readAndSubscribe") {
          void loadThread(selectedThreadId);
        }
        return;
      }

      if (payload.type !== "notification" || !payload.notification) {
        if (payload.type === "request" && payload.request) {
          handleServerRequest(payload.request);
        }
        return;
      }

      const { method, params } = payload.notification;

      switch (method) {
        case "cloud/threadConnection/changed": {
          const notification = params as {
            threadId?: string;
            connected?: boolean;
            reason?: string | null;
          };
          if (typeof notification?.threadId === "string" && notification.threadId) {
            cloudThreadConnectionsRef.current.handleConnectionEvent({
              threadId: notification.threadId,
              connected: Boolean(notification.connected),
              reason: notification.reason ?? null,
            });
          }
          break;
        }
        case "thread/started": {
          const thread = (params as { thread: Thread }).thread;
          outputSummary?.invalidate(thread.id);
          markThreadLive(thread.id);
          setThreads((current) => upsertThreadWithPending(current, thread));
          if (isSubagentThread(thread)) {
            void ensureThreadSubscribed(thread.id);
          } else {
            markThreadSubscribed(thread.id);
          }
          if (!selectedThreadId) {
            setSelectedThreadId(thread.id);
          }
          break;
        }
        case "thread/skills/updated": {
          const notification = params as {
            threadId: string;
            skills: ThreadSkill[];
          };
          updateThreadSkillsLocally(notification.threadId, notification.skills);
          break;
        }
        case "thread/contextUsage/updated": {
          const notification = params as {
            threadId: string;
            tokenUsage: ThreadTokenUsage;
            contextUsage: ThreadContextUsage;
          };
          updateThreadUsageLocally(notification.threadId, {
            tokenUsage: notification.tokenUsage,
            contextUsage: notification.contextUsage,
          });
          break;
        }
        case "thread/cacheUsage/updated": {
          const notification = params as {
            threadId: string;
            cacheUsage: CacheUsageSnapshot | null;
          };
          updateThreadLocally(notification.threadId, (thread) => ({
            ...thread,
            cacheUsage: notification.cacheUsage,
          }));
          break;
        }
        case "thread/runConfig/updated": {
          const notification = params as {
            threadId: string;
            runConfig: {
              model: string;
              modelProvider: string;
              reasoningEffort?: string | null;
              serviceTier?: string | null;
            };
          };
          if (notification?.threadId && notification?.runConfig) {
            updateThreadRunConfigLocally(notification.threadId, {
              model: notification.runConfig.model,
              modelProvider: notification.runConfig.modelProvider,
              reasoningEffort: notification.runConfig.reasoningEffort ?? null,
              serviceTier: notification.runConfig.serviceTier ?? null,
            });
          }
          break;
        }
        case "thread/tokenUsage/updated": {
          const notification = params as {
            threadId: string;
            tokenUsage: ThreadTokenUsage;
          };
          updateThreadUsageLocally(notification.threadId, {
            tokenUsage: notification.tokenUsage,
            contextUsage: null,
          });
          break;
        }
        case "skills/changed": {
          void refreshAvailableSkills();
          break;
        }
        case "thread/identity/updated": {
          const notification = params as {
            threadId: string;
            agentPath?: string | null;
            parentThreadId?: string | null;
          };
          updateThreadIdentityLocally(
            notification.threadId,
            notification.agentPath ?? null,
            notification.parentThreadId ?? null,
          );
          break;
        }
        case "thread/name/updated":
        case "thread/archived":
        case "thread/closed": {
          if (method !== "thread/name/updated") outputSummary?.invalidate((params as { threadId: string }).threadId);
          if (method === "thread/name/updated") {
            const notification = params as {
              threadId: string;
              threadName?: string | null;
            };
            updateThreadNameLocally(
              notification.threadId,
              notification.threadName ?? null,
            );
            break;
          }
          if (method === "thread/archived") {
            const notification = params as { threadId: string };
            removeThreadLocally([notification.threadId]);
            break;
          }
          break;
        }
        case "thread/status/changed": {
          const notification = params as {
            threadId: string;
            lifecycleStatus: Thread["lifecycleStatus"];
          };
          if (!isCompletedFinalLifecycleStatus(notification.lifecycleStatus)) {
            projectCompletionNotifiedThreadIdsRef.current.delete(
              notification.threadId,
            );
          } else if (
            !projectCompletionNotifiedThreadIdsRef.current.has(
              notification.threadId,
            ) &&
            maybeNotifyProjectThreadCompleted(
              threadsRef.current.find(
                (thread) => thread.id === notification.threadId,
              ) ?? null,
              notification.lifecycleStatus,
            )
          ) {
            projectCompletionNotifiedThreadIdsRef.current.add(
              notification.threadId,
            );
          }
          updateThreadLifecycleStatusLocally(
            notification.threadId,
            notification.lifecycleStatus,
          );
          break;
        }
        case "serverRequest/resolved": {
          const notification = params as {
            threadId: string;
            requestId: string | number;
          };
          handleApprovalRequestResolved(
            notification.threadId,
            notification.requestId,
          );
          break;
        }
        case "thread/goal/updated": {
          const notification = params as {
            threadId: string;
            goal: ThreadGoal;
          };
          handleThreadGoalUpdated(notification.threadId, notification.goal);
          break;
        }
        case "thread/goal/cleared": {
          const notification = params as { threadId: string };
          handleThreadGoalCleared(notification.threadId);
          break;
        }
        case "account/updated": {
          void refreshAuthFailure();
          break;
        }
        case "error": {
          outputSummary?.invalidate();
          const notification = params as AppServerErrorNotification;
          const message =
            notification.error?.message ?? "App-server reported an error.";
          const details = notification.error?.additionalDetails;
          setError(details ? `${message} ${details}` : message);
          break;
        }
        case "retry/attempt": {
          const notification = params as AppServerRetryAttemptNotification;
          // Ignore a late retry fact for a turn that is no longer the thread's
          // active turn (e.g. it arrived just after a new turn started), so a
          // stale card cannot attach to the current turn.
          const thread =
            threadsRef.current.find(
              (candidate) => candidate.id === notification.threadId,
            ) ?? null;
          const activeTurn = getInterruptibleTurn(thread);
          setRetryByThread((current) => {
            const existingCard = current[notification.threadId];
            if (
              !shouldAcceptRetryAttemptForActiveTurn({
                activeTurnId: activeTurn?.id ?? null,
                notificationTurnId: notification.turnId,
                existingTurnId: existingCard?.turnId,
                existingPhase: existingCard?.phase,
              })
            ) {
              return current;
            }
            return applyRetryAttempt(
              current,
              notification,
              currentConversationAnchor(
                notification.threadId,
                notification.turnId,
              ),
            );
          });
          break;
        }
        case "turn/started":
        case "turn/completed": {
          const notification = params as { threadId: string; turn: Turn };
          if (method === "turn/completed" && notification.turn.status !== "completed") {
            outputSummary?.invalidate(notification.threadId, notification.turn.id);
          }
          markThreadLive(notification.threadId);
          clearThreadApprovalRequests(notification.threadId);
          const threadId = notification.threadId;
          if (method === "turn/started") {
            // A new turn is the user's next action; clear any prior card
            // (including a persisted Interrupted one).
            setRetryByThread((current) =>
              clearRetryRowForThread(current, threadId),
            );
          } else if (notification.turn.status === "interrupted") {
            // Cancellation completed: persist an Interrupted card (story 7)
            // instead of showing a stale waiting/stopping state.
            setRetryByThread((current) => {
              const card = current[threadId];
              if (!card) return current;
              return {
                ...current,
                [threadId]: {
                  ...card,
                  phase: "interrupted",
                  endedAtMs:
                    notification.turn.completedAt != null
                      ? notification.turn.completedAt * 1000
                      : Date.now(),
                },
              };
            });
          } else {
            // Any other terminal status (completed/failed): collapse the row to
            // its session-only recovered/exhausted summary instead of deleting
            // it, so the long gap between the pre-retry item and the outcome is
            // explained (story 4 / story 8).
            setRetryByThread((current) => {
              const card = current[threadId];
              if (!card) return current;
              const endedAtMs =
                notification.turn.completedAt != null
                  ? notification.turn.completedAt * 1000
                  : Date.now();
              return {
                ...current,
                [threadId]: {
                  ...card,
                  phase:
                    notification.turn.status === "failed"
                      ? "exhausted"
                      : "settled",
                  endedAtMs,
                },
              };
            });
          }
          if (
            method === "turn/started" &&
            notification.threadId === selectedThreadId
          ) {
            setError(null);
          }
          if (method === "turn/completed") {
            // Clear per-thread: a stop on thread A may complete while the user
            // is looking at thread B, and B must stay stoppable.
            const completedThreadId = notification.threadId;
            setStoppingThreadIds((current) =>
              removeStoppingThreadId(current, completedThreadId),
            );
          }
          updateInitializedThreadLocally(notification.threadId, (thread) =>
            updateThreadTurnNotification(thread, method, notification.turn),
          );
          if (method === "turn/completed") {
            // A finished turn consumes (or fails to consume) queued input and
            // may start the next turn. Re-read once so the queued strip matches
            // the backend snapshot; there is no polling.
            void refreshQueuedInputSnapshot(notification.threadId);
          }
          break;
        }
        case "item/started":
        case "item/completed": {
          const notification = params as {
            threadId: string;
            turnId: string;
            item: ThreadItem;
            startedAtMs?: number | null;
            completedAtMs?: number | null;
          };
          if (CLIENT_OUTPUT_TRACE_ENABLED && notification.threadId === selectedThreadIdRef.current &&
            notification.item.type === "agentMessage") {
            traceClientOutput("completion_ingress", notification.item.id, notification.item.text.length);
          }
          const id = { threadId: notification.threadId, turnId: notification.turnId, itemId: notification.item.id };
          const item = notification.item;
          if (method === "item/started") outputSummary?.checkStart(id);
          else outputSummary?.checkIdentity(id, item.type === "agentMessage");
          const start = method === "item/started" && item.type === "agentMessage" &&
            item.text === "" && notification.threadId === selectedThreadIdRef.current &&
            loadedThreadIdsRef.current.has(notification.threadId) ? outputSummary?.start(id) : null;
          const terminal = method === "item/completed" && item.type === "agentMessage" &&
            outputSummary?.complete(id, item.text.length);
          for (const threadId of getThreadItemNotificationTargetThreadIds(
            notification.threadId,
            notification.item,
          )) {
            markThreadLive(threadId);
            updateInitializedThreadLocally(threadId, (thread) => {
              const next = updateThreadItemNotification(
                thread,
                method,
                notification.turnId,
                notification.item,
                {
                  startedAtMs: notification.startedAtMs,
                  completedAtMs: notification.completedAtMs,
                  syntheticTurnStatus:
                    getThreadItemNotificationSyntheticTurnStatus(
                      method,
                      notification.item,
                    ),
                },
              );
              if (threadId !== id.threadId || (!start && !terminal)) return next;
              const previous = readOutputItem(thread, id.turnId, id.itemId);
              if (start) return previous ? next : tagOutputItem(next, id.turnId, id.itemId, start);
              const witness = previous?.[outputWitness];
              if (!witness || item.type !== "agentMessage") return next;
              const reconciled = previous.text !== item.text;
              return tagOutputItem(next, id.turnId, id.itemId, {
                ...witness, revision: witness.revision + Number(reconciled), terminal: true, reconciled,
              });
            });
          }
          if (
            method === "item/completed" &&
            notification.item.type === "userMessage"
          ) {
            // The backend admitted a queued next-turn message into the running
            // turn (e.g. after a retry recovered). Re-read once so the queued
            // strip matches the backend's live projection; there is no polling.
            void refreshQueuedInputSnapshot(notification.threadId);
          }
          if (notification.item.type === "contextCompaction") {
            // A compact boundary starts a new transcript segment. Any retry
            // card captured before it belongs to the previous turn and must
            // not stay parked above the compaction summary.
            setRetryByThread((current) =>
              clearRetryRowForThread(current, notification.threadId),
            );
          }
          convergeSelectedThreadAfterCompaction({
            threadId: notification.threadId,
            method,
            item: notification.item,
          });
          break;
        }
        case "item/retracted": {
          const notification = params as {
            threadId: string;
            turnId: string;
            itemIds: string[];
          };
          outputSummary?.invalidate(notification.threadId, notification.turnId, notification.itemIds);
          markThreadLive(notification.threadId);
          updateInitializedThreadLocally(notification.threadId, (thread) =>
            retractThreadItems(
              thread,
              notification.turnId,
              notification.itemIds,
            ),
          );
          break;
        }
        case "item/agentMessage/delta": {
          const notification = params as {
            threadId: string;
            turnId: string;
            itemId: string;
            delta: string;
          };
          if (CLIENT_OUTPUT_TRACE_ENABLED && notification.threadId === selectedThreadIdRef.current &&
            notification.delta.length > 0) {
            traceClientOutput("delta_ingress", notification.itemId, notification.delta.length);
          }
          const sequence = outputSummary?.ingress(notification, notification.delta.length);
          markThreadLive(notification.threadId);
          updateInitializedThreadLocally(notification.threadId, (thread) => {
            const next = appendAgentDelta(
              thread,
              notification.turnId,
              notification.itemId,
              notification.delta,
            );
            if (!sequence) return next;
            const before = readOutputItem(thread, notification.turnId, notification.itemId);
            const after = readOutputItem(next, notification.turnId, notification.itemId);
            const witness = before?.[outputWitness];
            if (!witness || !before || !after || before === after ||
              after.text !== before.text + notification.delta) return next;
            return tagOutputItem(next, notification.turnId, notification.itemId, {
              ...witness, revision: sequence, count: witness.count + 1,
              length: witness.length + notification.delta.length,
            });
          });
          break;
        }
        case "item/commandExecution/outputDelta": {
          const notification = params as {
            threadId: string;
            turnId: string;
            itemId: string;
            delta: string;
          };
          markThreadLive(notification.threadId);
          updateInitializedThreadLocally(notification.threadId, (thread) =>
            appendCommandExecutionDelta(
              markThreadCommandExecutionRunning(thread),
              notification.turnId,
              notification.itemId,
              notification.delta,
            ),
          );
          break;
        }
        default:
          break;
      }
    } catch (streamError) {
      setError({ messageKey: "eventError", error: toErrorMessage(streamError) });
    }
  }

  function handleConversationScroll() {
    const container = conversationScrollRef.current;
    if (!container) {
      return;
    }
    // While the hydration placeholder (or another thread's stale DOM) is
    // mounted, the container's metrics describe that placeholder, not this
    // thread. Treating its clamped scrollTop as user scroll would overwrite the
    // remembered stickiness and pull a mid-conversation thread to the bottom.
    if (
      !selectedThreadId ||
      !shouldTrackConversationScroll({
        selectedThreadId,
        isHydrationStale: isSelectedThreadHydrationStale || isLoadingThread,
      })
    ) {
      return;
    }
    shouldStickConversationToBottomRef.current = isConversationNearBottom({
      scrollHeight: container.scrollHeight,
      clientHeight: container.clientHeight,
      scrollTop: container.scrollTop,
    });
    conversationScrollMemoryRef.current.set(selectedThreadId, {
      scrollTop: container.scrollTop,
      shouldStick: shouldStickConversationToBottomRef.current,
    });
  }

  async function loadFilePreview(
    target: string,
    options: { preserveRightPanel?: boolean } = {},
  ) {
    if (!options.preserveRightPanel) {
      setRightPanelView("preview");
      setIsRightPanelCollapsed(false);
      setFilePanelView("preview");
    }
    return loadPreview(target);
  }

  async function handleOpenLocalFile(target: string) {
    if (selectedThread?.id) {
      try {
        const preview = await readFilePreview(target);
        upsertWorkspaceObjectTab(
          workspaceTabForFile(preview, selectedTreeRootId),
        );
        return;
      } catch (localDocumentError) {
        setError(toErrorMessage(localDocumentError));
        return;
      }
    }
    await openFilePathInWorkspace(target);
  }

  function handleOpenArtifactUrl(url: string) {
    if (webRuntime) {
      // The web client has no embedded browser panel; open the link in a new
      // browser tab instead of switching to a view the rail cannot render.
      void window.codexDesktop.openLink(url).catch((openError) => {
        setError(toErrorMessage(openError));
      });
      return;
    }
    browserNavigationRequestTokenRef.current += 1;
    setBrowserNavigationRequest({
      threadId: selectedThreadIdRef.current,
      url,
      token: browserNavigationRequestTokenRef.current,
    });
    setRightPanelView("browser");
    setIsRightPanelCollapsed(false);
  }

  const handleOpenUserLink: OpenUserLink = (url, disposition) => {
    if (disposition === "external") {
      void window.codexDesktop.openLink(url).catch((openError) => {
        setError(toErrorMessage(openError));
      });
      return;
    }
    handleOpenArtifactUrl(url);
  };

  function handleBrowserNavigationRequestHandled(token: number) {
    setBrowserNavigationRequest((current) =>
      current?.token === token ? null : current,
    );
  }

  function handleSetFilePanelView(nextView: FilePanelView) {
    setFilePanelView(nextView);
    if (nextView === "tree" && selectedThread?.cwd) {
      ensureFileTreeDirectoryLoaded(selectedThread.cwd);
    }
  }

  function handleOpenTreeFile(target: string) {
    void openFilePathInWorkspace(target);
  }

  async function openPreviewExternally() {
    try {
      await openFilePreviewExternally();
    } catch (openError) {
      setError(toErrorMessage(openError));
    }
  }

  function openPreviewInBrowser() {
    const result = browserPreviewResult();
    if (result.type === "ignored") {
      return;
    }
    if (result.type === "unavailable") {
      setError({ messageKey: "browserUnavailable" });
      return;
    }
    handleOpenArtifactUrl(result.url);
  }

  function selectWorkspaceTab(tabId: string) {
    const tab = workspaceTabs.find((item) => item.id === tabId);
    if (!tab) {
      return;
    }
    activateWorkspaceTab(tab);
  }

  function openConfigWorkspace() {
    // The settings entry always opens the User config; a thread's own config is
    // reached explicitly from its sidebar row. In the web client the User
    // config is the selected cloud thread's sandbox app-server (the bridge
    // routes every config request over that thread's WebSocket), so the same
    // workspace renders the sandbox's Config/Providers sections.
    setPendingThreadConfig(null);
    configWorkspaceRef.current?.requestUserConfig();
    upsertWorkspaceObjectTab({ id: "config", kind: "config", title: "Config" });
  }
  // Stable indirection for the window-level Cmd+, listener so the listener
  // effect can keep a real dependency list instead of re-registering per render.
  const openConfigWorkspaceRef = useRef(openConfigWorkspace);
  openConfigWorkspaceRef.current = openConfigWorkspace;

  function openThreadConfig(threadId: string) {
    const cloud = cloudThreadIdsRef.current.has(threadId);
    if (webRuntime) {
      // The web client has no local app-server: the config workspace always
      // reads the selected cloud thread's sandbox. Select the thread the gear
      // belongs to, then open its User config so the Providers registry is
      // reachable (the sandbox's User layer is where cloud providers live).
      if (selectedThreadIdRef.current !== threadId) {
        if (cloud) openCloudThread(threadId);
        else selectThread(threadId);
        // Selecting the thread reloads the User config for it (the workspace
        // reads `selectedThreadId`); no pinned thread scope is needed here.
      } else {
        setPendingThreadConfig(null);
        configWorkspaceRef.current?.requestUserConfig();
      }
      upsertWorkspaceObjectTab({ id: "config", kind: "config", title: "Config" });
      if (cloud) {
        void connectCloudThreadForConversation(threadId).catch(() => {});
      }
      return;
    }
    const requestConfig = () => {
      if (configWorkspaceRef.current) configWorkspaceRef.current.requestThreadConfig(threadId);
      else setPendingThreadConfig({ threadId });
    };
    requestConfig();
    upsertWorkspaceObjectTab({ id: "config", kind: "config", title: "Config" });
    // A cloud thread's project layer lives on its sandbox app-server, so the
    // remote connection has to be open for the read to reach it. The first read
    // may race the socket opening; re-request once connected so the panel shows
    // the sandbox config instead of the "connection is not open" error.
    if (cloud) {
      void connectCloudThreadForConversation(threadId).then(() => {
        if (cloudThreadIdsRef.current.has(threadId)) requestConfig();
      }).catch(() => {});
    }
  }

  function openAccountSettings() {
    if (webRuntime) {
      // The web client signs in through the control plane's /login redirect and
      // signs out through its logout route; there is no local account section.
      if (cloudAuthRef.current.state === "loggedIn") {
        void window.codexDesktop.cloudLogout?.();
      } else {
        void requestCloudLogin();
      }
      return;
    }
    openConfigSection("account");
  }

  function openApplicationSettings() {
    openConfigSection("application");
  }

  function openConfigSection(section: "account" | "application") {
    if (configWorkspaceRef.current) configWorkspaceRef.current.requestSection(section);
    else {
      try { localStorage.setItem("config-workspace:section", section); } catch { /* optional preference */ }
    }
    openConfigWorkspace();
  }

  useEffect(() => {
    function openSettings(event: KeyboardEvent) {
      if ((event.metaKey || event.ctrlKey) && event.key === ",") {
        event.preventDefault();
        openConfigWorkspaceRef.current();
      }
    }
    window.addEventListener("keydown", openSettings);
    return () => window.removeEventListener("keydown", openSettings);
  }, []);

  function activateWorkspaceTab(tab: WorkspaceObjectTab) {
    if (tab.kind === "conversation" && tab.threadId) {
      if (cloudThreadIdsRef.current.has(tab.threadId)) {
        openCloudThread(tab.threadId);
      } else {
        if (!threads.some((thread) => thread.id === tab.threadId)) {
          return;
        }
        selectThread(tab.threadId);
      }
    }
    if (tab.kind === "terminal") {
      setTerminalPanelFocusRequestToken((current) => current + 1);
    }
    if (tab.kind === "file" && tab.path) {
      setFilePanelView("preview");
      if (filePreview?.path !== tab.path) {
        void loadFilePreview(tab.path, { preserveRightPanel: true });
      }
    }
    setActiveWorkspaceTabId(tab.id);
  }

  function commitWorkspaceTabs(
    next: WorkspaceObjectTab[],
    previousOrder = storedWorkspaceTabOrderRef.current,
  ) {
    workspaceTabsRef.current = next;
    setWorkspaceTabs(next);
    storedWorkspaceTabOrderRef.current = storeWorkspaceTabOrder(
      next,
      undefined,
      previousOrder,
    );
  }

  function upsertWorkspaceObjectTab(
    tab: WorkspaceObjectTab,
    options: { activate?: boolean } = {},
  ) {
    const next = applyStoredWorkspaceTabOrder(
      upsertWorkspaceTab(workspaceTabsRef.current, tab),
      storedWorkspaceTabOrderRef.current,
    );
    commitWorkspaceTabs(next);
    if (options.activate ?? true) {
      activateWorkspaceTab(tab);
    }
  }

  function openConversationWorkspaceTab(threadId: string) {
    const thread =
      threadsRef.current.find((item) => item.id === threadId) ??
      threads.find((item) => item.id === threadId);
    if (!thread) {
      // A cloud thread can be selected before its placeholder lands in
      // `threads` (e.g. while not signed in). Open the tab from the cloud row
      // metadata so the conversation workspace still shows its empty state.
      const cloudRow = findCloudRowByIdOrSpawnId(
        threadId,
        cloudRowById,
        cloudRowBySpawnId,
      );
      if (!cloudRow) {
        return;
      }
      const cloudTab: WorkspaceObjectTab = {
        id: conversationWorkspaceTabId(threadId),
        kind: "conversation",
        title: cloudThreadDisplayName(cloudRow, null) ?? threadId,
        subtitle: null,
        threadId,
      };
      upsertWorkspaceObjectTab(cloudTab, { activate: false });
      setActiveWorkspaceTabId(cloudTab.id);
      return;
    }
    const tab = workspaceTabForThread(thread, cloudRowById);
    upsertWorkspaceObjectTab(tab, { activate: false });
    setActiveWorkspaceTabId(tab.id);
  }

  function openCurrentFileInWorkspace() {
    if (!filePreview) {
      return;
    }
    if (rightPanelView === "preview") {
      setRightPanelView("skills");
    }
    upsertWorkspaceObjectTab(
      workspaceTabForFile(filePreview, selectedTreeRootId),
    );
  }

  async function openFilePathInWorkspace(target: string) {
    const result = await loadFilePreview(target, { preserveRightPanel: true });
    if (!result) {
      return;
    }
    upsertWorkspaceObjectTab(
      workspaceTabForFile(result.preview, result.rootId),
    );
  }

  function openBrowserInWorkspace(
    tab: BrowserWorkspaceTabDescriptor | null = null,
  ) {
    upsertWorkspaceObjectTab(
      workspaceTabForBrowser(tab, selectedThreadIdRef.current),
    );
  }

  function openTerminalInWorkspace(
    tab: Extract<
      WorkspaceObjectDragPayload,
      { kind: "terminal" }
    > | null = null,
  ) {
    upsertWorkspaceObjectTab(workspaceTabForTerminal(tab, selectedThread));
  }

  function bindWorkspaceTabPlaceholder(
    workspaceTabId: string,
    nextTab: WorkspaceObjectTab,
  ) {
    const currentTabs = workspaceTabsRef.current;
    const next = currentTabs.map((item) =>
      item.id === workspaceTabId ? nextTab : item,
    );
    setActiveWorkspaceTabId((current) =>
      current === workspaceTabId ? nextTab.id : current,
    );
    const previousOrder = storedWorkspaceTabOrderRef.current.map(
      (id) => (id === workspaceTabId ? nextTab.id : id),
    );
    commitWorkspaceTabs(next, previousOrder);
  }

  function bindWorkspaceBrowserTab(
    workspaceTabId: string,
    tab: BrowserWorkspaceTabDescriptor,
  ) {
    const currentTabs = workspaceTabsRef.current;
    const existingTab = currentTabs.find((item) => item.id === workspaceTabId);
    if (existingTab?.kind !== "browser" || existingTab.browserTabId) {
      return;
    }
    const nextTab = workspaceTabForBrowser(tab, existingTab.threadId ?? null);
    bindWorkspaceTabPlaceholder(workspaceTabId, nextTab);
  }

  function bindWorkspaceTerminalTab(
    workspaceTabId: string,
    tab: Extract<WorkspaceObjectDragPayload, { kind: "terminal" }>,
  ) {
    const currentTabs = workspaceTabsRef.current;
    const existingTab = currentTabs.find((item) => item.id === workspaceTabId);
    if (existingTab?.kind !== "terminal" || existingTab.terminalTabId) {
      return;
    }
    const tabThreadId = tab.threadId ?? existingTab.threadId ?? null;
    const tabThread = tabThreadId
      ? (threads.find((thread) => thread.id === tabThreadId) ?? null)
      : selectedThread;
    const nextTab = workspaceTabForTerminal(tab, tabThread);
    bindWorkspaceTabPlaceholder(workspaceTabId, nextTab);
  }

  function toggleWorkspaceAddMenu() {
    if (workspaceAddMenuOpen) {
      setWorkspaceAddMenuOpen(false);
      return;
    }
    const button = workspaceAddButtonRef.current;
    if (!button) {
      return;
    }
    const rect = button.getBoundingClientRect();
    setWorkspaceAddMenuPosition({
      left: Math.max(8, Math.min(rect.left, window.innerWidth - 232)),
      top: rect.bottom + 6,
    });
    setWorkspaceAddMenuOpen(true);
  }

  function selectWorkspaceAddMenuItem(
    kind: "terminal" | "browser" | "file" | "chat",
  ) {
    setWorkspaceAddMenuOpen(false);
    if (kind === "terminal") {
      openTerminalInWorkspace();
      return;
    }
    if (kind === "browser") {
      openBrowserInWorkspace();
      return;
    }
    if (kind === "file") {
      void openFileAnywhereInWorkspace();
      return;
    }
    void createBlankChatThread();
  }

  // VSCode-style "Open file…". Only the picker is new: the chosen path goes
  // through `openFilePathInWorkspace`, which already runs the existing
  // `readLocalFile` preview chain (and its validation).
  async function openFileAnywhereInWorkspace() {
    let selection: { path: string | null };
    try {
      // Start the picker at the active project, but the user may navigate
      // anywhere: the main process does not restrict the chosen path.
      selection = await window.codexDesktop.selectLocalFile(
        selectedThread?.cwd ?? undefined,
      );
    } catch (pickerError) {
      setError(toErrorMessage(pickerError));
      return;
    }
    const selectedPath = selection?.path ?? null;
    // Cancelling the dialog is a no-op: no error, no toast, no loading state.
    if (!selectedPath) {
      return;
    }
    await openFilePathInWorkspace(selectedPath);
  }

  function handleGitDiffPreviewChange(state: GitDiffPreviewState) {
    if (!state.targetId) {
      return;
    }
    setGitDiffWorkspaceStateById((current) => ({
      ...current,
      [state.targetId!]: state,
    }));
    const tab = workspaceTabForGitDiff(state);
    if (tab) {
      if (
        state.loading || state.activate ||
        workspaceTabsRef.current.some((item) => item.id === tab.id)
      ) {
        upsertWorkspaceObjectTab(tab, { activate: Boolean(state.loading || state.activate) });
      }
    }
  }

  const handleOpenRecordedPatch: OpenRecordedPatch = (item, index, trigger) => {
    if (!selectedThread || activeWorkspaceTab?.kind !== "conversation") return;
    const state = recordedFileChangePreview(selectedThread.id, item, index);
    if (!state) return;
    patchReturnRef.current = {
      tabId: activeWorkspaceTab.id, threadId: selectedThread.id,
      targetId: state.targetId!, itemId: item.id, path: item.changes[index].path, index,
      scrollTop: conversationScrollRef.current?.scrollTop ?? 0, trigger,
    };
    handleGitDiffPreviewChange(state);
  };

  function openRightPanelObjectInWorkspace(
    payload:
      | NonNullable<ReturnType<typeof readWorkspaceObjectDragData>>
      | WorkspaceObjectDragPayload["kind"],
  ) {
    const normalizedPayload =
      typeof payload === "string" ? { kind: payload } : payload;
    const kind = normalizedPayload.kind;
    if (kind === "file") {
      openCurrentFileInWorkspace();
      return;
    }
    if (kind === "browser") {
      openBrowserInWorkspace(
        "browserTabId" in normalizedPayload ? normalizedPayload : null,
      );
      return;
    }
    openTerminalInWorkspace(
      "terminalTabId" in normalizedPayload ? normalizedPayload : null,
    );
  }

  function handleSetRightPanelView(view: RightPanelView) {
    setRightPanelView(view);
  }

  function selectToolTransaction(itemId: string, trigger: HTMLElement) {
    if (!selectedThread) {
      return;
    }
    const item = findInspectableToolItem(selectedThread, itemId);
    if (!item) {
      return;
    }
    const selection = { threadId: selectedThread.id, itemId };
    toolInspectorTriggerRef.current = trigger;
    setAnnotationInspectorSelection(null);
    setToolInspectorSelection(selection);
  }

  function inspectAnnotationInput(entryId: string, trigger: HTMLElement) {
    if (!selectedThread) {
      return;
    }
    const entry = conversationCells
      .flatMap((cell) => cell.entries)
      .find((candidate) => candidate.id === entryId && candidate.annotation);
    if (!entry) {
      return;
    }
    annotationInspectorTriggerRef.current = trigger;
    setToolInspectorSelection(null);
    toolInspectorTriggerRef.current = null;
    setAnnotationInspectorSelection({
      threadId: selectedThread.id,
      entryId,
    });
  }

  function closeAnnotationInputInspector() {
    setAnnotationInspectorSelection(null);
    window.requestAnimationFrame(() => {
      const trigger = annotationInspectorTriggerRef.current;
      if (trigger?.isConnected && trigger.getClientRects().length > 0) {
        trigger.focus();
      } else {
        conversationScrollRef.current?.focus();
      }
      annotationInspectorTriggerRef.current = null;
    });
  }

  function closeToolInspector() {
    const selection = toolInspectorSelection;
    if (!selection) {
      return;
    }
    setToolInspectorSelection(null);
    window.requestAnimationFrame(() => {
      const isVisibleFocusTarget = (
        element: HTMLElement | null | undefined,
      ): element is HTMLElement =>
        Boolean(
          element?.isConnected &&
            !element.closest("[hidden]") &&
            element.getClientRects().length > 0,
        );
      const connectedTrigger = isVisibleFocusTarget(
        toolInspectorTriggerRef.current,
      )
        ? toolInspectorTriggerRef.current
        : null;
      const mountedRow = document.querySelector<HTMLElement>(
        `[data-tool-transaction-id="${CSS.escape(selection.itemId)}"]`,
      );
      const groupHeader = [
        ...document.querySelectorAll<HTMLElement>(
          "[data-tool-group-entry-ids]",
        ),
      ].find((element) =>
        element.dataset.toolGroupEntryIds
          ?.split(/\s+/)
          .includes(selection.itemId),
      );
      (
        connectedTrigger ??
        (isVisibleFocusTarget(mountedRow) ? mountedRow : null) ??
        groupHeader ??
        conversationScrollRef.current
      )?.focus();
      toolInspectorTriggerRef.current = null;
    });
  }

  function updateInitContextPreference(
    updater: (
      current: NonNullable<typeof selectedInitContextPreference>,
    ) => NonNullable<typeof selectedInitContextPreference>,
  ) {
    if (!selectedThreadId) {
      return;
    }
    setInitContextPreferencesByThread((current) => {
      const preference = current[selectedThreadId] ?? {
        sectionId: null,
        modes: {},
      };
      return {
        ...current,
        [selectedThreadId]: updater(preference),
      };
    });
  }

  function selectInjectedContext(
    itemId: string,
    sectionIndex: number | null = null,
  ) {
    if (!selectedThread) {
      return;
    }
    // A blank thread can expose its live initialization snapshot before the
    // runtime reports an effective identity, so accept the resolved item too.
    // Threads with an effective identity still reject historical snapshots.
    const isCurrent =
      itemId === selectedThread.effectiveInitContext?.id ||
      (conversationCells.length === 0 && itemId === blankThreadInitContextItem?.id);
    if (!isCurrent) {
      setError({ messageKey: "historicalContext" });
      return;
    }
    updateInitContextPreference((current) => ({
      ...current,
      sectionId:
        selectedInjectedContextItem && sectionIndex !== null
          ? contextSectionPreferenceId(
              selectedInjectedContextItem,
              sectionIndex,
            )
          : null,
    }));
    setRightPanelView("context-inspector");
    setIsRightPanelCollapsed(false);
  }

  function selectInjectedContextSection(sectionIndex: number | null) {
    updateInitContextPreference((current) => ({
      ...current,
      sectionId:
        selectedInjectedContextItem && sectionIndex !== null
          ? contextSectionPreferenceId(
              selectedInjectedContextItem,
              sectionIndex,
            )
          : null,
    }));
  }

  function updateInitContextMode(
    sectionKey: string,
    mode: ContextInspectorMode,
  ) {
    updateInitContextPreference((current) => ({
      ...current,
      modes: { ...current.modes, [sectionKey]: mode },
    }));
  }

  function activateWorkspaceFallbackTab(tab: WorkspaceObjectTab | null) {
    setActiveWorkspaceTabId(tab?.id ?? null);
    if (tab?.kind === "conversation" && tab.threadId) {
      selectThread(tab.threadId);
      return;
    }
    if (tab?.kind === "terminal") {
      setTerminalPanelFocusRequestToken((current) => current + 1);
      return;
    }
    if (tab?.kind === "file" && tab.path) {
      setFilePanelView("preview");
      if (filePreview?.path !== tab.path) {
        void loadFilePreview(tab.path, { preserveRightPanel: true });
      }
    }
  }

  function isBrowserTabNotFoundError(error: unknown) {
    return /browser tab not found/i.test(toErrorMessage(error));
  }

  function isTerminalTabNotFoundError(error: unknown) {
    return /terminal tab not found/i.test(toErrorMessage(error));
  }

  function rememberClosingWorkspaceBrowserTab(tabId: string) {
    setClosingWorkspaceBrowserTabIds((current) =>
      current.includes(tabId) ? current : [...current, tabId],
    );
  }

  function forgetClosingWorkspaceBrowserTab(tabId: string) {
    setClosingWorkspaceBrowserTabIds((current) =>
      current.filter((id) => id !== tabId),
    );
  }

  function suppressClosedWorkspaceBrowserTab(tabId: string) {
    setClosedWorkspaceBrowserTabIds((current) =>
      current.includes(tabId) ? current : [...current, tabId],
    );
  }

  function releaseClosedWorkspaceBrowserTab(tabId: string) {
    setClosedWorkspaceBrowserTabIds((current) =>
      current.filter((id) => id !== tabId),
    );
  }

  function rememberClosingWorkspaceTerminalTab(tabId: string) {
    setClosingWorkspaceTerminalTabIds((current) =>
      current.includes(tabId) ? current : [...current, tabId],
    );
  }

  function forgetClosingWorkspaceTerminalTab(tabId: string) {
    setClosingWorkspaceTerminalTabIds((current) =>
      current.filter((id) => id !== tabId),
    );
  }

  function restoreWorkspaceTabAfterFailedClose(tab: WorkspaceObjectTab) {
    const next = upsertWorkspaceTab(workspaceTabsRef.current, tab);
    commitWorkspaceTabs(next);
  }

  function pruneMissingWorkspaceBrowserTabs(browserTabIds: string[]) {
    const liveBrowserTabIds = new Set(browserTabIds);
    setClosedWorkspaceBrowserTabIds((current) =>
      current.filter((id) => liveBrowserTabIds.has(id)),
    );
    const currentTabs = workspaceTabsRef.current;
    const staleBrowserTabs = currentTabs.filter(
      (tab) =>
        tab.kind === "browser" &&
        tab.browserTabId &&
        !liveBrowserTabIds.has(tab.browserTabId),
    );
    if (staleBrowserTabs.length === 0) {
      return;
    }
    const staleWorkspaceTabIds = new Set(staleBrowserTabs.map((tab) => tab.id));
    const firstStaleIndex = currentTabs.findIndex((tab) =>
      staleWorkspaceTabIds.has(tab.id),
    );
    const currentVisibleWorkspaceTabId = resolveActiveWorkspaceTabId(
      currentTabs,
      activeWorkspaceTabId,
      selectedThreadWorkspaceTabId,
    );
    const next = currentTabs.filter((tab) => !staleWorkspaceTabIds.has(tab.id));
    const previousOrder = storedWorkspaceTabOrderRef.current.filter(
      (id) => !staleWorkspaceTabIds.has(id),
    );
    commitWorkspaceTabs(next, previousOrder);
    if (
      currentVisibleWorkspaceTabId &&
      staleWorkspaceTabIds.has(currentVisibleWorkspaceTabId)
    ) {
      activateWorkspaceFallbackTab(
        next[firstStaleIndex] ?? next[firstStaleIndex - 1] ?? next[0] ?? null,
      );
    }
  }

  function closeWorkspaceTab(
    tabId: string,
    options: {
      closeOwnedBrowserTab?: boolean;
      closeOwnedTerminalTab?: boolean;
      configCloseApproved?: boolean;
    } = {},
  ) {
    const currentTabs = workspaceTabsRef.current;
    const closingIndex = currentTabs.findIndex((tab) => tab.id === tabId);
    if (closingIndex === -1) {
      return;
    }
    const closingTab = currentTabs[closingIndex];
    // The workspace is lazy-loaded, so the ref can still be null while its
    // chunk is in flight. An unmounted editor has no unsaved draft, so fall
    // through to the normal close path instead of dropping the click; that
    // path also activates the fallback tab from the still-current state.
    if (
      closingTab?.kind === "config" &&
      !options.configCloseApproved &&
      configWorkspaceRef.current
    ) {
      setActiveWorkspaceTabId(closingTab.id);
      configWorkspaceRef.current.requestClose();
      return;
    }
    const currentVisibleWorkspaceTabId = resolveActiveWorkspaceTabId(
      currentTabs,
      activeWorkspaceTabId,
      selectedThreadWorkspaceTabId,
    );
    const next = closeWorkspaceTabById(currentTabs, tabId);
    const previousOrder = storedWorkspaceTabOrderRef.current.filter(
      (id) => id !== tabId,
    );
    commitWorkspaceTabs(next, previousOrder);
    if (
      options.closeOwnedBrowserTab &&
      closingTab?.kind === "browser" &&
      closingTab.browserTabId
    ) {
      rememberClosingWorkspaceBrowserTab(closingTab.browserTabId);
      suppressClosedWorkspaceBrowserTab(closingTab.browserTabId);
      void window.codexDesktop
        .closeBrowserTab(closingTab.browserTabId)
        .catch((error) => {
          if (isBrowserTabNotFoundError(error)) {
            return;
          }
          releaseClosedWorkspaceBrowserTab(closingTab.browserTabId!);
          restoreWorkspaceTabAfterFailedClose(closingTab);
          setError(toErrorMessage(error));
        })
        .finally(() => {
          forgetClosingWorkspaceBrowserTab(closingTab.browserTabId!);
        });
    }
    if (
      options.closeOwnedTerminalTab &&
      closingTab?.kind === "terminal" &&
      closingTab.terminalTabId
    ) {
      rememberClosingWorkspaceTerminalTab(closingTab.terminalTabId);
      void window.codexDesktop
        .closeTerminalTab(closingTab.terminalTabId)
        .catch((error) => {
          if (isTerminalTabNotFoundError(error)) {
            return;
          }
          restoreWorkspaceTabAfterFailedClose(closingTab);
          setError(toErrorMessage(error));
        })
        .finally(() => {
          forgetClosingWorkspaceTerminalTab(closingTab.terminalTabId!);
        });
    }
    if (currentVisibleWorkspaceTabId !== tabId) {
      return;
    }
    const fallback =
      next[closingIndex] ?? next[closingIndex - 1] ?? next[0] ?? null;
    activateWorkspaceFallbackTab(fallback);
  }

  function handleWorkspaceObjectDragOver(event: DragEvent<HTMLElement>) {
    if (hasWorkspaceObjectDragData(event.dataTransfer)) {
      event.preventDefault();
      event.dataTransfer.dropEffect = "move";
    }
  }

  function handleWorkspaceObjectDrop(event: DragEvent<HTMLElement>) {
    const payload = readWorkspaceObjectDragData(event.dataTransfer);
    if (!payload) {
      return;
    }
    event.preventDefault();
    openRightPanelObjectInWorkspace(payload);
  }

  function handleReturnWorkspaceObjectToRightPanel(
    payload: NonNullable<ReturnType<typeof readWorkspaceObjectDragData>>,
  ) {
    if (payload.kind === "browser") {
      if (!("browserTabId" in payload)) {
        return;
      }
      const tab = workspaceTabsRef.current.find(
        (item) =>
          item.kind === "browser" && item.browserTabId === payload.browserTabId,
      );
      if (!tab) {
        return;
      }
      closeWorkspaceTab(tab.id);
      setRightPanelView("browser");
      setIsRightPanelCollapsed(false);
      setRightPanelBrowserTabFocusRequest((current) => ({
        tabId: payload.browserTabId,
        token: (current?.token ?? 0) + 1,
      }));
      return;
    }
    if (payload.kind === "terminal") {
      if (!("terminalTabId" in payload)) {
        return;
      }
      const tab = workspaceTabsRef.current.find(
        (item) =>
          item.kind === "terminal" &&
          item.terminalTabId === payload.terminalTabId,
      );
      if (!tab) {
        return;
      }
      closeWorkspaceTab(tab.id);
      setRightPanelView("terminal");
      setIsRightPanelCollapsed(false);
      setRightPanelTerminalTabFocusRequest((current) => ({
        tabId: payload.terminalTabId,
        token: (current?.token ?? 0) + 1,
      }));
    }
  }

  function handleWorkspaceTabDragStart(
    event: DragEvent<HTMLButtonElement>,
    tabId: string,
  ) {
    setDraggedWorkspaceTab(tabId);
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", tabId);
    const tab = workspaceTabsRef.current.find((item) => item.id === tabId);
    const payload = tab ? workspaceObjectDragPayloadForTab(tab) : null;
    if (payload) {
      writeWorkspaceObjectDragData(event.dataTransfer, payload);
    }
  }

  function handleWorkspaceTabDragOver(
    event: DragEvent<HTMLButtonElement>,
    targetTabId: string,
  ) {
    if (!draggedWorkspaceTab || draggedWorkspaceTab === targetTabId) {
      return;
    }
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    const placement = getWorkspaceTabDropPlacement(event);
    const next = reorderWorkspaceTabs(
      workspaceTabsRef.current,
      draggedWorkspaceTab,
      targetTabId,
      placement,
    );
    commitWorkspaceTabs(next);
  }

  function handleWorkspaceTabDrop(
    event: DragEvent<HTMLButtonElement>,
    targetTabId: string,
  ) {
    if (
      !draggedWorkspaceTab &&
      hasWorkspaceObjectDragData(event.dataTransfer)
    ) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    const draggedTab =
      draggedWorkspaceTab ?? event.dataTransfer.getData("text/plain");
    const placement = getWorkspaceTabDropPlacement(event);
    const next = reorderWorkspaceTabs(
      workspaceTabsRef.current,
      draggedTab,
      targetTabId,
      placement,
    );
    commitWorkspaceTabs(next);
    setDraggedWorkspaceTab(null);
  }

  function getWorkspaceTabDropPlacement(
    event: DragEvent<HTMLButtonElement>,
  ): WorkspaceTabDropPlacement {
    const bounds = event.currentTarget.getBoundingClientRect();
    return event.clientX > bounds.left + bounds.width / 2 ? "after" : "before";
  }

  function handleThreadAnalysisCommandFocus(
    monitor: MonitorSummary,
  ) {
    if (!selectedThread || monitor.kind !== "command") {
      return;
    }
    if (!findInspectableToolItem(selectedThread, monitor.id)) {
      return;
    }
    openConversationWorkspaceTab(selectedThread.id);
    setFocusedConversationItem((current) => ({
      threadId: selectedThread.id,
      itemId: monitor.id,
      token:
        current?.threadId === selectedThread.id &&
        current.itemId === monitor.id
          ? current.token + 1
          : 1,
    }));
  }

  useEffect(() => {
    if (!focusedConversationItem) {
      return;
    }
    const { itemId, token } = focusedConversationItem;
    let frameId = 0;
    let attempts = 0;
    const selectWhenVisible = () => {
      const element = document.querySelector<HTMLElement>(
        `[data-tool-transaction-id="${CSS.escape(itemId)}"]`,
      );
      const isVisible =
        element?.isConnected &&
        element.getClientRects().length > 0 &&
        !element.closest("[hidden]");
      if (isVisible) {
        element.scrollIntoView({ block: "center", behavior: "smooth" });
        selectToolTransaction(itemId, element);
        return;
      }
      attempts += 1;
      if (attempts < 60) {
        frameId = window.requestAnimationFrame(selectWhenVisible);
      }
    };
    frameId = window.requestAnimationFrame(selectWhenVisible);
    return () => window.cancelAnimationFrame(frameId);
  }, [focusedConversationItem?.itemId, focusedConversationItem?.token]);

  useLayoutEffect(() => {
    const origin = patchReturnRef.current;
    if (!origin) return;
    if (!canRetainRecordedPatchOrigin(origin, activeWorkspaceTab, selectedThreadId, workspaceTabs)) {
      patchReturnRef.current = null;
      return;
    }
    if (activeWorkspaceTab?.id !== origin.tabId) return;
    const container = conversationScrollRef.current;
    if (!container) return;
    return restoreRecordedPatchOrigin({
      ...origin, container,
      onDone: () => { if (patchReturnRef.current === origin) patchReturnRef.current = null; },
    });
  }, [activeWorkspaceTab?.id, selectedThreadId, workspaceTabs]);
  const activeTerminalThread =
    activeWorkspaceTab?.kind === "terminal" && activeWorkspaceTab.threadId
      ? (threads.find((thread) => thread.id === activeWorkspaceTab.threadId) ??
        null)
      : selectedThread;
  const activeWorkspaceDiffState =
    activeWorkspaceTab?.kind === "diff" && activeWorkspaceTab.gitDiffTargetId
      ? (gitDiffWorkspaceStateById[activeWorkspaceTab.gitDiffTargetId] ??
        EMPTY_GIT_DIFF_PREVIEW)
      : EMPTY_GIT_DIFF_PREVIEW;
  useEffect(() => {
    registerAppErrorDiagnosticContextProvider(() => {
      const firstCell = conversationCells[0] ?? null;
      const lastCell = conversationCells.at(-1) ?? null;
      return {
        selectedThreadId,
        rightPanelView,
        activeWorkspaceTabId: activeWorkspaceTab?.id ?? null,
        workspaceTabCount: workspaceTabs.length,
        conversationCellCount: conversationCells.length,
        conversationFirstCellKind: firstCell?.kind ?? null,
        conversationFirstCellId: firstCell?.id ?? null,
        conversationLastCellKind: lastCell?.kind ?? null,
        conversationLastCellId: lastCell?.id ?? null,
        isLoadingThread,
      };
    });
    return () => registerAppErrorDiagnosticContextProvider(null);
  }, [
    activeWorkspaceTab?.id,
    conversationCells,
    isLoadingThread,
    rightPanelView,
    selectedThreadId,
    workspaceTabs.length,
  ]);
  const detachedWorkspaceBrowserTabIds = useMemo(
    () => [
      ...workspaceTabs
        .filter((tab) => tab.kind === "browser" && tab.browserTabId)
        .map((tab) => tab.browserTabId as string),
      ...closingWorkspaceBrowserTabIds,
      ...closedWorkspaceBrowserTabIds,
    ],
    [
      closedWorkspaceBrowserTabIds,
      closingWorkspaceBrowserTabIds,
      workspaceTabs,
    ],
  );
  const detachedWorkspaceTerminalTabIds = useMemo(
    () => [
      ...workspaceTabs
        .filter((tab) => tab.kind === "terminal" && tab.terminalTabId)
        .map((tab) => tab.terminalTabId as string),
      ...closingWorkspaceTerminalTabIds,
    ],
    [closingWorkspaceTerminalTabIds, workspaceTabs],
  );
  const appAnnotation = useAppAnnotationController({
    threadId: selfThreadId,
    threadPath: "/self",
    onAddToPrompt: addAnnotationToPrompt,
    onSendNow: sendConversationAnnotation,
    draftAnnotations: selfComposerDraft.annotations ?? [],
    reopenRequest: appAnnotationReopenRequest,
    confirmedConsumption: appAnnotationConfirmedConsumption,
  });
  const browserNativeModalOverlayActive =
    isSelfCommandOpen ||
    isCreatingChatThread ||
    isToolInspectorOpen ||
    selectedAnnotationInspectorEntry != null ||
    appAnnotation.overlayActive;

  // Stable handler identities for the memoized sidebar tree. Each wrapper always
  // invokes the latest closure (via ref) so behavior is identical to passing the
  // inline handlers, but the reference never changes across renders. This lets
  // `SidebarTreeContent` skip re-rendering when only conversation turn content
  // changed.
  const sidebarHandlers = {
    archiveRootThread,
    archiveThread,
    archiveChatThread,
    createBlankChatThread,
    selectThread,
    toggleTreeNode,
    openConfigWorkspace,
    openThreadConfig,
    openAccountSettings,
    submitNewThreadDraft,
    openApplicationSettings,
  };
  const sidebarHandlersRef = useRef(sidebarHandlers);
  sidebarHandlersRef.current = sidebarHandlers;
  const sidebarOnArchiveRootThread = useCallback((threadId: string) => {
    void sidebarHandlersRef.current.archiveRootThread(threadId);
  }, []);
  const sidebarOnArchiveThread = useCallback((threadId: string) => {
    void sidebarHandlersRef.current.archiveThread(threadId);
  }, []);
  const sidebarOnArchiveChatThread = useCallback((threadId: string) => {
    void sidebarHandlersRef.current.archiveChatThread(threadId);
  }, []);
  const sidebarOnCreateChatThread = useCallback(() => {
    void sidebarHandlersRef.current.createBlankChatThread();
  }, []);
  const sidebarOnOpenThreadConfig = useCallback(
    (threadId: string) => sidebarHandlersRef.current.openThreadConfig(threadId),
    [],
  );
  const sidebarOnSelectThread = useCallback(
    (threadId: string) => sidebarHandlersRef.current.selectThread(threadId),
    [],
  );
  const sidebarOnToggleTreeNode = useCallback(
    (threadId: string) => sidebarHandlersRef.current.toggleTreeNode(threadId),
    [],
  );
  const sidebarOnOpenSettings = useCallback(() => {
    sidebarHandlersRef.current.openConfigWorkspace();
  }, []);
  const sidebarOnOpenAccountSettings = useCallback(() => {
    sidebarHandlersRef.current.openAccountSettings();
  }, []);
  const sidebarOnOpenCloudAgentCreate = useCallback(() => {
    setCloudAgentCreateDialogOpen(true);
  }, []);
  useEffect(() => {
    void refreshCloudAuthStatus();
  }, [sidebarTab]);
  const sidebarOnSubmitNewThreadDraft = useCallback((draft: NewThreadDraft) => {
    void sidebarHandlersRef.current.submitNewThreadDraft(draft);
  }, []);
  // AppPreferences subscribes to locale itself, so this element only depends on
  // the stable openApplicationSettings wrapper; memoizing it keeps the
  // sidebar's settingsAction prop referentially stable across streaming renders.
  const sidebarSettingsAction = useMemo(
    () => (
      <AppPreferences
        onOpenConfig={() => sidebarHandlersRef.current.openApplicationSettings()}
      />
    ),
    [],
  );

  // Stable handler identities for the memoized ConversationPanel. Same pattern
  // as the sidebar handlers above: the ref always holds the latest closures so
  // behavior is identical to passing the inline/plain handlers directly, while
  // the wrapper references never change. This lets ConversationPanel skip
  // re-rendering when a non-selected thread streams (its handler props stay
  // referentially stable; only conversation content for the selected thread
  // changes the props that matter).
  const conversationHandlers = {
    openRecordedPatch: handleOpenRecordedPatch,
    cancelGoal: () => void clearCurrentThreadGoal(),
    conversationScroll: handleConversationScroll,
    draftChange: handleDraftChange,
    composerPaste: handleComposerPaste,
    imageSelection: handleFileSelection,
    openFilePicker,
    removeDraftFile,
    openLocalFile: handleOpenLocalFile,
    openArtifactUrl: handleOpenArtifactUrl,
    navigateToAgent: selectThread,
    pauseGoal: pauseCurrentThreadGoal,
    removeDraftAnnotation,
    editDraftAnnotationComment,
    removeDraftImage,
    removeDraftSkill,
    reopenDraftAnnotation,
    respondApproval: respondToApprovalRequest,
    respondUserInput: respondToUserInputRequest,
    cancelUserInput: cancelUserInputRequest,
    resumeGoal: resumeCurrentThreadGoal,
    runSlashCommand: runComposerSlashCommand,
    updateRunConfig: updateSelectedThreadRunConfig,
    sendMessage,
    queueMessageForNextTurn,
    selectInjectedContext,
    selectToolTransaction,
    inspectAnnotation: inspectAnnotationInput,
    stopTurn: interruptCurrentTurn,
    addDraftSkill,
    retryInitContext: () => {
      const threadId = selectedThreadIdRef.current;
      if (threadId) {
        void loadThread(threadId);
      }
    },
  };
  const conversationHandlersRef = useRef(conversationHandlers);
  conversationHandlersRef.current = conversationHandlers;
  const onOpenRecordedPatchStable = useCallback<OpenRecordedPatch>(
    (item, index, trigger) =>
      conversationHandlersRef.current.openRecordedPatch(item, index, trigger),
    [],
  );
  const onCancelGoalStable = useCallback(
    () => conversationHandlersRef.current.cancelGoal(),
    [],
  );
  const onConversationScrollStable = useCallback(
    () => conversationHandlersRef.current.conversationScroll(),
    [],
  );
  const onDraftChangeStable = useCallback(
    (value: string) => conversationHandlersRef.current.draftChange(value),
    [],
  );
  const onComposerPasteStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onHandleComposerPaste"]
  >(
    (event) => conversationHandlersRef.current.composerPaste(event),
    [],
  );
  const onImageSelectionStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onHandleImageSelection"]
  >(
    (event) => conversationHandlersRef.current.imageSelection(event),
    [],
  );
  const onOpenFilePickerStable = useCallback(
    () => conversationHandlersRef.current.openFilePicker(),
    [],
  );
  const onRemoveDraftFileStable = useCallback(
    (fileId: string) => conversationHandlersRef.current.removeDraftFile(fileId),
    [],
  );
  const onOpenLocalFileStable = useCallback(
    (target: string) => void conversationHandlersRef.current.openLocalFile(target),
    [],
  );
  const onOpenArtifactUrlStable = useCallback(
    (url: string) => conversationHandlersRef.current.openArtifactUrl(url),
    [],
  );
  const onNavigateToAgentStable = useCallback(
    (threadId: string, _agentPath: string) =>
      conversationHandlersRef.current.navigateToAgent(threadId),
    [],
  );
  const onPauseGoalStable = useCallback(
    () => conversationHandlersRef.current.pauseGoal(),
    [],
  );
  const onRemoveDraftAnnotationStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onRemoveDraftAnnotation"]
  >(
    (annotation) =>
      conversationHandlersRef.current.removeDraftAnnotation(annotation),
    [],
  );
  const onEditDraftAnnotationCommentStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onEditDraftAnnotationComment"]
  >(
    (annotation, comment) =>
      conversationHandlersRef.current.editDraftAnnotationComment(
        annotation,
        comment,
      ),
    [],
  );
  const onRemoveDraftImageStable = useCallback(
    (imageId: string) =>
      conversationHandlersRef.current.removeDraftImage(imageId),
    [],
  );
  const onRemoveDraftSkillStable = useCallback(
    (path: string) => conversationHandlersRef.current.removeDraftSkill(path),
    [],
  );
  const onReopenDraftAnnotationStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onReopenDraftAnnotation"]
  >(
    (annotation) =>
      conversationHandlersRef.current.reopenDraftAnnotation(annotation),
    [],
  );
  const onRespondApprovalStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onRespondApproval"]
  >(
    (request, decision) =>
      void conversationHandlersRef.current.respondApproval(request, decision),
    [],
  );
  const onRespondUserInputStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onRespondUserInput"]
  >(
    (request, drafts) =>
      void conversationHandlersRef.current.respondUserInput(request, drafts),
    [],
  );
  const onCancelUserInputStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onCancelUserInput"]
  >(
    (request) =>
      void conversationHandlersRef.current.cancelUserInput(request),
    [],
  );
  const onResumeGoalStable = useCallback(
    () => conversationHandlersRef.current.resumeGoal(),
    [],
  );
  const onRunSlashCommandStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onRunSlashCommand"]
  >(
    (commandId) => conversationHandlersRef.current.runSlashCommand(commandId),
    [],
  );
  const onUpdateRunConfigStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onUpdateRunConfig"]
  >(
    (selection) =>
      void conversationHandlersRef.current.updateRunConfig(selection),
    [],
  );
  const onSendMessageStable = useCallback(
    () => void conversationHandlersRef.current.sendMessage(),
    [],
  );
  const onQueueMessageStable = useCallback(
    () => void conversationHandlersRef.current.queueMessageForNextTurn(),
    [],
  );
  const onSelectInjectedContextStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onSelectInjectedContext"]
  >(
    (itemId, sectionIndex) =>
      conversationHandlersRef.current.selectInjectedContext(itemId, sectionIndex),
    [],
  );
  const onSelectToolTransactionStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onSelectToolTransaction"]
  >(
    (itemId, trigger) =>
      conversationHandlersRef.current.selectToolTransaction(itemId, trigger),
    [],
  );
  const onInspectAnnotationStable = useCallback<
    NonNullable<
      ComponentProps<typeof ConversationPanel>["onInspectAnnotation"]
    >
  >(
    (entryId, trigger) =>
      conversationHandlersRef.current.inspectAnnotation(entryId, trigger),
    [],
  );
  const onStopTurnStable = useCallback(
    () => void conversationHandlersRef.current.stopTurn(),
    [],
  );
  const onAddDraftSkillStable = useCallback<
    ComponentProps<typeof ConversationPanel>["onAddDraftSkill"]
  >(
    (skill) => conversationHandlersRef.current.addDraftSkill(skill),
    [],
  );
  const onRetryInitContextStable = useCallback(
    () => conversationHandlersRef.current.retryInitContext(),
    [],
  );

  return (
    <div className="app-shell">
      {[...pendingCloudSpawnIds].map((threadId) => (
        <CloudSpawnPoller
          key={threadId}
          api={cloudAgentApi}
          threadId={threadId}
          onDone={finishPendingCloudSpawn}
        />
      ))}
      {isAppServerRestarting ? (
        <div className="error-banner app-server-recovering" role="status">
          {runtimeText()("appServerRestarting")}
        </div>
      ) : null}
      {isAuthFailureNoticeVisible(authFailure, dismissedAuthFailureReason) ? (
        <AuthFailureBanner
          failure={authFailure}
          onSignIn={openConfigWorkspace}
          onDismiss={dismissAuthNotice}
        />
      ) : null}
      {error ? <div className="error-banner">{error}</div> : null}

      <main
        className="workspace"
        style={
          {
            "--sidebar-width": `${sidebarWidth}px`,
            "--right-panel-width": `${
              effectiveRightPanelCollapsed
                ? RIGHT_PANEL_COLLAPSED_WIDTH
                : rightPanelWidth
            }px`,
            gridTemplateColumns: `${sidebarWidth}px ${PANEL_RESIZER_WIDTH}px minmax(0, 1fr) ${PANEL_RESIZER_WIDTH}px ${
              effectiveRightPanelCollapsed
                ? RIGHT_PANEL_COLLAPSED_WIDTH
                : rightPanelWidth
            }px`,
          } as CSSProperties
        }
      >
        <SidebarPanel
          globalAction={appAnnotation.action}
          cloudAgentGroup={
            <Suspense fallback={null}>
              <CloudAgentSidebarGroup
                rows={cloudAgentSnapshot.rows}
                state={cloudAgentSnapshot.state}
                selectedThreadId={
                  selectedCloudThread ? selectedThreadId : null
                }
                onSelect={(threadId) => openCloudThread(threadId)}
                onRetry={cloudAgentSnapshot.reload}
                onDelete={(threadId) => void deleteCloudThread(threadId)}
                onOpenThreadConfig={sidebarOnOpenThreadConfig}
                deletingThreadIds={cloudDeletingThreadIds}
                deleteError={cloudDeleteError}
                onDismissDeleteError={() => setCloudDeleteError(null)}
                threadStatusByThreadId={cloudThreadStatusByThreadId}
              />
            </Suspense>
          }
          collapsedSet={collapsedSet}
          deletingThreadIds={deletingThreadIds}
          isCreatingChatThread={isCreatingChatThread}
          localSidebar={localSidebar}
          onArchiveRootThread={sidebarOnArchiveRootThread}
          onArchiveThread={sidebarOnArchiveThread}
          onArchiveChatThread={sidebarOnArchiveChatThread}
          onCreateChatThread={sidebarOnCreateChatThread}
          onOpenThreadConfig={sidebarOnOpenThreadConfig}
          onSelectSidebarTab={setSidebarTab}
          onSelectThread={sidebarOnSelectThread}
          onOpenSettings={sidebarOnOpenSettings}
          onOpenAccountSettings={sidebarOnOpenAccountSettings}
          onOpenCloudAgentCreate={sidebarOnOpenCloudAgentCreate}
          settingsAction={sidebarSettingsAction}
          sidebarTab={effectiveSidebarTab}
          cloudOnly={webRuntime}
          onSubmitNewThreadDraft={sidebarOnSubmitNewThreadDraft}
          onToggleTreeNode={sidebarOnToggleTreeNode}
          runModels={runModels}
          runModelsError={runModelsError}
          runModelsLoading={runModelsLoading}
          selectedThreadId={selectedThreadId}
          workspacePath={workspace}
        />
        {cloudAgentCreateDialogOpen ? (
          <Suspense fallback={null}>
            <CloudAgentCreateDialog
              api={cloudAgentApi}
              onClose={() => setCloudAgentCreateDialogOpen(false)}
              onCreated={(failure, threadId) => {
                setCloudAgentCreateDialogOpen(false);
                if (failure) {
                  // The instance exists but a later stage (e.g. bot binding)
                  // failed; the reload below surfaces the created row and the
                  // banner tells the user instead of silently reporting success.
                  setError(
                    tCloud("createPartialFailure", { message: failure.message }),
                  );
                } else if (threadId) {
                  pendingOpenCloudThreadIdRef.current = threadId;
                  trackPendingCloudSpawn(threadId);
                }
                cloudAgentSnapshot.reload();
              }}
            />
          </Suspense>
        ) : null}
        <div
          className="panel-resizer"
          role="separator"
          aria-label={t("resizeSidebar")}
          onPointerDown={(event) =>
            beginResize(
              "left",
              event.clientX,
              event.currentTarget,
              event.pointerId,
            )
          }
        />
        <section
          className="workspace-main"
          aria-label={t("workspace")}
          onDragOver={handleWorkspaceObjectDragOver}
          onDrop={handleWorkspaceObjectDrop}
        >
          <div className="workspace-tab-strip">
            <div
              className="workspace-tab-list"
              role="tablist"
              aria-label={t("workspaceTabs")}
            >
              {workspaceTabs.map((tab) => {
                const active = tab.id === visibleWorkspaceTabId;
                const tabThread = getWorkspaceTabThread(tab, threads);
                return (
                  <button
                    key={tab.id}
                    type="button"
                    className={`workspace-tab ${active ? "active" : ""} ${
                      draggedWorkspaceTab === tab.id ? "dragging" : ""
                    }`}
                    role="tab"
                    aria-selected={active}
                    draggable
                    title={`${tab.title}${tab.subtitle ? ` · ${tab.subtitle}` : ""}`}
                    onClick={() => selectWorkspaceTab(tab.id)}
                    onDragEnd={() => setDraggedWorkspaceTab(null)}
                    onDragOver={(event) =>
                      handleWorkspaceTabDragOver(event, tab.id)
                    }
                    onDragStart={(event) =>
                      handleWorkspaceTabDragStart(event, tab.id)
                    }
                    onDrop={(event) => handleWorkspaceTabDrop(event, tab.id)}
                  >
                    <span
                      className={`workspace-tab-dot ${threadDisplayStatusClass(tabThread)}`}
                    />
                    <span className="workspace-tab-label">{tab.title}</span>
                    <span
                      aria-label={t("closeTab", { title: tab.title })}
                      className="workspace-tab-close"
                      role="button"
                      tabIndex={0}
                      onClick={(event) => {
                        event.stopPropagation();
                        closeWorkspaceTab(tab.id, {
                          closeOwnedBrowserTab: true,
                          closeOwnedTerminalTab: true,
                        });
                      }}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" || event.key === " ") {
                          event.preventDefault();
                          event.stopPropagation();
                          closeWorkspaceTab(tab.id, {
                            closeOwnedBrowserTab: true,
                            closeOwnedTerminalTab: true,
                          });
                        }
                      }}
                    >
                      <XIcon />
                    </span>
                  </button>
                );
              })}
              {webRuntime ? null : <button
                ref={workspaceAddButtonRef}
                type="button"
                className={`workspace-tab-add-button ${
                  workspaceAddMenuOpen ? "active" : ""
                }`}
                aria-label={t("addTab")}
                aria-haspopup="menu"
                aria-expanded={workspaceAddMenuOpen}
                onClick={toggleWorkspaceAddMenu}
              >
                <PlusIcon />
              </button>}
            </div>
          </div>
          {workspaceAddMenuOpen && workspaceAddMenuPosition ? (
            <div
              ref={workspaceAddMenuRef}
              className="workspace-tab-add-menu"
              role="menu"
              aria-label={t("addTab")}
              style={{
                left: workspaceAddMenuPosition.left,
                top: workspaceAddMenuPosition.top,
              }}
            >
              <button
                type="button"
                role="menuitem"
                className="workspace-tab-add-menu-item"
                onClick={() => selectWorkspaceAddMenuItem("terminal")}
              >
                <span className="workspace-tab-add-menu-icon">
                  <TerminalIcon />
                </span>
                <span className="workspace-tab-add-menu-copy">
                  <span className="workspace-tab-add-menu-label">Terminal</span>
                  <span className="workspace-tab-add-menu-description">
                    Open a workspace terminal
                  </span>
                </span>
              </button>
              <button
                type="button"
                role="menuitem"
                className="workspace-tab-add-menu-item"
                onClick={() => selectWorkspaceAddMenuItem("browser")}
              >
                <span className="workspace-tab-add-menu-icon">
                  <BrowserIcon />
                </span>
                <span className="workspace-tab-add-menu-copy">
                  <span className="workspace-tab-add-menu-label">Browser</span>
                  <span className="workspace-tab-add-menu-description">
                    Open a workspace browser
                  </span>
                </span>
              </button>
              <button
                type="button"
                role="menuitem"
                className="workspace-tab-add-menu-item"
                onClick={() => selectWorkspaceAddMenuItem("file")}
              >
                <span className="workspace-tab-add-menu-icon">
                  <DocumentIcon />
                </span>
                <span className="workspace-tab-add-menu-copy">
                  <span className="workspace-tab-add-menu-label">
                    {t("openFile")}
                  </span>
                  <span className="workspace-tab-add-menu-description">
                    {t("openFileDescription")}
                  </span>
                </span>
              </button>
              <button
                type="button"
                role="menuitem"
                className="workspace-tab-add-menu-item"
                disabled={isCreatingChatThread}
                onClick={() => selectWorkspaceAddMenuItem("chat")}
              >
                <span className="workspace-tab-add-menu-icon">
                  <RobotIcon />
                </span>
                <span className="workspace-tab-add-menu-copy">
                  <span className="workspace-tab-add-menu-label">{t("chat")}</span>
                  <span className="workspace-tab-add-menu-description">
                    Start a blank chat
                  </span>
                </span>
              </button>
            </div>
          ) : null}
          <div className="workspace-tab-content">
            {workspaceTabs.some((tab) => tab.kind === "config") && <div
              className="workspace-tab-panel"
              hidden={activeWorkspaceTab?.kind !== "config"}
            >
              <Suspense
                fallback={
                  <div className="preview-panel preview-empty">
                    Loading config...
                  </div>
                }
              >
                <ConfigWorkspace
                  ref={configWorkspaceRef}
                  models={runModels}
                  modelsLoading={runModelsLoading}
                  modelsError={runModelsError}
                  onSaved={refreshRunModels}
                  selectedThreadId={selectedThreadId}
                  pendingThreadConfig={pendingThreadConfig}
                  cloudThreadIds={cloudThreadIds}
                  threadTitles={threadTitles}
                  isActive={activeWorkspaceTab?.kind === "config"}
                  onCloseApproved={() => closeWorkspaceTab("config", { configCloseApproved: true })}
                  onOpenFile={(path) => void openFilePathInWorkspace(path)}
                  webRuntime={webRuntime}
                  clientVersion={clientVersion ?? undefined}
                />
              </Suspense>
            </div>}
            <div
              className={`workspace-tab-panel${
                selectedCloudThread ? " cloud-thread-panel" : ""
              }`}
              hidden={activeWorkspaceTab?.kind !== "conversation"}
            >
              {selectedCloudThread && selectedThreadId ? (
                <CloudThreadStatusBar
                  row={selectedCloudRow}
                  connection={selectedCloudConnectionState?.connection}
                  loggedIn={cloudAuth.state === "loggedIn"}
                  loginPending={cloudThreadLoginPending}
                  onLogin={() => void loginCloudThread()}
                  onRetryConnect={() => void connectCloudThreadForConversation(selectedThreadId)}
                  onRefreshStatus={() => void cloudAgentSnapshot.reload()}
                  onResumeInstance={() => void resumeCloudThread(selectedThreadId)}
                  resuming={cloudResumingThreadIds.has(selectedThreadId)}
                  resumeError={
                    cloudResumeError?.threadId === selectedThreadId
                      ? cloudResumeError.message
                      : null
                  }
                />
              ) : null}
              <ConversationPanel
                onOpenRecordedPatch={onOpenRecordedPatchStable}
                modelContextWindowOverride={selectedModelContextWindow}
                availableSkills={availableSkills}
                approvalRequests={selectedApprovalRequests}
                userInputRequests={selectedUserInputRequests}
                conversationCells={conversationCells}
                conversationScrollRef={conversationScrollRef}
                conversationRestoreScroll={
                  selectedThreadId
                    ? conversationScrollMemoryRef.current.get(
                        selectedThreadId,
                      ) ?? null
                    : null
                }
                composerDraft={selectedComposerDraft}
                pendingComposerSnapshot={
                  pendingComposerSubmission?.threadId === selectedThreadId
                    ? pendingComposerSubmission.draft
                    : null
                }
                focusedConversationItem={
                  focusedConversationItem?.threadId === selectedThreadId
                    ? {
                        itemId: focusedConversationItem.itemId,
                        token: focusedConversationItem.token,
                      }
                    : null
                }
                imageInputRef={imageInputRef}
                isHydrationStale={isSelectedThreadHydrationStale}
                isLoadingThread={isLoadingThread}
                isCloudThread={selectedCloudThread}
                composerBlocked={Boolean(selectedCloudComposerBlocked)}
                composerBlockedReason={selectedCloudComposerBlockedReason}
                isApplyingRunConfig={isApplyingSelectedRunConfig}
                isSending={isSending}
                isStoppingTurn={
                  selectedThreadId != null &&
                  stoppingThreadIds.has(selectedThreadId)
                }
                retryRow={
                  selectedThreadId ? (retryByThread[selectedThreadId] ?? null) : null
                }
                pendingInput={selectedThread?.pendingInput ?? null}
                runModels={runModels}
                runModelsError={runModelsError}
                runModelsLoading={runModelsLoading}
                goal={selectedThreadGoal}
                goalAction={selectedThreadGoalAction}
                goalActionError={selectedThreadGoalError}
                onAddDraftSkill={onAddDraftSkillStable}
                onCancelGoal={onCancelGoalStable}
                onConversationScroll={onConversationScrollStable}
                onDraftChange={onDraftChangeStable}
                onHandleComposerPaste={onComposerPasteStable}
                onHandleImageSelection={onImageSelectionStable}
                onOpenFilePicker={onOpenFilePickerStable}
                onRemoveDraftFile={onRemoveDraftFileStable}
                onOpenLocalFile={onOpenLocalFileStable}
                onOpenArtifactUrl={onOpenArtifactUrlStable}
                onNavigateToAgent={onNavigateToAgentStable}
                onPauseGoal={onPauseGoalStable}
                onRemoveDraftAnnotation={onRemoveDraftAnnotationStable}
                onEditDraftAnnotationComment={
                  onEditDraftAnnotationCommentStable
                }
                onRemoveDraftImage={onRemoveDraftImageStable}
                onRemoveDraftSkill={onRemoveDraftSkillStable}
                onReopenDraftAnnotation={onReopenDraftAnnotationStable}
                onRespondApproval={onRespondApprovalStable}
                onRespondUserInput={onRespondUserInputStable}
                onCancelUserInput={onCancelUserInputStable}
                onResumeGoal={onResumeGoalStable}
                onRunSlashCommand={onRunSlashCommandStable}
                onUpdateRunConfig={onUpdateRunConfigStable}
                onSendMessage={onSendMessageStable}
                onQueueMessage={onQueueMessageStable}
                onSelectInjectedContext={onSelectInjectedContextStable}
                onSelectToolTransaction={onSelectToolTransactionStable}
                onInspectAnnotation={onInspectAnnotationStable}
                inspectableToolTransactionIds={
                  inspectableToolTransactionIds
                }
                isToolInspectorOpen={selectedToolInspectorItem != null}
                onStopTurn={onStopTurnStable}
                selectedThread={selectedThread}
                selectedThreadId={selectedThreadId}
                selectedInjectedContextItemId={
                  rightPanelView === "context-inspector"
                    ? (selectedInjectedContextItem?.id ?? selectedInitContextSnapshotId)
                    : null
                }
                selectedToolTransactionId={
                  selectedToolInspectorItem?.id ?? null
                }
                initContextItem={blankThreadInitContextItem}
                initContextRequested={
                  selectedInitContextSnapshotId !== null ||
                  blankThreadInitContextItem !== null
                }
                initContextLoading={isLoadingThread || isSelectedThreadHydrationStale}
                onRetryInitContext={onRetryInitContextStable}
              />
            </div>
            <div
              className="workspace-tab-panel"
              hidden={activeWorkspaceTab?.kind !== "file"}
            >
              <Suspense
                fallback={
                  <div className="preview-panel preview-empty">
                    Loading preview...
                  </div>
                }
              >
                <FilePreviewPanel
                  variant="workspace"
                  expandedTreeDirectories={expandedTreeDirectories}
                  filePanelView="preview"
                  fileTreeEntriesByPath={fileTreeEntriesByPath}
                  fileTreeErrorsByPath={fileTreeErrorsByPath}
                  fileTreeLoadingPath={fileTreeLoadingPath}
                  gitDiffPreview={null}
                  gitDiffPreviewError={null}
                  gitDiffPreviewLoading={false}
                  onNavigateToSymbol={handleNavigateToSymbol}
                  onOpenPreviewExternally={() => void openPreviewExternally()}
                  onOpenPreviewInBrowser={openPreviewInBrowser}
                  onOpenTreeFile={handleOpenTreeFile}
                  onPreviewUpdated={updateFilePreviewAfterSave}
                  onToggleTreeDirectory={handleToggleTreeDirectory}
                  preview={filePreview}
                  previewError={previewError}
                  previewLoading={isLoadingPreview}
                  previewRootId={selectedTreeRootId}
                  thread={selectedThread}
                />
              </Suspense>
            </div>
            <div
              className="workspace-tab-panel"
              hidden={activeWorkspaceTab?.kind !== "diff"}
            >
              {activeWorkspaceTab?.kind === "diff" ? (
                <div className="preview-panel diff-panel-workspace">
                  <Suspense
                    fallback={
                      <div className="preview-empty">Loading Git diff...</div>
                    }
                  >
                    <GitDiffPreviewPanel
                      diff={activeWorkspaceDiffState.diff}
                      error={activeWorkspaceDiffState.error}
                      loading={activeWorkspaceDiffState.loading}
                    />
                  </Suspense>
                </div>
              ) : null}
            </div>
            <div
              className="workspace-tab-panel"
              hidden={activeWorkspaceTab?.kind !== "browser"}
            >
              {activeWorkspaceTab?.kind === "browser" ? (
                <BrowserPanel
                  active
                  variant="workspace"
                  nativeOverlayActive={browserNativeModalOverlayActive}
                  nativePreviewOverlayActive={workspaceAddMenuOpen}
                  resizing={isRightPanelResizing}
                  navigationRequest={null}
                  onOpenBrowserTabInWorkspace={openBrowserInWorkspace}
                  onBrowserTabIdsChange={pruneMissingWorkspaceBrowserTabs}
                  activeBrowserTabId={activeWorkspaceTab.browserTabId ?? null}
                  threads={threads}
                  relatedThreadId={activeWorkspaceTab.threadId ?? null}
                  onRelatedThreadChange={(threadId) => {
                    if (threadId) {
                      void ensureThreadSubscribed(threadId);
                    }
                    setWorkspaceTabs((current) =>
                      current.map((tab) =>
                        tab.id === activeWorkspaceTab.id
                          ? { ...tab, threadId }
                          : tab,
                      ),
                    );
                  }}
                  onOpenRelatedThread={selectThread}
                  onAddBrowserAnnotationToPrompt={
                    (annotation) => addAnnotationToPrompt(annotation)
                  }
                  onSendBrowserAnnotation={sendConversationAnnotation}
                  reopenAnnotationRequest={browserAnnotationReopenRequest}
                  draftBrowserAnnotations={browserAnnotationDrafts}
                  onWorkspaceBrowserTabBound={(tab) =>
                    bindWorkspaceBrowserTab(activeWorkspaceTab.id, tab)
                  }
                />
              ) : null}
            </div>
            <div
              className="workspace-tab-panel"
              hidden={activeWorkspaceTab?.kind !== "terminal"}
            >
              {activeWorkspaceTab?.kind === "terminal" ? (
                <TerminalPanel
                  variant="workspace"
                  thread={activeTerminalThread}
                  focusPanelRequestToken={terminalPanelFocusRequestToken}
                  onOpenTerminalTabInWorkspace={openTerminalInWorkspace}
                  activeTerminalTabId={activeWorkspaceTab.terminalTabId ?? null}
                  onWorkspaceTerminalTabBound={(tab) =>
                    bindWorkspaceTerminalTab(activeWorkspaceTab.id, tab)
                  }
                />
              ) : null}
            </div>
          </div>
        </section>
        <div
          className="panel-resizer"
          role="separator"
          aria-label={t("resizeRight")}
          aria-disabled={isConfigWorkspaceTabActive}
          onPointerDown={(event) => {
            if (isConfigWorkspaceTabActive) {
              return;
            }
            if (effectiveRightPanelCollapsed && selectedThread !== null) {
              setIsRightPanelCollapsed(false);
            }
            beginResize(
              "right",
              event.clientX,
              event.currentTarget,
              event.pointerId,
            );
          }}
        />
        <Suspense
          fallback={
            <aside
              className={`right-panel ${effectiveRightPanelCollapsed ? "collapsed" : ""}`}
            >
              <div className="right-panel-body">
                <div className="right-panel-content">
                  <div className="preview-empty">Loading panel...</div>
                </div>
              </div>
            </aside>
          }
        >
          <RightPanel
            activeView={rightPanelView}
            browserNativeOverlayActive={browserNativeModalOverlayActive}
            browserPanelResizing={isRightPanelResizing}
            browserNavigationRequest={browserNavigationRequest}
            onBrowserNavigationRequestHandled={
              handleBrowserNavigationRequestHandled
            }
            workspaceTabsEnabled
            collapseLocked={isConfigWorkspaceTabActive}
            onGitDiffPreviewChange={handleGitDiffPreviewChange}
            onFocusCommandMonitor={handleThreadAnalysisCommandFocus}
            availableSkillCount={availableSkills.length}
            isCollapsed={effectiveRightPanelCollapsed}
            expandedTreeDirectories={expandedTreeDirectories}
            fileTreeEntriesByPath={fileTreeEntriesByPath}
            fileTreeErrorsByPath={fileTreeErrorsByPath}
            fileTreeLoadingPath={fileTreeLoadingPath}
            onNavigateToSymbol={(destination, sourceLocation) =>
              void handleNavigateToSymbol(destination, sourceLocation)
            }
            onOpenPreviewExternally={() => void openPreviewExternally()}
            onOpenPreviewInBrowser={openPreviewInBrowser}
            onOpenUserLink={handleOpenUserLink}
            threads={threads}
            onOpenRelatedThread={selectThread}
            onRelatedThreadChange={(threadId) => {
              if (threadId) {
                void ensureThreadSubscribed(threadId);
              }
            }}
            onAddBrowserAnnotationToPrompt={(annotation) =>
              addAnnotationToPrompt(annotation)
            }
            onSendBrowserAnnotation={sendConversationAnnotation}
            browserAnnotationReopenRequest={browserAnnotationReopenRequest}
            draftBrowserAnnotations={browserAnnotationDrafts}
            onOpenBrowserTabInWorkspace={openBrowserInWorkspace}
            onBrowserTabIdsChange={pruneMissingWorkspaceBrowserTabs}
            onOpenTerminalTabInWorkspace={openTerminalInWorkspace}
            onOpenWorkspaceObject={openRightPanelObjectInWorkspace}
            onReturnWorkspaceObject={handleReturnWorkspaceObjectToRightPanel}
            browserTabFocusRequest={rightPanelBrowserTabFocusRequest}
            terminalTabFocusRequest={rightPanelTerminalTabFocusRequest}
            detachedBrowserTabIds={detachedWorkspaceBrowserTabIds}
            detachedTerminalTabIds={detachedWorkspaceTerminalTabIds}
            onOpenTreeFile={handleOpenTreeFile}
            onPreviewUpdated={updateFilePreviewAfterSave}
            previewRootId={selectedTreeRootId}
            onSetActiveView={handleSetRightPanelView}
            onSetCollapsed={setIsRightPanelCollapsed}
            onSendProjectTaskMessage={sendProjectTaskMessage}
            onSetFilePanelView={handleSetFilePanelView}
            onToggleTreeDirectory={handleToggleTreeDirectory}
            preview={filePreview}
            previewError={previewError}
            previewLoading={isLoadingPreview}
            goal={selectedThreadGoal}
            goalAction={selectedThreadGoalAction}
            goalActionError={selectedThreadGoalError}
            onCancelGoal={() => void clearCurrentThreadGoal()}
            onPauseGoal={pauseCurrentThreadGoal}
            onResumeGoal={resumeCurrentThreadGoal}
            thread={selectedThread}
            modelContextWindowOverride={selectedModelContextWindow}
            contextInspectorItem={selectedInjectedContextItem}
            contextInspectorRequestedItemId={
              selectedInjectedContextItem?.id ?? selectedInitContextSnapshotId
            }
            contextInspectorSelectedSectionIndex={
              selectedInitContextSectionIndex
            }
            contextInspectorModes={
              selectedInitContextPreference?.modes ?? {}
            }
            contextInspectorLoading={
              isLoadingThread || isSelectedThreadHydrationStale
            }
            onRetryContextInspector={() => {
              if (selectedThreadId) {
                void loadThread(selectedThreadId);
              }
            }}
            onSelectContextInspectorSection={selectInjectedContextSection}
            onUpdateContextInspectorMode={updateInitContextMode}
            webRuntime={webRuntime}
            cloudThreadIds={cloudThreadIds}
          />
        </Suspense>
        {selectedToolInspectorItem ? (
          <div className="tool-inspector-layer">
            <Suspense
              fallback={
                <div className="tool-inspector-loading" role="status">
                  Loading tool details...
                </div>
              }
            >
              <ToolInspectorPanel
                item={selectedToolInspectorItem}
                onClose={closeToolInspector}
              />
            </Suspense>
          </div>
        ) : null}
        {selectedAnnotationInspectorEntry ? (
          <div className="tool-inspector-layer">
            <AnnotationInputInspector
              entry={selectedAnnotationInspectorEntry}
              onClose={closeAnnotationInputInspector}
            />
          </div>
        ) : null}
      </main>
      {appAnnotation.overlays}

      {webRuntime ? null : (
        <SelfCommandDialog
          error={selfCommandError}
          isOpen={isSelfCommandOpen}
          isSubmitting={isSelfCommandSubmitting}
          onClose={closeSelfCommand}
          onSubmit={() => void submitSelfCommand()}
          onTextChange={setSelfCommandText}
          project={selfCommandProject}
          text={selfCommandText}
          unavailableMessage={selfCommandUnavailableMessage}
        />
      )}
    </div>
  );
}

export default App;

function readStoredSelectedThreadId() {
  try {
    return window.localStorage.getItem(SELECTED_THREAD_STORAGE_KEY);
  } catch {
    return null;
  }
}

function readSessionStorage() {
  try {
    return window.sessionStorage;
  } catch {
    return null;
  }
}

function writeStoredSelectedThreadId(threadId: string) {
  try {
    window.localStorage.setItem(SELECTED_THREAD_STORAGE_KEY, threadId);
  } catch {
    // Selection persistence is best-effort. The client should still work in
    // restricted storage environments.
  }
}
