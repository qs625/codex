import React, {
  useEffect,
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
  ChevronDownIcon,
  DocumentIcon,
  InitContextIcon,
  GridIcon,
  GearIcon,
  OpenIcon,
  PencilIcon,
  RefreshIcon,
  SaveIcon,
  TaskBoardIcon,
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
import { countActiveCommandItemsWithProcess } from "../lib/activeCommands";
import { isChatCompatCwd } from "../lib/chatCompat";
import { getContextUsageCategoryColor } from "../lib/contextUsage";
import { buildGitPanelViewModel, isGitGraphCommit } from "../lib/gitPanelView";
import { filePreviewOpenInBrowserActionVisible } from "../lib/filePreviewBrowser";
import { MarkdownContent, type OpenUserLink } from "../lib/markdown";
import { resolveRightPanelTabClick } from "../lib/rightPanelView";
import { nextProjectTaskWidenWidth } from "../lib/projectTaskBoard";
import { ProjectTaskBoardPanel } from "./ProjectTaskBoardPanel";
import type { BrowserAnnotationDraft } from "../lib/browserAnnotation";
import {
  hasWorkspaceObjectDragData,
  readWorkspaceObjectDragData,
  writeWorkspaceObjectDragData,
  type WorkspaceOpenableRightPanelObject,
  type WorkspaceObjectDragPayload,
} from "../lib/workspaceObjectDrag";
import { runtimeRestartPresentation, type RuntimeRestartProgress } from "../lib/runtimeRestartProgress";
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
  contextCapturedBytes,
  contextInspectorTitle,
  initialContextInspectorUiState,
  reduceContextInspectorUiState,
  type ContextInspectorMode,
  type InjectedContextItem,
} from "../lib/contextInspector";
import {
  buildWorkflowPanelViewModel,
  formatWorkflowTimestamp,
  type WorkflowRunView,
  type WorkflowStageView,
  type WorkflowTimelineItem,
} from "../lib/workflowProgress";
import type {
  FilePanelView,
  FileLocation,
  FilePreview,
  FileTreeEntry,
  RightPanelView,
  Thread,
  ThreadGoal,
  ThreadPlanStep,
  ThreadPlanUpdate,
  ThreadSkill,
  TodoCardItem,
  WorkflowSummary,
} from "../types";

export {
  BrowserPanel,
  browserBoundsFromElement,
  browserBoundsMatch,
  browserTabLabel,
  completeBrowserNavigationRequest,
  currentBrowserPanelApi,
  nextBrowserBoundsSequence,
  normalizeBrowserPanelState,
  resolveCreatedWorkspaceBrowserTab,
  runBrowserNavigationRequest,
  runBrowserDevToolsCommand,
  resolveBrowserPanelChromeLabels,
  resolveBrowserPanelTabSelection,
  shouldClearBrowserLocalError,
  shouldApplyBrowserCommandError,
  shouldApplyBrowserStateRevision,
} from "./BrowserPanel";
export type {
  BrowserPanelTabState,
  BrowserWorkspaceTabDescriptor,
} from "./BrowserPanel";
export { resolveThreadAnalysisCommandFocus } from "../lib/threadAnalysisCommandFocus";
export type { ThreadAnalysisCommandFocusTarget } from "../lib/threadAnalysisCommandFocus";
export {
  filePreviewIdentity,
  shouldClearGitDiffPreviewForFilePreviewChange,
} from "./useGitDiffPreviewController";
export type {
  GitDiffPreviewSnapshot,
  GitDiffPreviewState,
} from "./useGitDiffPreviewController";
export {
  beginFilePreviewEdit,
  beginFilePreviewSave,
  cancelFilePreviewEdit,
  completeFilePreviewSave,
  failFilePreviewSave,
  syncFilePreviewEditState,
  updateFilePreviewDraft,
} from "./useFilePreviewEditController";
export { resolvePreviewDefinitionPosition } from "./useFilePreviewDefinitionController";

type GoalActionKind = "set" | "pause" | "resume" | "clear";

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
import { projectTasksText } from "../i18n/catalogs/projectTasks";
import { initText } from "../i18n/catalogs/initContext";
import { filesText } from "../i18n/catalogs/files";
import { displayUiError } from "../lib/shared";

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

