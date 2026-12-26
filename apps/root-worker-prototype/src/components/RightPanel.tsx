import React, {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type DragEvent,
  type ReactNode,
} from "react";
import Editor, { DiffEditor } from "@monaco-editor/react";
import { UnifiedPatchView } from "./UnifiedPatchView";
import { parseUnifiedPatch } from "../lib/unifiedPatch";

import {
  BranchIcon,
  BrowserIcon,
  CheckIcon,
  ChevronDownIcon,
  CollapseIcon,
  CopyIcon,
  DocumentIcon,
  InitContextIcon,
  GearIcon,
  OpenIcon,
  PencilIcon,
  RefreshIcon,
  SaveIcon,
  TerminalIcon,
  XIcon,
} from "./icons";
import {
  BrowserPanel,
  type BrowserNavigationRequest,
  type BrowserWorkspaceTabDescriptor,
} from "./BrowserPanel";
import { JsonSchemaViewer } from "./JsonSchemaViewer";
import { TerminalPanel } from "./TerminalPanel";
import { LocalImagePreview } from "./Conversation";
import { buildScheduleAgendaPresentation } from "../lib/scheduleAgendaPresentation";
import {
  useGitDiffPreviewController,
  type GitDiffPreviewSnapshot,
  type GitDiffPreviewState,
} from "./useGitDiffPreviewController";
import {
  useGitSnapshotController,
  type GitChange,
  type GitCommitFile,
  type GitCommitFilesSnapshot,
  type GitGraphCommit,
  type GitGraphItem,
} from "./useGitSnapshotController";
import {
  useFilePreviewEditController,
  type FilePreviewEditState,
} from "./useFilePreviewEditController";
import { useFilePreviewDefinitionController } from "./useFilePreviewDefinitionController";
import { isChatCompatCwd } from "../lib/chatCompat";
import {
  isProjectTaskRootThread,
  resolveProjectTaskScope,
} from "../lib/projectTaskBoard";
import { buildGitPanelViewModel, isGitGraphCommit } from "../lib/gitPanelView";
import { filePreviewOpenInBrowserActionVisible } from "../lib/filePreviewBrowser";
import { MarkdownContent, type OpenUserLink } from "../lib/markdown";
import {
  isRightPanelViewAvailable,
  resolveRightPanelTabClick,
} from "../lib/rightPanelView";
import { useResolvedTheme } from "../lib/themePreference";
import { ProjectTaskListSection } from "./ProjectTaskBoardPanel";
import { useLiveCommandNowMs } from "./useLiveCommandNowMs";
import { hasYoungRunningCommandExecution } from "../lib/activeCommands";
import type { BrowserAnnotationDraft } from "../lib/browserAnnotation";
import {
  hasWorkspaceObjectDragData,
  readWorkspaceObjectDragData,
  writeWorkspaceObjectDragData,
  type WorkspaceOpenableRightPanelObject,
  type WorkspaceObjectDragPayload,
} from "../lib/workspaceObjectDrag";
import type { TerminalCommandFocusRequest } from "../lib/terminalCommandFocus";
import {
  resolveThreadAnalysisCommandFocus,
} from "../lib/threadAnalysisCommandFocus";
import {
  buildThreadAnalysis,
  type MonitorSummary,
  type ScheduleAgendaGroup,
  type ThreadAnalysis,
} from "../lib/threadAnalysis";
import {
  buildContextSectionPresentation,
  initContextAgentRoleFields,
  initialContextInspectorUiState,
  withVisibleInitContextSections,
  reduceContextInspectorUiState,
  type ContextInspectorMode,
  type InjectedContextItem,
} from "../lib/contextInspector";
import type {
  FilePanelView,
  FileLocation,
  FilePreview,
  FileTreeEntry,
  RightPanelView,
  Thread,
  ThreadGoal,
  ThreadSkill,
  TodoCardItem,
} from "../types";

// App imports this type from here to keep the lazy-loaded right panel module as the single
// import surface for its diff preview state; other controller helpers are imported from
// their owning modules directly.
export type { GitDiffPreviewState } from "./useGitDiffPreviewController";

type GitGraphVisualCommit = {
  commit: GitGraphCommit;
  rowIndex: number;
  lane: number;
  colorLane: number;
  x: number;
  y: number;
};
type GitGraphVisualPath = {
  id: string;
  lane: number;
  colorLane: number;
  kind: "main" | "branch";
  d: string;
};
type GitGraphVisualModel = {
  width: number;
  height: number;
  commits: GitGraphVisualCommit[];
  paths: GitGraphVisualPath[];
};
type GitGraphVisualOptions = {
  expandedHeightsByHash?: Record<string, number>;
  rowHeight?: number;
};

const GIT_GRAPH_SPINE_X = 18;
const GIT_GRAPH_LANE_WIDTH = 23;
const GIT_GRAPH_COMMIT_ROW_HEIGHT = 42;
const GIT_COMMIT_FILE_ROW_HEIGHT = 28;
const GIT_COMMIT_FILES_STATE_HEIGHT = 34;
const GIT_COMMIT_FILES_BLOCK_MARGIN_BOTTOM = 6;
import { useI18n } from "../i18n/react";
import { workspaceText } from "../i18n/catalogs/workspace";
import { initText } from "../i18n/catalogs/initContext";
import { filesText } from "../i18n/catalogs/files";
import { Badge, Button } from "./ui";
import type { ContextUsageAnalysis } from "../lib/contextUsage";
import {
  formatGoalActionProgress,
  formatGoalStatus,
  getGoalPrimaryAction,
  type GoalActionKind,
} from "../lib/goalPresentation";
import { assertNever, displayUiError, formatTokenCount } from "../lib/shared";

function formatByteSize(bytes: number) {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  return `${value < 10 && unitIndex > 0 ? value.toFixed(1) : Math.round(value)} ${units[unitIndex]}`;
}

export function RightPanel({
  activeView,
  browserNativeOverlayActive = false,
  browserPanelResizing = false,
  browserNavigationRequest,
  onBrowserNavigationRequestHandled,
  workspaceTabsEnabled = false,
  onFocusCommandMonitor,
  onOpenWorkspaceFiles,
  onGitDiffPreviewChange,
  availableSkillCount,
  isCollapsed,
  collapseLocked = false,
  onNavigateToSymbol,
  onOpenPreviewExternally,
  onOpenPreviewInBrowser,
  onOpenUserLink,
  threads = [],
  onOpenRelatedThread,
  onRelatedThreadChange,
  onAddBrowserAnnotationToPrompt,
  onSendBrowserAnnotation,
  browserAnnotationReopenRequest,
  draftBrowserAnnotations = [],
  onOpenTreeFile,
  onOpenBrowserTabInWorkspace,
  onBrowserTabIdsChange,
  onOpenTerminalTabInWorkspace,
  onOpenWorkspaceObject,
  onReturnWorkspaceObject,
  browserTabFocusRequest,
  terminalTabFocusRequest,
  detachedBrowserTabIds,
  detachedTerminalTabIds,
  onPreviewUpdated,
  onSetActiveView,
  onSetCollapsed,
  onSendProjectTaskMessage,
  onSetFilePanelView,
  onToggleTreeDirectory,
  onCancelGoal,
  onPauseGoal,
  onResumeGoal,
  fileTreeEntriesByPath,
  fileTreeErrorsByPath,
  fileTreeLoadingPath,
  expandedTreeDirectories,
  goal,
  goalAction,
  goalActionError,
  preview,
  previewError,
  previewLoading,
  previewRootId,
  thread,
  modelContextWindowOverride,
  todoItems,
  contextInspectorItem,
  contextInspectorRequestedItemId = null,
  contextInspectorSelectedSectionIndex = null,
  contextInspectorModes = {},
  contextInspectorLoading = false,
  onRetryContextInspector,
  onSelectContextInspectorSection,
  onUpdateContextInspectorMode,
  webRuntime = false,
  cloudThreadIds,
}: {
  activeView: RightPanelView;
  browserNativeOverlayActive?: boolean;
  browserPanelResizing?: boolean;
  browserNavigationRequest?: BrowserNavigationRequest | null;
  onBrowserNavigationRequestHandled?: (token: number) => void;
  workspaceTabsEnabled?: boolean;
  onFocusCommandMonitor?: (monitor: MonitorSummary) => void;
  onOpenWorkspaceFiles?: () => void;
  onGitDiffPreviewChange?: (state: GitDiffPreviewState) => void;
  availableSkillCount: number;
  isCollapsed: boolean;
  collapseLocked?: boolean;
  onNavigateToSymbol: (
    destination: FileLocation,
    sourceLocation: FileLocation,
  ) => void;
  onOpenPreviewExternally: () => void;
  onOpenPreviewInBrowser: () => void;
  onOpenUserLink?: OpenUserLink;
  threads?: Thread[];
  onOpenRelatedThread?: (threadId: string) => void;
  onRelatedThreadChange?: (threadId: string | null) => void;
  onAddBrowserAnnotationToPrompt?: (
    draft: BrowserAnnotationDraft,
  ) => void | Promise<void>;
  onSendBrowserAnnotation?: (draft: BrowserAnnotationDraft) => Promise<void>;
  browserAnnotationReopenRequest?: {
    annotation: BrowserAnnotationDraft;
    token: number;
  } | null;
  draftBrowserAnnotations?: BrowserAnnotationDraft[];
  onOpenTreeFile: (path: string) => void;
  onOpenBrowserTabInWorkspace?: (tab: BrowserWorkspaceTabDescriptor) => void;
  onBrowserTabIdsChange?: (tabIds: string[]) => void;
  onOpenTerminalTabInWorkspace?: (
    tab: Extract<WorkspaceObjectDragPayload, { kind: "terminal" }>,
  ) => void;
  onOpenWorkspaceObject?: (kind: WorkspaceOpenableRightPanelObject) => void;
  onReturnWorkspaceObject?: (
    payload: NonNullable<ReturnType<typeof readWorkspaceObjectDragData>>,
  ) => void;
  browserTabFocusRequest?: { tabId: string; token: number } | null;
  terminalTabFocusRequest?: { tabId: string; token: number } | null;
  detachedBrowserTabIds?: string[];
  detachedTerminalTabIds?: string[];
  onPreviewUpdated: (preview: FilePreview, rootId: string | null) => void;
  onSetActiveView: (value: RightPanelView) => void;
  onSetCollapsed: (value: boolean) => void;
  onSendProjectTaskMessage?: (text: string) => Promise<void>;
  onSetFilePanelView: (value: FilePanelView) => void;
  onToggleTreeDirectory: (path: string) => void;
  onCancelGoal: () => void;
  onPauseGoal: () => void;
  onResumeGoal: () => void;
  fileTreeEntriesByPath: Record<string, FileTreeEntry[]>;
  fileTreeErrorsByPath: Record<string, string>;
  fileTreeLoadingPath: string | null;
  expandedTreeDirectories: string[];
  goal: ThreadGoal | null;
  goalAction: GoalActionKind | null;
  goalActionError: string | null;
  preview: FilePreview | null;
  previewError: string | null;
  previewLoading: boolean;
  previewRootId: string | null;
  thread: Thread | null;
  modelContextWindowOverride?: number | null;
  todoItems: TodoCardItem[];
  contextInspectorItem?: InjectedContextItem | null;
  contextInspectorRequestedItemId?: string | null;
  contextInspectorSelectedSectionIndex?: number | null;
  contextInspectorModes?: Record<string, ContextInspectorMode>;
  contextInspectorLoading?: boolean;
  onRetryContextInspector?: () => void;
  onSelectContextInspectorSection?: (sectionIndex: number | null) => void;
  onUpdateContextInspectorMode?: (
    sectionKey: string,
    mode: ContextInspectorMode,
  ) => void;
  /// The browser client has no local workspace (no git/browser/terminal/file
  /// preview bridge), so its rail only offers the cloud-backed Thread analysis
  /// and Init Context views.
  webRuntime?: boolean;
  /// Cloud thread ids (owned by App's cloud agent snapshot). A cloud thread's
  /// task board lives on the control service and is scoped by its instance
  /// path (`/qs_bot`), not by a local cwd (which is empty in the web client).
  cloudThreadIds?: ReadonlySet<string>;
}) {
  const { t } = useI18n("workspace");
  const gitController = useGitSnapshotController({ cwd: thread?.cwd ?? null });
  // The App folds the panel itself (including the Config-tab lock), so this
  // component only renders the fold it receives. `collapseLocked` stays a
  // rail-interaction lock and no longer folds the panel a second time.
  const effectiveCollapsed = isCollapsed;
  // Live Commands only lists running commands older than the exec_command wait
  // window, so the panel ticks a clock while a young command is still running
  // in the Thread analysis view. Without one the analysis keeps using its own
  // fresh `now` (so the schedule agenda is unaffected).
  const liveCommandClockEnabled =
    activeView === "skills" &&
    !effectiveCollapsed &&
    hasYoungRunningCommandExecution(thread, Date.now());
  const liveCommandNowMs = useLiveCommandNowMs(liveCommandClockEnabled);
  const threadAnalysis = useMemo(
    () =>
      buildThreadAnalysis(
        thread,
        availableSkillCount,
        modelContextWindowOverride,
        liveCommandClockEnabled ? { now: liveCommandNowMs } : undefined,
      ),
    [
      thread,
      availableSkillCount,
      modelContextWindowOverride,
      liveCommandClockEnabled,
      liveCommandNowMs,
    ],
  );
  const { contextUsage } = threadAnalysis;
  // The task board and the task list share one scope: the agent path wins so a
  // sub-agent shows its parent project's tasks, and a chat thread has none.
  // Cloud threads keep their board on the control service and address it by
  // the instance path (`/qs_bot`), which is also their agentPath; their cwd is
  // empty in the web client. Local threads keep the local IPC board and are
  // hidden in the web runtime.
  const threadIsCloud = Boolean(
    thread?.id && cloudThreadIds?.has(thread.id),
  );
  const threadProjectTaskCwd =
    thread && (threadIsCloud || (!webRuntime && !isChatCompatCwd(thread.cwd)))
      ? resolveProjectTaskScope(
          // `agentPath` is the client-owned identity attached by the main
          // process (server no longer sends it).
          thread.agentPath,
          threadIsCloud ? null : thread.cwd,
        )
      : null;
  // Tasks are per creating thread: a sub-agent shares its project id with the
  // root thread, so the project alone cannot tell their tasks apart. Only the
  // root thread also sees pre-scope history (tasks with no creator).
  const threadProjectTaskIsRoot = isProjectTaskRootThread(
    thread?.agentPath,
    threadProjectTaskCwd,
  );
  const [terminalCommandFocusRequest, setTerminalCommandFocusRequest] =
    useState<TerminalCommandFocusRequest | null>(null);
  const [terminalPanelFocusRequestToken, setTerminalPanelFocusRequestToken] =
    useState(0);
  const [contextTooltipVisible, setContextTooltipVisible] = useState(false);
  const initContextScrollByThreadRef = useRef<Map<string, number>>(new Map());

  const {
    clearGitDiffPreview,
    fileSourcePanelView,
    gitDiffPreview,
    openGitCommitFileDiff,
    openGitFileDiff,
  } = useGitDiffPreviewController({
    cwd: thread?.cwd ?? null,
    onGitDiffPreviewChange,
    onOpenWorkspaceFiles,
    onSetActiveView,
    onSetFilePanelView,
    preview,
    previewRootId,
    workspaceTabsEnabled,
  });

  const focusCommandMonitor = (monitor: MonitorSummary) => {
    if (collapseLocked) {
      return;
    }
    if (onFocusCommandMonitor) {
      onFocusCommandMonitor(monitor);
      return;
    }
    const target = resolveThreadAnalysisCommandFocus(thread, monitor);
    if (!target) {
      return;
    }
    setTerminalCommandFocusRequest((current) => ({
      ...target,
      token: (current?.token ?? 0) + 1,
    }));
    onSetActiveView("terminal");
    onSetCollapsed(false);
  };
  function openTreeFileFromPreview(path: string) {
    openCwdTreeFilePreview({
      clearGitDiffPreview,
      openTreeFile: onOpenTreeFile,
      path,
    });
  }

  function workspaceObjectKindForView(
    view: RightPanelView,
  ): WorkspaceOpenableRightPanelObject | null {
    if (view === "preview") {
      return preview ? "file" : null;
    }
    if (view === "browser") {
      return "browser";
    }
    if (view === "terminal") {
      return "terminal";
    }
    return null;
  }

  function handleWorkspaceObjectDragStart(
    event: DragEvent<HTMLButtonElement>,
    view: RightPanelView,
  ) {
    if (collapseLocked) {
      event.preventDefault();
      return;
    }
    const kind = workspaceObjectKindForView(view);
    if (!kind) {
      event.preventDefault();
      return;
    }
    writeWorkspaceObjectDragData(event.dataTransfer, kind);
  }

  function getReturnableWorkspaceObject(
    event: DragEvent<HTMLElement>,
    view: RightPanelView | null = null,
  ): ReturnType<typeof readWorkspaceObjectDragData> {
    const payload = readWorkspaceObjectDragData(event.dataTransfer);
    if (
      !payload ||
      (payload.kind !== "browser" && payload.kind !== "terminal")
    ) {
      return null;
    }
    if (view != null && payload.kind !== workspaceObjectKindForView(view)) {
      return null;
    }
    return payload;
  }

  function handleWorkspaceObjectReturnDragOver(
    event: DragEvent<HTMLElement>,
  ) {
    if (collapseLocked) {
      return;
    }
    if (!hasWorkspaceObjectDragData(event.dataTransfer)) {
      return;
    }
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
  }

  function handleWorkspaceObjectReturnDrop(
    event: DragEvent<HTMLElement>,
    view: RightPanelView | null,
  ) {
    if (collapseLocked) {
      return;
    }
    const payload = getReturnableWorkspaceObject(event, view);
    if (!payload) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    onSetActiveView(payload.kind === "browser" ? "browser" : "terminal");
    onSetCollapsed(false);
    onReturnWorkspaceObject?.(payload);
  }

  return (
    <aside
      className={`right-panel ${effectiveCollapsed ? "collapsed" : ""}${activeView === "context-inspector" ? " init-context-active" : ""}`}
    >
      <div className="right-panel-body">
        {!effectiveCollapsed ? (
          <div
            className="right-panel-content"
            onDragOver={(event) =>
              handleWorkspaceObjectReturnDragOver(event)
            }
            onDrop={(event) => handleWorkspaceObjectReturnDrop(event, null)}
          >
            {activeView === "context-inspector" ? (
              <ContextInspectorPanel
                threadId={thread?.id ?? null}
                scrollMemory={initContextScrollByThreadRef.current}
                item={contextInspectorItem ?? null}
                requestedItemId={contextInspectorRequestedItemId}
                selectedSectionIndex={contextInspectorSelectedSectionIndex}
                modes={contextInspectorModes}
                loading={contextInspectorLoading}
                onRetry={onRetryContextInspector}
                onSelectSection={onSelectContextInspectorSection}
                onUpdateMode={onUpdateContextInspectorMode}
              />
            ) : activeView === "skills" ? (
              <ThreadAnalysisPanel
                analysis={threadAnalysis}
                goal={goal}
                goalAction={goalAction}
                goalActionError={goalActionError}
                onFocusCommandMonitor={focusCommandMonitor}
                onCancelGoal={onCancelGoal}
                onPauseGoal={onPauseGoal}
                onResumeGoal={onResumeGoal}
                projectTaskCwd={threadProjectTaskCwd}
                projectTaskThreadId={thread?.id ?? null}
                projectTaskIsRootThread={threadProjectTaskIsRoot}
                projectTaskIsCloud={threadIsCloud}
                onSendProjectTaskMessage={onSendProjectTaskMessage}
                webRuntime={webRuntime}
              />
            ) : activeView === "git" ? (
              <GitPanel
                controller={gitController}
                onOpenCommitFileDiff={openGitCommitFileDiff}
                onOpenDiff={openGitFileDiff}
                thread={thread}
              />
            ) : activeView === "browser" ? (
              <BrowserPanel
                active
                nativeOverlayActive={browserNativeOverlayActive}
                resizing={browserPanelResizing}
                navigationRequest={browserNavigationRequest ?? null}
                onNavigationRequestHandled={onBrowserNavigationRequestHandled}
                onOpenBrowserTabInWorkspace={onOpenBrowserTabInWorkspace}
                onBrowserTabIdsChange={onBrowserTabIdsChange}
                focusBrowserTabRequest={browserTabFocusRequest}
                detachedBrowserTabIds={detachedBrowserTabIds}
                threads={threads}
                relatedThreadId={thread?.id ?? null}
                onOpenRelatedThread={onOpenRelatedThread}
                onRelatedThreadChange={onRelatedThreadChange}
                onAddBrowserAnnotationToPrompt={onAddBrowserAnnotationToPrompt}
                onSendBrowserAnnotation={onSendBrowserAnnotation}
                reopenAnnotationRequest={browserAnnotationReopenRequest}
                draftBrowserAnnotations={draftBrowserAnnotations}
              />
            ) : activeView === "terminal" ? (
              <TerminalPanel
                thread={thread}
                focusCommandRequest={terminalCommandFocusRequest}
                focusPanelRequestToken={terminalPanelFocusRequestToken}
                onOpenTerminalTabInWorkspace={onOpenTerminalTabInWorkspace}
                focusTerminalTabRequest={terminalTabFocusRequest}
                detachedTerminalTabIds={detachedTerminalTabIds}
              />
            ) : (
              <FilePreviewPanel
                expandedTreeDirectories={expandedTreeDirectories}
                filePanelView={fileSourcePanelView}
                fileTreeEntriesByPath={fileTreeEntriesByPath}
                fileTreeErrorsByPath={fileTreeErrorsByPath}
                fileTreeLoadingPath={fileTreeLoadingPath}
                onNavigateToSymbol={onNavigateToSymbol}
                onOpenPreviewExternally={onOpenPreviewExternally}
                onOpenPreviewInBrowser={onOpenPreviewInBrowser}
                onOpenUserLink={onOpenUserLink}
                gitDiffPreview={
                  workspaceTabsEnabled ? null : gitDiffPreview.diff
                }
                gitDiffPreviewError={
                  workspaceTabsEnabled ? null : gitDiffPreview.error
                }
                gitDiffPreviewLoading={
                  workspaceTabsEnabled ? false : gitDiffPreview.loading
                }
                onOpenTreeFile={openTreeFileFromPreview}
                onPreviewUpdated={onPreviewUpdated}
                onToggleTreeDirectory={onToggleTreeDirectory}
                preview={preview}
                previewError={previewError}
                previewLoading={previewLoading}
                previewRootId={previewRootId}
                thread={thread}
              />
            )}
          </div>
        ) : null}

        <nav className="panel-rail" aria-label={t("views")}>
          {(
            [
              {
                view: "skills",
                label: t("analysis"),
                icon: <GearIcon />,
              },
              {
                view: "context-inspector",
                label: t("init"),
                icon: <InitContextIcon />,
              },
              {
                view: "preview",
                label: t("preview"),
                icon: <DocumentIcon />,
              },
              {
                view: "git",
                label: t("gitChanges"),
                icon: <BranchIcon />,
              },
              {
                view: "browser",
                label: t("browser"),
                icon: <BrowserIcon />,
              },
              {
                view: "terminal",
                label: t("terminal"),
                icon: <TerminalIcon />,
              },
            ] satisfies Array<{
              view: RightPanelView;
              label: string;
              icon: ReactNode;
            }>
          )
            .filter((item) =>
              isRightPanelViewAvailable(item.view, webRuntime),
            )
            .map((item) => (
            <button
              key={item.view}
              type="button"
              disabled={collapseLocked}
              draggable={!collapseLocked && workspaceObjectKindForView(item.view) != null}
              className={`panel-rail-button ${
                item.view === activeView ? "active" : ""
              }`}
              aria-label={item.label}
              aria-current={item.view === activeView ? "page" : undefined}
              onMouseEnter={() => { if (item.view === "context-inspector") setContextTooltipVisible(true); }}
              onMouseLeave={() => setContextTooltipVisible(false)}
              onFocus={() => { if (item.view === "context-inspector") setContextTooltipVisible(true); }}
              onBlur={() => setContextTooltipVisible(false)}
              onKeyDown={(event) => { if (event.key === "Escape") setContextTooltipVisible(false); }}
              onDoubleClick={() => {
                if (collapseLocked) {
                  return;
                }
                const kind = workspaceObjectKindForView(item.view);
                if (kind) {
                  onOpenWorkspaceObject?.(kind);
                }
              }}
              onDragStart={(event) =>
                handleWorkspaceObjectDragStart(event, item.view)
              }
              onDragOver={(event) =>
                handleWorkspaceObjectReturnDragOver(event)
              }
              onDrop={(event) =>
                handleWorkspaceObjectReturnDrop(event, item.view)
              }
              onClick={() => {
                if (collapseLocked) {
                  return;
                }
                const next = resolveRightPanelTabClick({
                  activeView,
                  clickedView: item.view,
                  isCollapsed: effectiveCollapsed,
                });
                if (item.view === "terminal") {
                  setTerminalPanelFocusRequestToken((current) => current + 1);
                }
                onSetActiveView(next.nextView);
                onSetCollapsed(next.nextCollapsed);
              }}
            >
              <span className="panel-rail-icon">{item.icon}</span>
              {item.view === "context-inspector" && contextTooltipVisible ? (
                <span role="tooltip" className="init-context-tooltip">{t("init")}</span>
              ) : null}
            </button>
          ))}
        </nav>
      </div>
    </aside>
  );
}

function ThreadAnalysisPanel({
  analysis,
  goal,
  goalAction,
  goalActionError,
  onFocusCommandMonitor,
  onCancelGoal,
  onPauseGoal,
  onResumeGoal,
  projectTaskCwd,
  projectTaskThreadId,
  projectTaskIsRootThread,
  projectTaskIsCloud = false,
  onSendProjectTaskMessage,
  webRuntime = false,
}: {
  analysis: ThreadAnalysis;
  goal: ThreadGoal | null;
  goalAction: GoalActionKind | null;
  goalActionError: string | null;
  onFocusCommandMonitor: (monitor: MonitorSummary) => void;
  onCancelGoal: () => void;
  onPauseGoal: () => void;
  onResumeGoal: () => void;
  projectTaskCwd: string | null;
  projectTaskThreadId: string | null;
  projectTaskIsRootThread: boolean;
  /// Cloud threads read their task board from the control service.
  projectTaskIsCloud?: boolean;
  onSendProjectTaskMessage?: (text: string) => Promise<void>;
  /// The web client cannot open the local terminal or read local project task
  /// storage; the analysis keeps its read-only cloud facts instead.
  webRuntime?: boolean;
}) {
  const t = workspaceText();
  const { contextUsage, monitors, runtime } = analysis;
  const displayedMonitorSections = monitors.sections;
  const displayedMonitorCount = displayedMonitorSections.reduce(
    (count, section) => count + section.monitors.length,
    0,
  );
  const displayedEventCount = displayedMonitorSections.reduce(
    (count, section) =>
      count +
      section.monitors.reduce(
        (sectionCount, monitor) => sectionCount + monitor.eventCount,
        0,
      ),
    0,
  );

  // Expansion state is panel-local: it resets whenever the selected thread
  // changes, and is kept while the panel stays mounted for that thread.
  const [expandedGoalThreadId, setExpandedGoalThreadId] = useState<
    string | null
  >(null);
  const [expandedContextThreadId, setExpandedContextThreadId] = useState<
    string | null
  >(null);
  const goalExpanded =
    projectTaskThreadId != null && expandedGoalThreadId === projectTaskThreadId;
  const contextExpanded =
    projectTaskThreadId != null &&
    expandedContextThreadId === projectTaskThreadId;

  return (
    <div className="skills-panel context-usage-panel ta">
      <header className="ta__head">
        <h2 className="ta__title">{t("analysis")}</h2>
        <span className="ta__meta">
          {t("lifetime", { duration: runtime.lifetimeLabel, count: runtime.compactionCount })}
        </span>
      </header>

      <div className="ta__scroll">
        <GoalDetailPanel
          expanded={goalExpanded}
          goal={goal}
          action={goalAction}
          actionError={goalActionError}
          onCancel={onCancelGoal}
          onPause={onPauseGoal}
          onResume={onResumeGoal}
          onToggleExpanded={() =>
            setExpandedGoalThreadId(goalExpanded ? null : projectTaskThreadId)
          }
        />

        <ContextUsageSection
          contextUsage={contextUsage}
          expanded={contextExpanded}
          onToggleExpanded={() =>
            setExpandedContextThreadId(
              contextExpanded ? null : projectTaskThreadId,
            )
          }
        />

        <ProjectTaskListSection
          cwd={projectTaskCwd}
          threadId={projectTaskThreadId}
          isRootThread={projectTaskIsRootThread}
          cloud={projectTaskIsCloud}
          active
          onSendTaskMessage={onSendProjectTaskMessage}
        />

        <section className="ta__sec ta__sec-monitors" aria-label={t("monitors")}>
          <div className="ta__sec-head">
            <h3 className="ta__sec-title">{t("monitors")}</h3>
            <span className="ta__sec-metric">
              {t("monitorCount", { items: t("items", { count: displayedMonitorCount }), events: t("events", { count: displayedEventCount }) })}
            </span>
          </div>

          <div className="ta__mon">
            {displayedMonitorSections.map((section) => (
              <div key={section.kind} className="ta__mon-group">
                <div className="ta__mon-group-title">
                  <span className={`ta__mon-dot ${section.kind}`} aria-hidden="true" />
                  <span>{section.title}</span>
                </div>
                {section.monitors.length > 0 ? (
                  <div className="ta__mon-list">
                    {section.monitors.map((monitor) =>
                      monitor.kind === "command" && !webRuntime ? (
                        <button
                          key={monitor.id}
                          type="button"
                          className="ta__mon-row clickable"
                          aria-label={t("openMonitor", { label: monitor.label })}
                          onClick={() => onFocusCommandMonitor(monitor)}
                        >
                          <MonitorRowContent monitor={monitor} />
                        </button>
                      ) : (
                        <article key={monitor.id} className="ta__mon-row">
                          <MonitorRowContent monitor={monitor} />
                        </article>
                      ),
                    )}
                  </div>
                ) : (
                  <p className="ta__empty">{section.emptyLabel}</p>
                )}
              </div>
            ))}
          </div>
        </section>

        <section className="ta__sec ta__sec-skills" aria-label={t("skills")}>
          <div className="ta__sec-head">
            <h3 className="ta__sec-title">{t("skills")}</h3>
            <span className="ta__sec-metric">
              {contextUsage.loadedSkills} / {contextUsage.totalSkills}
            </span>
          </div>

          {contextUsage.loadedConcreteSkills.length > 0 ? (
            <div className="ta__skill">
              {contextUsage.loadedConcreteSkills.map((skill) => (
                <article
                  key={`${skill.kind}:${skill.path}:${skill.name}`}
                  className="ta__skill-row"
                >
                  <span className="ta__skill-name" title={skill.name}>
                    {skill.name}
                  </span>
                  <SkillLoadBadge skill={skill} />
                </article>
              ))}
            </div>
          ) : (
            <p className="ta__empty">{t("noSkills")}</p>
          )}
        </section>
        <ScheduleAgenda
          groups={monitors.scheduleAgenda}
          threadId={projectTaskThreadId}
        />
      </div>
    </div>
  );
}

const CONTEXT_TOP_CATEGORY_COUNT = 4;

/**
 * Context window section: big percent, segmented bar (category shares from
 * `sharePercent`, colours from the `--ctx-*` tokens), auto-compact marker, and
 * a Top-4 summary that expands in place to every category (original order).
 */