function formatTokenCount(value: number | null) {
  if (!value || value <= 0) {
    return "0";
  }
  if (value >= 1_000_000) {
    return `${Math.round((value / 1_000_000) * 10) / 10}M`;
  }
  if (value >= 1_000) {
    return `${Math.round(value / 100) / 10}K`;
  }
  return String(value);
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
  availableWorkflows,
  isCollapsed,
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
  onSetRightPanelWidth,
  rightPanelWidth,
  onSendProjectTaskMessage,
  onSetFilePanelView,
  onToggleTreeDirectory,
  onCancelGoal,
  onPauseGoal,
  onResumeGoal,
  runtimeRestartProgress = null,
  fileTreeEntriesByPath,
  fileTreeErrorsByPath,
  fileTreeLoadingPath,
  expandedTreeDirectories,
  planUpdate,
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
  availableWorkflows: WorkflowSummary[];
  isCollapsed: boolean;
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
  onSetRightPanelWidth?: (width: number) => void;
  rightPanelWidth?: number;
  onSendProjectTaskMessage?: (text: string) => Promise<void>;
  onSetFilePanelView: (value: FilePanelView) => void;
  onToggleTreeDirectory: (path: string) => void;
  onCancelGoal: () => void;
  onPauseGoal: () => void;
  onResumeGoal: () => void;
  runtimeRestartProgress?: RuntimeRestartProgress | null;
  fileTreeEntriesByPath: Record<string, FileTreeEntry[]>;
  fileTreeErrorsByPath: Record<string, string>;
  fileTreeLoadingPath: string | null;
  expandedTreeDirectories: string[];
  planUpdate: ThreadPlanUpdate | null;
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
}) {
  const { t, locale } = useI18n("workspace");
  const gitController = useGitSnapshotController({ cwd: thread?.cwd ?? null });
  const gitChangeCount = buildGitPanelViewModel(gitController.snapshot).changeCount;
  const todoStats = useMemo(() => buildTodoStats(todoItems), [todoItems]);
  const threadAnalysis = buildThreadAnalysis(
    thread,
    availableSkillCount,
    modelContextWindowOverride,
  );
  const workflowPanel = useMemo(
    () => buildWorkflowPanelViewModel(thread, availableWorkflows),
    [availableWorkflows, thread, locale],
  );
  const { contextUsage } = threadAnalysis;
  const [terminalCommandFocusRequest, setTerminalCommandFocusRequest] =
    useState<TerminalCommandFocusRequest | null>(null);
  const [terminalPanelFocusRequestToken, setTerminalPanelFocusRequestToken] =
    useState(0);
  const [contextTooltipVisible, setContextTooltipVisible] = useState(false);
  const initContextScrollByThreadRef = useRef<Map<string, number>>(new Map());
  const [projectTaskCount, setProjectTaskCount] = useState(0);
  const [projectTaskCreateOpen, setProjectTaskCreateOpen] = useState(false);
  const projectTaskWiden = useProjectTaskWiden({
    active: activeView === "project-task-board" && !isCollapsed,
    currentWidth: rightPanelWidth,
    onSetRightPanelWidth,
  });
  // The board unmounts when the user switches views, so a count it reported
  // for one project would otherwise linger on the rail badge for another
  // thread. Clearing on deactivate keeps the badge honest; opening the board
  // refetches and reports the real count.
  const isProjectTaskBoardActive =
    activeView === "project-task-board" && !isCollapsed;
  useEffect(() => {
    if (!isProjectTaskBoardActive) {
      setProjectTaskCount(0);
      setProjectTaskCreateOpen(false);
    }
  }, [isProjectTaskBoardActive]);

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
      className={`right-panel ${isCollapsed ? "collapsed" : ""}${activeView === "context-inspector" ? " init-context-active" : ""}`}
    >
      <div className="right-panel-body">
        {!isCollapsed ? (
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
                planUpdate={planUpdate}
                runtimeRestartProgress={runtimeRestartProgress}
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
            ) : activeView === "workflow" ? (
              <WorkflowPanel model={workflowPanel} />
            ) : activeView === "project-task-board" ? (
              <ProjectTaskBoardPanel
                cwd={
                  thread && !isChatCompatCwd(thread.cwd) ? thread.cwd : null
                }
                active={!isCollapsed}
                isWidened={projectTaskWiden.isWidened}
                widenHintVisible={projectTaskWiden.isWidened}
                onToggleWiden={projectTaskWiden.toggle}
                createFormOpen={projectTaskCreateOpen}
                onRequestCreate={() => setProjectTaskCreateOpen(true)}
                onCloseCreate={() => setProjectTaskCreateOpen(false)}
                onTaskCreated={() => {
                  setProjectTaskCreateOpen(false);
                }}
                onTaskCountChange={setProjectTaskCount}
                onSendTaskMessage={onSendProjectTaskMessage}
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
                badge:
                  todoStats.openCount > 0
                    ? String(todoStats.openCount)
                    : threadAnalysis.monitors.totalCount > 0
                      ? String(threadAnalysis.monitors.totalCount)
                      : contextUsage.loadedSkills > 0
                        ? String(contextUsage.loadedSkills)
                        : "",
              },
              {
                view: "context-inspector",
                label: t("init"),
                icon: <InitContextIcon />,
                badge: contextInspectorItem ? "1" : "",
              },
              {
                view: "preview",
                label: t("preview"),
                icon: <DocumentIcon />,
                badge: preview ? "1" : "",
              },
              {
                view: "git",
                label: t("gitChanges"),
                icon: <BranchIcon />,
                badge:
                  gitChangeCount !== null && gitChangeCount > 0
                    ? String(gitChangeCount)
                    : "",
              },
              {
                view: "browser",
                label: t("browser"),
                icon: <BrowserIcon />,
                badge: "",
              },
              {
                view: "terminal",
                label: t("terminal"),
                icon: <TerminalIcon />,
                badge: String(countActiveCommandItemsWithProcess(thread) || ""),
              },
              {
                view: "workflow",
                label: t("workflow"),
                icon: <GridIcon />,
                badge:
                  workflowPanel.selectedRun?.statusTone === "running"
                    ? "1"
                    : workflowPanel.runs.length > 0
                      ? String(workflowPanel.runs.length)
                      : "",
              },
              {
                view: "project-task-board",
                label: projectTasksText()("view"),
                icon: <TaskBoardIcon />,
                badge: projectTaskCount > 0 ? String(projectTaskCount) : "",
              },
            ] satisfies Array<{
              view: RightPanelView;
              label: string;
              icon: ReactNode;
              badge: string;
            }>
          ).map((item) => (
            <button
              key={item.view}
              type="button"
              draggable={workspaceObjectKindForView(item.view) != null}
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
                const next = resolveRightPanelTabClick({
                  activeView,
                  clickedView: item.view,
                  isCollapsed,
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
              {item.badge ? (
                <span className="panel-rail-badge">{item.badge}</span>
              ) : null}
            </button>
          ))}
        </nav>
      </div>
    </aside>
  );
}