export function ContextUsageSection({
  contextUsage,
  expanded,
  onToggleExpanded,
}: {
  contextUsage: ContextUsageAnalysis;
  expanded: boolean;
  onToggleExpanded: () => void;
}) {
  const t = workspaceText();
  const detailId = useId();
  const hasBudget = contextUsage.hasBudgetData;
  const categories = contextUsage.categories;
  const topCategories = categories.slice(0, CONTEXT_TOP_CATEGORY_COUNT);
  const markerPercent = contextCompactMarkerPercent(contextUsage);
  const percentLabel = hasBudget
    ? `${contextUsage.budgetUsedPercent}%`
    : "—";

  return (
    <section className="ta__sec ta__sec-context" aria-label={t("context")}>
      <div className="ta__sec-head">
        <h3 className="ta__sec-title">{t("context")}</h3>
        <span className="ta__sec-metric">
          {hasBudget
            ? `${formatTokenCount(contextUsage.usedTokens)} / ${formatTokenCount(contextUsage.contextWindowTokens)}`
            : t("waitingUsage")}
        </span>
      </div>
      <p className="ta__ctx-value">{percentLabel}</p>
      {hasBudget ? (
        <>
          <div className="ta__ctx-track">
            <div className="ta__ctx-bar" aria-hidden="true">
              {categories.map((category) => (
                <span
                  key={category.id}
                  className="ta__ctx-seg"
                  style={{
                    width: `${clampPercent(category.sharePercent)}%`,
                    background: contextCategoryColor(category.id),
                  }}
                />
              ))}
            </div>
            {markerPercent != null ? (
              <span
                className="ta__ctx-marker"
                style={{ left: `${markerPercent}%` }}
                aria-hidden="true"
              />
            ) : null}
          </div>
          <div className="ta__ctx-threshold">
            <span>
              {contextUsage.compactTriggerTokens != null
                ? t("compactAt", { tokens: formatTokenCount(contextUsage.compactTriggerTokens) })
                : ""}
            </span>
            {markerPercent != null ? (
              <span>{Math.round(markerPercent)}%</span>
            ) : null}
          </div>
          {topCategories.length > 0 ? (
            <div className="ta__ctx-top">
              {topCategories.map((category) => (
                <span key={category.id} className="ta__ctx-top-item">
                  <span
                    className="ta__ctx-swatch"
                    style={{ background: contextCategoryColor(category.id) }}
                    aria-hidden="true"
                  />
                  <span>{category.label}</span>
                  <span className="ta__ctx-top-value">
                    {category.sharePercent}%
                  </span>
                </span>
              ))}
            </div>
          ) : null}
          {categories.length > 0 ? (
            <>
              <button
                type="button"
                className="ta__link"
                aria-expanded={expanded}
                aria-controls={detailId}
                onClick={onToggleExpanded}
              >
                <span className="ta__link-chevron" aria-hidden="true" />
                {expanded
                  ? t("hideContextBreakdown")
                  : t("showAllCategories", { count: categories.length })}
              </button>
              {expanded ? (
                <div id={detailId} className="ta__ctx-detail">
                  {categories.map((category) => (
                    <span key={category.id} className="ta__ctx-detail-row">
                      <span
                        className="ta__ctx-swatch"
                        style={{ background: contextCategoryColor(category.id) }}
                        aria-hidden="true"
                      />
                      <span className="ta__ctx-detail-label" title={category.label}>
                        {category.label}
                      </span>
                      <span className="ta__ctx-detail-value">
                        {category.sharePercent}%
                      </span>
                    </span>
                  ))}
                </div>
              ) : null}
            </>
          ) : null}
        </>
      ) : (
        <p className="ta__empty">{t("waitingUsageDetail")}</p>
      )}
    </section>
  );
}

function clampPercent(value: number) {
  if (!Number.isFinite(value)) {
    return 0;
  }
  return Math.max(0, Math.min(100, value));
}

function contextCompactMarkerPercent(contextUsage: ContextUsageAnalysis) {
  const trigger = contextUsage.compactTriggerTokens;
  const window = contextUsage.contextWindowTokens;
  if (
    trigger == null ||
    window == null ||
    !Number.isFinite(trigger) ||
    !Number.isFinite(window) ||
    window <= 0
  ) {
    return null;
  }
  return clampPercent((trigger / window) * 100);
}

const CONTEXT_CATEGORY_COLORS: Record<string, string> = {
  compact: "var(--ctx-compact)",
  skillsMetadata: "var(--ctx-skills-metadata)",
  concreteSkills: "var(--ctx-concrete-skills)",
  toolsMetadata: "var(--ctx-tools-metadata)",
  toolCalls: "var(--ctx-tool-calls)",
  fileWrites: "var(--ctx-file-writes)",
  fileReads: "var(--ctx-file-reads)",
  commands: "var(--ctx-commands)",
  interAgent: "var(--ctx-inter-agent)",
  searchMedia: "var(--ctx-search-media)",
  otherTools: "var(--ctx-other-tools)",
  userMessages: "var(--ctx-user-messages)",
  llmMessages: "var(--ctx-llm-messages)",
  reasoning: "var(--ctx-reasoning)",
};

function contextCategoryColor(categoryId: string) {
  return CONTEXT_CATEGORY_COLORS[categoryId] ?? "var(--ctx-other-tools)";
}

function initContextSectionTypeLabel(type: string): string {
  const t = initText();
  // `agents` (Agent types) was removed from the protocol; legacy rollouts that
  // still carry it are dropped from the Init Context view, and if one reaches
  // a label lookup it falls back to the neutral context label.
  if (type === "agents") {
    return t("context");
  }
  return (t as (key: string) => string)(type);
}

function contextSectionLabel(
  section: InjectedContextItem["sections"][number],
  index: number,
  structured: ReturnType<typeof buildContextSectionPresentation>["structured"],
) {
  const t = initText();
  return structured ? initContextSectionTypeLabel(structured.type) : section.label.trim() || t("section", { index: index + 1 });
}

function ContextInspectorHeader({ title }: { title: string }) {
  return (
    <header className="panel-content-header context-inspector-header">
      <div className="panel-content-copy">
        <h2 id="context-inspector-title" tabIndex={-1}>
          {title}
        </h2>
      </div>
    </header>
  );
}

export function ContextInspector({
  item,
  modes = {},
  selectedSectionIndex,
  showHeader = true,
  onSelectSection,
  onUpdateMode,
}: {
  item: InjectedContextItem;
  modes?: Record<string, ContextInspectorMode>;
  selectedSectionIndex: number | null;
  showHeader?: boolean;
  onSelectSection?: (sectionIndex: number | null) => void;
  onUpdateMode?: (sectionKey: string, mode: ContextInspectorMode) => void;
}) {
  const { t } = useI18n("initContext");
  // Removed sections (legacy Agent types) never reach the tab strip or overview.
  item = withVisibleInitContextSections(item);
  const inspectorRef = useRef<HTMLDivElement | null>(null);
  const tabListRef = useRef<HTMLDivElement | null>(null);
  const previousSectionIndex = useRef(selectedSectionIndex);
  const [uiState, dispatchUi] = useReducer(
    reduceContextInspectorUiState,
    item.id,
    initialContextInspectorUiState,
  );
  useEffect(() => {
    dispatchUi({ type: "resetItem", itemId: item.id });
  }, [item.id]);
  const effectiveUiState =
    uiState.itemId === item.id
      ? { ...uiState, modes: { ...uiState.modes, ...modes } }
      : initialContextInspectorUiState(item.id);
  const selectedSection =
    selectedSectionIndex == null
      ? null
      : (item.sections[selectedSectionIndex] ?? null);
  const selectedPresentation = selectedSection
    ? buildContextSectionPresentation(selectedSection.structured, selectedSection.text, selectedSection.kind)
    : null;
  const dismissedSelection = useRef(false);
  useEffect(() => {
    if (selectedSectionIndex != null) {
      dismissedSelection.current = false;
      return;
    }
    if (dismissedSelection.current || item.sections.length === 0) return;
    // Open on the first section so the panel never shows an empty body.
    onSelectSection?.(0);
  }, [item.id, item.sections.length, selectedSectionIndex]);
  useEffect(() => {
    const changed = previousSectionIndex.current !== selectedSectionIndex;
    previousSectionIndex.current = selectedSectionIndex;
    if (changed && selectedSectionIndex != null) {
      const scroll = inspectorRef.current?.closest(".context-inspector-route-scroll")
        ?? inspectorRef.current?.querySelector(".context-inspector-scroll");
      if (scroll) scroll.scrollTop = 0;
      inspectorRef.current
        ?.querySelector<HTMLElement>(".context-inspector-semantic h3")
        ?.focus({ preventScroll: true });
    }
  }, [item.id, selectedSectionIndex]);

  const presentations = item.sections.map((section) =>
    buildContextSectionPresentation(section.structured, section.text, section.kind),
  );
  const baseLabels = item.sections.map((section, index) =>
    contextSectionLabel(section, index, presentations[index].structured),
  );
  const labelCounts = new Map<string, number>();
  for (const label of baseLabels) labelCounts.set(label, (labelCounts.get(label) ?? 0) + 1);
  const tabs: ContextInspectorTab[] = item.sections.map((section, index) => ({
    index,
    // Repeated kinds stay distinguishable by their captured section label.
    label: (labelCounts.get(baseLabels[index]) ?? 0) > 1 && section.label.trim()
      ? section.label.trim()
      : baseLabels[index],
    size: formatByteSize(new TextEncoder().encode(section.text).byteLength),
    kind: presentations[index].kind,
  }));
  const pendingTabFocus = useRef<number | null>(null);
  function focusTab(index: number | null) {
    if (index == null) return;
    tabListRef.current
      ?.querySelectorAll<HTMLButtonElement>(".context-inspector-tab")
      ?.[index]?.focus({ preventScroll: true });
  }
  function moveTab(current: number, delta: number | "first" | "last") {
    if (tabs.length === 0) return;
    const next = delta === "first" ? 0
      : delta === "last" ? tabs.length - 1
        : Math.min(tabs.length - 1, Math.max(0, current + delta));
    pendingTabFocus.current = next;
    onSelectSection?.(next);
  }
  useEffect(() => {
    if (pendingTabFocus.current == null) return;
    const index = pendingTabFocus.current;
    pendingTabFocus.current = null;
    focusTab(Math.min(index, tabs.length - 1));
  }, [selectedSectionIndex]);

  return (
    <div
      ref={inspectorRef}
      className="skills-panel context-inspector-panel"
      onKeyDown={(event) => {
        // Escape leaves the selected section and returns focus to its tab.
        if (event.key !== "Escape" || selectedSectionIndex == null) return;
        event.preventDefault();
        event.stopPropagation();
        pendingTabFocus.current = selectedSectionIndex;
        dismissedSelection.current = true;
        onSelectSection?.(null);
      }}
    >
      {showHeader ? <ContextInspectorHeader title={t("title")} /> : null}

      <div
        className={
          showHeader
            ? "skills-scroll context-inspector-scroll"
            : "context-inspector-content"
        }
      >
        <div
          ref={tabListRef}
          className="context-inspector-tabs"
          role="tablist"
          aria-label={t("sectionSelector")}
        >
          {tabs.map((tab) => {
            const selected = selectedSectionIndex === tab.index;
            return (
              <button
                key={`${tab.label}:${tab.index}`}
                type="button"
                role="tab"
                className={`context-inspector-tab${selected ? " selected" : ""}`}
                aria-selected={selected}
                tabIndex={selected || (selectedSectionIndex == null && tab.index === 0) ? 0 : -1}
                title={tab.label}
                onClick={() => onSelectSection?.(tab.index)}
                onKeyDown={(event) => {
                  if (event.key === "ArrowRight") { event.preventDefault(); moveTab(tab.index, 1); }
                  else if (event.key === "ArrowLeft") { event.preventDefault(); moveTab(tab.index, -1); }
                  else if (event.key === "Home") { event.preventDefault(); moveTab(tab.index, "first"); }
                  else if (event.key === "End") { event.preventDefault(); moveTab(tab.index, "last"); }
                  else if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    onSelectSection?.(tab.index);
                  }
                }}
              >
                <span className={`context-section-kind ${tab.kind}`} />
                <span className="context-inspector-tab-label">{tab.label}</span>
                <span className="context-inspector-tab-size">{tab.size}</span>
              </button>
            );
          })}
        </div>

        {tabs.length === 0 ? (
          <section className="context-inspector-empty">
            <strong>{t("noSections")}</strong>
          </section>
        ) : selectedSection && selectedPresentation ? (
          <ContextInspectorSection
            index={selectedSectionIndex ?? 0}
            label={selectedSection.label}
            text={selectedSection.text}
            presentation={selectedPresentation}
            sectionKey={`${item.id}:${contextSectionStateKey(
              selectedSection,
              selectedSectionIndex ?? 0,
              selectedPresentation.kind,
            )}`}
            uiState={effectiveUiState}
            dispatchUi={dispatchUi}
            onUpdateMode={onUpdateMode}
          />
        ) : null}
      </div>
    </div>
  );
}

export function ContextInspectorPanel({
  threadId,
  scrollMemory,
  item,
  requestedItemId,
  selectedSectionIndex,
  modes = {},
  loading = false,
  onRetry,
  onSelectSection,
  onUpdateMode,
}: {
  threadId: string | null;
  scrollMemory?: Map<string, number>;
  item: InjectedContextItem | null;
  requestedItemId: string | null;
  selectedSectionIndex: number | null;
  modes?: Record<string, ContextInspectorMode>;
  loading?: boolean;
  onRetry?: () => void;
  onSelectSection?: (sectionIndex: number | null) => void;
  onUpdateMode?: (sectionKey: string, mode: ContextInspectorMode) => void;
}) {
  const { t } = useI18n("initContext");
  const scrollRef = useRef<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    if (threadId && scrollRef.current) {
      scrollRef.current.scrollTop = scrollMemory?.get(threadId) ?? 0;
    }
  }, [scrollMemory, threadId]);
  return (
    <aside
      id="context-inspector-panel"
      className="context-inspector-view"
      aria-labelledby="context-inspector-title"
      aria-busy={loading}
    >
      <div className="skills-panel context-inspector-route">
        <ContextInspectorHeader title={t("title")} />
        <div
          ref={scrollRef}
          className="skills-scroll context-inspector-route-scroll"
          onScroll={(event) => {
            if (threadId) {
              scrollMemory?.set(threadId, event.currentTarget.scrollTop);
            }
          }}
        >
          {loading ? (
            <section className="context-inspector-empty" role="status">
              <strong>{t("loading")}</strong>
            </section>
          ) : requestedItemId === null ? (
            <section className="context-inspector-empty">
              <strong>{t("noCurrent")}</strong>
            </section>
          ) : !item ? (
            <section className="context-inspector-unavailable" role="alert">
              <strong>{t("unavailable")}</strong>
              <button type="button" onClick={onRetry}>
                {t("retryThread")}
              </button>
            </section>
          ) : (
            <ContextInspector
              item={item}
              modes={modes}
              selectedSectionIndex={selectedSectionIndex}
              showHeader={false}
              onSelectSection={onSelectSection}
              onUpdateMode={onUpdateMode}
            />
          )}
        </div>
      </div>
    </aside>
  );
}

type ContextInspectorTab = {
  index: number;
  label: string;
  size: string;
  kind: ReturnType<typeof buildContextSectionPresentation>["kind"];
};

function ContextInspectorSection({
  index,
  label,
  text,
  presentation,
  sectionKey,
  uiState,
  dispatchUi,
  onUpdateMode,
}: {
  index: number;
  label: string;
  text: string;
  presentation: ReturnType<typeof buildContextSectionPresentation>;
  sectionKey: string;
  uiState: ReturnType<typeof initialContextInspectorUiState>;
  dispatchUi: React.Dispatch<
    Parameters<typeof reduceContextInspectorUiState>[1]
  >;
  onUpdateMode?: (sectionKey: string, mode: ContextInspectorMode) => void;
}) {
  const t = initText();
  const sectionRef = useRef<HTMLElement | null>(null);
  const hasStructured = presentation.availability === "structured";
  const mode = hasStructured
    ? (uiState.modes[sectionKey] ?? "structured")
    : "exact";
  const expandedKeys = [...uiState.expandedKeys].filter((key) =>
    key.startsWith(`${sectionKey}:`),
  );
  const collapseAll =
    expandedKeys.length > 0
      ? () => {
          const first = [...(sectionRef.current?.querySelectorAll<HTMLButtonElement>(
            ".context-inspector-disclosure > button",
          ) ?? [])].find((button) => expandedKeys.includes(button.dataset.disclosureKey ?? ""));
          dispatchUi({ type: "collapseSection", sectionKey });
          if (first instanceof HTMLButtonElement) first.focus();
        }
      : undefined;
  return (
    <>
      <section ref={sectionRef} className="context-inspector-semantic">
        <div className="context-section-header">
          <h3 className="sr-only" tabIndex={-1}>{presentation.structured ? initContextSectionTypeLabel(presentation.structured.type) : label.trim() || t("section", { index: index + 1 })}</h3>
          {hasStructured ? (
            <div
              className="context-inspector-mode-switch"
              role="group"
              aria-label={t("presentation")}
            >
              <button
                type="button"
                className={mode === "structured" ? "selected" : ""}
                aria-pressed={mode === "structured"}
                onClick={() => {
                  dispatchUi({ type: "setMode", sectionKey, mode: "structured" });
                  onUpdateMode?.(sectionKey, "structured");
                }}
              >
                {t("structured")}
              </button>
              <button
                type="button"
                className={mode === "exact" ? "selected" : ""}
                aria-pressed={mode === "exact"}
                onClick={() => {
                  dispatchUi({ type: "setMode", sectionKey, mode: "exact" });
                  onUpdateMode?.(sectionKey, "exact");
                }}
              >
                {t("exact")}
              </button>
            </div>
          ) : null}
          <div className="context-inspector-header-actions">
            <ContextCopyButton label={t("copyExact")} text={text} />
            {mode === "structured" && collapseAll ? (
              <button
                type="button"
                className="context-inspector-collapse context-inspector-icon-button"
                aria-label={t("collapseAll")}
                title={t("collapseAll")}
                onClick={collapseAll}
              >
                <CollapseIcon />
              </button>
            ) : null}
          </div>
        </div>
        {mode === "structured" && presentation.structured ? (
          <StructuredContextFacts
            structured={presentation.structured}
            sectionKey={sectionKey}
            expandedKeys={uiState.expandedKeys}
            onToggle={(disclosureKey) =>
              dispatchUi({ type: "toggleDisclosure", disclosureKey })
            }
          />
        ) : !hasStructured ? (
          <span className="context-inspector-tag" role="status">{t("exact")}</span>
        ) : null}
      </section>

      <section className="context-inspector-exact" hidden={mode !== "exact"}>
        <pre tabIndex={0} aria-label={t("exactText")}>{text}</pre>
      </section>
    </>
  );
}

function ContextCopyButton({ label, text }: { label: string; text: string }) {
  const t = initText();
  const [status, setStatus] = useState<"copied" | "failed" | null>(null);
  return (
    <span className="context-inspector-copy-control">
      <button
        type="button"
        className="context-inspector-icon-button"
        aria-label={label}
        title={label}
        onClick={() => {
          void copyContextText(text).then((copied) =>
            setStatus(copied ? "copied" : "failed"),
          );
        }}
      >
        {status === "copied" ? <CheckIcon /> : <CopyIcon />}
      </button>
      <span className="context-inspector-copy-status" aria-live="polite">
        {status === "copied" ? t("copied", { label }) : status === "failed" ? t("copyFailed") : ""}
      </span>
    </span>
  );
}

export async function copyContextText(
  text: string,
  writeText: (value: string) => Promise<void> = (value) =>
    navigator.clipboard.writeText(value),
): Promise<boolean> {
  try {
    await writeText(text);
    return true;
  } catch {
    return false;
  }
}

function StructuredContextFacts({
  structured,
  sectionKey,
  expandedKeys,
  onToggle,
}: {
  structured: NonNullable<
    ReturnType<typeof buildContextSectionPresentation>["structured"]
  >;
  sectionKey: string;
  expandedKeys: ReadonlySet<string>;
  onToggle: (key: string) => void;
}) {
  const t = initText();
  switch (structured.type) {
    case "permissions":
      return (
        <div className="context-inspector-status-groups">
          <SemanticGroup title={t("approval")}>
            <ContextFactList
              facts={[
                [t("approvalPolicy"), structured.approvalPolicy ?? t("unknown")],
                [t("reviewer"), structured.approvalsReviewer ??
                  (structured.approvalPolicy === "never" ? t("notApplicable") : t("unknown"))],
              ]}
            />
          </SemanticGroup>
          <SemanticGroup title={t("sandboxNetwork")}>
            <ContextFactList
              facts={[
                [t("sandboxPolicy"), structured.sandboxPolicy ?? t("unknown")],
                [t("writableRoots"), structured.sandboxPolicy === "danger-full-access"
                  && structured.writableRoots.length === 0
                  ? t("fullDisk") : structured.writableRoots],
                [t("networkAccess"), statusBadge(structured.networkAccess)],
              ]}
            />
          </SemanticGroup>
          <SemanticGroup title={t("permissionTools")}>
            <ContextFactList
              facts={[
                [t("interactiveApproval"), statusBadge(structured.execPermissionApprovals)],
                [
                  t("permissionRequests"),
                  statusBadge(structured.requestPermissionsTool),
                ],
              ]}
            />
          </SemanticGroup>
        </div>
      );
    case "apps":
      return (
        <ContextFactList
          facts={[[t("availability"), statusBadge(structured.available)]]}
        />
      );
    case "skills":
      return (
        <CollectionRenderer
          emptyCopy={t("noSkills")}
          items={structured.skills.map((skill, itemIndex) => ({
            key: `${itemIndex}`,
            title: skill.name,
            summary: skill.description,
            meta: `${skill.path} · ${skill.scope}`,
            detail: (
              <ContextFactList
                facts={[
                  [t("description"), skill.description, true],
                  [t("location"), skill.path],
                  [t("scope"), skill.scope],
                ]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="skills"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
          footer={
            <ContextFactList
              facts={[
                [t("total"), structured.totalCount],
                [t("omitted"), structured.omittedCount],
                [t("rootAliases"), structured.rootAliases],
                [
                  t("truncatedDescriptions"),
                  t("chars", { count: structured.truncatedDescriptionCount, chars: structured.truncatedDescriptionChars }),
                ],
              ]}
            />
          }
        />
      );
    case "workflows":
      return (
        <CollectionRenderer
          emptyCopy={t("noWorkflows")}
          items={structured.workflows.map((workflow, itemIndex) => ({
            key: workflow.id || `${itemIndex}`,
            title: workflow.name,
            summary: workflow.description,
            meta: workflow.source,
            detail: (
              <ContextFactList
                facts={[
                  [t("description"), workflow.description, true],
                  [t("id"), workflow.id],
                  [t("source"), workflow.source],
                  [t("whenToUse"), workflow.whenToUse],
                ]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="workflows"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
          footer={<span>{t("omittedCount", { count: structured.omittedCount })}</span>}
        />
      );
    case "agentRole": {
      // Role facts come from the thread's role.md; name, description, and path
      // are optional, and legacy `source` is intentionally not shown.
      const role = initContextAgentRoleFields(structured);
      const facts: Array<[string, ReactNode, boolean?]> = [];
      if (role.name) {
        facts.push([t("role"), role.name]);
      }
      if (role.description) {
        facts.push([t("description"), role.description, true]);
      }
      if (role.roleFilePath) {
        facts.push([t("roleFile"), role.roleFilePath]);
      }
      return (
        <>
          {facts.length > 0 ? (
            <ContextFactList facts={facts} />
          ) : (
            <TypedEmpty copy={t("noDescription")} />
          )}
        </>
      );
    }
    case "environment":
      return (
        <div className="context-inspector-status-groups">
          <div>
            <ContextFactList
              facts={[
                [t("currentDate"), structured.currentDate ?? t("unknown")],
                [t("timezone"), structured.timezone ?? t("unknown")],
              ]}
            />
          </div>
          {structured.environments.map((environment, environmentIndex) => (
            <SemanticGroup
              key={`${environment.id}:${environmentIndex}`}
              title={environment.id ?? t("environmentIndex", { index: environmentIndex + 1 })}
            >
              <ContextFactList
                facts={[
                  [t("workingDirectory"), environment.cwd],
                  [t("shell"), environment.shell],
                ]}
              />
            </SemanticGroup>
          ))}
          {structured.network ? (
            <SemanticGroup title={t("networkPolicy")}>
              <ContextFactList
                facts={[
                  [t("allowedDomains"), structured.network.allowedDomains],
                  [t("deniedDomains"), structured.network.deniedDomains],
                ]}
              />
            </SemanticGroup>
          ) : null}
        </div>
      );
    case "runtimeActivity":
      return (
        <div className="context-inspector-status-groups">
          <SemanticGroup
            title={t("commands")}
          >
            {structured.runningCommands.length > 0 ? (
              <CollectionRenderer
                emptyCopy={t("noCommands")}
                items={structured.runningCommands.map((command) => ({
                  key: String(command.commandId),
                  title: t("command", { id: command.commandId }),
                  summary: command.label,
                  meta: command.callId,
                  detail: (
                    <ContextFactList
                      facts={[
                        [t("label"), command.label],
                        [t("callId"), command.callId],
                        ["TTY", yesNo(command.tty)],
                        [t("notify"), command.notifyOn],
                        [t("latestOutput"), command.latestOutputTail ?? t("none")],
                        [t("outputTruncated"), yesNo(command.outputTruncated)],
                      ]}
                    />
                  ),
                }))}
                sectionKey={sectionKey}
                rendererKind="runtime-command"
                expandedKeys={expandedKeys}
                onToggle={onToggle}
              />
            ) : (
              <TypedEmpty copy={t("noCommands")} />
            )}
          </SemanticGroup>
          <ContextFactList facts={[
            [t("pendingSources"), structured.pendingPollEventSourceCount],
            [t("pendingItems"), structured.pendingPollEventItemCount],
            [t("activeSubscriptions"), structured.activeSubscriptionCount],
          ]} />
        </div>
      );
    case "mcpServers":
      return (
        <CollectionRenderer
          emptyCopy={t("noMcpServers")}
          items={structured.servers.map((server, itemIndex) => ({
            key: `${itemIndex}`,
            title: server.name,
            summary: server.instructions,
            detail: (
              <ContextFactList
                facts={[[t("instructions"), server.instructions, true]]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="mcpServers"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
        />
      );
    case "tools":
      return (
        <div className="context-inspector-tool-groups">
          {structured.tools.length === 0 ? (
            <TypedEmpty copy={t("noTools")} />
          ) : (
            toolGroups(structured.tools).map(([namespace, tools]) => (
                <CollectionRenderer
                  key={namespace}
                  emptyCopy={t("noTools")}
                  items={tools.map(({ tool, index }) => ({
                    key: tool.name ?? `${index}`,
                    title: canonicalToolName(tool),
                    summary:
                      tool.description?.trim() || t("noDescription"),
                    meta: toolSchemaStatus(tool.inputSchema),
                    detail: (
                      <ToolDetails
                        tool={tool}
                        toolIndex={index}
                        sectionKey={sectionKey}
                        expandedKeys={expandedKeys}
                        onToggle={onToggle}
                      />
                    ),
                  }))}
                  sectionKey={sectionKey}
                  rendererKind={`tools:${namespace}`}
                  expandedKeys={expandedKeys}
                  onToggle={onToggle}
                />
            ))
          )}
        </div>
      );
    default:
      // The client no longer renders `multiAgentContext` (agent identity is
      // client-owned and shown in the tree). Any unhandled/removed variant is
      // treated like an unknown structured shape: fall back to exact text.
      return <TypedEmpty copy={t("exact")} />;
  }
}

type CollectionItem = {
  key: string;
  title: string;
  summary: string;
  meta?: string;
  detail: ReactNode;
};

function CollectionRenderer({
  emptyCopy,
  items,
  sectionKey,
  rendererKind,
  expandedKeys,
  onToggle,
  footer,
}: {
  emptyCopy: string;
  items: CollectionItem[];
  sectionKey: string;
  rendererKind: string;
  expandedKeys: ReadonlySet<string>;
  onToggle: (key: string) => void;
  footer?: ReactNode;
}) {
  return (
    <div className="context-inspector-collection">
      {items.length === 0 ? <TypedEmpty copy={emptyCopy} /> : null}
      {items.map((item, index) => {
        const disclosureKey = `${sectionKey}:${rendererKind}:${index}:${item.key}:item`;
        const expanded = expandedKeys.has(disclosureKey);
        const panelId = contextDisclosureId(disclosureKey, index);
        return (
          <article
            key={`${item.key}:${index}`}
            className={`context-inspector-disclosure${expanded ? " expanded" : ""}`}
          >
            <button
              type="button"
              data-disclosure-key={disclosureKey}
              aria-expanded={expanded}
              aria-controls={panelId}
              onClick={() => onToggle(disclosureKey)}
            >
              <span aria-hidden="true">{expanded ? "⌄" : "›"}</span>
              <span className="context-inspector-disclosure-copy">
                <strong>{item.title}</strong>
                {!expanded ? <span>{item.summary}</span> : null}
                {!expanded && item.meta ? <small>{item.meta}</small> : null}
              </span>
            </button>
            <div id={panelId} hidden={!expanded}>
              {item.detail}
            </div>
          </article>
        );
      })}
      {footer ? <footer>{footer}</footer> : null}
    </div>
  );
}

function ToolDetails({
  tool,
  toolIndex,
  sectionKey,
  expandedKeys,
  onToggle,
}: {
  tool: Extract<
    NonNullable<
      ReturnType<typeof buildContextSectionPresentation>["structured"]
    >,
    { type: "tools" }
  >["tools"][number];
  toolIndex: number;
  sectionKey: string;
  expandedKeys: ReadonlySet<string>;
  onToggle: (key: string) => void;
}) {
  const t = initText();
  return (
    <div className="context-inspector-tool-details">
      <p className="context-inspector-description">{tool.description ?? t("unavailableValue")}</p>
      <NestedDisclosure
        title={t("inputSchema")}
        summary={toolSchemaStatus(tool.inputSchema)}
        disclosureKey={`${sectionKey}:tools:${toolIndex}:schema`}
        expandedKeys={expandedKeys}
        onToggle={onToggle}
      >
        {tool.inputSchema.status === "complete" ? (
          <JsonSchemaViewer schema={tool.inputSchema.schema} />
        ) : (
          <TypedEmpty copy={toolSchemaStatus(tool.inputSchema)} />
        )}
      </NestedDisclosure>
      <NestedDisclosure
        title={t("rawProviderJson")}
        summary={t("exactAudit")}
        disclosureKey={`${sectionKey}:tools:${toolIndex}:raw`}
        expandedKeys={expandedKeys}
        onToggle={onToggle}
      >
        <pre>{JSON.stringify(tool.auditJson, null, 2)}</pre>
      </NestedDisclosure>
    </div>
  );
}

type StructuredTool = Extract<
  NonNullable<ReturnType<typeof buildContextSectionPresentation>["structured"]>,
  { type: "tools" }
>["tools"][number];

function toolGroups(
  tools: StructuredTool[],
): Array<[string, Array<{ tool: StructuredTool; index: number }>]> {
  const groups = new Map<
    string,
    Array<{ tool: StructuredTool; index: number }>
  >();
  tools.forEach((tool, index) => {
    const namespace = tool.namespace?.trim() || "Unavailable namespace";
    const group = groups.get(namespace) ?? [];
    group.push({ tool, index });
    groups.set(namespace, group);
  });
  return [...groups.entries()].sort(([left], [right]) =>
    left.localeCompare(right),
  );
}

function canonicalToolName(tool: StructuredTool) {
  const namespace = tool.namespace?.trim();
  const name = tool.name?.trim();
  if (!name) return initText()("unavailableToolName");
  return namespace ? `${namespace}.${name}` : name;
}

function NestedDisclosure({
  title,
  summary,
  disclosureKey,
  expandedKeys,
  onToggle,
  children,
}: {
  title: string;
  summary: string;
  disclosureKey: string;
  expandedKeys: ReadonlySet<string>;
  onToggle: (key: string) => void;
  children: ReactNode;
}) {
  const expanded = expandedKeys.has(disclosureKey);
  const panelId = contextDisclosureId(disclosureKey, 0);
  return (
    <section className="context-inspector-nested-disclosure">
      <button
        type="button"
        aria-expanded={expanded}
        aria-controls={panelId}
        onClick={() => onToggle(disclosureKey)}
      >
        <strong>{title}</strong>
        <span>{summary}</span>
      </button>
      <div id={panelId} hidden={!expanded}>
        {children}
      </div>
    </section>
  );
}

function SemanticGroup({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <section className="context-inspector-semantic-group">
      <h4>{title}</h4>
      {children}
    </section>
  );
}

function TypedEmpty({ copy }: { copy: string }) {
  return <div className="context-inspector-typed-empty">{copy}</div>;
}

function ContextFactList({ facts }: { facts: Array<[string, ReactNode, boolean?]> }) {
  return (
    <dl className="context-inspector-facts">
      {facts.map(([label, value, hideLabel], index) => (
        <React.Fragment key={index}>
          <dt className={hideLabel ? "sr-only" : undefined}>{label}</dt>
          <dd>
            {Array.isArray(value)
              ? value.length > 0
                ? value.map((entry, entryIndex) => (
                    <span key={`${entry}:${entryIndex}`}>{entry}</span>
                  ))
                : initText()("none")
              : value}
          </dd>
        </React.Fragment>
      ))}
    </dl>
  );
}

function contextSectionStateKey(
  section: InjectedContextItem["sections"][number],
  index: number,
  rendererKind: string,
): string {
  return `${index}:${section.id ?? "section"}:${rendererKind}`;
}

function contextDisclosureId(key: string, index: number): string {
  return `context-disclosure-${key.replaceAll(/[^a-zA-Z0-9_-]/g, "-")}-${index}`;
}

function statusBadge(value: boolean): ReactNode {
  return (
    <span className={`context-status-badge ${value ? "enabled" : "disabled"}`}>
      {value ? initText()("enabled") : initText()("disabled")}
    </span>
  );
}

function toolSchemaStatus(
  schema: Extract<
    NonNullable<
      ReturnType<typeof buildContextSectionPresentation>["structured"]
    >,
    { type: "tools" }
  >["tools"][number]["inputSchema"],
): string {
  const t = initText();
  switch (schema.status) {
    case "complete":
      return t("schemaComplete", { bytes: schema.captured_bytes });
    case "omittedDueToSize":
      return t("schemaOmitted", { bytes: schema.captured_bytes, max: schema.max_bytes });
    case "unavailable":
      return t("schemaUnavailable");
    default:
      return assertNever(schema, "structured context variant");
  }
}

function yesNo(value: boolean): string {
  return value ? initText()("yes") : initText()("no");
}

function MonitorRowContent({ monitor }: { monitor: MonitorSummary }) {
  const statusText = monitor.statusLabel ?? monitor.status;
  return (
    <>
      <div className="ta__mon-main">
        <strong
          className={`ta__mon-label${monitor.kind === "command" ? " ta__mono" : ""}`}
          title={monitor.label}
        >
          {monitor.label}
        </strong>
        <span className="ta__mon-detail" title={monitor.detail}>
          {monitor.detail}
        </span>
        {shouldRenderMonitorLatestEvent(monitor) ? (
          <span className="ta__mon-event" title={monitor.latestEvent ?? undefined}>
            {monitor.latestEvent}
          </span>
        ) : null}
      </div>
      <MonitorStatusBadge monitor={monitor} label={statusText} />
    </>
  );
}

function MonitorStatusBadge({
  monitor,
  label,
}: {
  monitor: MonitorSummary;
  label: string;
}) {
  const statusClass = statusClassName(monitor.status);
  const variant =
    statusClass === "running"
      ? "ok"
      : statusClass === "evented"
        ? "accent"
        : statusClass === "failed"
          ? "danger"
          : "default";
  return (
    <span className="ta__mon-status">
      <Badge variant={variant}>{label}</Badge>
    </span>
  );
}

function ScheduleAgenda({
  groups,
  threadId,
}: {
  groups: ScheduleAgendaGroup[];
  threadId: string | null;
}) {
  const [collapsed, setCollapsed] = useState(false);
  // Switching threads returns the agenda to its default (expanded) state; the
  // toggle is remembered only while the same thread stays selected.
  useEffect(() => {
    setCollapsed(false);
  }, [threadId]);

  if (groups.length === 0) {
    return null;
  }

  return (
    <ScheduleAgendaLayout
      groups={groups}
      collapsed={collapsed}
      onToggleCollapsed={() => setCollapsed((current) => !current)}
    />
  );
}

export function ScheduleAgendaLayout({
  groups,
  collapsed,
  onToggleCollapsed,
  locale,
  timeZone,
}: {
  groups: ScheduleAgendaGroup[];
  collapsed: boolean;
  onToggleCollapsed: () => void;
  locale?: string;
  timeZone?: string;
}) {
  const { t, locale: uiLocale } = useI18n("workspace");
  if (groups.length === 0) {
    return null;
  }

  const itemCount = groups.reduce(
    (total, group) => total + group.items.length,
    0,
  );
  const groupsId = "schedule-agenda-groups";
  const presentation = buildScheduleAgendaPresentation(groups, { locale: locale ?? uiLocale, timeZone });

  return (
    <div className="schedule-agenda" aria-label={t("scheduleEvents")}>
      <button
        type="button"
        className="schedule-agenda-header"
        aria-expanded={!collapsed}
        aria-controls={groupsId}
        onClick={onToggleCollapsed}
      >
        <span className="schedule-agenda-chevron" aria-hidden="true" />
        <span className="schedule-agenda-title">{t("upcoming")}</span>
        <span className="schedule-agenda-count">
          {t("items", { count: itemCount })}
        </span>
      </button>
      <div id={groupsId} className="schedule-agenda-groups" hidden={collapsed}>
        {!collapsed ? <>
          {presentation.items.length > 0 ? <div className="schedule-agenda-timezone">
            {presentation.yearLabel} · {presentation.timeZone}
          </div> : null}
          <div className="schedule-agenda-items">
            {presentation.items.map((item) => (
              <div key={item.id} data-occurrence-id={item.id} className="schedule-agenda-row">
                <span className="schedule-agenda-label">{item.label}</span>
                <time dateTime={item.startsAt} aria-label={item.fullDateTime}>{item.shortDateTime}</time>
                <span className="schedule-agenda-rule">{item.rule}</span>
              </div>
            ))}
          </div>
        </> : null}
      </div>
    </div>
  );
}

function shouldRenderMonitorLatestEvent(monitor: MonitorSummary) {
  return monitor.kind !== "command" && Boolean(monitor.latestEvent);
}

export function GoalDetailPanel({
  action,
  actionError,
  expanded,
  goal,
  onCancel,
  onPause,
  onResume,
  onToggleExpanded,
}: {
  action: GoalActionKind | null;
  actionError: string | null;
  expanded: boolean;
  goal: ThreadGoal | null;
  onCancel: () => void;
  onPause: () => void;
  onResume: () => void;
  onToggleExpanded: () => void;
}) {
  const t = workspaceText();
  const primaryAction = getGoalPrimaryAction(goal, t);
  const objectiveId = useId();
  const statusDotClass = goal ? goalStatusDotClass(goal.status) : null;

  return (
    <section className="ta__sec ta__sec-goal" aria-label={t("goal")}>
      <div className="ta__sec-head">
        <div className="ta__goal-title">
          <h3 className="ta__sec-title">{t("goal")}</h3>
          {goal ? (
            <span className="ta__goal-status">
              {statusDotClass ? (
                <span
                  className={`ui-dot ${statusDotClass}`}
                  aria-hidden="true"
                />
              ) : null}
              {formatGoalStatus(goal.status, t)}
            </span>
          ) : null}
        </div>
        <div className="ta__goal-actions">
          {primaryAction ? (
            <Button
              size="sm"
              variant="secondary"
              disabled={!!action}
              title={primaryAction.title}
              onClick={primaryAction.kind === "pause" ? onPause : onResume}
            >
              {action === primaryAction.kind
                ? formatGoalActionProgress(action, t)
                : primaryAction.label}
            </Button>
          ) : null}
          <Button
            size="sm"
            variant="ghost"
            disabled={!goal || !!action}
            title={goal ? t("cancelGoal") : t("noActiveGoal")}
            onClick={onCancel}
          >
            {action === "clear" ? t("cancelling") : t("cancel")}
          </Button>
        </div>
      </div>
      {goal ? (
        <>
          <p
            id={objectiveId}
            className={`ta__goal-objective${expanded ? "" : " is-clamped"}`}
          >
            {goal.objective}
          </p>
          <button
            type="button"
            className="ta__link"
            aria-expanded={expanded}
            aria-controls={objectiveId}
            onClick={onToggleExpanded}
          >
            <span className="ta__link-chevron" aria-hidden="true" />
            {expanded ? t("collapseGoal") : t("expandGoal")}
          </button>
          <div className="ta__goal-metrics">
            <span>{formatGoalTokens(goal)}</span>
            <span>{formatGoalDuration(goal.timeUsedSeconds)}</span>
          </div>
        </>
      ) : (
        <p className="ta__empty">{t("noGoal")}</p>
      )}
      {actionError ? (
        <p className="ta__goal-error" role="status">
          {t("goalError", { error: actionError })}
        </p>
      ) : null}
    </section>
  );
}

function goalStatusDotClass(status: ThreadGoal["status"]) {
  switch (status) {
    case "active":
      return "ui-dot--run";
    case "paused":
      return "ui-dot--warn";
    case "budgetLimited":
      return "ui-dot--danger";
    case "complete":
      return "ui-dot--accent";
  }
}

function formatGoalTokens(goal: ThreadGoal) {
  const t = workspaceText();
  if (goal.tokenBudget && goal.tokenBudget > 0) {
    return t("goalBudget", { used: formatTokenCount(goal.tokensUsed), budget: formatTokenCount(goal.tokenBudget) });
  }
  return t("goalTokens", { used: formatTokenCount(goal.tokensUsed) });
}

function formatGoalDuration(seconds: number) {
  if (!Number.isFinite(seconds) || seconds <= 0) {
    return "0s";
  }
  if (seconds >= 3600) {
    return `${Math.floor(seconds / 3600)}h ${Math.floor((seconds % 3600) / 60)}m`;
  }
  if (seconds >= 60) {
    return `${Math.floor(seconds / 60)}m`;
  }
  return `${Math.floor(seconds)}s`;
}

function statusClassName(status: string) {
  if (status === "Event received") {
    return "evented";
  }

  return status.toLowerCase().replace(/\s+/g, "-");
}

function GitPanel({
  controller,
  onOpenCommitFileDiff,
  onOpenDiff,
  thread,
}: {
  controller: ReturnType<typeof useGitSnapshotController>;
  onOpenCommitFileDiff: (commit: GitGraphCommit, file: GitCommitFile) => void;
  onOpenDiff: (change: GitChange, mode: "staged" | "unstaged") => void;
  thread: Thread | null;
}) {
  const { t, locale } = useI18n("files");
  const gitPanelRef = useRef<HTMLDivElement | null>(null);
  const [changesCollapsed, setChangesCollapsed] = useState(false);
  const [graphPanePercent, setGraphPanePercent] = useState(66);
  const [isResizingPanes, setIsResizingPanes] = useState(false);
  const [stagedChangesCollapsed, setStagedChangesCollapsed] = useState(false);
  const [unstagedChangesCollapsed, setUnstagedChangesCollapsed] =
    useState(false);
  const graphScroll = useDragScroll<HTMLDivElement>();
  const changesScroll = useDragScroll<HTMLDivElement>();
  const {
    commitFilesByHash,
    commitFilesLoadingByHash,
    hasProjectCwd,
    loading,
    refresh,
    selectedCommitHash,
    selectedGraphRef,
    setSelectedGraphRef,
    snapshot,
    toggleSelectedCommit,
  } = controller;

  const gitPanelView = useMemo(
    () => buildGitPanelViewModel(snapshot),
    [snapshot, locale],
  );

  function updatePaneSplit(clientY: number) {
    const panel = gitPanelRef.current;
    if (!panel) {
      return;
    }
    const rect = panel.getBoundingClientRect();
    const nextPercent = ((clientY - rect.top) / Math.max(1, rect.height)) * 100;
    setGraphPanePercent(Math.min(82, Math.max(35, nextPercent)));
  }

  function handlePaneSplitterPointerDown(
    event: React.PointerEvent<HTMLDivElement>,
  ) {
    if (changesCollapsed) {
      return;
    }
    event.currentTarget.setPointerCapture(event.pointerId);
    setIsResizingPanes(true);
    updatePaneSplit(event.clientY);
    event.preventDefault();
  }

  function handlePaneSplitterPointerMove(
    event: React.PointerEvent<HTMLDivElement>,
  ) {
    if (!isResizingPanes) {
      return;
    }
    updatePaneSplit(event.clientY);
    event.preventDefault();
  }

  function handlePaneSplitterPointerEnd(
    event: React.PointerEvent<HTMLDivElement>,
  ) {
    if (
      isResizingPanes &&
      event.currentTarget.hasPointerCapture(event.pointerId)
    ) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    setIsResizingPanes(false);
  }

  function handlePaneSplitterKeyDown(
    event: React.KeyboardEvent<HTMLDivElement>,
  ) {
    if (event.key === "ArrowUp") {
      setGraphPanePercent((value) => Math.max(35, value - 4));
      event.preventDefault();
    } else if (event.key === "ArrowDown") {
      setGraphPanePercent((value) => Math.min(82, value + 4));
      event.preventDefault();
    }
  }

  return (
    <div
      ref={gitPanelRef}
      className={`preview-panel git-panel ${isResizingPanes ? "resizing-panes" : ""}`}
    >
      <section
        className={`git-section git-graph-section ${changesCollapsed ? "changes-collapsed" : ""}`}
        aria-label={t("gitGraph")}
        style={
          !changesCollapsed ? { flexBasis: `${graphPanePercent}%` } : undefined
        }
      >
        <GitSectionHeader
          graphToolbar
          count={0}
          title={t("graph")}
          trailing={
            <>
              <label className="git-ref-select-label" title={t("selectRef")}>
                <BranchIcon />
                <select
                  className="git-ref-select"
                  value={selectedGraphRef ?? ""}
                  disabled={
                    !thread || !hasProjectCwd || loading || !snapshot?.available
                  }
                  onChange={(event) => {
                    setSelectedGraphRef(event.target.value || null);
                  }}
                  aria-label={t("selectBranch")}
                  title={gitPanelView.branchLabel}
                >
                  <option value="">{t("auto")}</option>
                  {(snapshot?.refs ?? []).map((ref) => (
                    <option key={ref.name} value={ref.name}>
                      {ref.head ? "* " : ""}
                      {ref.name}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="button"
                className="git-icon-button"
                disabled={!thread || !hasProjectCwd || loading}
                onClick={refresh}
                title={t("refreshGit")}
                aria-label={t("refreshGit")}
              >
                <RefreshIcon />
              </button>
            </>
          }
        />
        <div className="git-graph-list drag-scroll-region" {...graphScroll}>
          {!thread ? (
            <GitEmptyState message={t("selectThread")} />
          ) : !hasProjectCwd ? (
            <GitEmptyState message={t("noWorkspace")} />
          ) : loading && !snapshot ? (
            <GitEmptyState message={t("loadingGraph")} />
          ) : snapshot?.available === false ? (
            <GitEmptyState
              message={
                snapshot.error ?? t("gitUnavailable")
              }
            />
          ) : snapshot && gitPanelView.graphCommitCount > 0 ? (
            <GitGraphVisualList
              commitFilesByHash={commitFilesByHash}
              commitFilesLoadingByHash={commitFilesLoadingByHash}
              graph={snapshot.graph}
              onOpenCommitFileDiff={onOpenCommitFileDiff}
              onToggleCommit={toggleSelectedCommit}
              selectedCommitHash={selectedCommitHash}
            />
          ) : (
            <GitEmptyState message={t("noCommits")} />
          )}
        </div>
      </section>

      {!changesCollapsed ? (
        <div
          className="git-pane-splitter"
          role="separator"
          aria-orientation="horizontal"
          aria-label={t("resizeGit")}
          aria-valuemin={35}
          aria-valuemax={82}
          aria-valuenow={Math.round(graphPanePercent)}
          tabIndex={0}
          onPointerDown={handlePaneSplitterPointerDown}
          onPointerMove={handlePaneSplitterPointerMove}
          onPointerUp={handlePaneSplitterPointerEnd}
          onPointerCancel={handlePaneSplitterPointerEnd}
          onKeyDown={handlePaneSplitterKeyDown}
        />
      ) : null}

      <section
        className={`git-section git-changes-section ${changesCollapsed ? "collapsed" : ""}`}
        aria-label={t("gitChanges")}
        style={
          !changesCollapsed
            ? { flexBasis: `${100 - graphPanePercent}%` }
            : undefined
        }
      >
        <GitSectionHeader
          collapsed={changesCollapsed}
          count={gitPanelView.changeCount ?? 0}
          onToggle={() => setChangesCollapsed((collapsed) => !collapsed)}
          title={t("changes")}
          trailing={
            <button
              type="button"
              className="git-icon-button"
              disabled={!thread || !hasProjectCwd || loading}
              onClick={refresh}
              title={t("refreshChanges")}
              aria-label={t("refreshChanges")}
            >
              <RefreshIcon />
            </button>
          }
        />
        {!changesCollapsed ? (
          <div
            className="git-changes-list drag-scroll-region"
            {...changesScroll}
          >
            {loading && !snapshot ? (
              <GitEmptyState message={t("loadingChanges")} />
            ) : snapshot?.available === false ? (
              <GitEmptyState
                message={
                  snapshot.error ?? t("gitUnavailable")
                }
              />
            ) : snapshot ? (
              <>
                <GitChangeGroup
                  changes={gitPanelView.stagedChanges}
                  collapsed={stagedChangesCollapsed}
                  mode="staged"
                  onOpenDiff={onOpenDiff}
                  onToggle={() =>
                    setStagedChangesCollapsed((collapsed) => !collapsed)
                  }
                  title={t("stagedChanges")}
                />
                <GitChangeGroup
                  changes={gitPanelView.unstagedChanges}
                  collapsed={unstagedChangesCollapsed}
                  mode="unstaged"
                  onOpenDiff={onOpenDiff}
                  onToggle={() =>
                    setUnstagedChangesCollapsed((collapsed) => !collapsed)
                  }
                  title={t("changes")}
                />
              </>
            ) : (
              <GitEmptyState message={t("selectRepository")} />
            )}
          </div>
        ) : null}
      </section>
    </div>
  );
}

function GitSectionHeader({
  collapsed,
  count,
  graphToolbar,
  onToggle,
  title,
  trailing,
}: {
  collapsed?: boolean;
  count: number;
  graphToolbar?: boolean;
  onToggle?: () => void;
  title: string;
  trailing?: ReactNode;
}) {
  const { t } = useI18n("files");
  return (
    <div
      className={`git-section-header ${graphToolbar ? "graph-toolbar" : ""}`}
    >
      <div className="git-section-title">
        {onToggle ? (
          <button
            type="button"
            className="git-section-toggle"
            onClick={onToggle}
            aria-expanded={!collapsed}
            title={t(collapsed ? "expand" : "collapse", { title })}
          >
            <ChevronDownIcon />
          </button>
        ) : (
          <span className="git-section-marker" aria-hidden="true">
            <ChevronDownIcon />
          </span>
        )}
        <span>{title}</span>
        {count > 0 ? <span className="git-section-count">{count}</span> : null}
      </div>
      {trailing ? <div className="git-section-actions">{trailing}</div> : null}
    </div>
  );
}

function GitGraphVisualList({
  commitFilesByHash,
  commitFilesLoadingByHash,
  graph,
  onOpenCommitFileDiff,
  onToggleCommit,
  selectedCommitHash,
}: {
  commitFilesByHash: Record<string, GitCommitFilesSnapshot | undefined>;
  commitFilesLoadingByHash: Record<string, boolean>;
  graph: GitGraphItem[];
  onOpenCommitFileDiff: (commit: GitGraphCommit, file: GitCommitFile) => void;
  onToggleCommit: (commit: GitGraphCommit) => void;
  selectedCommitHash: string | null;
}) {
  const selectedCommitExtraHeight = selectedCommitHash
    ? estimateGitCommitFilesBlockHeight(
        commitFilesByHash[selectedCommitHash],
        Boolean(commitFilesLoadingByHash[selectedCommitHash]),
      )
    : 0;
  const visualModel = useMemo(
    () =>
      buildGitGraphVisualModel(graph, {
        expandedHeightsByHash:
          selectedCommitHash && selectedCommitExtraHeight > 0
            ? { [selectedCommitHash]: selectedCommitExtraHeight }
            : undefined,
      }),
    [graph, selectedCommitExtraHeight, selectedCommitHash],
  );
  return (
    <div
      className="git-graph-visual-stack"
      style={
        {
          "--git-graph-visual-width": `${visualModel.width}px`,
          "--git-graph-visual-height": `${visualModel.height}px`,
        } as React.CSSProperties
      }
    >
      <svg
        className="git-graph-overlay"
        width={visualModel.width}
        height={visualModel.height}
        viewBox={`0 0 ${visualModel.width} ${visualModel.height}`}
        aria-hidden="true"
        data-graph-overlay="true"
      >
        {visualModel.paths.map((path) => (
          <path
            key={path.id}
            className={`git-graph-path ${path.kind} lane-${path.colorLane % 6}`}
            d={path.d}
            data-graph-path-kind={path.kind}
          />
        ))}
        {visualModel.commits.map((visualCommit) => (
          <circle
            key={`dot:${visualCommit.commit.hash}`}
            className={`git-graph-dot lane-${visualCommit.colorLane % 6} ${
              visualCommit.lane === 0 ? "main" : "branch"
            } ${selectedCommitHash === visualCommit.commit.hash ? "selected" : ""}`}
            cx={visualCommit.x}
            cy={visualCommit.y}
            r={visualCommit.lane === 0 ? 4 : 4.25}
            data-graph-dot-lane={visualCommit.lane}
          />
        ))}
      </svg>
      {visualModel.commits.map((visualCommit) => (
        <GitGraphRow
          key={visualCommit.commit.hash}
          commit={visualCommit.commit}
          filesSnapshot={commitFilesByHash[visualCommit.commit.hash]}
          isLoadingFiles={Boolean(
            commitFilesLoadingByHash[visualCommit.commit.hash],
          )}
          isSelected={selectedCommitHash === visualCommit.commit.hash}
          onOpenFileDiff={(file) =>
            onOpenCommitFileDiff(visualCommit.commit, file)
          }
          onToggle={() => onToggleCommit(visualCommit.commit)}
        />
      ))}
    </div>
  );
}

function GitGraphRow({
  commit,
  filesSnapshot,
  isLoadingFiles,
  isSelected,
  onOpenFileDiff,
  onToggle,
}: {
  commit: GitGraphCommit;
  filesSnapshot?: GitCommitFilesSnapshot;
  isLoadingFiles: boolean;
  isSelected: boolean;
  onOpenFileDiff: (file: GitCommitFile) => void;
  onToggle: () => void;
}) {
  const { t } = useI18n("files");
  const headRef = commit.refs.find((ref) => ref.startsWith("HEAD -> "));
  const otherRefs = commit.refs.filter((ref) => ref !== headRef).slice(0, 3);
  const extraRefCount = Math.max(
    0,
    commit.refs.length - (headRef ? 1 : 0) - otherRefs.length,
  );
  const isMerge = commit.parents.length > 1;
  return (
    <article
      className={`git-graph-row ${isMerge ? "merge" : ""} ${isSelected ? "selected" : ""}`}
      role="button"
      tabIndex={0}
      aria-expanded={isSelected}
      aria-label={t(isSelected ? "hideFiles" : "showFiles", { hash: commit.shortHash })}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          onToggle();
        }
      }}
    >
      <div
        className="git-graph-row-main"
        onClick={(event) => {
          if (isSuppressedDragScrollClick(event.target)) {
            return;
          }
          onToggle();
        }}
      >
        <div
          className="git-graph-lanes"
          aria-hidden="true"
          data-drag-scroll-handle="true"
        >
          <span className="git-graph-lane-placeholder" />
        </div>
        <div className="git-graph-copy">
          <div className="git-graph-subject-line">
            <strong title={commit.subject}>{commit.subject}</strong>
            {headRef ? (
              <span className="git-head-ref" title={headRef}>
                <span className="git-head-ref-target" aria-hidden="true" />
                {headRef.replace("HEAD -> ", "")}
              </span>
            ) : null}
            {otherRefs.map((ref) => (
              <span key={ref} className="git-ref-pill" title={ref}>
                {ref}
              </span>
            ))}
            {extraRefCount > 0 ? (
              <span className="git-ref-more">+{extraRefCount}</span>
            ) : null}
          </div>
          <span className="git-graph-meta">
            {commit.author} · {commit.relativeTime || t("recently")} ·{" "}
            {commit.shortHash}
            {isMerge ? ` · ${t("merge", { count: commit.parents.length })}` : ""}
          </span>
        </div>
        <span className="git-graph-row-affordance" aria-hidden="true">
          <DocumentIcon />
        </span>
      </div>
      {isSelected ? (
        <GitCommitFileList
          filesSnapshot={filesSnapshot}
          isLoading={isLoadingFiles}
          onOpenFileDiff={onOpenFileDiff}
        />
      ) : null}
    </article>
  );
}

function GitCommitFileList({
  filesSnapshot,
  isLoading,
  onOpenFileDiff,
}: {
  filesSnapshot?: GitCommitFilesSnapshot;
  isLoading: boolean;
  onOpenFileDiff: (file: GitCommitFile) => void;
}) {
  const { t } = useI18n("files");
  if (isLoading && !filesSnapshot) {
    return (
      <div className="git-commit-files-state">{t("loadingCommit")}</div>
    );
  }
  if (filesSnapshot?.available === false) {
    return (
      <div className="git-commit-files-state error">
        {filesSnapshot.error ?? t("commitFailed")}
      </div>
    );
  }
  if (!filesSnapshot || filesSnapshot.files.length === 0) {
    return (
      <div className="git-commit-files-state">
        {t("noCommitChanges")}
      </div>
    );
  }

  return (
    <div className="git-commit-files" aria-label={t("commitFiles")}>
      {filesSnapshot.files.map((file) => (
        <GitCommitFileRow
          key={`${file.status}:${file.path}:${file.originalPath ?? ""}`}
          file={file}
          onOpenDiff={onOpenFileDiff}
        />
      ))}
    </div>
  );
}

export function GitCommitFileRow({
  file,
  onOpenDiff,
}: {
  file: GitCommitFile;
  onOpenDiff: (file: GitCommitFile) => void;
}) {
  const { t } = useI18n("files");
  const directory = directoryName(file.path);
  return (
    <button
      type="button"
      className="ui-row git-commit-file-row"
      onClick={(event) => {
        event.stopPropagation();
        onOpenDiff(file);
      }}
      onKeyDown={(event) => {
        event.stopPropagation();
      }}
      aria-label={t("openCommit", { path: file.path })}
      title={t("openCommit", { path: file.path })}
    >
      <span
        className={`git-file-kind ${gitStatusClass(file.status)}`}
        aria-hidden="true"
      >
        {fileIconLabel(file.path)}
      </span>
      <div className="git-commit-file-copy">
        <strong title={file.path}>{baseName(file.path)}</strong>
        <span title={file.path}>{directory}</span>
        {file.originalPath ? (
          <span title={file.originalPath}>{t("from", { path: file.originalPath })}</span>
        ) : null}
      </div>
      <span className={`git-commit-file-status ${gitStatusClass(file.status)}`}>
        {gitStatusLabel(file.status)}
      </span>
    </button>
  );
}

function fileIconLabel(path: string) {
  const extension = path.split(".").pop()?.toUpperCase() ?? "";
  return extension && extension.length <= 3 ? extension.slice(0, 2) : "F";
}

export function buildGitGraphVisualModel(
  graph: GitGraphItem[],
  options: GitGraphVisualOptions | number = {},
): GitGraphVisualModel {
  const rowHeight =
    typeof options === "number"
      ? options
      : (options.rowHeight ?? GIT_GRAPH_COMMIT_ROW_HEIGHT);
  const expandedHeightsByHash =
    typeof options === "number" ? undefined : options.expandedHeightsByHash;
  const commits = graph.filter(isGitGraphCommit);
  let nextRowTop = 0;
  const visualCommits = commits.map(
    (commit, rowIndex): GitGraphVisualCommit => {
      const lane = gitGraphVisualLane(commit);
      const visualCommit = {
        commit,
        rowIndex,
        lane,
        colorLane: lane,
        x: laneCenterX(lane),
        y: nextRowTop + rowHeight / 2,
      };
      nextRowTop += rowHeight + (expandedHeightsByHash?.[commit.hash] ?? 0);
      return visualCommit;
    },
  );
  const maxLane = Math.max(0, ...visualCommits.map((commit) => commit.lane));
  const height = Math.max(rowHeight, nextRowTop);
  const paths: GitGraphVisualPath[] = [];
  const { previousMainlineBefore, nextMainlineAtOrAfter } =
    buildGitGraphMainlineAnchors(visualCommits);

  if (visualCommits.length > 0) {
    const firstY = visualCommits[0].y;
    const lastY = visualCommits[visualCommits.length - 1].y;
    paths.push({
      id: "main-spine",
      lane: 0,
      colorLane: 0,
      kind: "main",
      d: `M ${laneCenterX(0)} ${firstY} L ${laneCenterX(0)} ${lastY}`,
    });
  }

  let index = 0;
  while (index < visualCommits.length) {
    const current = visualCommits[index];
    if (current.lane === 0) {
      index += 1;
      continue;
    }

    const runStart = index;
    const lane = current.lane;
    while (index < visualCommits.length && visualCommits[index].lane === lane) {
      index += 1;
    }
    const run = visualCommits.slice(runStart, index);
    const startAnchor = previousMainlineBefore[runStart];
    const endAnchor = nextMainlineAtOrAfter[index];
    paths.push({
      id: `branch:${runStart}:${index}:${lane}`,
      lane,
      colorLane: lane,
      kind: "branch",
      d: buildBranchPath(run, startAnchor, endAnchor, rowHeight),
    });
  }

  return {
    width: laneCenterX(maxLane) + GIT_GRAPH_LANE_WIDTH / 2,
    height,
    commits: visualCommits,
    paths,
  };
}

function estimateGitCommitFilesBlockHeight(
  filesSnapshot: GitCommitFilesSnapshot | undefined,
  isLoadingFiles: boolean,
) {
  if (isLoadingFiles && !filesSnapshot) {
    return GIT_COMMIT_FILES_STATE_HEIGHT + GIT_COMMIT_FILES_BLOCK_MARGIN_BOTTOM;
  }
  if (
    !filesSnapshot ||
    filesSnapshot.available === false ||
    filesSnapshot.files.length === 0
  ) {
    return GIT_COMMIT_FILES_STATE_HEIGHT + GIT_COMMIT_FILES_BLOCK_MARGIN_BOTTOM;
  }
  return (
    filesSnapshot.files.length * GIT_COMMIT_FILE_ROW_HEIGHT +
    GIT_COMMIT_FILES_BLOCK_MARGIN_BOTTOM
  );
}

function gitGraphVisualLane(commit: GitGraphCommit) {
  if (commit.parents.length > 1) {
    return 0;
  }
  const markerIndex = [...commit.graph].findIndex((char) => char === "*");
  if (markerIndex <= 0) {
    return 0;
  }
  const occupiedLaneCount = [...commit.graph.slice(0, markerIndex)].filter(
    (char) => char.trim().length > 0,
  ).length;
  return Math.min(Math.max(0, occupiedLaneCount), 3);
}

export function buildGitGraphMainlineAnchors<T extends { lane: number }>(
  commits: readonly T[],
) {
  const previousMainlineBefore: Array<T | null> = new Array(commits.length + 1);
  let previousMainline: T | null = null;
  for (let index = 0; index < commits.length; index += 1) {
    previousMainlineBefore[index] = previousMainline;
    const commit = commits[index];
    if (commit.lane === 0) {
      previousMainline = commit;
    }
  }
  previousMainlineBefore[commits.length] = previousMainline;

  const nextMainlineAtOrAfter: Array<T | null> = new Array(commits.length + 1);
  let nextMainline: T | null = null;
  nextMainlineAtOrAfter[commits.length] = null;
  for (let index = commits.length - 1; index >= 0; index -= 1) {
    const commit = commits[index];
    if (commit.lane === 0) {
      nextMainline = commit;
    }
    nextMainlineAtOrAfter[index] = nextMainline;
  }

  return { previousMainlineBefore, nextMainlineAtOrAfter };
}

function buildBranchPath(
  run: GitGraphVisualCommit[],
  startAnchor: GitGraphVisualCommit | null,
  endAnchor: GitGraphVisualCommit | null,
  rowHeight: number,
) {
  const first = run[0];
  const last = run[run.length - 1];
  const spineX = laneCenterX(0);
  const branchX = first.x;
  const startY = startAnchor?.y ?? first.y - rowHeight;
  const endY = endAnchor?.y ?? last.y + rowHeight;
  const pull = Math.max(GIT_GRAPH_LANE_WIDTH, (branchX - spineX) * 0.72);
  const commands = [
    `M ${spineX} ${startY}`,
    `C ${spineX + pull} ${startY} ${branchX} ${first.y - rowHeight * 0.34} ${branchX} ${first.y}`,
  ];

  for (const nextCommit of run.slice(1)) {
    commands.push(`L ${branchX} ${nextCommit.y}`);
  }

  commands.push(
    `C ${branchX} ${last.y + rowHeight * 0.34} ${spineX + pull} ${endY} ${spineX} ${endY}`,
  );
  return commands.join(" ");
}

function laneCenterX(lane: number) {
  return lane * GIT_GRAPH_LANE_WIDTH + GIT_GRAPH_SPINE_X;
}

export function GitChangeGroup({
  changes,
  collapsed,
  mode,
  onOpenDiff,
  onToggle,
  title,
}: {
  changes: GitChange[];
  collapsed: boolean;
  mode: "staged" | "unstaged";
  onOpenDiff: (change: GitChange, mode: "staged" | "unstaged") => void;
  onToggle: () => void;
  title: string;
}) {
  const rowsId = `git-change-group:${mode}`;
  return (
    <div className="git-change-group">
      <button
        type="button"
        className="git-change-group-header"
        aria-controls={rowsId}
        aria-expanded={!collapsed}
        data-drag-scroll-handle="true"
        onClick={onToggle}
      >
        <ChevronDownIcon />
        <span>{title}</span>
        <span className="git-change-count">{changes.length}</span>
      </button>
      {!collapsed && changes.length > 0 ? (
        <div className="git-change-rows" id={rowsId}>
          {changes.map((change) => (
            <GitChangeRow
              key={`${mode}:${change.path}:${change.originalPath ?? ""}`}
              change={change}
              mode={mode}
              onOpenDiff={onOpenDiff}
            />
          ))}
        </div>
      ) : null}
    </div>
  );
}

export function GitChangeRow({
  change,
  mode,
  onOpenDiff,
}: {
  change: GitChange;
  mode: "staged" | "unstaged";
  onOpenDiff: (change: GitChange, mode: "staged" | "unstaged") => void;
}) {
  const { t } = useI18n("files");
  const status =
    (mode === "staged" ? change.stagedStatus : change.unstagedStatus) ??
    change.stagedStatus ??
    change.unstagedStatus ??
    "M";
  const directory = directoryName(change.path);
  const label = t(mode === "staged" ? "openStaged" : "openUnstaged", { path: change.path });
  return (
    <article
      className="git-change-row clickable"
      role="button"
      tabIndex={0}
      aria-label={label}
      onClick={(event) => {
        if (isSuppressedDragScrollClick(event.target)) {
          return;
        }
        onOpenDiff(change, mode);
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          onOpenDiff(change, mode);
        }
      }}
    >
      <div className="git-change-copy">
        <strong title={change.path}>{baseName(change.path)}</strong>
        <span title={change.path}>{directory}</span>
        {change.originalPath ? (
          <span title={change.originalPath}>{t("from", { path: change.originalPath })}</span>
        ) : null}
      </div>
      <span
        className={`git-change-state ${gitStatusClass(status)}`}
        data-drag-scroll-handle="true"
        title={status}
        aria-label={status}
      >
        {gitStatusLabel(status)}
      </span>
    </article>
  );
}

function GitEmptyState({ message }: { message: string }) {
  return (
    <div className="git-empty-state" role="status">
      {message}
    </div>
  );
}

function useDragScroll<T extends HTMLElement>() {
  const ref = useRef<T | null>(null);
  const dragState = useRef<{
    dragging: boolean;
    startX: number;
    startY: number;
    scrollLeft: number;
    scrollTop: number;
  } | null>(null);

  function endDrag() {
    dragState.current = null;
    ref.current?.classList.remove("is-dragging");
  }

  return {
    ref,
    onMouseDown(event: React.MouseEvent<T>) {
      const element = ref.current;
      if (element) {
        delete element.dataset.dragScrollSuppressed;
      }
      if (
        !element ||
        event.button !== 0 ||
        isInteractiveDragTarget(event.target) ||
        !isDragScrollHandle(event.target, element)
      ) {
        return;
      }
      dragState.current = {
        dragging: false,
        startX: event.clientX,
        startY: event.clientY,
        scrollLeft: element.scrollLeft,
        scrollTop: element.scrollTop,
      };
    },
    onMouseMove(event: React.MouseEvent<T>) {
      const state = dragState.current;
      const element = ref.current;
      if (!state || !element) {
        return;
      }
      const deltaX = event.clientX - state.startX;
      const deltaY = event.clientY - state.startY;
      if (!state.dragging && Math.hypot(deltaX, deltaY) < 4) {
        return;
      }
      if (!state.dragging) {
        state.dragging = true;
        element.classList.add("is-dragging");
        element.dataset.dragScrollSuppressed = "true";
      }
      element.scrollLeft = state.scrollLeft - deltaX;
      element.scrollTop = state.scrollTop - deltaY;
      event.preventDefault();
    },
    onMouseLeave: endDrag,
    onMouseUp: endDrag,
  };
}

function isInteractiveDragTarget(target: EventTarget) {
  return (
    target instanceof Element &&
    Boolean(target.closest("button,a,input,textarea,select"))
  );
}

function isDragScrollHandle(target: EventTarget, scrollRoot: HTMLElement) {
  return (
    target instanceof Element &&
    (target === scrollRoot ||
      Boolean(target.closest("[data-drag-scroll-handle]")))
  );
}

function isSuppressedDragScrollClick(target: EventTarget) {
  return (
    target instanceof Element &&
    target.closest(".drag-scroll-region") instanceof HTMLElement &&
    target
      .closest(".drag-scroll-region")
      ?.getAttribute("data-drag-scroll-suppressed") === "true"
  );
}

export function resolveMarkdownPreviewLocalFileTarget(
  previewPath: string,
  target: string,
) {
  if (!isRelativeMarkdownPreviewTarget(target)) {
    return target;
  }

  const lastSlash = Math.max(
    previewPath.lastIndexOf("/"),
    previewPath.lastIndexOf("\\"),
  );
  if (lastSlash < 0) {
    return target;
  }

  const baseDir =
    lastSlash === 0 ? previewPath.slice(0, 1) : previewPath.slice(0, lastSlash);
  const separator =
    previewPath.includes("\\") && !previewPath.includes("/") ? "\\" : "/";
  return normalizeRelativeFileTarget(baseDir, target, separator);
}

function isRelativeMarkdownPreviewTarget(target: string) {
  return /^\.{1,2}[\\/]/.test(target);
}

function normalizeRelativeFileTarget(
  baseDir: string,
  target: string,
  separator: "/" | "\\",
) {
  const driveMatch = baseDir.match(/^([A-Za-z]:)(.*)$/);
  const isUncPath = baseDir.startsWith("\\\\");
  const isAbsolutePosixPath = baseDir.startsWith("/");
  const prefix = driveMatch
    ? `${driveMatch[1]}${separator}`
    : isUncPath
      ? "\\\\"
      : isAbsolutePosixPath
        ? "/"
        : "";
  const baseWithoutPrefix = driveMatch
    ? driveMatch[2]
    : isUncPath
      ? baseDir.replace(/^\\+/, "")
      : isAbsolutePosixPath
        ? baseDir.slice(1)
        : baseDir;
  const parts = baseWithoutPrefix.split(/[\\/]+/).filter(Boolean);

  for (const part of target.split(/[\\/]+/)) {
    if (!part || part === ".") {
      continue;
    }
    if (part === "..") {
      if (parts.length > 0) {
        parts.pop();
      }
      continue;
    }
    parts.push(part);
  }

  return `${prefix}${parts.join(separator)}`;
}

export function filePreviewRenderMode(preview: FilePreview | null) {
  if (!preview) {
    return "empty";
  }
  if (preview.image) {
    return "image";
  }
  if (preview.pdf) {
    return "pdf";
  }
  if (preview.language === "markdown") {
    return "markdown";
  }
  return "editor";
}

export function filePreviewCanEdit(preview: FilePreview | null) {
  const renderMode = filePreviewRenderMode(preview);
  return renderMode === "editor" || renderMode === "markdown";
}

export function filePreviewSourceEditorVisible(
  preview: FilePreview | null,
  editMode: FilePreviewEditState["mode"],
) {
  const renderMode = filePreviewRenderMode(preview);
  return (
    renderMode === "editor" ||
    (filePreviewCanEdit(preview) && editMode !== "readonly")
  );
}

export function filePreviewHeaderEditControlsVisible({
  filePanelView,
  preview,
  previewError,
  previewLoading,
}: {
  filePanelView: FilePanelView;
  preview: FilePreview | null;
  previewError: string | null;
  previewLoading: boolean;
}) {
  return (
    filePanelView === "preview" &&
    !previewLoading &&
    !previewError &&
    filePreviewCanEdit(preview)
  );
}

export function openCwdTreeFilePreview({
  clearGitDiffPreview,
  openTreeFile,
  path,
}: {
  clearGitDiffPreview: () => void;
  openTreeFile: (path: string) => void;
  path: string;
}) {
  clearGitDiffPreview();
  openTreeFile(path);
}

function PreviewHeaderActions({
  editActions,
  showOpenInBrowser,
  onOpenPreviewInBrowser,
  showOpenInEditor,
  openInEditor,
  openInEditorDisabled,
  openBrowserLabel,
  openInBrowserTitle,
  openEditorLabel,
}: {
  editActions: ReactNode;
  showOpenInBrowser: boolean;
  onOpenPreviewInBrowser: () => void;
  showOpenInEditor: boolean;
  openInEditor: () => void;
  openInEditorDisabled: boolean;
  openBrowserLabel: string;
  openInBrowserTitle: string;
  openEditorLabel: string;
}) {
  return (
    <div className="preview-header-actions">
      {editActions}
      {showOpenInBrowser ? (
        <button
          type="button"
          className="panel-inline-action preview-open-browser-button"
          aria-label={openBrowserLabel}
          title={openInBrowserTitle}
          onClick={onOpenPreviewInBrowser}
        >
          <BrowserIcon />
        </button>
      ) : null}
      {showOpenInEditor ? (
        <button
          type="button"
          className="panel-inline-action preview-open-button"
          aria-label={openEditorLabel}
          onClick={openInEditor}
          disabled={openInEditorDisabled}
        >
          <OpenIcon />
        </button>
      ) : null}
    </div>
  );
}

export function FilePreviewPanel({
  variant = "manager",
  expandedTreeDirectories,
  filePanelView,
  fileTreeEntriesByPath,
  fileTreeErrorsByPath,
  fileTreeLoadingPath,
  gitDiffPreview,
  gitDiffPreviewError,
  gitDiffPreviewLoading,
  onNavigateToSymbol,
  onOpenPreviewExternally,
  onOpenPreviewInBrowser,
  onOpenUserLink,
  onOpenTreeFile,
  onPreviewUpdated,
  onToggleTreeDirectory,
  preview,
  previewError,
  previewLoading,
  previewRootId,
  thread,
}: {
  variant?: "manager" | "workspace";
  expandedTreeDirectories: string[];
  filePanelView: FilePanelView;
  fileTreeEntriesByPath: Record<string, FileTreeEntry[]>;
  fileTreeErrorsByPath: Record<string, string>;
  fileTreeLoadingPath: string | null;
  gitDiffPreview: GitDiffPreviewSnapshot | null;
  gitDiffPreviewError: GitDiffPreviewState["error"];
  gitDiffPreviewLoading: boolean;
  onNavigateToSymbol: (
    destination: FileLocation,
    sourceLocation: FileLocation,
  ) => void;
  onOpenPreviewExternally: () => void;
  onOpenPreviewInBrowser: () => void;
  onOpenUserLink?: OpenUserLink;
  onOpenTreeFile: (path: string) => void;
  onPreviewUpdated: (preview: FilePreview, rootId: string | null) => void;
  onToggleTreeDirectory: (path: string) => void;
  preview: FilePreview | null;
  previewError: string | null;
  previewLoading: boolean;
  previewRootId: string | null;
  thread: Thread | null;
}) {
  const { t } = useI18n("files");
  const resolvedTheme = useResolvedTheme();
  const monacoTheme = resolvedTheme === "dark" ? "vs-dark" : "vs";
  const gitDiffErrorText = gitDiffPreviewError === null ? null : displayUiError(gitDiffPreviewError);
  const savePreviewDraftRef = useRef<() => void>(() => {});
  const previewRenderMode = filePreviewRenderMode(preview);
  const showingGitDiffPreview =
    filePanelView === "preview" &&
    (gitDiffPreviewLoading ||
      Boolean(gitDiffPreview) ||
      Boolean(gitDiffPreviewError));
  const previewIsEditable = filePreviewCanEdit(preview);
  const {
    cancelEdit,
    editState,
    isDirty: previewDirty,
    isEditing: isEditingPreview,
    isSaving: isSavingPreview,
    previewDraft,
    save: savePreviewDraft,
    startEditing,
    updateDraft,
  } = useFilePreviewEditController({
    editable: previewIsEditable,
    onPreviewUpdated,
    preview,
    previewRootId,
  });
  const { bindEditor: bindPreviewDefinitionEditor } =
    useFilePreviewDefinitionController({
      editMode: editState.mode,
      onNavigateToSymbol,
      preview,
    });
  const previewSourceEditorVisible = filePreviewSourceEditorVisible(
    preview,
    editState.mode,
  );
  const displayedPreviewInputs = {
    preview: showingGitDiffPreview ? null : preview,
    previewError: showingGitDiffPreview ? gitDiffErrorText : previewError,
    previewLoading: showingGitDiffPreview
      ? gitDiffPreviewLoading
      : previewLoading,
  };
  const showPreviewHeaderEditControls = filePreviewHeaderEditControlsVisible({
    filePanelView,
    ...displayedPreviewInputs,
  });
  const showOpenPreviewInBrowserAction = filePreviewOpenInBrowserActionVisible({
    filePanelView,
    ...displayedPreviewInputs,
  });
  const threadRootPath =
    thread && !isChatCompatCwd(thread.cwd) ? thread.cwd : null;

  useLayoutEffect(() => {
    savePreviewDraftRef.current = () => {
      void savePreviewDraft();
    };
  }, [savePreviewDraft]);
  const previewHeaderEditActions =
    preview && showPreviewHeaderEditControls ? (
      editState.mode === "readonly" ? (
        <button
          type="button"
          className="preview-edit-action preview-header-edit-action"
          onClick={startEditing}
        >
          <PencilIcon />
          {t("edit")}
        </button>
      ) : (
        <div className="preview-edit-actions preview-header-edit-actions">
          <button
            type="button"
            className="preview-edit-action primary"
            onClick={() => void savePreviewDraft()}
            disabled={!previewDirty || isSavingPreview}
          >
            <SaveIcon />
            {t(isSavingPreview ? "saving" : "save")}
          </button>
          <button
            type="button"
            className="preview-edit-action"
            onClick={cancelEdit}
            disabled={isSavingPreview}
          >
            <XIcon />
            {t("cancel")}
          </button>
        </div>
      )
    ) : null;
  const isWorkspaceVariant = variant === "workspace";
  const workspaceModeLabel =
    previewRenderMode === "markdown"
      ? "markdown"
      : previewRenderMode === "image"
        ? "image"
        : previewRenderMode === "pdf"
          ? "pdf"
          : preview?.language || "plain";
  const workspaceStatusBar =
    isWorkspaceVariant &&
    filePanelView === "preview" &&
    !showingGitDiffPreview ? (
      <div className="preview-workspace-status-bar">
        <div className="preview-utility-primary">
          <span className="preview-signal plain" />
          <button type="button" className="preview-lsp-button plain" disabled>
            {workspaceModeLabel.toUpperCase()}
          </button>
          {preview?.lsp.enabled ? <span>{t("languageServer")}</span> : null}
          {threadRootPath ? (
            <span className="preview-utility-cwd">
              {trimPathTail(threadRootPath)}
            </span>
          ) : null}
        </div>
        <PreviewHeaderActions
          editActions={previewHeaderEditActions}
          showOpenInBrowser={showOpenPreviewInBrowserAction}
          onOpenPreviewInBrowser={onOpenPreviewInBrowser}
          showOpenInEditor
          openInEditor={onOpenPreviewExternally}
          openInEditorDisabled={!preview}
          openBrowserLabel={t("openBrowser")}
          openInBrowserTitle={t("openInBrowser")}
          openEditorLabel={t("openEditor")}
        />
      </div>
    ) : null;

  return (
    <div
      className={`preview-panel ${isWorkspaceVariant ? "preview-panel-workspace" : ""}`}
    >
      {!isWorkspaceVariant ? (
        <header className="panel-content-header preview-header">
          <div className="panel-content-copy">
            <h2 title={filePanelView === "tree" ? threadRootPath ?? undefined : undefined}>
              {filePanelView === "tree"
                ? t("workspace")
                : showingGitDiffPreview && gitDiffPreview?.path
                  ? gitDiffPreview.path
                  : preview
                    ? preview.displayPath
                    : t("linkedContext")}
            </h2>
          </div>
          <PreviewHeaderActions
            editActions={previewHeaderEditActions}
            showOpenInBrowser={showOpenPreviewInBrowserAction}
            onOpenPreviewInBrowser={onOpenPreviewInBrowser}
            showOpenInEditor={filePanelView === "preview"}
            openInEditor={onOpenPreviewExternally}
            openInEditorDisabled={!preview || showingGitDiffPreview}
            openBrowserLabel={t("openBrowser")}
            openInBrowserTitle={t("openInBrowser")}
            openEditorLabel={t("openEditor")}
          />
        </header>
      ) : null}
      {workspaceStatusBar}

      {filePanelView === "tree" ? (
        <CwdFileTreePanel
          entriesByPath={fileTreeEntriesByPath}
          errorsByPath={fileTreeErrorsByPath}
          expandedDirectories={expandedTreeDirectories}
          loadingPath={fileTreeLoadingPath}
          onOpenFile={onOpenTreeFile}
          onToggleDirectory={onToggleTreeDirectory}
          rootPath={threadRootPath}
          hasThread={thread !== null}
        />
      ) : null}
      {filePanelView === "tree" ? null : (
        <>
          {showingGitDiffPreview ? (
            <GitDiffPreviewPanel
              diff={gitDiffPreview}
              error={gitDiffPreviewError}
              loading={gitDiffPreviewLoading}
            />
          ) : null}
          {!showingGitDiffPreview && previewLoading ? (
            <div className="preview-empty">{t("loadingFile")}</div>
          ) : null}
          {!showingGitDiffPreview && !previewLoading && previewError ? (
            <div className="preview-empty">{previewError}</div>
          ) : null}
          {!showingGitDiffPreview &&
          !previewLoading &&
          !previewError &&
          !preview ? (
            <div className="preview-empty">
              <p>
                {t("pinContext")}
              </p>
            </div>
          ) : null}
          {!showingGitDiffPreview &&
          !previewLoading &&
          !previewError &&
          previewRenderMode === "image" &&
          preview?.image ? (
            <div className="preview-editor-shell preview-image-shell">
              <div className="preview-utility-strip">
                <div className="preview-utility-primary">
                  <span className="preview-signal plain" />
                  <button
                    type="button"
                    className="preview-lsp-button plain"
                    disabled
                  >
                    IMAGE
                  </button>
                </div>
                <div className="preview-utility-secondary">
                  <span>{preview.image.mimeType}</span>
                  <span className="preview-utility-separator">•</span>
                  <span>{formatByteSize(preview.image.byteSize)}</span>
                  <span className="preview-utility-separator">•</span>
                  <span className="preview-utility-cwd">
                    {preview.image.name}
                  </span>
                </div>
              </div>
              <div className="preview-image-pad">
                <LocalImagePreview
                  path={preview.image.path}
                  label={preview.image.name}
                  className="preview-image"
                />
              </div>
            </div>
          ) : null}
          {!showingGitDiffPreview &&
          !previewLoading &&
          !previewError &&
          previewRenderMode === "pdf" &&
          preview?.pdf ? (
            <div className="preview-editor-shell preview-pdf-shell">
              <div className="preview-utility-strip">
                <div className="preview-utility-primary">
                  <span className="preview-signal plain" />
                  <button
                    type="button"
                    className="preview-lsp-button plain"
                    disabled
                  >
                    PDF
                  </button>
                </div>
                <div className="preview-utility-secondary">
                  <span>{preview.pdf.mimeType}</span>
                  <span className="preview-utility-separator">•</span>
                  <span>{formatByteSize(preview.pdf.byteSize)}</span>
                  <span className="preview-utility-separator">•</span>
                  <span className="preview-utility-cwd">
                    {preview.pdf.name}
                  </span>
                </div>
              </div>
              <object
                className="preview-pdf-frame"
                data={preview.pdf.url}
                type={preview.pdf.mimeType}
                aria-label={t("pdfPreview", { name: preview.pdf.name })}
              >
                <div className="preview-empty">
                  <p>
                    {t("pdfFallback")}
                  </p>
                </div>
              </object>
            </div>
          ) : null}
          {!showingGitDiffPreview &&
          !previewLoading &&
          !previewError &&
          preview &&
          previewRenderMode !== "image" &&
          previewRenderMode !== "pdf" ? (
            <div className="preview-editor-shell">
              <div className="preview-utility-strip">
                <div className="preview-utility-primary">
                  <span
                    className={`preview-signal ${previewLspState(preview)}`}
                  />
                  <button
                    type="button"
                    className={`preview-lsp-button ${previewLspState(preview)}`}
                    disabled
                  >
                    {t(`phase_${preview.lsp.lspStatus.phase}`)}
                  </button>
                </div>
                <div className="preview-utility-secondary">
                  <span>{preview.language}</span>
                  <span className="preview-utility-separator">•</span>
                  <span>
                    {preview.lsp.lspStatus.detail ??
                      (preview.lsp.lspStatus.phase === "starting" ||
                       preview.lsp.lspStatus.phase === "indexing" ||
                       preview.lsp.lspStatus.phase === "ready" ||
                       preview.lsp.lspStatus.phase === "plain"
                        ? t(`detail_${preview.lsp.lspStatus.phase}`)
                        : preview.lsp.serverLabel ?? t("lspIdle"))}
                  </span>
                  <span className="preview-utility-separator">•</span>
                  <span className="preview-utility-cwd">
                    {preview.lsp.workspaceRoot ?? t("noRoot")}
                  </span>
                </div>
              </div>
              {!previewSourceEditorVisible ? (
                <div className="preview-markdown-pad">
                  <MarkdownContent
                    text={preview.content}
                    imageBasePath={resolveMarkdownPreviewLocalFileTarget(
                      preview.path,
                      "./",
                    )}
                    onOpenUserLink={onOpenUserLink}
                    onOpenLocalFile={(target) =>
                      onOpenTreeFile(
                        resolveMarkdownPreviewLocalFileTarget(
                          preview.path,
                          target,
                        ),
                      )
                    }
                  />
                </div>
              ) : (
                <div className="preview-editor-pad">
                  {editState.error ? (
                    <div className="preview-edit-error" role="alert">
                      {displayUiError(editState.error)}
                    </div>
                  ) : null}
                  <Editor
                    key={`${preview.path}:${preview.line ?? 0}:${preview.column ?? 0}:${preview.lsp.enabled ? "lsp" : "plain"}`}
                    height="100%"
                    onMount={(editor, monaco) => {
                      bindPreviewDefinitionEditor(editor);
                      editor.addCommand(
                        monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS,
                        () => {
                          savePreviewDraftRef.current();
                        },
                      );
                    }}
                    onChange={(value) => {
                      if (!isEditingPreview) {
                        return;
                      }
                      updateDraft(value ?? "");
                    }}
                    language={preview.language}
                    loading={
                      <div className="preview-empty">{t("loadingEditor")}</div>
                    }
                    options={{
                      automaticLayout: true,
                      definitionLinkOpensInPeek: false,
                      contextmenu: false,
                      fontSize: 12,
                      lineNumbersMinChars: 3,
                      minimap: { enabled: false },
                      readOnly: !isEditingPreview,
                      renderLineHighlight: "all",
                      roundedSelection: false,
                      scrollBeyondLastLine: false,
                      selectionHighlight: false,
                      wordWrap: "on",
                    }}
                    path={preview.path}
                    theme={monacoTheme}
                    value={previewDraft}
                  />
                </div>
              )}
            </div>
          ) : null}
        </>
      )}
    </div>
  );
}

export function GitDiffPreviewPanel({
  diff,
  error,
  loading,
}: {
  diff: GitDiffPreviewSnapshot | null;
  error: GitDiffPreviewState["error"];
  loading: boolean;
}) {
  const { t } = useI18n("files");
  const resolvedTheme = useResolvedTheme();
  const monacoTheme = resolvedTheme === "dark" ? "vs-dark" : "vs";
  const errorText = error === null ? null : displayUiError(error);
  if (loading) {
    return <div className="preview-empty">{t("loadingGitDiff")}</div>;
  }
  if (!diff) {
    return (
      <div className="preview-empty">{errorText ?? t("noDiff")}</div>
    );
  }

  const status = diff.status ?? "M";
  const canRenderSideBySide = diff.available && !diff.binary;
  const patchHunks = diff.recordedPatch
    ? diff.recordedPatch.hunks
    : !canRenderSideBySide && !diff.binary ? parseUnifiedPatch(diff.unifiedDiff) : null;
  return (
    <div className={`preview-editor-shell git-diff-preview-shell${diff.recordedPatch ? " recorded-patch-preview-shell" : ""}`}>
      <div className="preview-utility-strip">
        <div className="preview-utility-primary">
          <span
            className={`preview-signal ${diff.available || patchHunks ? "ready" : "unavailable"}`}
          />
          <button type="button" className="preview-lsp-button plain" disabled>
            DIFF
          </button>
          <span className={`git-status-letter ${gitStatusClass(status)}`}>
            {gitStatusLabel(status)}
          </span>
        </div>
        <div className="preview-utility-secondary">
          <span>
            {"modeLabel" in diff && diff.modeLabel
              ? diff.modeLabel
              : diff.staged
                ? t("staged")
                : t("unstaged")}
          </span>
          {diff.originalPath ? (
            <>
              <span className="preview-utility-separator">•</span>
              <span className="preview-utility-cwd">
                {diff.originalPath}
                {" -> "}
                {diff.path}
              </span>
            </>
          ) : null}
          {diff.root ? (
            <>
              <span className="preview-utility-separator">•</span>
              <span className="preview-utility-cwd">{diff.root}</span>
            </>
          ) : null}
        </div>
      </div>
      {patchHunks ? <>
        {!diff.recordedPatch && (errorText || diff.error) ? <div className="patch-range-note" role="status">{errorText || diff.error}</div> : null}
        <UnifiedPatchView hunks={patchHunks} />
      </> : diff.recordedPatch ? (
        <div className="preview-empty">{t("patchUnavailable")}</div>
      ) : !canRenderSideBySide ? (
        <div className="preview-git-diff-fallback">
          <div className="preview-empty">
            {diff.recordedPatch && "modeLabel" in diff ? diff.modeLabel : errorText ??
              diff.error ??
              t("diffFallback")}
          </div>
          {diff.unifiedDiff ? (
            <Editor
              height="100%"
              language="diff"
              loading={<div className="preview-empty">{t("loadingDiff")}</div>}
              options={{
                automaticLayout: true,
                contextmenu: false,
                fontSize: 12,
                lineNumbersMinChars: 3,
                minimap: { enabled: false },
                readOnly: true,
                renderLineHighlight: "none",
                roundedSelection: false,
                scrollBeyondLastLine: false,
                selectionHighlight: false,
                wordWrap: "off",
              }}
              path={`git-diff:${diff.path ?? "unknown"}`}
              theme={monacoTheme}
              value={diff.unifiedDiff}
            />
          ) : null}
        </div>
      ) : (
        <div className="preview-editor-pad">
          <DiffEditor
            height="100%"
            language={diff.language}
            loading={
              <div className="preview-empty">{t("loadingDiffEditor")}</div>
            }
            modified={diff.newContent}
            original={diff.oldContent}
            options={{
              automaticLayout: true,
              contextmenu: false,
              fontSize: 12,
              lineNumbersMinChars: 3,
              minimap: { enabled: false },
              originalEditable: false,
              readOnly: true,
              renderSideBySide: true,
              scrollBeyondLastLine: false,
              wordWrap: "on",
            }}
            theme={monacoTheme}
          />
        </div>
      )}
    </div>
  );
}

function CwdFileTreePanel({
  entriesByPath,
  errorsByPath,
  expandedDirectories,
  loadingPath,
  onOpenFile,
  onToggleDirectory,
  rootPath,
  hasThread,
}: {
  entriesByPath: Record<string, FileTreeEntry[]>;
  errorsByPath: Record<string, string>;
  expandedDirectories: string[];
  loadingPath: string | null;
  onOpenFile: (path: string) => void;
  onToggleDirectory: (path: string) => void;
  rootPath: string | null;
  hasThread: boolean;
}) {
  const { t } = useI18n("files");
  const expandedDirectoryLookup =
    buildCwdTreeExpandedDirectoryLookup(expandedDirectories);

  if (!rootPath) {
    return (
      <div className="preview-empty">
        <p>
          {hasThread
            ? t("noCwd")
            : t("selectTree")}
        </p>
      </div>
    );
  }

  const rootEntries = entriesByPath[rootPath] ?? [];
  const isLoadingRoot = loadingPath === rootPath && rootEntries.length === 0;
  const rootError = errorsByPath[rootPath] ?? null;

  if (rootError && rootEntries.length === 0) {
    return <div className="preview-empty">{rootError}</div>;
  }

  if (isLoadingRoot) {
    return <div className="preview-empty">{t("loadingTree")}</div>;
  }

  return (
    <div className="preview-tree-shell">
      <div className="preview-utility-strip">
        <div className="preview-utility-primary">
          <span className="preview-signal ready" />
          <span className="preview-tree-label">cwd</span>
        </div>
        <div className="preview-utility-secondary">
          <span className="preview-utility-cwd">{rootPath}</span>
        </div>
      </div>
      {rootEntries.length > 0 ? (
        <div
          className="cwd-tree-list"
          role="tree"
          aria-label={t("tree")}
        >
          {rootEntries.map((entry) => (
            <CwdTreeEntryRow
              key={entry.path}
              depth={0}
              entriesByPath={entriesByPath}
              entry={entry}
              errorsByPath={errorsByPath}
              expandedDirectoryLookup={expandedDirectoryLookup}
              loadingPath={loadingPath}
              onOpenFile={onOpenFile}
              onToggleDirectory={onToggleDirectory}
            />
          ))}
        </div>
      ) : (
        <div className="preview-empty">
          <p>{t("noFiles")}</p>
        </div>
      )}
      {rootError && rootEntries.length > 0 ? (
        <div className="cwd-tree-error" role="status">
          {rootError}
        </div>
      ) : null}
    </div>
  );
}

function CwdTreeEntryRow({
  depth,
  entriesByPath,
  entry,
  errorsByPath,
  expandedDirectoryLookup,
  loadingPath,
  onOpenFile,
  onToggleDirectory,
}: {
  depth: number;
  entriesByPath: Record<string, FileTreeEntry[]>;
  entry: FileTreeEntry;
  errorsByPath: Record<string, string>;
  expandedDirectoryLookup: ReadonlySet<string>;
  loadingPath: string | null;
  onOpenFile: (path: string) => void;
  onToggleDirectory: (path: string) => void;
}) {
  const { t } = useI18n("files");
  const isDirectory = entry.kind === "directory";
  const isExpanded = isDirectory && expandedDirectoryLookup.has(entry.path);
  const childEntries = entriesByPath[entry.path] ?? [];
  const childError = errorsByPath[entry.path] ?? null;
  const isLoading = loadingPath === entry.path;

  return (
    <>
      <div
        className="cwd-tree-row"
        role="treeitem"
        aria-expanded={isDirectory ? isExpanded : undefined}
        style={{ paddingLeft: `${12 + depth * 16}px` }}
      >
        {isDirectory ? (
          <button
            type="button"
            className="ui-row cwd-tree-button directory"
            onClick={() => onToggleDirectory(entry.path)}
          >
            <span className={`cwd-tree-caret ${isExpanded ? "expanded" : ""}`}>
              ▸
            </span>
            <span className="cwd-tree-name" title={entry.path}>
              {entry.name}
            </span>
          </button>
        ) : (
          <button
            type="button"
            className="ui-row cwd-tree-button file"
            onClick={() => onOpenFile(entry.path)}
          >
            <DocumentIcon />
            <span className="cwd-tree-name" title={entry.path}>
              {entry.name}
            </span>
          </button>
        )}
      </div>
      {isDirectory && isExpanded ? (
        isLoading && childEntries.length === 0 ? (
          <div
            className="cwd-tree-loading"
            style={{ paddingLeft: `${28 + depth * 16}px` }}
          >
            {t("loading")}
          </div>
        ) : childEntries.length > 0 ? (
          childEntries.map((child) => (
            <CwdTreeEntryRow
              key={child.path}
              depth={depth + 1}
              entriesByPath={entriesByPath}
              entry={child}
              errorsByPath={errorsByPath}
              expandedDirectoryLookup={expandedDirectoryLookup}
              loadingPath={loadingPath}
              onOpenFile={onOpenFile}
              onToggleDirectory={onToggleDirectory}
            />
          ))
        ) : childError ? (
          <div
            className="cwd-tree-error"
            style={{ paddingLeft: `${28 + depth * 16}px` }}
          >
            {childError}
          </div>
        ) : (
          <div
            className="cwd-tree-loading"
            style={{ paddingLeft: `${28 + depth * 16}px` }}
          >
            {t("emptyDirectory")}
          </div>
        )
      ) : null}
    </>
  );
}

export function buildCwdTreeExpandedDirectoryLookup(
  expandedDirectories: readonly string[],
) {
  return new Set(expandedDirectories);
}

export function SkillLoadBadge({ skill }: {
  skill: { kind: ThreadSkill["kind"]; loadCount?: number | null };
}) {
  const { t } = useI18n("files");
  const kind = formatSkillKind(skill.kind);
  const count = skill.loadCount;
  const available = typeof count === "number" && Number.isInteger(count) && count >= 0;
  return (
    <span className={`skill-kind-badge ${skill.kind}`}>
      <span aria-hidden="true">{kind}{available ? ` · ${count}` : ""}</span>
      <span className="sr-only">
        {available ? t("skillLoads", { kind, count })
          : t("skillLoadsUnavailable", { kind })}
      </span>
    </span>
  );
}

function formatSkillKind(kind: ThreadSkill["kind"]) {
  switch (kind) {
    case "explicit":
      return filesText()("explicit");
    case "implicit":
      return filesText()("implicit");
    case "all":
      return filesText()("all");
    default:
      return kind;
  }
}

function previewLspState(preview: FilePreview) {
  return preview.lsp.lspStatus.phase;
}

function baseName(value: string) {
  const parts = value.split("/");
  return parts[parts.length - 1] || value;
}

function directoryName(value: string) {
  const index = value.lastIndexOf("/");
  return index > 0 ? value.slice(0, index) : ".";
}

function gitStatusLabel(status: string) {
  return status === "?" ? "U" : status;
}

function gitStatusClass(status: string) {
  switch (status) {
    case "A":
      return "added";
    case "D":
      return "deleted";
    case "R":
    case "C":
      return "renamed";
    case "?":
      return "untracked";
    default:
      return "modified";
  }
}

function trimPathTail(value: string) {
  return value.length > 48 ? `…${value.slice(-47)}` : value;
}