/**
 * Temporary widen for the project task board only.
 *
 * Remembers the width on first widen and restores it when the board is
 * toggled off, the view changes, or the panel collapses. Never persisted and
 * never global: the board is a peer of the conversation, not a workspace.
 */
function useProjectTaskWiden({
  active,
  currentWidth,
  onSetRightPanelWidth,
}: {
  active: boolean;
  currentWidth?: number;
  onSetRightPanelWidth?: (width: number) => void;
}) {
  const [isWidened, setIsWidened] = useState(false);
  const restoreWidthRef = useRef<number | null>(null);
  // Keep the latest non-widened width so restore returns to what the user
  // actually had, not a hard-coded default ratio.
  const narrowWidthRef = useRef<number | null>(currentWidth ?? null);
  if (!isWidened && currentWidth != null) {
    narrowWidthRef.current = currentWidth;
  }

  const restore = () => {
    setIsWidened(false);
    const restoreWidth = restoreWidthRef.current;
    restoreWidthRef.current = null;
    if (restoreWidth != null && onSetRightPanelWidth) {
      onSetRightPanelWidth(restoreWidth);
    }
  };

  // Leaving the board or collapsing the panel restores the previous width.
  useEffect(() => {
    if (!active && isWidened) {
      restore();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, isWidened]);

  return {
    isWidened,
    toggle: () => {
      if (!onSetRightPanelWidth) {
        return;
      }
      if (isWidened) {
        restore();
        return;
      }
      const viewportWidth =
        typeof window === "undefined" ? 1440 : window.innerWidth;
      const currentWidth =
        narrowWidthRef.current ?? Math.round(viewportWidth * 0.31);
      restoreWidthRef.current = currentWidth;
      setIsWidened(true);
      onSetRightPanelWidth(nextProjectTaskWidenWidth(viewportWidth));
    },
  };
}

function WorkflowPanel({
  model,
}: {
  model: ReturnType<typeof buildWorkflowPanelViewModel>;
}) {
  const t = workspaceText();
  const run = model.selectedRun;
  return (
    <div className="skills-panel workflow-panel">
      <header className="panel-content-header">
        <div className="panel-content-copy">
          <h2>{run ? run.workflowName : t("workflow")}</h2>
        </div>
        {run ? (
          <span className={`workflow-status-pill ${run.statusTone}`}>
            {run.statusLabel}
          </span>
        ) : null}
      </header>

      <div className="skills-scroll workflow-scroll">
        {run ? (
          <>
            <WorkflowRunSummary run={run} />
            <WorkflowStageRail run={run} />
            <WorkflowTimeline timeline={run.timeline} />
          </>
        ) : (
          <WorkflowEmptyState availableWorkflows={model.availableWorkflows} />
        )}
      </div>
    </div>
  );
}

function WorkflowRunSummary({ run }: { run: WorkflowRunView }) {
  const t = workspaceText();
  return (
    <section className="workflow-summary-card">
      <div className="workflow-summary-grid">
        <WorkflowSummaryMetric
          label={t("runner")}
          value={run.runnerStatus || t("unknown")}
        />
        <WorkflowSummaryMetric
          label={t("run")}
          value={run.statusLabel}
          tone={run.statusTone}
        />
        <WorkflowSummaryMetric
          label={t("updated")}
          value={formatWorkflowTimestamp(run.updatedAt)}
        />
      </div>
      <div className="workflow-message" title={run.message}>
        {run.message || t("noWorkflowMessage")}
      </div>
      <div className="workflow-run-meta">
        <span title={run.runId}>{run.runId}</span>
        <span>{run.source}</span>
      </div>
    </section>
  );
}

function WorkflowSummaryMetric({
  label,
  value,
  tone = "unknown",
}: {
  label: string;
  value: string;
  tone?: WorkflowRunView["statusTone"];
}) {
  return (
    <div className={`workflow-summary-metric ${tone}`}>
      <span>{label}</span>
      <strong title={value}>{value}</strong>
    </div>
  );
}

function WorkflowStageRail({ run }: { run: WorkflowRunView }) {
  const t = workspaceText();
  return (
    <section className="context-section-card workflow-graph-card">
      <div className="context-section-header">
        <div>
          <span className="context-section-eyebrow">{t("graph")}</span>
          <strong>{t("stages")}</strong>
        </div>
        <span className={`workflow-graph-source ${run.graphSource}`}>
          {run.graphSource}
        </span>
      </div>

      {run.stages.length > 0 ? (
        <ol className="workflow-stage-list" aria-label={t("workflowStages")}>
          {run.stages.map((stage, index) => (
            <WorkflowStageRow
              key={stage.id}
              isLast={index === run.stages.length - 1}
              stage={stage}
            />
          ))}
        </ol>
      ) : (
        <div className="workflow-graph-empty">{t("graphUnavailable")}</div>
      )}

      {run.graphNote ? (
        <p className="workflow-graph-note">{run.graphNote}</p>
      ) : null}
    </section>
  );
}

function WorkflowStageRow({
  isLast,
  stage,
}: {
  isLast: boolean;
  stage: WorkflowStageView;
}) {
  return (
    <li className={`workflow-stage-row ${stage.status}`}>
      <span className="workflow-stage-marker" aria-hidden="true">
        <span className="workflow-stage-dot" />
        {!isLast ? <span className="workflow-stage-line" /> : null}
      </span>
      <span className="workflow-stage-label">{stage.label}</span>
      <span className={`workflow-stage-status ${stage.status}`}>
        {formatWorkflowStageStatus(stage.status)}
      </span>
    </li>
  );
}

function WorkflowTimeline({ timeline }: { timeline: WorkflowTimelineItem[] }) {
  const t = workspaceText();
  return (
    <section className="context-section-card workflow-timeline-card">
      <div className="context-section-header">
        <div>
          <span className="context-section-eyebrow">{t("progress")}</span>
          <strong>{t("recentEvents")}</strong>
        </div>
        <span className="context-inline-metric">
          {t("events", { count: timeline.length })}
        </span>
      </div>

      <div className="workflow-timeline-list">
        {timeline.map((item) => (
          <article key={item.id} className="workflow-timeline-row">
            <div className="workflow-timeline-main">
              <div className="workflow-timeline-head">
                <strong>{item.label}</strong>
                <span className={`workflow-status-pill ${item.statusTone}`}>
                  {item.statusLabel}
                </span>
              </div>
              <span title={item.message}>
                {item.message || item.runnerStatus}
              </span>
              <time dateTime={new Date(item.updatedAt * 1000).toISOString()}>
                {formatWorkflowTimestamp(item.updatedAt)}
              </time>
            </div>
          </article>
        ))}
      </div>
    </section>
  );
}

function WorkflowEmptyState({
  availableWorkflows,
}: {
  availableWorkflows: WorkflowSummary[];
}) {
  const t = workspaceText();
  return (
    <div className="workflow-empty-state">
      <div className="empty-card">
        <p>{t("noWorkflow")}</p>
      </div>
      {availableWorkflows.length > 0 ? (
        <section className="context-section-card workflow-available-card">
          <div className="context-section-header">
            <div>
              <span className="context-section-eyebrow">{t("available")}</span>
              <strong>{t("workflows")}</strong>
            </div>
            <span className="context-inline-metric">
              {availableWorkflows.length}
            </span>
          </div>
          <div className="workflow-available-list">
            {availableWorkflows.slice(0, 5).map((workflow) => (
              <article key={workflow.id} className="workflow-available-row">
                <strong>{workflow.name || workflow.id}</strong>
                <span>{workflow.description || workflow.id}</span>
              </article>
            ))}
          </div>
        </section>
      ) : null}
    </div>
  );
}

function formatWorkflowStageStatus(status: WorkflowStageView["status"]) {
  const t = workspaceText();
  switch (status) {
    case "completed":
      return t("done");
    case "current":
      return t("current");
    case "failed":
      return t("failed");
    case "aborted":
      return t("aborted");
    case "pending":
      return t("waiting");
    default:
      return t("unknown");
  }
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
  planUpdate,
  runtimeRestartProgress,
}: {
  analysis: ThreadAnalysis;
  goal: ThreadGoal | null;
  goalAction: GoalActionKind | null;
  goalActionError: string | null;
  onFocusCommandMonitor: (monitor: MonitorSummary) => void;
  onCancelGoal: () => void;
  onPauseGoal: () => void;
  onResumeGoal: () => void;
  planUpdate: ThreadPlanUpdate | null;
  runtimeRestartProgress: RuntimeRestartProgress | null;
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

  return (
    <div className="skills-panel context-usage-panel">
      <header className="panel-content-header">
        <div className="panel-content-copy">
          <h2>{t("analysis")}</h2>
          <span className="thread-analysis-metadata">
            {t("lifetime", { duration: runtime.lifetimeLabel, count: runtime.compactionCount })}
          </span>
        </div>
      </header>

      <div className="skills-scroll">
        <RuntimeRestartProgressCard progress={runtimeRestartProgress} />

        <GoalDetailPanel
          goal={goal}
          action={goalAction}
          actionError={goalActionError}
          onCancel={onCancelGoal}
          onPause={onPauseGoal}
          onResume={onResumeGoal}
        />

        <CurrentPlanCard planUpdate={planUpdate} />

        <section className="context-budget-card">
          <div className="context-budget-header">
            <div>
              <h3 className="analysis-section-title">{t("context")}</h3>
              <strong>
                {contextUsage.hasBudgetData
                  ? `${contextUsage.budgetUsedPercent}%`
                  : t("unavailable")}
              </strong>
            </div>
            <span className="context-budget-note">
              {contextUsage.hasBudgetData
                ? `${formatTokenCount(contextUsage.usedTokens)} / ${formatTokenCount(contextUsage.contextWindowTokens)}`
                : t("waitingUsage")}
            </span>
          </div>
          <div className="context-category-row">
            {contextUsage.categories.map((category) => (
              <div key={category.id} className="context-category-pill"
                title={category.unknown ? t("reasoningEstimateUnknown") : t("categoryAllocationEstimate")}
                aria-label={`${category.label}: ${category.unknown ? t("unknown") : `${category.sharePercent}%`}. ${category.unknown ? t("reasoningEstimateUnknown") : t("categoryAllocationEstimate")}`}>
                <span
                  className="context-category-dot"
                  style={{
                    backgroundColor: getContextUsageCategoryColor(category.id),
                  }}
                />
                <span className="context-category-pill-label">
                  {category.label}
                </span>
                <span className="context-category-pill-value">
                  {category.unknown ? t("unknown") : `${category.sharePercent}%`}
                </span>
              </div>
            ))}
          </div>
        </section>

        <section className="context-section-card">
          <div className="context-section-header">
            <h3 className="analysis-section-title">{t("monitors")}</h3>
            <span className="context-inline-metric">
              {t("monitorCount", { items: t("items", { count: displayedMonitorCount }), events: t("events", { count: displayedEventCount }) })}
            </span>
          </div>

          <div className="monitor-section-list">
            {displayedMonitorSections.map((section) => (
              <div key={section.kind} className="monitor-section">
                <div className="monitor-section-title">
                  <span className={`monitor-kind-dot ${section.kind}`} />
                  <span>{section.title}</span>
                </div>
                {section.monitors.length > 0 ? (
                  <div className="monitor-list">
                    {section.monitors.map((monitor) =>
                      monitor.kind === "command" ? (
                        <button
                          key={monitor.id}
                          type="button"
                          className="monitor-row clickable"
                          aria-label={t("openMonitor", { label: monitor.label })}
                          onClick={() => onFocusCommandMonitor(monitor)}
                        >
                          <MonitorRowContent monitor={monitor} />
                        </button>
                      ) : (
                        <article key={monitor.id} className="monitor-row">
                          <MonitorRowContent monitor={monitor} />
                        </article>
                      ),
                    )}
                  </div>
                ) : (
                  <div className="monitor-empty">{section.emptyLabel}</div>
                )}
              </div>
            ))}
          </div>
        </section>

        <section className="context-section-card">
          <div className="context-section-header">
            <h3 className="analysis-section-title">{t("skills")}</h3>
            <span className="context-inline-metric">
              {contextUsage.loadedSkills} / {contextUsage.totalSkills}
            </span>
          </div>

          {contextUsage.loadedConcreteSkills.length > 0 ? (
            <div className="context-skill-list">
              {contextUsage.loadedConcreteSkills.map((skill) => (
                <article
                  key={`${skill.kind}:${skill.path}:${skill.name}`}
                  className="context-skill-row"
                >
                  <div className="context-skill-copy">
                    <strong>{skill.name}</strong>
                  </div>
                  <SkillLoadBadge skill={skill} />
                </article>
              ))}
            </div>
          ) : (
            <div className="empty-card">
              <p>{t("noSkills")}</p>
            </div>
          )}
        </section>
        <ScheduleAgenda groups={monitors.scheduleAgenda} />
      </div>
    </div>
  );
}

function contextSectionLabel(
  section: InjectedContextItem["sections"][number],
  index: number,
  structured: ReturnType<typeof buildContextSectionPresentation>["structured"],
) {
  const t = initText();
  return structured ? t(structured.type) : section.label.trim() || t("section", { index: index + 1 });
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
  const inspectorRef = useRef<HTMLDivElement | null>(null);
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
    ? buildContextSectionPresentation(selectedSection.structured)
    : null;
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

  return (
    <div ref={inspectorRef} className="skills-panel context-inspector-panel">
      {showHeader ? (
        <header className="panel-content-header context-inspector-header">
          <div className="panel-content-copy">
            <h2 id="context-inspector-title" tabIndex={-1}>
              {t("title")}
            </h2>
          </div>
        </header>
      ) : null}

      <div
        className={
          showHeader
            ? "skills-scroll context-inspector-scroll"
            : "context-inspector-content"
        }
      >
        <section className="context-inspector-identity">
          <strong>{contextInspectorTitle(item)}</strong>
          {item.preview ? <p>{item.preview}</p> : null}
          {item.injectionReason ? (
            <p>{t("injectionReason", { reason: item.injectionReason })}</p>
          ) : null}
          <div className="context-inspector-metrics">
            <span>
              {t("sectionCount", { count: item.sections.length })}
            </span>
            <span>{t("captured", { size: formatByteSize(contextCapturedBytes(item)) })}</span>
          </div>
        </section>
        <label className="context-inspector-selector">
          <span className="sr-only">{t("sectionSelector")}</span>
          <select
            aria-label={t("sectionSelector")}
            value={selectedSection ? selectedSectionIndex! : ""}
            onChange={(event) =>
              onSelectSection?.(event.target.value === "" ? null : Number(event.target.value))
            }
          >
            <option value="">{t("sections")}</option>
            {item.sections.map((section, index) => (
              <option key={`${section.id ?? section.label}:${index}`} value={index}>
                {contextSectionLabel(
                  section,
                  index,
                  buildContextSectionPresentation(section.structured).structured,
                )}
              </option>
            ))}
          </select>
        </label>

        {selectedSection && selectedPresentation ? (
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
        ) : (
          <ContextInspectorOverview
            item={item}
            onSelectSection={onSelectSection}
          />
        )}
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
        <header className="panel-content-header context-inspector-header">
          <div className="panel-content-copy">
            <h2 id="context-inspector-title" tabIndex={-1}>
              {t("title")}
            </h2>
          </div>
        </header>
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
              <span>{t("reading")}</span>
            </section>
          ) : requestedItemId === null ? (
            <section className="context-inspector-empty">
              <strong>{t("noCurrent")}</strong>
              <span>{t("noEffective")}</span>
            </section>
          ) : !item ? (
            <section className="context-inspector-unavailable" role="alert">
              <strong>{t("unavailable")}</strong>
              <span>
                {t("identityMissing")}
              </span>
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

function ContextInspectorOverview({
  item,
  onSelectSection,
}: {
  item: InjectedContextItem;
  onSelectSection?: (sectionIndex: number) => void;
}) {
  const t = initText();
  if (item.sections.length === 0) {
    return (
      <section className="context-inspector-empty">
        <strong>{t("noSections")}</strong>
        <span>{t("noSectionText")}</span>
      </section>
    );
  }

  return (
    <section
      className="context-inspector-section-list"
      aria-label={t("capturedSections")}
    >
      {item.sections.map((section, index) => {
        const presentation = buildContextSectionPresentation(
          section.structured,
        );
        return (
          <button
            key={`${section.label}:${index}`}
            type="button"
            className="context-inspector-section-row"
            onClick={() => onSelectSection?.(index)}
          >
            <span className={`context-section-kind ${presentation.kind}`} />
            <span className="context-inspector-section-copy">
              <strong>{contextSectionLabel(section, index, presentation.structured)}</strong>
              {presentation.structured && section.label ? <small>{t("capturedLabel", { label: section.label })}</small> : null}
            </span>
            <span className="context-inspector-section-size">
              {formatByteSize(
                new TextEncoder().encode(section.text).byteLength,
              )}
            </span>
          </button>
        );
      })}
    </section>
  );
}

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
  const mode =
    presentation.availability === "structured"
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
          <div>
            <h3 className="sr-only" tabIndex={-1}>{presentation.structured ? t(presentation.structured.type) : label.trim() || t("section", { index: index + 1 })}</h3>
            {presentation.structured && label ? <span className="context-inline-metric">{t("capturedLabel", { label })}</span> : null}
          </div>
          <div className="context-inspector-header-actions">
            {mode === "structured" ? <ContextCopyButton label={t("copySection")} text={text} /> : null}
            {mode === "structured" && presentation.structured ? (
              <ContextCopyButton
                label={t("copyStructured")}
                text={JSON.stringify(presentation.structured, null, 2)}
              />
            ) : null}
            {mode === "structured" && collapseAll ? (
              <button
                type="button"
                className="context-inspector-collapse"
                onClick={collapseAll}
              >
                {t("collapseAll")}
              </button>
            ) : null}
          </div>
        </div>
        <div
          className="context-inspector-mode-switch"
          role="group"
          aria-label={t("presentation")}
        >
          <button
            type="button"
            className={mode === "structured" ? "selected" : ""}
            disabled={presentation.availability !== "structured"}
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
        {mode === "structured" && presentation.structured ? (
          <StructuredContextFacts
            structured={presentation.structured}
            sectionKey={sectionKey}
            expandedKeys={uiState.expandedKeys}
            onToggle={(disclosureKey) =>
              dispatchUi({ type: "toggleDisclosure", disclosureKey })
            }
          />
        ) : mode === "exact" ? null : (
          <p className="context-inspector-empty-copy">
            {t("unavailableSentence")}
          </p>
        )}
        {presentation.availability !== "structured" ? (
          <div className="context-inspector-unavailable" role="status">
            <strong>{t("unavailableTitle")}</strong>
            <span>{structuredUnavailableCopy(presentation.availability)}</span>
          </div>
        ) : null}
      </section>

      <section className="context-inspector-exact" hidden={mode !== "exact"}>
        <div className="context-section-header">
          <div className="context-inspector-header-actions">
            <span className="context-inline-metric">
              {formatByteSize(new TextEncoder().encode(text).byteLength)}
            </span>
            <ContextCopyButton label={t("copyExact")} text={text} />
          </div>
        </div>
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
        onClick={() => {
          void copyContextText(text).then((copied) =>
            setStatus(copied ? "copied" : "failed"),
          );
        }}
      >
        {label}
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
        <>
          <ContextFactList
            facts={[[t("availability"), statusBadge(structured.available)]]}
          />
          <p className="context-inspector-note">
            {t("noConnectors")}
          </p>
        </>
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
                  [t("plugin"), skill.pluginId ?? t("none")],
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
    case "agents":
      return (
        <CollectionRenderer
          emptyCopy={t("noAgents")}
          items={structured.agents.map((agent, itemIndex) => ({
            key: `${itemIndex}`,
            title: agent.name,
            summary: agent.description,
            meta: agent.source ?? t("sourceNotRecorded"),
            detail: (
              <ContextFactList
                facts={[
                  [t("description"), agent.description, true],
                  [t("source"), agent.source ?? t("notRecorded")],
                ]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="agents"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
          footer={<span>{t("omittedCount", { count: structured.omittedCount })}</span>}
        />
      );
    case "plugins":
      return (
        <CollectionRenderer
          emptyCopy={t("noPlugins")}
          items={structured.plugins.map((plugin, itemIndex) => ({
            key: `${itemIndex}`,
            title: plugin.displayName,
            summary: plugin.description ?? t("noDescription"),
            detail: (
              <ContextFactList
                facts={[
                  [t("description"), plugin.description ?? t("notRecorded"), true],
                ]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="plugins"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
          footer={<span>{t("unknownAvailability")}</span>}
        />
      );
    case "agentRole":
      return (
        <>
          <ContextFactList
            facts={[
              [t("role"), structured.name],
              [t("source"), structured.source ?? t("notRecorded")],
            ]}
          />
          <p className="context-inspector-note">
            {t("exactRole")}
          </p>
        </>
      );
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
    case "multiAgentContext":
      return (
        <>
          <ContextFactList facts={[[t("currentThread"), structured.currentThreadPath || t("unknownPath")]]} />
          <h4>{t("directSubagents")}</h4>
          {structured.directSubagentPaths.length > 0 ? (
            <ul className="context-inspector-compact-list">
              {structured.directSubagentPaths.map((path) => (
                <li key={path}>{path}</li>
              ))}
            </ul>
          ) : (
            <TypedEmpty copy={t("noSubagents")} />
          )}
        </>
      );
    case "runtimeActivity":
      return (
        <div className="context-inspector-status-groups">
          <p className="context-inspector-snapshot-note">
            {t("snapshot")}
          </p>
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
      return assertNever(structured);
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

function structuredUnavailableCopy(
  availability: ReturnType<
    typeof buildContextSectionPresentation
  >["availability"],
): string {
  const t = initText();
  switch (availability) {
    case "missing":
      return t("noTyped");
    case "malformed":
      return t("malformed");
    case "unknown":
      return t("unrecognized");
    case "structured":
      return "";
    default:
      return assertNever(availability);
  }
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
      return assertNever(schema);
  }
}

function yesNo(value: boolean): string {
  return value ? initText()("yes") : initText()("no");
}

function assertNever(value: never): never {
  throw new Error(
    `Unhandled structured context variant: ${JSON.stringify(value)}`,
  );
}

function RuntimeRestartProgressCard({
  progress,
}: {
  progress: RuntimeRestartProgress | null;
}) {
  const t = workspaceText();
  if (!progress) {
    return null;
  }
  const presentation = runtimeRestartPresentation(progress);
  const meta = [
    progress.requestId ? [t("request"), progress.requestId] : null,
    progress.releaseId ? [t("release"), progress.releaseId] : null,
    progress.activationId ? [t("activation"), progress.activationId] : null,
    progress.generationId ? [t("generation"), progress.generationId] : null,
    progress.supervisionKind === "degraded"
      ? [t("observedProcesses"), String(progress.observedProcessCount ?? 0)]
      : null,
    progress.supervisionKind === "degraded"
      ? [t("warnings"), String(progress.warningCount ?? 0)]
      : null,
    progress.supervisionKind === "direct_payload_observed_exited"
      ? [t("directExited"), t("yes")]
      : null,
    progress.supervisionKind === "legacy_takeover_complete"
      ? [t("observedExited"), String(progress.observedIdentityCount ?? 0)]
      : null,
  ].filter((item): item is [string, string] => Boolean(item));

  return (
    <section
      className={`context-section-card runtime-restart-card ${progress.status}`}
    >
      <div className="context-section-header">
        <div>
          <span className="context-section-eyebrow">{t("runtimeRestart")}</span>
          <strong>{presentation.stageLabel}</strong>
        </div>
        <span className={`runtime-restart-pill ${progress.status}`}>
          {formatRuntimeRestartStatus(progress.status)}
        </span>
      </div>
      <p className="runtime-restart-message">{presentation.message}</p>
      {progress.reason &&
      (progress.status === "failed" ||
        progress.status === "degraded") ? (
        <p className="runtime-restart-reason">{progress.reason}</p>
      ) : null}
      {meta.length > 0 ? (
        <dl className="runtime-restart-meta">
          {meta.map(([label, value], index) => (
            <div key={index}>
              <dt>{label}</dt>
              <dd title={value}>{value}</dd>
            </div>
          ))}
        </dl>
      ) : null}
    </section>
  );
}

function formatRuntimeRestartStatus(status: RuntimeRestartProgress["status"]) {
  const t = workspaceText();
  switch (status) {
    case "active":
      return t("running");
    case "completed":
      return t("completed");
    case "degraded":
      return t("degraded");
    case "failed":
      return t("failed");
  }
}

function MonitorRowContent({ monitor }: { monitor: MonitorSummary }) {
  return (
    <>
      <div className="monitor-row-main">
        <strong title={monitor.label}>{monitor.label}</strong>
        <span title={monitor.detail}>{monitor.detail}</span>
        {shouldRenderMonitorLatestEvent(monitor) ? (
          <span title={monitor.latestEvent ?? undefined}>
            {monitor.latestEvent}
          </span>
        ) : null}
      </div>
      <span className={`monitor-status ${statusClassName(monitor.status)}`}>
        {monitor.statusLabel ?? monitor.status}
      </span>
    </>
  );
}

function ScheduleAgenda({ groups }: { groups: ScheduleAgendaGroup[] }) {
  const [collapsed, setCollapsed] = useState(false);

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

function GoalDetailPanel({
  action,
  actionError,
  goal,
  onCancel,
  onPause,
  onResume,
}: {
  action: GoalActionKind | null;
  actionError: string | null;
  goal: ThreadGoal | null;
  onCancel: () => void;
  onPause: () => void;
  onResume: () => void;
}) {
  const t = workspaceText();
  const primaryAction = getGoalPrimaryAction(goal);

  return (
    <section className="context-section-card goal-detail-card">
      <div className="context-section-header">
        <div>
          <h3 className="analysis-section-title">{t("goal")}</h3>
          {goal ? <span className="context-inline-metric">{formatGoalStatus(goal.status)}</span> : null}
        </div>
        <div className="goal-detail-actions">
          {primaryAction ? (
            <button
              type="button"
              className="goal-detail-cancel goal-detail-primary-action"
              disabled={!!action}
              title={primaryAction.title}
              onClick={primaryAction.kind === "pause" ? onPause : onResume}
            >
              {action === primaryAction.kind
                ? formatGoalActionProgress(action)
                : primaryAction.label}
            </button>
          ) : null}
          <button
            type="button"
            className="goal-detail-cancel"
            disabled={!goal || !!action}
            title={goal ? t("cancelGoal") : t("noActiveGoal")}
            onClick={onCancel}
          >
            {action === "clear" ? t("cancelling") : t("cancel")}
          </button>
        </div>
      </div>
      {goal ? (
        <>
          <p className="goal-detail-objective">{goal.objective}</p>
          <div className="goal-detail-metrics">
            <span>{formatGoalTokens(goal)}</span>
            <span>{formatGoalDuration(goal.timeUsedSeconds)}</span>
          </div>
        </>
      ) : (
        <p className="goal-detail-empty">{t("noGoal")}</p>
      )}
      {actionError ? (
        <p className="goal-detail-error" role="status">
          {t("goalError", { error: actionError })}
        </p>
      ) : null}
    </section>
  );
}

function getGoalPrimaryAction(goal: ThreadGoal | null) {
  const t = workspaceText();
  if (!goal) {
    return null;
  }

  switch (goal.status) {
    case "active":
      return {
        kind: "pause" as const,
        label: t("pause"),
        title: t("pauseGoal"),
      };
    case "paused":
      return {
        kind: "resume" as const,
        label: t("resume"),
        title: t("resumeGoal"),
      };
    case "budgetLimited":
    case "complete":
      return null;
  }
}

function formatGoalActionProgress(action: GoalActionKind) {
  const t = workspaceText();
  switch (action) {
    case "set":
      return t("setting");
    case "pause":
      return t("pausing");
    case "resume":
      return t("resuming");
    case "clear":
      return t("cancelling");
  }
}

function formatGoalStatus(status: ThreadGoal["status"]) {
  const t = workspaceText();
  switch (status) {
    case "active":
      return t("goalActive");
    case "paused":
      return t("goalPaused");
    case "budgetLimited":
      return t("budgetLimited");
    case "complete":
      return t("goalComplete");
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

function CurrentPlanCard({
  planUpdate,
}: {
  planUpdate: ThreadPlanUpdate | null;
}) {
  const t = workspaceText();
  const plan = planUpdate?.plan ?? [];
  return (
    <section
      className="context-section-card current-plan-card"
      aria-label={t("currentPlan")}
    >
      <div className="current-plan-header">
        <div>
          <h3 className="analysis-section-title">{t("plan")}</h3>
        </div>
        {plan.length > 0 ? (
          <span className="current-plan-count">
            {t("steps", { count: plan.length })}
          </span>
        ) : null}
      </div>
      {planUpdate?.explanation ? (
        <p className="current-plan-explanation">{planUpdate.explanation}</p>
      ) : null}
      {plan.length > 0 ? (
        <ol className="current-plan-list">
          {plan.map((step, index) => (
            <li key={`${step.status}:${index}:${step.step}`}>
              <span className={`plan-status-dot ${planStatusClass(step)}`} />
              <span className="current-plan-step">{step.step}</span>
              <span className={`plan-status-label ${planStatusClass(step)}`}>
                {formatPlanStatus(step.status)}
              </span>
            </li>
          ))}
        </ol>
      ) : (
        <div className="current-plan-empty">{t("noPlan")}</div>
      )}
    </section>
  );
}

function planStatusClass(step: ThreadPlanStep) {
  return step.status;
}

function formatPlanStatus(status: ThreadPlanStep["status"]) {
  const t = workspaceText();
  switch (status) {
    case "completed":
      return t("done");
    case "inProgress":
      return t("inProgress");
    case "blocked":
      return t("blocked");
    case "pending":
      return t("pending");
  }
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
      className="git-commit-file-row"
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
  const showPreviewHeaderEditControls = filePreviewHeaderEditControlsVisible({
    filePanelView,
    preview: showingGitDiffPreview ? null : preview,
    previewError: showingGitDiffPreview ? gitDiffErrorText : previewError,
    previewLoading: showingGitDiffPreview
      ? gitDiffPreviewLoading
      : previewLoading,
  });
  const showOpenPreviewInBrowserAction = filePreviewOpenInBrowserActionVisible({
    filePanelView,
    preview: showingGitDiffPreview ? null : preview,
    previewError: showingGitDiffPreview ? gitDiffErrorText : previewError,
    previewLoading: showingGitDiffPreview
      ? gitDiffPreviewLoading
      : previewLoading,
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
              {trimPath(threadRootPath)}
            </span>
          ) : null}
        </div>
        <div className="preview-header-actions">
          {previewHeaderEditActions}
          {showOpenPreviewInBrowserAction ? (
            <button
              type="button"
              className="panel-inline-action preview-open-browser-button"
              aria-label={t("openBrowser")}
              title={t("openInBrowser")}
              onClick={onOpenPreviewInBrowser}
            >
              <BrowserIcon />
            </button>
          ) : null}
          <button
            type="button"
            className="panel-inline-action preview-open-button"
            aria-label={t("openEditor")}
            onClick={onOpenPreviewExternally}
            disabled={!preview}
          >
            <OpenIcon />
          </button>
        </div>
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
          <div className="preview-header-actions">
            {previewHeaderEditActions}
            {showOpenPreviewInBrowserAction ? (
              <button
                type="button"
                className="panel-inline-action preview-open-browser-button"
                aria-label={t("openBrowser")}
                title={t("openInBrowser")}
                onClick={onOpenPreviewInBrowser}
              >
                <BrowserIcon />
              </button>
            ) : null}
            {filePanelView === "preview" ? (
              <button
                type="button"
                className="panel-inline-action preview-open-button"
                aria-label={t("openEditor")}
                onClick={onOpenPreviewExternally}
                disabled={!preview || showingGitDiffPreview}
              >
                <OpenIcon />
              </button>
            ) : null}
          </div>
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
                    theme="vs"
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
              theme="vs"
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
            theme="vs"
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
            className="cwd-tree-button directory"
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
            className="cwd-tree-button file"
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

function buildTodoStats(todoItems: TodoCardItem[]) {
  let todo = 0;
  let doing = 0;
  let blocked = 0;
  let done = 0;
  for (const item of todoItems) {
    switch (item.status) {
      case "todo":
        todo += 1;
        break;
      case "doing":
        doing += 1;
        break;
      case "blocked":
        blocked += 1;
        break;
      case "done":
        done += 1;
        break;
    }
  }
  return {
    todo,
    doing,
    blocked,
    done,
    openCount: todo + doing + blocked,
  };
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

function trimPath(value: string) {
  return value.length > 48 ? `…${value.slice(-47)}` : value;
}
