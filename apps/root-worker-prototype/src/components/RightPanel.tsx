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
import type * as Monaco from "monaco-editor";

import {
  ArrowLeftIcon,
  ArrowRightIcon,
  BranchIcon,
  BrowserIcon,
  ChevronDownIcon,
  DocumentIcon,
  GridIcon,
  GearIcon,
  OpenIcon,
  PencilIcon,
  PlusIcon,
  RefreshIcon,
  SaveIcon,
  StopIcon,
  TerminalIcon,
  XIcon,
} from "./icons";
import {
  BrowserPanel,
  type BrowserWorkspaceTabDescriptor,
} from "./BrowserPanel";
import { TerminalPanel } from "./TerminalPanel";
import { LocalImagePreview } from "./Conversation";
import { countActiveCommandItemsWithProcess } from "../lib/activeCommands";
import { isChatCompatCwd } from "../lib/chatCompat";
import { getContextUsageCategoryColor } from "../lib/contextUsage";
import { buildGitPanelViewModel, isGitGraphCommit } from "../lib/gitPanelView";
import { filePreviewOpenInBrowserActionVisible } from "../lib/filePreviewBrowser";
import { MarkdownContent, type OpenUserLink } from "../lib/markdown";
import { resolveRightPanelTabClick } from "../lib/rightPanelView";
import type { BrowserAnnotationDraft } from "../lib/browserAnnotation";
import {
  hasWorkspaceObjectDragData,
  readWorkspaceObjectDragData,
  writeWorkspaceObjectDragData,
  type WorkspaceOpenableRightPanelObject,
  type WorkspaceObjectDragPayload,
} from "../lib/workspaceObjectDrag";
import type { RuntimeRestartProgress } from "../lib/runtimeRestartProgress";
import type { TerminalCommandFocusRequest } from "../lib/terminalCommandFocus";
import {
  resolveThreadAnalysisCommandFocus,
  type ThreadAnalysisCommandFocusTarget,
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
  type InitContextSnapshot,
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
  currentBrowserPanelApi,
  nextBrowserBoundsSequence,
  normalizeBrowserPanelState,
  resolveCreatedWorkspaceBrowserTab,
  runBrowserDevToolsCommand,
  resolveBrowserPanelChromeLabels,
  resolveBrowserPanelTabSelection,
  shouldClearBrowserLocalError,
} from "./BrowserPanel";
export type {
  BrowserPanelTabState,
  BrowserWorkspaceTabDescriptor,
} from "./BrowserPanel";
export { resolveThreadAnalysisCommandFocus } from "../lib/threadAnalysisCommandFocus";
export type { ThreadAnalysisCommandFocusTarget } from "../lib/threadAnalysisCommandFocus";

type GoalActionKind = "set" | "pause" | "resume" | "clear";

type FilePreviewEditState = {
  mode: "readonly" | "editing" | "saving";
  path: string | null;
  baseContent: string;
  draft: string;
  error: string | null;
};

type GitSnapshot = Awaited<
  ReturnType<Window["codexDesktop"]["readGitSnapshot"]>
>;
type GitChange = GitSnapshot["changes"][number];
type GitGraphItem = GitSnapshot["graph"][number];
type GitGraphCommit = Extract<GitGraphItem, { type: "commit" }>;
type GitCommitFilesSnapshot = Awaited<
  ReturnType<Window["codexDesktop"]["readGitCommitFiles"]>
>;
type GitFileDiffSnapshot = Awaited<
  ReturnType<Window["codexDesktop"]["readGitFileDiff"]>
>;
type GitCommitFileDiffSnapshot = Awaited<
  ReturnType<Window["codexDesktop"]["readGitCommitFileDiff"]>
>;
type GitCommitFile = GitCommitFilesSnapshot["files"][number];
export type GitDiffPreviewSnapshot =
  | GitFileDiffSnapshot
  | GitCommitFileDiffSnapshot;
export type GitDiffPreviewState = {
  loading: boolean;
  diff: GitDiffPreviewSnapshot | null;
  error: string | null;
  targetId?: string | null;
  title?: string | null;
  subtitle?: string | null;
};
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
type PreviewDefinitionPositionEditor = {
  getModel(): {
    getWordAtPosition(position: PreviewDefinitionPosition): {
      startColumn: number;
      endColumn: number;
    } | null;
  } | null;
};
type PreviewDefinitionPosition = {
  lineNumber: number;
  column: number;
};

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
  onSetFilePanelView,
  onToggleTreeDirectory,
  onCancelGoal,
  onPauseGoal,
  onResumeGoal,
  runtimeRestartProgress = null,
  filePanelView,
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
  skills,
  thread,
  modelContextWindowOverride,
  todoItems,
  contextInspectorSnapshots = [],
  contextInspectorItem,
  contextInspectorRequestedItemId = null,
  contextInspectorSelectedSectionIndex = null,
  contextInspectorModes = {},
  contextInspectorHasNewSnapshot = false,
  contextInspectorLoading = false,
  onDismissNewContextSnapshot,
  onSelectContextInspectorSnapshot,
  onSelectContextInspectorSection,
  onUpdateContextInspectorMode,
  onViewLatestContextSnapshot,
}: {
  activeView: RightPanelView;
  browserNativeOverlayActive?: boolean;
  browserPanelResizing?: boolean;
  browserNavigationRequest?: { url: string; token: number } | null;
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
  onAddBrowserAnnotationToPrompt?: (draft: BrowserAnnotationDraft) => void;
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
  onReturnWorkspaceObject?: (payload: WorkspaceObjectDragPayload) => void;
  browserTabFocusRequest?: { tabId: string; token: number } | null;
  terminalTabFocusRequest?: { tabId: string; token: number } | null;
  detachedBrowserTabIds?: string[];
  detachedTerminalTabIds?: string[];
  onPreviewUpdated: (preview: FilePreview, rootId: string | null) => void;
  onSetActiveView: (value: RightPanelView) => void;
  onSetCollapsed: (value: boolean) => void;
  onSetFilePanelView: (value: FilePanelView) => void;
  onToggleTreeDirectory: (path: string) => void;
  onCancelGoal: () => void;
  onPauseGoal: () => void;
  onResumeGoal: () => void;
  runtimeRestartProgress?: RuntimeRestartProgress | null;
  filePanelView: FilePanelView;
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
  skills: ThreadSkill[];
  thread: Thread | null;
  modelContextWindowOverride?: number | null;
  todoItems: TodoCardItem[];
  contextInspectorSnapshots?: InitContextSnapshot[];
  contextInspectorItem?: InjectedContextItem | null;
  contextInspectorRequestedItemId?: string | null;
  contextInspectorSelectedSectionIndex?: number | null;
  contextInspectorModes?: Record<string, ContextInspectorMode>;
  contextInspectorHasNewSnapshot?: boolean;
  contextInspectorLoading?: boolean;
  onDismissNewContextSnapshot?: () => void;
  onSelectContextInspectorSnapshot?: (snapshotId: string) => void;
  onSelectContextInspectorSection?: (sectionIndex: number | null) => void;
  onUpdateContextInspectorMode?: (
    sectionKey: string,
    mode: ContextInspectorMode,
  ) => void;
  onViewLatestContextSnapshot?: () => void;
}) {
  const todoStats = useMemo(() => buildTodoStats(todoItems), [todoItems]);
  const threadAnalysis = buildThreadAnalysis(
    thread,
    availableSkillCount,
    modelContextWindowOverride,
  );
  const workflowPanel = useMemo(
    () => buildWorkflowPanelViewModel(thread, availableWorkflows),
    [availableWorkflows, thread],
  );
  const { contextUsage } = threadAnalysis;
  const [terminalCommandFocusRequest, setTerminalCommandFocusRequest] =
    useState<TerminalCommandFocusRequest | null>(null);
  const [terminalPanelFocusRequestToken, setTerminalPanelFocusRequestToken] =
    useState(0);
  const [gitDiffPreview, setGitDiffPreview] = useState<GitDiffPreviewState>({
    loading: false,
    diff: null,
    error: null,
  });
  const gitDiffRequestSequenceRef = useRef(0);
  const gitDiffRequestScopeByTargetRef = useRef<Map<string, number>>(new Map());
  const gitDiffBasePreviewKey = useRef<string | null>(null);
  const initContextScrollByThreadRef = useRef<Map<string, number>>(new Map());

  function updateGitDiffPreview(state: GitDiffPreviewState) {
    setGitDiffPreview(state);
    onGitDiffPreviewChange?.(state);
  }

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
  function clearGitDiffPreview() {
    gitDiffRequestSequenceRef.current += 1;
    if (!workspaceTabsEnabled) {
      gitDiffRequestScopeByTargetRef.current.clear();
    }
    gitDiffBasePreviewKey.current = null;
    updateGitDiffPreview({ loading: false, diff: null, error: null });
  }

  function beginGitDiffRequest(
    targetId: string,
    options: { exclusive?: boolean } = {},
  ) {
    const scope = gitDiffRequestSequenceRef.current + 1;
    gitDiffRequestSequenceRef.current = scope;
    if (options.exclusive) {
      gitDiffRequestScopeByTargetRef.current.clear();
    }
    gitDiffRequestScopeByTargetRef.current.set(targetId, scope);
    return scope;
  }

  function isCurrentGitDiffRequest(targetId: string, scope: number) {
    return gitDiffRequestScopeByTargetRef.current.get(targetId) === scope;
  }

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
  ): WorkspaceObjectDragPayload | null {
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
    view: RightPanelView | null,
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

  function openGitFileDiff(change: GitChange, mode: "staged" | "unstaged") {
    if (!thread || isChatCompatCwd(thread.cwd)) {
      return;
    }
    const targetId = `worktree:${thread.cwd}:${mode}:${change.originalPath ?? ""}:${change.path}`;
    const title = change.path.split("/").filter(Boolean).at(-1) ?? change.path;
    const subtitle = `${mode} diff · ${change.path}`;
    const scope = beginGitDiffRequest(targetId, {
      exclusive: !workspaceTabsEnabled,
    });
    gitDiffBasePreviewKey.current = filePreviewIdentity(preview, previewRootId);
    updateGitDiffPreview({
      loading: true,
      diff: null,
      error: null,
      targetId,
      title,
      subtitle,
    });
    if (!workspaceTabsEnabled) {
      onSetFilePanelView("preview");
      onSetActiveView("preview");
      onOpenWorkspaceFiles?.();
    }

    window.codexDesktop
      .readGitFileDiff(thread.cwd, {
        path: change.path,
        originalPath: change.originalPath,
        staged: mode === "staged",
      })
      .then((diff) => {
        if (isCurrentGitDiffRequest(targetId, scope)) {
          updateGitDiffPreview({
            loading: false,
            diff,
            error: diff.error,
            targetId,
            title,
            subtitle,
          });
        }
      })
      .catch((error) => {
        if (isCurrentGitDiffRequest(targetId, scope)) {
          updateGitDiffPreview({
            loading: false,
            diff: null,
            error:
              error instanceof Error
                ? error.message
                : "Failed to read Git diff.",
            targetId,
            title,
            subtitle,
          });
        }
      });
  }

  function openGitCommitFileDiff(commit: GitGraphCommit, file: GitCommitFile) {
    if (!thread || isChatCompatCwd(thread.cwd)) {
      return;
    }
    const targetId = `commit:${thread.cwd}:${commit.hash}:${file.originalPath ?? ""}:${file.path}`;
    const fileName = file.path.split("/").filter(Boolean).at(-1) ?? file.path;
    const shortHash = commit.hash.slice(0, 7);
    const title = `${fileName} diff`;
    const subtitle = `${shortHash} · ${file.path}`;
    const scope = beginGitDiffRequest(targetId, {
      exclusive: !workspaceTabsEnabled,
    });
    gitDiffBasePreviewKey.current = filePreviewIdentity(preview, previewRootId);
    updateGitDiffPreview({
      loading: true,
      diff: null,
      error: null,
      targetId,
      title,
      subtitle,
    });
    if (!workspaceTabsEnabled) {
      onSetFilePanelView("preview");
      onSetActiveView("preview");
      onOpenWorkspaceFiles?.();
    }

    window.codexDesktop
      .readGitCommitFileDiff(thread.cwd, {
        hash: commit.hash,
        path: file.path,
        originalPath: file.originalPath,
        status: file.status,
      })
      .then((diff) => {
        if (isCurrentGitDiffRequest(targetId, scope)) {
          updateGitDiffPreview({
            loading: false,
            diff,
            error: diff.error,
            targetId,
            title,
            subtitle,
          });
        }
      })
      .catch((error) => {
        if (isCurrentGitDiffRequest(targetId, scope)) {
          updateGitDiffPreview({
            loading: false,
            diff: null,
            error:
              error instanceof Error
                ? error.message
                : "Failed to read Git commit diff.",
            targetId,
            title,
            subtitle,
          });
        }
      });
  }

  useEffect(() => {
    const gitDiffActive =
      gitDiffPreview.loading ||
      Boolean(gitDiffPreview.diff) ||
      Boolean(gitDiffPreview.error);
    if (
      shouldClearGitDiffPreviewForFilePreviewChange({
        active: gitDiffActive,
        basePreviewKey: gitDiffBasePreviewKey.current,
        currentPreviewKey: filePreviewIdentity(preview, previewRootId),
      })
    ) {
      clearGitDiffPreview();
    }
  }, [
    gitDiffPreview.diff,
    gitDiffPreview.error,
    gitDiffPreview.loading,
    preview?.column,
    preview?.line,
    preview?.path,
    previewRootId,
  ]);
  const fileSourcePanelView: FilePanelView =
    !workspaceTabsEnabled &&
    (gitDiffPreview.loading || gitDiffPreview.diff || gitDiffPreview.error)
      ? "preview"
      : "tree";

  return (
    <aside
      className={`right-panel ${isCollapsed ? "collapsed" : ""}${activeView === "context-inspector" ? " init-context-active" : ""}`}
    >
      <div className="right-panel-body">
        {!isCollapsed ? (
          <div
            className="right-panel-content"
            onDragOver={(event) =>
              handleWorkspaceObjectReturnDragOver(event, null)
            }
            onDrop={(event) => handleWorkspaceObjectReturnDrop(event, null)}
          >
            {activeView === "context-inspector" ? (
              <ContextInspectorPanel
                threadId={thread?.id ?? null}
                scrollMemory={initContextScrollByThreadRef.current}
                snapshots={contextInspectorSnapshots}
                item={contextInspectorItem}
                requestedItemId={contextInspectorRequestedItemId}
                selectedSectionIndex={contextInspectorSelectedSectionIndex}
                modes={contextInspectorModes}
                hasNewSnapshot={contextInspectorHasNewSnapshot}
                loading={contextInspectorLoading}
                onDismissNewSnapshot={onDismissNewContextSnapshot}
                onSelectSnapshot={onSelectContextInspectorSnapshot}
                onSelectSection={onSelectContextInspectorSection}
                onUpdateMode={onUpdateContextInspectorMode}
                onViewLatest={onViewLatestContextSnapshot}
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
                changedFiles={threadAnalysis.changedFiles}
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
                onAddBrowserAnnotationToPrompt={
                  onAddBrowserAnnotationToPrompt
                }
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

        <nav className="panel-rail" aria-label="Right panel views">
          {(
            [
              {
                view: "skills",
                label: "Thread Analysis",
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
                label: "Init Context",
                icon: <DocumentIcon />,
                badge:
                  contextInspectorSnapshots.length > 0
                    ? String(contextInspectorSnapshots.length)
                    : "",
              },
              {
                view: "preview",
                label: "File Preview",
                icon: <DocumentIcon />,
                badge: preview ? "1" : "",
              },
              {
                view: "git",
                label: "Git Changes",
                icon: <BranchIcon />,
                badge:
                  threadAnalysis.changedFiles.length > 0
                    ? String(threadAnalysis.changedFiles.length)
                    : "",
              },
              {
                view: "browser",
                label: "Browser",
                icon: <BrowserIcon />,
                badge: "",
              },
              {
                view: "terminal",
                label: "Terminal",
                icon: <TerminalIcon />,
                badge: String(countActiveCommandItemsWithProcess(thread) || ""),
              },
              {
                view: "workflow",
                label: "Workflow",
                icon: <GridIcon />,
                badge:
                  workflowPanel.selectedRun?.statusTone === "running"
                    ? "1"
                    : workflowPanel.runs.length > 0
                      ? String(workflowPanel.runs.length)
                      : "",
              },
            ] satisfies Array<{
              view: RightPanelView;
              label: string;
              icon: ReactNode;
              badge: string;
            }>
          ).map((item) => (
            <button
              key={item.label}
              type="button"
              draggable={workspaceObjectKindForView(item.view) != null}
              className={`panel-rail-button ${
                item.view === activeView ? "active" : ""
              }`}
              aria-label={item.label}
              aria-current={
                item.view === activeView ? "page" : undefined
              }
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
                handleWorkspaceObjectReturnDragOver(event, item.view)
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

function WorkflowPanel({
  model,
}: {
  model: ReturnType<typeof buildWorkflowPanelViewModel>;
}) {
  const run = model.selectedRun;
  return (
    <div className="skills-panel workflow-panel">
      <header className="panel-content-header">
        <div className="panel-content-copy">
          <h2>{run ? run.workflowName : "Workflow"}</h2>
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
  return (
    <section className="workflow-summary-card">
      <div className="workflow-summary-grid">
        <WorkflowSummaryMetric
          label="Runner"
          value={run.runnerStatus || "unknown"}
        />
        <WorkflowSummaryMetric
          label="Run"
          value={run.statusLabel}
          tone={run.statusTone}
        />
        <WorkflowSummaryMetric
          label="Updated"
          value={formatWorkflowTimestamp(run.updatedAt)}
        />
      </div>
      <div className="workflow-message" title={run.message}>
        {run.message || "No workflow message."}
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
  return (
    <section className="context-section-card workflow-graph-card">
      <div className="context-section-header">
        <div>
          <span className="context-section-eyebrow">Graph</span>
          <strong>Stages</strong>
        </div>
        <span className={`workflow-graph-source ${run.graphSource}`}>
          {run.graphSource}
        </span>
      </div>

      {run.stages.length > 0 ? (
        <ol className="workflow-stage-list" aria-label="Workflow stages">
          {run.stages.map((stage, index) => (
            <WorkflowStageRow
              key={stage.id}
              isLast={index === run.stages.length - 1}
              stage={stage}
            />
          ))}
        </ol>
      ) : (
        <div className="workflow-graph-empty">Graph unavailable</div>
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
  return (
    <section className="context-section-card workflow-timeline-card">
      <div className="context-section-header">
        <div>
          <span className="context-section-eyebrow">Progress</span>
          <strong>Recent Events</strong>
        </div>
        <span className="context-inline-metric">
          {timeline.length} event{timeline.length === 1 ? "" : "s"}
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
  return (
    <div className="workflow-empty-state">
      <div className="empty-card">
        <p>No workflow activity in this thread.</p>
      </div>
      {availableWorkflows.length > 0 ? (
        <section className="context-section-card workflow-available-card">
          <div className="context-section-header">
            <div>
              <span className="context-section-eyebrow">Available</span>
              <strong>Workflows</strong>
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
  switch (status) {
    case "completed":
      return "Done";
    case "current":
      return "Current";
    case "failed":
      return "Failed";
    case "aborted":
      return "Aborted";
    case "pending":
      return "Waiting";
    default:
      return "Unknown";
  }
}

function toFilePreviewSaveError(error: unknown) {
  if (error instanceof Error) {
    return error.message;
  }
  if (typeof error === "string") {
    return error;
  }
  return "Failed to save file.";
}

function initialFilePreviewEditState(): FilePreviewEditState {
  return {
    mode: "readonly",
    path: null,
    baseContent: "",
    draft: "",
    error: null,
  };
}

export function syncFilePreviewEditState(
  state: FilePreviewEditState,
  preview: FilePreview | null,
  _renderMode: ReturnType<typeof filePreviewRenderMode>,
): FilePreviewEditState {
  if (!preview || !filePreviewCanEdit(preview)) {
    return initialFilePreviewEditState();
  }
  if (state.path !== preview.path) {
    return {
      mode: "readonly",
      path: preview.path,
      baseContent: preview.content,
      draft: preview.content,
      error: null,
    };
  }
  if (state.mode === "readonly" && state.baseContent !== preview.content) {
    return {
      ...state,
      baseContent: preview.content,
      draft: preview.content,
      error: null,
    };
  }
  return state;
}

export function beginFilePreviewEdit(
  state: FilePreviewEditState,
): FilePreviewEditState {
  if (!state.path || state.mode === "saving") {
    return state;
  }
  return {
    ...state,
    mode: "editing",
    draft: state.baseContent,
    error: null,
  };
}

export function updateFilePreviewDraft(
  state: FilePreviewEditState,
  draft: string,
): FilePreviewEditState {
  if (state.mode !== "editing") {
    return state;
  }
  return { ...state, draft, error: null };
}

export function cancelFilePreviewEdit(
  state: FilePreviewEditState,
): FilePreviewEditState {
  return {
    ...state,
    mode: "readonly",
    draft: state.baseContent,
    error: null,
  };
}

export function beginFilePreviewSave(
  state: FilePreviewEditState,
): FilePreviewEditState {
  if (state.mode !== "editing") {
    return state;
  }
  return { ...state, mode: "saving", error: null };
}

export function completeFilePreviewSave(
  state: FilePreviewEditState,
  content: string,
): FilePreviewEditState {
  return {
    ...state,
    mode: "readonly",
    baseContent: content,
    draft: content,
    error: null,
  };
}

export function failFilePreviewSave(
  state: FilePreviewEditState,
  error: string,
): FilePreviewEditState {
  return {
    ...state,
    mode: "editing",
    error,
  };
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
          <h2>Thread Analysis</h2>
        </div>
      </header>

      <div className="skills-scroll">
        <section
          className="thread-analysis-summary"
          aria-label="Thread analysis summary"
        >
          <OverviewMetric
            label="Context"
            value={
              contextUsage.hasBudgetData ? contextUsage.budgetUsedPercent : 0
            }
            tone="open"
          />
          <OverviewMetric
            label="Lifetime"
            value={runtime.lifetimeLabel}
            tone="open"
          />
          <OverviewMetric
            label="Compactions"
            value={runtime.compactionCount}
            tone="doing"
          />
          <OverviewMetric
            label="Monitors"
            value={displayedMonitorCount}
            tone="doing"
          />
          <OverviewMetric
            label="Events"
            value={displayedEventCount}
            tone="blocked"
          />
        </section>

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
              <span className="context-budget-label">Context Window Used</span>
              <strong>
                {contextUsage.hasBudgetData
                  ? `${contextUsage.budgetUsedPercent}%`
                  : "Unavailable"}
              </strong>
            </div>
            <span className="context-budget-note">
              {contextUsage.hasBudgetData
                ? `${formatTokenCount(contextUsage.usedTokens)} / ${formatTokenCount(contextUsage.contextWindowTokens)}`
                : "Waiting for token usage"}
            </span>
          </div>
          <div className="context-budget-track" aria-hidden="true">
            <span
              className="context-budget-fill"
              style={{ width: `${contextUsage.budgetUsedPercent}%` }}
            />
          </div>
          <div className="context-category-row">
            {contextUsage.categories.map((category) => (
              <div key={category.id} className="context-category-pill">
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
                  {category.sharePercent}%
                </span>
              </div>
            ))}
          </div>
        </section>

        <section className="context-section-card">
          <div className="context-section-header">
            <div>
              <span className="context-section-eyebrow">Monitor Activity</span>
              <strong>Live Index</strong>
            </div>
            <span className="context-inline-metric">
              {displayedMonitorCount} item
              {displayedMonitorCount === 1 ? "" : "s"}
            </span>
          </div>

          <ScheduleAgenda groups={monitors.scheduleAgenda} />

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
                          aria-label={`Open terminal for ${monitor.label}`}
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
            <div>
              <span className="context-section-eyebrow">Skills Analysis</span>
              <strong>Loaded Skills</strong>
            </div>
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
                    <span>
                      loaded {skill.loadCount} time
                      {skill.loadCount === 1 ? "" : "s"}
                    </span>
                  </div>
                  <span className={`skill-kind-badge ${skill.kind}`}>
                    {formatSkillKind(skill.kind)}
                  </span>
                </article>
              ))}
            </div>
          ) : (
            <div className="empty-card">
              <p>No loaded skills yet.</p>
            </div>
          )}
        </section>
      </div>
    </div>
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
  onUpdateMode?: (
    sectionKey: string,
    mode: ContextInspectorMode,
  ) => void;
}) {
  const inspectorRef = useRef<HTMLDivElement | null>(null);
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
    if (selectedSectionIndex != null) {
      inspectorRef.current
        ?.querySelector<HTMLElement>(".context-inspector-semantic h3")
        ?.focus();
    }
  }, [item.id, selectedSectionIndex]);

  return (
    <div ref={inspectorRef} className="skills-panel context-inspector-panel">
      {showHeader ? (
        <header className="panel-content-header context-inspector-header">
          <div className="panel-content-copy">
            <h2 id="context-inspector-title" tabIndex={-1}>
              Init Context
            </h2>
          </div>
          {selectedSection ? (
            <button
              type="button"
              className="context-inspector-back"
              onClick={() => onSelectSection?.(null)}
            >
              Overview
            </button>
          ) : null}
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
          <span className="context-section-eyebrow">Captured context</span>
          <strong>{contextInspectorTitle(item)}</strong>
          {item.preview ? <p>{item.preview}</p> : null}
          {item.injectionReason ? (
            <p>Injection reason: {item.injectionReason}</p>
          ) : null}
          <div className="context-inspector-metrics">
            <span>
              {item.sections.length} section
              {item.sections.length === 1 ? "" : "s"}
            </span>
            <span>{formatByteSize(contextCapturedBytes(item))} captured</span>
          </div>
        </section>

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
  snapshots,
  item,
  requestedItemId,
  selectedSectionIndex,
  modes = {},
  hasNewSnapshot = false,
  loading = false,
  onDismissNewSnapshot,
  onSelectSnapshot,
  onSelectSection,
  onUpdateMode,
  onViewLatest,
}: {
  threadId: string | null;
  scrollMemory?: Map<string, number>;
  snapshots: InitContextSnapshot[];
  item: InjectedContextItem | null;
  requestedItemId: string | null;
  selectedSectionIndex: number | null;
  modes?: Record<string, ContextInspectorMode>;
  hasNewSnapshot?: boolean;
  loading?: boolean;
  onDismissNewSnapshot?: () => void;
  onSelectSnapshot?: (snapshotId: string) => void;
  onSelectSection?: (sectionIndex: number | null) => void;
  onUpdateMode?: (
    sectionKey: string,
    mode: ContextInspectorMode,
  ) => void;
  onViewLatest?: () => void;
}) {
  const latestSnapshot = snapshots.at(-1) ?? null;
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
              Init Context
            </h2>
            <span>Thread snapshots</span>
          </div>
          {item && selectedSectionIndex !== null ? (
            <button
              type="button"
              className="context-inspector-back"
              onClick={() => onSelectSection?.(null)}
            >
              Overview
            </button>
          ) : null}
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
              <strong>Loading snapshot</strong>
              <span>Reading typed Init Context history for this thread.</span>
            </section>
          ) : snapshots.length === 0 && requestedItemId === null ? (
            <section className="context-inspector-empty">
              <strong>No Init Context snapshots</strong>
              <span>
                This thread has no typed injected context history yet.
              </span>
            </section>
          ) : (
            <>
              <label className="context-inspector-snapshot-selector">
                <span>Snapshot</span>
                <select
                  aria-label="Init Context snapshot"
                  value={item?.id ?? requestedItemId ?? ""}
                  onChange={(event) => onSelectSnapshot?.(event.target.value)}
                >
                  {!item && requestedItemId ? (
                    <option value={requestedItemId}>
                      Unavailable snapshot
                    </option>
                  ) : null}
                  {[...snapshots].reverse().map((snapshot) => (
                    <option
                      key={snapshot.item.id}
                      value={snapshot.item.id}
                    >
                      {contextInspectorSnapshotLabel(snapshot)}
                    </option>
                  ))}
                </select>
              </label>
              <ol
                className="context-inspector-timeline"
                aria-label="Init Context timeline"
              >
                {snapshots.map((snapshot) => {
                  const selected = snapshot.item.id === item?.id;
                  const current =
                    snapshot.item.id === latestSnapshot?.item.id;
                  return (
                    <li key={snapshot.item.id}>
                      <button
                        type="button"
                        className={selected ? "selected" : ""}
                        aria-pressed={selected}
                        onClick={() =>
                          onSelectSnapshot?.(snapshot.item.id)
                        }
                      >
                        <span>{contextInspectorTitle(snapshot.item)}</span>
                        <small>
                          {formatInitContextSnapshotTime(
                            snapshot.timestampMs,
                          )}
                          {current ? " · Current" : ""}
                        </small>
                      </button>
                    </li>
                  );
                })}
              </ol>
              {hasNewSnapshot ? (
                <section
                  className="context-inspector-new-snapshot"
                  role="status"
                  aria-live="polite"
                >
                  <div>
                    <strong>New snapshot available</strong>
                    <span>Your current snapshot and scroll are unchanged.</span>
                  </div>
                  <button type="button" onClick={onViewLatest}>
                    View
                  </button>
                  <button type="button" onClick={onDismissNewSnapshot}>
                    Dismiss
                  </button>
                </section>
              ) : null}
              {!item && requestedItemId ? (
                <section className="context-inspector-unavailable" role="alert">
                  <strong>Snapshot unavailable</strong>
                  <span>
                    The requested typed snapshot is no longer present in this
                    thread replay.
                  </span>
                  {latestSnapshot ? (
                    <button type="button" onClick={onViewLatest}>
                      View latest snapshot
                    </button>
                  ) : null}
                </section>
              ) : item ? (
                <ContextInspector
                  item={item}
                  modes={modes}
                  selectedSectionIndex={selectedSectionIndex}
                  showHeader={false}
                  onSelectSection={onSelectSection}
                  onUpdateMode={onUpdateMode}
                />
              ) : null}
            </>
          )}
        </div>
      </div>
    </aside>
  );
}

function contextInspectorSnapshotLabel(snapshot: InitContextSnapshot) {
  return `${contextInspectorTitle(snapshot.item)} #${snapshot.ordinal} · ${formatInitContextSnapshotTime(snapshot.timestampMs)}`;
}

function formatInitContextSnapshotTime(timestampMs: number | null) {
  if (timestampMs === null) {
    return "Time unavailable";
  }
  return new Date(timestampMs).toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

function ContextInspectorOverview({
  item,
  onSelectSection,
}: {
  item: InjectedContextItem;
  onSelectSection?: (sectionIndex: number) => void;
}) {
  if (item.sections.length === 0) {
    return (
      <section className="context-inspector-empty">
        <strong>No context sections captured</strong>
        <span>The typed item contains no section text.</span>
      </section>
    );
  }

  return (
    <section
      className="context-inspector-section-list"
      aria-label="Captured context sections"
    >
      <div className="context-section-header">
        <div>
          <span className="context-section-eyebrow">Overview</span>
          <strong>Sections</strong>
        </div>
      </div>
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
              <strong>{section.label.trim() || `Section ${index + 1}`}</strong>
              <span>{presentation.summaryLabel}</span>
            </span>
            <span className="context-inspector-section-size">
              {formatByteSize(new TextEncoder().encode(section.text).byteLength)}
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
  onUpdateMode?: (
    sectionKey: string,
    mode: ContextInspectorMode,
  ) => void;
}) {
  const mode =
    presentation.availability === "structured"
      ? (uiState.modes[sectionKey] ?? "structured")
      : "exact";
  const expandedKeys = [...uiState.expandedKeys].filter((key) =>
    key.startsWith(`${sectionKey}:`),
  );
  const collapseAll =
    expandedKeys.length > 0
      ? () => dispatchUi({ type: "collapseSection", sectionKey })
      : undefined;
  return (
    <>
      <section className="context-inspector-semantic">
        <div className="context-section-header">
          <div>
            <span className="context-section-eyebrow">
              {presentation.eyebrow}
            </span>
            <h3 tabIndex={-1}>{label.trim() || `Section ${index + 1}`}</h3>
          </div>
          <div className="context-inspector-header-actions">
            <ContextCopyButton label="Copy section" text={text} />
            {mode === "structured" && presentation.structured ? (
              <ContextCopyButton
                label="Copy structured values"
                text={JSON.stringify(presentation.structured, null, 2)}
              />
            ) : null}
            {mode === "structured" && collapseAll ? (
              <button
                type="button"
                className="context-inspector-collapse"
                onClick={collapseAll}
              >
                Collapse all
              </button>
            ) : null}
          </div>
        </div>
        <span className="context-inspector-summary-label">
          {presentation.summaryLabel}
        </span>
        <div
          className="context-inspector-mode-switch"
          role="group"
          aria-label="Context presentation"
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
            Structured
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
            Exact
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
            Structured view unavailable.
          </p>
        )}
        {presentation.availability !== "structured" ? (
          <div className="context-inspector-unavailable" role="status">
            <strong>Structured view unavailable</strong>
            <span>{structuredUnavailableCopy(presentation.availability)}</span>
          </div>
        ) : null}
      </section>

      <section
        className="context-inspector-exact"
        hidden={mode !== "exact"}
      >
        <div className="context-section-header">
          <div>
            <span className="context-section-eyebrow">Audit view</span>
            <strong>Exact model-visible text</strong>
          </div>
          <div className="context-inspector-header-actions">
            <span className="context-inline-metric">
              {formatByteSize(new TextEncoder().encode(text).byteLength)}
            </span>
            <ContextCopyButton label="Copy exact text" text={text} />
          </div>
        </div>
        <pre>{text}</pre>
      </section>
    </>
  );
}

function ContextCopyButton({
  label,
  text,
}: {
  label: string;
  text: string;
}) {
  const [status, setStatus] = useState("");
  return (
    <span className="context-inspector-copy-control">
      <button
        type="button"
        onClick={() => {
          void copyContextText(text).then((copied) =>
            setStatus(copied ? `${label} copied` : "Copy failed"),
          );
        }}
      >
        {label}
      </button>
      <span className="context-inspector-copy-status" aria-live="polite">
        {status}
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
  switch (structured.type) {
    case "permissions":
      return (
        <div className="context-inspector-status-groups">
          <SemanticGroup title="Approval">
            <ContextFactList
              facts={[
                ["Policy", structured.approvalPolicy || "Unknown"],
                [
                  "Interactive approval",
                  statusBadge(structured.execPermissionApprovals),
                ],
                ["Reviewer", structured.approvalsReviewer ?? "Unknown"],
              ]}
            />
          </SemanticGroup>
          <SemanticGroup title="Sandbox">
            <ContextFactList
              facts={[
                ["Policy", structured.sandboxPolicy || "Unknown"],
                ["Writable roots", structured.writableRoots],
              ]}
            />
          </SemanticGroup>
          <SemanticGroup title="Network">
            <ContextFactList
              facts={[["Access", statusBadge(structured.networkAccess)]]}
            />
          </SemanticGroup>
          <SemanticGroup title="Requestable permissions">
            <ContextFactList
              facts={[
                ["Permission requests", statusBadge(structured.requestPermissionsTool)],
              ]}
            />
          </SemanticGroup>
        </div>
      );
    case "apps":
      return (
        <SemanticGroup title="App connectors">
          <ContextFactList
            facts={[["Availability", statusBadge(structured.available)]]}
          />
          <p className="context-inspector-note">
            No connector inventory was captured in this typed snapshot.
          </p>
        </SemanticGroup>
      );
    case "skills":
      return (
        <CollectionRenderer
          emptyCopy="No skills captured"
          items={structured.skills.map((skill, itemIndex) => ({
            key: `${itemIndex}`,
            title: skill.name,
            summary: skill.description,
            meta: `${skill.path} · ${skill.scope}`,
            detail: (
              <ContextFactList
                facts={[
                  ["Description", skill.description],
                  ["Location", skill.path],
                  ["Scope", skill.scope],
                  ["Plugin", skill.pluginId ?? "None"],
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
                ["Total", structured.totalCount],
                ["Omitted", structured.omittedCount],
                ["Root aliases", structured.rootAliases],
                [
                  "Truncated descriptions",
                  `${structured.truncatedDescriptionCount} (${structured.truncatedDescriptionChars} chars)`,
                ],
              ]}
            />
          }
        />
      );
    case "workflows":
      return (
        <CollectionRenderer
          emptyCopy="No workflows captured"
          items={structured.workflows.map((workflow, itemIndex) => ({
            key: workflow.id || `${itemIndex}`,
            title: workflow.name,
            summary: workflow.description,
            meta: workflow.source,
            detail: (
              <ContextFactList
                facts={[
                  ["ID", workflow.id],
                  ["Source", workflow.source],
                  ["When to use", workflow.whenToUse],
                ]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="workflows"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
          footer={<span>{structured.omittedCount} omitted</span>}
        />
      );
    case "agents":
      return (
        <CollectionRenderer
          emptyCopy="No agent types captured"
          items={structured.agents.map((agent, itemIndex) => ({
            key: `${itemIndex}`,
            title: agent.name,
            summary: agent.description,
            meta: agent.source ?? "Source not recorded",
            detail: (
              <ContextFactList
                facts={[
                  ["Description", agent.description],
                  ["Source", agent.source ?? "Not recorded"],
                ]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="agents"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
          footer={<span>{structured.omittedCount} omitted</span>}
        />
      );
    case "plugins":
      return (
        <CollectionRenderer
          emptyCopy="No plugins captured"
          items={structured.plugins.map((plugin, itemIndex) => ({
            key: `${itemIndex}`,
            title: plugin.displayName,
            summary: plugin.description ?? "No description captured",
            meta: "Availability not recorded",
            detail: (
              <ContextFactList
                facts={[
                  ["Description", plugin.description ?? "Not recorded"],
                  ["Status", "Unknown"],
                ]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="plugins"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
        />
      );
    case "agentRole":
      return (
        <SemanticGroup title="Role identity">
          <ContextFactList
            facts={[
              ["Role", structured.name],
              ["Source", structured.source ?? "Not recorded"],
            ]}
          />
          <p className="context-inspector-note">
            The exact role document remains available in Exact.
          </p>
        </SemanticGroup>
      );
    case "environment":
      return (
        <div className="context-inspector-status-groups">
          <SemanticGroup title="Session">
            <ContextFactList
              facts={[
                ["Current date", structured.currentDate ?? "Unknown"],
                ["Timezone", structured.timezone ?? "Unknown"],
              ]}
            />
          </SemanticGroup>
          {structured.environments.map((environment, environmentIndex) => (
            <SemanticGroup
              key={`${environment.id}:${environmentIndex}`}
              title={environment.id ?? `Environment ${environmentIndex + 1}`}
            >
              <ContextFactList
                facts={[
                  ["Working directory", environment.cwd],
                  ["Shell", environment.shell],
                ]}
              />
            </SemanticGroup>
          ))}
          {structured.network ? (
            <SemanticGroup title="Network policy">
              <ContextFactList
                facts={[
                  ["Allowed domains", structured.network.allowedDomains],
                  ["Denied domains", structured.network.deniedDomains],
                ]}
              />
            </SemanticGroup>
          ) : null}
        </div>
      );
    case "multiAgentContext":
      return (
        <SemanticGroup title="Agent topology">
          <div className="context-inspector-path">
            {structured.currentThreadPath || "Unknown path"}
          </div>
          {structured.directSubagentPaths.length > 0 ? (
            <ul className="context-inspector-compact-list">
              {structured.directSubagentPaths.map((path) => (
                <li key={path}>{path}</li>
              ))}
            </ul>
          ) : (
            <TypedEmpty copy="No direct subagents captured" />
          )}
        </SemanticGroup>
      );
    case "runtimeActivity":
      return (
        <div className="context-inspector-status-groups">
          <p className="context-inspector-snapshot-note">
            Captured snapshot — not live
          </p>
          <SemanticGroup title={`Commands (${structured.runningCommands.length})`}>
            {structured.runningCommands.length > 0 ? (
              <CollectionRenderer
                emptyCopy="No captured commands"
                items={structured.runningCommands.map((command) => ({
                  key: String(command.commandId),
                  title: `Command ${command.commandId}`,
                  summary: command.label,
                  meta: command.callId,
                  detail: (
                    <ContextFactList
                      facts={[
                        ["TTY", yesNo(command.tty)],
                        ["Notify", command.notifyOn],
                        ["Latest output", command.latestOutputTail ?? "None"],
                        ["Output truncated", yesNo(command.outputTruncated)],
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
              <TypedEmpty copy="No captured commands" />
            )}
          </SemanticGroup>
          <SemanticGroup
            title={`Pending events (${structured.pendingPollEventItemCount})`}
          >
            <ContextFactList
              facts={[
                ["Sources", structured.pendingPollEventSourceCount],
                ["Items", structured.pendingPollEventItemCount],
              ]}
            />
          </SemanticGroup>
          <SemanticGroup
            title={`Subscriptions (${structured.activeSubscriptionCount})`}
          >
            {structured.activeSubscriptionCount === 0 ? (
              <TypedEmpty copy="No active subscriptions captured" />
            ) : (
              <span>{structured.activeSubscriptionCount} captured</span>
            )}
          </SemanticGroup>
        </div>
      );
    case "tools":
      return (
        <SemanticGroup title={`Captured tools (${structured.tools.length})`}>
          {structured.tools.length === 0 ? (
            <TypedEmpty copy="No tools captured" />
          ) : (
            <CollectionRenderer
              emptyCopy="No tools captured"
              items={structured.tools.map((tool, toolIndex) => ({
                key: `${toolIndex}`,
                title: `Tool ${toolIndex + 1}`,
                summary: toolSchemaStatus(tool.inputSchema),
                meta: "Provider-facing audit",
                detail: (
                  <ToolDetails
                    tool={tool}
                    toolIndex={toolIndex}
                    sectionKey={sectionKey}
                    expandedKeys={expandedKeys}
                    onToggle={onToggle}
                  />
                ),
              }))}
              sectionKey={sectionKey}
              rendererKind="tools"
              expandedKeys={expandedKeys}
              onToggle={onToggle}
            />
          )}
        </SemanticGroup>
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
  if (items.length === 0) {
    return <TypedEmpty copy={emptyCopy} />;
  }
  return (
    <div className="context-inspector-collection">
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
              aria-expanded={expanded}
              aria-controls={panelId}
              onClick={() => onToggle(disclosureKey)}
            >
              <span aria-hidden="true">{expanded ? "⌄" : "›"}</span>
              <span className="context-inspector-disclosure-copy">
                <strong>{item.title}</strong>
                <span>{item.summary}</span>
                {item.meta ? <small>{item.meta}</small> : null}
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
  return (
    <div className="context-inspector-tool-details">
      <NestedDisclosure
        title="Input schema"
        summary={toolSchemaStatus(tool.inputSchema)}
        disclosureKey={`${sectionKey}:tools:${toolIndex}:schema`}
        expandedKeys={expandedKeys}
        onToggle={onToggle}
      >
        {tool.inputSchema.status === "complete" ? (
          <pre>{JSON.stringify(tool.inputSchema.schema, null, 2)}</pre>
        ) : (
          <TypedEmpty copy={toolSchemaStatus(tool.inputSchema)} />
        )}
      </NestedDisclosure>
      <NestedDisclosure
        title="Raw provider JSON"
        summary="Exact captured audit value"
        disclosureKey={`${sectionKey}:tools:${toolIndex}:raw`}
        expandedKeys={expandedKeys}
        onToggle={onToggle}
      >
        <pre>{JSON.stringify(tool.auditJson, null, 2)}</pre>
      </NestedDisclosure>
    </div>
  );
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

function ContextFactList({
  facts,
}: {
  facts: Array<[string, ReactNode]>;
}) {
  return (
    <dl className="context-inspector-facts">
      {facts.map(([label, value], index) => (
        <React.Fragment key={`${label}:${index}`}>
          <dt>{label}</dt>
          <dd>
            {Array.isArray(value)
              ? value.length > 0
                ? value.map((entry, entryIndex) => (
                    <span key={`${entry}:${entryIndex}`}>{entry}</span>
                  ))
                : "None"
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
  switch (availability) {
    case "missing":
      return "No typed representation was captured. Showing exact text.";
    case "malformed":
      return "The typed representation is malformed. Showing exact text.";
    case "unknown":
      return "This typed representation is not recognized. Showing exact text.";
    case "structured":
      return "";
    default:
      return assertNever(availability);
  }
}

function statusBadge(value: boolean): ReactNode {
  return (
    <span className={`context-status-badge ${value ? "enabled" : "disabled"}`}>
      {value ? "Enabled" : "Disabled"}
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
  switch (schema.status) {
    case "complete":
      return `Schema complete · ${schema.captured_bytes} bytes`;
    case "omittedDueToSize":
      return `Schema omitted · ${schema.captured_bytes}/${schema.max_bytes} bytes`;
    case "unavailable":
      return "Schema unavailable";
    default:
      return assertNever(schema);
  }
}

function yesNo(value: boolean): string {
  return value ? "Yes" : "No";
}

function assertNever(value: never): never {
  throw new Error(`Unhandled structured context variant: ${JSON.stringify(value)}`);
}

function RuntimeRestartProgressCard({
  progress,
}: {
  progress: RuntimeRestartProgress | null;
}) {
  if (!progress) {
    return null;
  }
  const meta = [
    progress.requestId ? ["Request", progress.requestId] : null,
    progress.originThreadId ? ["Source", progress.originThreadId] : null,
    progress.releaseId ? ["Release", progress.releaseId] : null,
    progress.activationId ? ["Activation", progress.activationId] : null,
    progress.generationId ? ["Generation", progress.generationId] : null,
    progress.sourceReleaseId
      ? ["Source release", progress.sourceReleaseId]
      : null,
    progress.sourceGenerationId
      ? ["Source generation", progress.sourceGenerationId]
      : null,
    progress.commitRevision
      ? ["Receipt revision", String(progress.commitRevision)]
      : null,
    progress.committedAt ? ["Committed at", progress.committedAt] : null,
    progress.proofKind ? ["Proof", progress.proofKind] : null,
    progress.supervisionKind === "degraded"
      ? ["Observed processes", String(progress.observedProcessCount ?? 0)]
      : null,
    progress.supervisionKind === "degraded"
      ? ["Warnings", String(progress.warningCount ?? 0)]
      : null,
    progress.supervisionKind === "cooperative_observed_empty" ||
    progress.supervisionKind === "legacy_takeover_complete"
      ? ["Observed exited", String(progress.observedIdentityCount ?? 0)]
      : null,
  ].filter((item): item is [string, string] => Boolean(item));

  return (
    <section
      className={`context-section-card runtime-restart-card ${progress.status}`}
    >
      <div className="context-section-header">
        <div>
          <span className="context-section-eyebrow">Runtime Restart</span>
          <strong>{progress.stageLabel}</strong>
        </div>
        <span className={`runtime-restart-pill ${progress.status}`}>
          {formatRuntimeRestartStatus(progress.status)}
        </span>
      </div>
      <p className="runtime-restart-message">{progress.message}</p>
      {progress.reason &&
      (progress.status === "failed" ||
        progress.status === "fallback" ||
        progress.status === "unknown" ||
        progress.status === "degraded") ? (
        <p className="runtime-restart-reason">{progress.reason}</p>
      ) : null}
      {meta.length > 0 ? (
        <dl className="runtime-restart-meta">
          {meta.map(([label, value]) => (
            <div key={label}>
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
  switch (status) {
    case "active":
      return "Running";
    case "completed":
      return "Completed";
    case "degraded":
      return "Available with warnings";
    case "failed":
      return "Failed";
    case "fallback":
      return "Fallback active";
    case "unknown":
      return "Proof unavailable";
    case "recovered":
      return "Recovered";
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
        {monitor.status}
      </span>
    </>
  );
}

function ScheduleAgenda({ groups }: { groups: ScheduleAgendaGroup[] }) {
  const [collapsed, setCollapsed] = useState(false);
  const [collapsedDateKeys, setCollapsedDateKeys] = useState<Set<string>>(
    () => new Set(),
  );

  if (groups.length === 0) {
    return null;
  }

  const toggleDateKey = (dateKey: string) => {
    setCollapsedDateKeys((current) => {
      const next = new Set(current);
      if (next.has(dateKey)) {
        next.delete(dateKey);
      } else {
        next.add(dateKey);
      }
      return next;
    });
  };

  return (
    <ScheduleAgendaLayout
      groups={groups}
      collapsed={collapsed}
      collapsedDateKeys={collapsedDateKeys}
      onToggleCollapsed={() => setCollapsed((current) => !current)}
      onToggleDateKey={toggleDateKey}
    />
  );
}

export function ScheduleAgendaLayout({
  groups,
  collapsed,
  collapsedDateKeys,
  onToggleCollapsed,
  onToggleDateKey,
}: {
  groups: ScheduleAgendaGroup[];
  collapsed: boolean;
  collapsedDateKeys: Set<string>;
  onToggleCollapsed: () => void;
  onToggleDateKey: (dateKey: string) => void;
}) {
  if (groups.length === 0) {
    return null;
  }

  const itemCount = groups.reduce(
    (total, group) => total + group.items.length,
    0,
  );
  const groupsId = "schedule-agenda-groups";

  return (
    <div className="schedule-agenda" aria-label="Upcoming schedule events">
      <button
        type="button"
        className="schedule-agenda-header"
        aria-expanded={!collapsed}
        aria-controls={groupsId}
        onClick={onToggleCollapsed}
      >
        <span className="schedule-agenda-chevron" aria-hidden="true" />
        <span className="schedule-agenda-title">Upcoming</span>
        <span className="schedule-agenda-count">
          {itemCount} item{itemCount === 1 ? "" : "s"}
        </span>
      </button>
      {collapsed ? null : (
        <div id={groupsId} className="schedule-agenda-groups">
          {groups.map((group) => (
            <ScheduleAgendaDateGroup
              key={group.dateKey}
              group={group}
              collapsed={collapsedDateKeys.has(group.dateKey)}
              onToggle={() => onToggleDateKey(group.dateKey)}
            />
          ))}
        </div>
      )}
    </div>
  );
}

export function ScheduleAgendaDateGroup({
  group,
  collapsed,
  onToggle,
}: {
  group: ScheduleAgendaGroup;
  collapsed: boolean;
  onToggle: () => void;
}) {
  const itemsId = `schedule-agenda-items-${group.dateKey}`;

  return (
    <div className="schedule-agenda-group">
      <button
        type="button"
        className="schedule-agenda-date"
        aria-expanded={!collapsed}
        aria-controls={itemsId}
        onClick={onToggle}
      >
        <span className="schedule-agenda-chevron" aria-hidden="true" />
        <span>{group.dateLabel}</span>
        <span className="schedule-agenda-count">
          {group.items.length} item{group.items.length === 1 ? "" : "s"}
        </span>
      </button>
      {collapsed ? null : (
        <div id={itemsId} className="schedule-agenda-items">
          {group.items.map((item) => (
            <div key={item.id} className="schedule-agenda-row">
              <time dateTime={item.startsAt}>{item.timeLabel}</time>
              <span className="schedule-agenda-label" title={item.label}>
                {item.label}
              </span>
              <span className="schedule-agenda-rule" title={item.rule}>
                {item.rule}
              </span>
            </div>
          ))}
        </div>
      )}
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
  const primaryAction = getGoalPrimaryAction(goal);

  return (
    <section className="context-section-card goal-detail-card">
      <div className="context-section-header">
        <div>
          <span className="context-section-eyebrow">Thread Goal</span>
          <strong>
            {goal ? formatGoalStatus(goal.status) : "No active goal"}
          </strong>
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
            title={goal ? "Cancel goal" : "No active goal"}
            onClick={onCancel}
          >
            {action === "clear" ? "Cancelling" : "Cancel"}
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
        <p className="goal-detail-empty">No active goal.</p>
      )}
      {actionError ? (
        <p className="goal-detail-error" role="status">
          Could not update goal: {actionError}
        </p>
      ) : null}
    </section>
  );
}

function getGoalPrimaryAction(goal: ThreadGoal | null) {
  if (!goal) {
    return null;
  }

  switch (goal.status) {
    case "active":
      return {
        kind: "pause" as const,
        label: "Pause",
        title: "Pause goal",
      };
    case "paused":
      return {
        kind: "resume" as const,
        label: "Resume",
        title: "Resume goal",
      };
    case "budgetLimited":
    case "complete":
      return null;
  }
}

function formatGoalActionProgress(action: GoalActionKind) {
  switch (action) {
    case "set":
      return "Setting";
    case "pause":
      return "Pausing";
    case "resume":
      return "Resuming";
    case "clear":
      return "Cancelling";
  }
}

function formatGoalStatus(status: ThreadGoal["status"]) {
  switch (status) {
    case "active":
      return "Goal active";
    case "paused":
      return "Goal paused";
    case "budgetLimited":
      return "Budget limited";
    case "complete":
      return "Goal complete";
  }
}

function formatGoalTokens(goal: ThreadGoal) {
  if (goal.tokenBudget && goal.tokenBudget > 0) {
    return `${formatTokenCount(goal.tokensUsed)} / ${formatTokenCount(goal.tokenBudget)} tokens`;
  }
  return `${formatTokenCount(goal.tokensUsed)} tokens`;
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
  const plan = planUpdate?.plan ?? [];
  return (
    <section
      className="context-section-card current-plan-card"
      aria-label="Current thread plan"
    >
      <div className="current-plan-header">
        <div>
          <span className="current-plan-eyebrow">Current Thread</span>
          <strong>Plan</strong>
        </div>
        {plan.length > 0 ? (
          <span className="current-plan-count">
            {plan.length} step{plan.length === 1 ? "" : "s"}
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
        <div className="current-plan-empty">No plan published yet.</div>
      )}
    </section>
  );
}

function planStatusClass(step: ThreadPlanStep) {
  return step.status;
}

function formatPlanStatus(status: ThreadPlanStep["status"]) {
  switch (status) {
    case "completed":
      return "Done";
    case "inProgress":
      return "In progress";
    case "blocked":
      return "Blocked";
    case "pending":
      return "Pending";
  }
}

function GitPanel({
  changedFiles,
  onOpenCommitFileDiff,
  onOpenDiff,
  thread,
}: {
  changedFiles: ThreadAnalysis["changedFiles"];
  onOpenCommitFileDiff: (commit: GitGraphCommit, file: GitCommitFile) => void;
  onOpenDiff: (change: GitChange, mode: "staged" | "unstaged") => void;
  thread: Thread | null;
}) {
  const hasProjectCwd = thread ? !isChatCompatCwd(thread.cwd) : false;
  const gitPanelRef = useRef<HTMLDivElement | null>(null);
  const [snapshot, setSnapshot] = useState<GitSnapshot | null>(null);
  const [loading, setLoading] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);
  const [selectedGraphRef, setSelectedGraphRef] = useState<string | null>(null);
  const [changesCollapsed, setChangesCollapsed] = useState(false);
  const [graphPanePercent, setGraphPanePercent] = useState(66);
  const [isResizingPanes, setIsResizingPanes] = useState(false);
  const [selectedCommitHash, setSelectedCommitHash] = useState<string | null>(
    null,
  );
  const [stagedChangesCollapsed, setStagedChangesCollapsed] = useState(false);
  const [unstagedChangesCollapsed, setUnstagedChangesCollapsed] =
    useState(false);
  const [commitFilesByHash, setCommitFilesByHash] = useState<
    Record<string, GitCommitFilesSnapshot | undefined>
  >({});
  const [commitFilesLoadingByHash, setCommitFilesLoadingByHash] = useState<
    Record<string, boolean>
  >({});
  const lastGitCwd = useRef<string | null>(null);
  const gitRequestScope = useRef(0);
  const graphScroll = useDragScroll<HTMLDivElement>();
  const changesScroll = useDragScroll<HTMLDivElement>();

  useEffect(() => {
    let cancelled = false;
    const currentCwd = thread?.cwd ?? null;
    if (lastGitCwd.current !== currentCwd) {
      lastGitCwd.current = currentCwd;
      if (selectedGraphRef) {
        setSnapshot(null);
        setSelectedCommitHash(null);
        setCommitFilesByHash({});
        setCommitFilesLoadingByHash({});
        setSelectedGraphRef(null);
        return;
      }
    }
    gitRequestScope.current += 1;
    setSnapshot(null);
    setSelectedCommitHash(null);
    setCommitFilesByHash({});
    setCommitFilesLoadingByHash({});

    if (!thread || !hasProjectCwd) {
      setLoading(false);
      return;
    }

    setLoading(true);
    window.codexDesktop
      .readGitSnapshot(
        thread.cwd,
        selectedGraphRef ? { ref: selectedGraphRef } : undefined,
      )
      .then((nextSnapshot) => {
        if (!cancelled) {
          setSnapshot(nextSnapshot);
          if (selectedGraphRef && !nextSnapshot.selectedRef) {
            setSelectedGraphRef(null);
          }
        }
      })
      .catch((error) => {
        if (!cancelled) {
          const unavailableSnapshot = {
            available: false,
            root: null,
            treeRoot: null,
            branch: null,
            selectedRef: null,
            refs: [],
            graph: [],
            changes: [],
            error:
              error instanceof Error
                ? error.message
                : "Failed to read Git status.",
          };
          setSnapshot(unavailableSnapshot);
        }
      })
      .finally(() => {
        if (!cancelled) {
          setLoading(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [hasProjectCwd, refreshKey, selectedGraphRef, thread?.cwd]);

  const gitPanelView = useMemo(
    () => buildGitPanelViewModel(snapshot, changedFiles),
    [changedFiles, snapshot],
  );

  function loadCommitFiles(hash: string) {
    if (
      !thread ||
      !hasProjectCwd ||
      commitFilesByHash[hash] ||
      commitFilesLoadingByHash[hash]
    ) {
      return;
    }

    const scope = gitRequestScope.current;
    setCommitFilesLoadingByHash((current) => ({ ...current, [hash]: true }));
    window.codexDesktop
      .readGitCommitFiles(thread.cwd, hash)
      .then((filesSnapshot) => {
        if (gitRequestScope.current === scope) {
          setCommitFilesByHash((current) => ({
            ...current,
            [hash]: filesSnapshot,
          }));
        }
      })
      .catch((error) => {
        if (gitRequestScope.current === scope) {
          setCommitFilesByHash((current) => ({
            ...current,
            [hash]: {
              available: false,
              files: [],
              error:
                error instanceof Error
                  ? error.message
                  : "Failed to read commit files.",
            },
          }));
        }
      })
      .finally(() => {
        if (gitRequestScope.current === scope) {
          setCommitFilesLoadingByHash((current) => ({
            ...current,
            [hash]: false,
          }));
        }
      });
  }

  function toggleSelectedCommit(commit: GitGraphCommit) {
    setSelectedCommitHash((current) => {
      if (current === commit.hash) {
        return null;
      }
      loadCommitFiles(commit.hash);
      return commit.hash;
    });
  }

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
        aria-label="Git graph"
        style={
          !changesCollapsed ? { flexBasis: `${graphPanePercent}%` } : undefined
        }
      >
        <GitSectionHeader
          graphToolbar
          count={0}
          title="Graph"
          trailing={
            <>
              <label className="git-ref-select-label" title="Select Git ref">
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
                  aria-label="Select Git branch or ref"
                  title={gitPanelView.branchLabel}
                >
                  <option value="">Auto</option>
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
                onClick={() => setRefreshKey((value) => value + 1)}
                title="Refresh Git view"
                aria-label="Refresh Git view"
              >
                <RefreshIcon />
              </button>
            </>
          }
        />
        <div className="git-graph-list drag-scroll-region" {...graphScroll}>
          {!thread ? (
            <GitEmptyState message="Select a thread to inspect its repository." />
          ) : !hasProjectCwd ? (
            <GitEmptyState message="This thread has no project workspace." />
          ) : loading && !snapshot ? (
            <GitEmptyState message="Loading Git graph..." />
          ) : snapshot?.available === false ? (
            <GitEmptyState
              message={
                snapshot.error ?? "Git is unavailable for this workspace."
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
            <GitEmptyState message="No commits found in this repository." />
          )}
        </div>
      </section>

      {!changesCollapsed ? (
        <div
          className="git-pane-splitter"
          role="separator"
          aria-orientation="horizontal"
          aria-label="Resize Git graph and changes panes"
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
        aria-label="Git changes"
        style={
          !changesCollapsed
            ? { flexBasis: `${100 - graphPanePercent}%` }
            : undefined
        }
      >
        <GitSectionHeader
          collapsed={changesCollapsed}
          count={gitPanelView.changeCount}
          onToggle={() => setChangesCollapsed((collapsed) => !collapsed)}
          title="Changes"
          trailing={
            <button
              type="button"
              className="git-icon-button"
              disabled={!thread || !hasProjectCwd || loading}
              onClick={() => setRefreshKey((value) => value + 1)}
              title="Refresh changes"
              aria-label="Refresh changes"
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
              <GitEmptyState message="Loading changes..." />
            ) : snapshot?.available === false ? (
              <GitEmptyState
                message={
                  snapshot.error ?? "Git is unavailable for this workspace."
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
                  title="Staged Changes"
                />
                <GitChangeGroup
                  changes={gitPanelView.unstagedChanges}
                  collapsed={unstagedChangesCollapsed}
                  mode="unstaged"
                  onOpenDiff={onOpenDiff}
                  onToggle={() =>
                    setUnstagedChangesCollapsed((collapsed) => !collapsed)
                  }
                  title="Changes"
                />
              </>
            ) : (
              <GitEmptyState message="Select a Git repository to inspect changes." />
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
            title={`${collapsed ? "Expand" : "Collapse"} ${title}`}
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
      aria-label={`${isSelected ? "Hide" : "Show"} files changed by ${commit.shortHash}`}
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
            {commit.author} · {commit.relativeTime || "recently"} ·{" "}
            {commit.shortHash}
            {isMerge ? ` · merge ${commit.parents.length}` : ""}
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
  if (isLoading && !filesSnapshot) {
    return (
      <div className="git-commit-files-state">Loading commit files...</div>
    );
  }
  if (filesSnapshot?.available === false) {
    return (
      <div className="git-commit-files-state error">
        {filesSnapshot.error ?? "Failed to read commit files."}
      </div>
    );
  }
  if (!filesSnapshot || filesSnapshot.files.length === 0) {
    return (
      <div className="git-commit-files-state">
        No file changes in this commit.
      </div>
    );
  }

  return (
    <div className="git-commit-files" aria-label="Commit changed files">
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
      aria-label={`Open commit diff for ${file.path}`}
      title={`Open commit diff for ${file.path}`}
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
          <span title={file.originalPath}>from {file.originalPath}</span>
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
              key={`${title}:${change.path}:${change.originalPath ?? ""}`}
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
  const status =
    (mode === "staged" ? change.stagedStatus : change.unstagedStatus) ??
    change.stagedStatus ??
    change.unstagedStatus ??
    "M";
  const directory = directoryName(change.path);
  const label = `Open ${mode} diff for ${change.path}`;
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
      <span
        className={`git-status-letter ${gitStatusClass(status)}`}
        data-drag-scroll-handle="true"
      >
        {gitStatusLabel(status)}
      </span>
      <div className="git-change-copy">
        <strong title={change.path}>{baseName(change.path)}</strong>
        <span title={change.path}>{directory}</span>
        {change.originalPath ? (
          <span title={change.originalPath}>from {change.originalPath}</span>
        ) : null}
      </div>
      <span
        className={`git-change-state ${gitStatusClass(status)}`}
        data-drag-scroll-handle="true"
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

export function filePreviewIdentity(
  preview: FilePreview | null,
  rootId: string | null,
) {
  if (!preview) {
    return null;
  }
  return [
    rootId ?? "",
    preview.path,
    preview.line ?? "",
    preview.column ?? "",
  ].join(":");
}

export function shouldClearGitDiffPreviewForFilePreviewChange({
  active,
  basePreviewKey,
  currentPreviewKey,
}: {
  active: boolean;
  basePreviewKey: string | null;
  currentPreviewKey: string | null;
}) {
  return active && currentPreviewKey !== basePreviewKey;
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
  gitDiffPreviewError: string | null;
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
  const editorRef = useRef<Monaco.editor.IStandaloneCodeEditor | null>(null);
  const hoverPositionRef = useRef<Monaco.Position | null>(null);
  const decorationCollectionRef =
    useRef<Monaco.editor.IEditorDecorationsCollection | null>(null);
  const pendingDefinitionRef = useRef(false);
  const modifierPressedRef = useRef(false);
  const previewEnabledRef = useRef(preview?.lsp.enabled ?? false);
  const savePreviewDraftRef = useRef<() => void>(() => {});
  const [editState, setEditState] = useState<FilePreviewEditState>(() =>
    initialFilePreviewEditState(),
  );
  const previewRenderMode = filePreviewRenderMode(preview);
  const showingGitDiffPreview =
    filePanelView === "preview" &&
    (gitDiffPreviewLoading ||
      Boolean(gitDiffPreview) ||
      Boolean(gitDiffPreviewError));
  const previewIsEditable = filePreviewCanEdit(preview);
  const previewSourceEditorVisible = filePreviewSourceEditorVisible(
    preview,
    editState.mode,
  );
  const showPreviewHeaderEditControls = filePreviewHeaderEditControlsVisible({
    filePanelView,
    preview: showingGitDiffPreview ? null : preview,
    previewError: showingGitDiffPreview ? gitDiffPreviewError : previewError,
    previewLoading: showingGitDiffPreview
      ? gitDiffPreviewLoading
      : previewLoading,
  });
  const showOpenPreviewInBrowserAction = filePreviewOpenInBrowserActionVisible({
    filePanelView,
    preview: showingGitDiffPreview ? null : preview,
    previewError: showingGitDiffPreview ? gitDiffPreviewError : previewError,
    previewLoading: showingGitDiffPreview
      ? gitDiffPreviewLoading
      : previewLoading,
  });
  const isEditingPreview = editState.mode === "editing";
  const isSavingPreview = editState.mode === "saving";
  const previewDraft =
    previewIsEditable && editState.path === preview?.path
      ? editState.draft
      : (preview?.content ?? "");
  const previewDirty =
    previewIsEditable &&
    editState.path === preview?.path &&
    editState.draft !== editState.baseContent;

  useEffect(() => {
    previewEnabledRef.current =
      (preview?.lsp.enabled ?? false) && editState.mode === "readonly";
  }, [editState.mode, preview?.lsp.enabled]);

  useEffect(() => {
    setEditState((current) =>
      syncFilePreviewEditState(current, preview, previewRenderMode),
    );
  }, [preview, previewRenderMode]);

  useEffect(() => {
    const editor = editorRef.current;
    if (!editor) {
      return;
    }

    editor.revealPositionInCenter({
      lineNumber: preview?.line ?? 1,
      column: preview?.column ?? 1,
    });
    editor.setPosition({
      lineNumber: preview?.line ?? 1,
      column: preview?.column ?? 1,
    });
  }, [preview?.column, preview?.line, preview?.path]);

  useEffect(() => {
    function handleModifierKey(event: KeyboardEvent) {
      modifierPressedRef.current = event.metaKey || event.ctrlKey;
      updateLinkDecoration(editorRef.current, decorationCollectionRef.current, {
        enabled: previewEnabledRef.current,
        modifierPressed: modifierPressedRef.current,
        position: hoverPositionRef.current,
      });
    }

    function clearModifierState() {
      modifierPressedRef.current = false;
      updateLinkDecoration(editorRef.current, decorationCollectionRef.current, {
        enabled: previewEnabledRef.current,
        modifierPressed: false,
        position: hoverPositionRef.current,
      });
    }

    window.addEventListener("keydown", handleModifierKey);
    window.addEventListener("keyup", handleModifierKey);
    window.addEventListener("blur", clearModifierState);

    return () => {
      window.removeEventListener("keydown", handleModifierKey);
      window.removeEventListener("keyup", handleModifierKey);
      window.removeEventListener("blur", clearModifierState);
    };
  }, []);

  const threadRootPath =
    thread && !isChatCompatCwd(thread.cwd) ? thread.cwd : null;

  async function savePreviewDraft() {
    if (
      !preview ||
      !previewIsEditable ||
      !isEditingPreview ||
      !previewDirty ||
      isSavingPreview
    ) {
      return;
    }
    const draft = editState.draft;
    setEditState((current) => beginFilePreviewSave(current));
    try {
      await window.codexDesktop.writeLocalFile(preview.path, draft);
      const updatedPreview = {
        ...preview,
        content: draft,
      };
      onPreviewUpdated(updatedPreview, previewRootId);
      setEditState((current) =>
        current.path === preview.path
          ? completeFilePreviewSave(current, draft)
          : current,
      );
    } catch (error) {
      setEditState((current) =>
        current.path === preview.path
          ? failFilePreviewSave(current, toFilePreviewSaveError(error))
          : current,
      );
    }
  }
  savePreviewDraftRef.current = () => {
    void savePreviewDraft();
  };
  const previewHeaderEditActions =
    preview && showPreviewHeaderEditControls ? (
      editState.mode === "readonly" ? (
        <button
          type="button"
          className="preview-edit-action preview-header-edit-action"
          onClick={() =>
            setEditState((current) =>
              beginFilePreviewEdit(
                syncFilePreviewEditState(current, preview, previewRenderMode),
              ),
            )
          }
        >
          <PencilIcon />
          Edit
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
            {isSavingPreview ? "Saving" : "Save"}
          </button>
          <button
            type="button"
            className="preview-edit-action"
            onClick={() =>
              setEditState((current) => cancelFilePreviewEdit(current))
            }
            disabled={isSavingPreview}
          >
            <XIcon />
            Cancel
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
          {preview?.lsp.enabled ? <span>language server</span> : null}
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
              aria-label="Open preview in Browser"
              title="Open in Browser"
              onClick={onOpenPreviewInBrowser}
            >
              <BrowserIcon />
            </button>
          ) : null}
          <button
            type="button"
            className="panel-inline-action preview-open-button"
            aria-label="Open preview in system editor"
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
            <h2>
              {filePanelView === "tree"
                ? threadRootPath
                  ? trimPath(threadRootPath)
                  : "Workspace Browser"
                : showingGitDiffPreview && gitDiffPreview?.path
                  ? gitDiffPreview.path
                  : preview
                    ? preview.displayPath
                    : "Linked Context"}
            </h2>
          </div>
          <div className="preview-header-actions">
            {previewHeaderEditActions}
            {showOpenPreviewInBrowserAction ? (
              <button
                type="button"
                className="panel-inline-action preview-open-browser-button"
                aria-label="Open preview in Browser"
                title="Open in Browser"
                onClick={onOpenPreviewInBrowser}
              >
                <BrowserIcon />
              </button>
            ) : null}
            {filePanelView === "preview" ? (
              <button
                type="button"
                className="panel-inline-action preview-open-button"
                aria-label="Open preview in system editor"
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
            <div className="preview-empty">Loading file…</div>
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
                Open a local file link in the conversation to pin code context
                here.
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
                aria-label={`PDF preview for ${preview.pdf.name}`}
              >
                <div className="preview-empty">
                  <p>
                    This PDF cannot be embedded here. Use the open button to
                    view it in the system app.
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
                    {preview.lsp.lspStatus.phase.toUpperCase()}
                  </button>
                </div>
                <div className="preview-utility-secondary">
                  <span>{preview.language}</span>
                  <span className="preview-utility-separator">•</span>
                  <span>
                    {preview.lsp.lspStatus.detail ??
                      preview.lsp.serverLabel ??
                      "LSP idle"}
                  </span>
                  <span className="preview-utility-separator">•</span>
                  <span className="preview-utility-cwd">
                    {preview.lsp.workspaceRoot ?? "No workspace root"}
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
                      {editState.error}
                    </div>
                  ) : null}
                  <Editor
                    key={`${preview.path}:${preview.line ?? 0}:${preview.column ?? 0}:${preview.lsp.enabled ? "lsp" : "plain"}`}
                    height="100%"
                    onMount={(editor, monaco) => {
                      editorRef.current = editor;
                      decorationCollectionRef.current =
                        editor.createDecorationsCollection();
                      editor.addCommand(
                        monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS,
                        () => {
                          savePreviewDraftRef.current();
                        },
                      );
                      editor.revealPositionInCenter({
                        lineNumber: preview.line ?? 1,
                        column: preview.column ?? 1,
                      });
                      editor.setPosition({
                        lineNumber: preview.line ?? 1,
                        column: preview.column ?? 1,
                      });

                      editor.onMouseMove((event) => {
                        hoverPositionRef.current =
                          event.target.position ?? null;
                        modifierPressedRef.current =
                          event.event.browserEvent.metaKey ||
                          event.event.browserEvent.ctrlKey;
                        updateLinkDecoration(
                          editor,
                          decorationCollectionRef.current,
                          {
                            modifierPressed: modifierPressedRef.current,
                            enabled: previewEnabledRef.current,
                            position: hoverPositionRef.current,
                          },
                        );
                      });

                      editor.onMouseLeave(() => {
                        hoverPositionRef.current = null;
                        updateLinkDecoration(
                          editor,
                          decorationCollectionRef.current,
                          {
                            enabled: previewEnabledRef.current,
                            modifierPressed: false,
                            position: null,
                          },
                        );
                      });

                      editor.onMouseDown((event) => {
                        if (
                          !previewEnabledRef.current ||
                          !event.target.position ||
                          event.event.browserEvent.button !== 0 ||
                          !(
                            event.event.browserEvent.metaKey ||
                            event.event.browserEvent.ctrlKey
                          ) ||
                          pendingDefinitionRef.current
                        ) {
                          return;
                        }

                        pendingDefinitionRef.current = true;
                        event.event.preventDefault();
                        event.event.stopPropagation();
                        event.event.browserEvent.preventDefault();
                        event.event.browserEvent.stopPropagation();
                        const sourcePosition = resolvePreviewDefinitionPosition(
                          editor,
                          event.target.position,
                        );

                        void window.codexDesktop
                          .lspDefinition({
                            path: preview.path,
                            line: sourcePosition.lineNumber,
                            column: sourcePosition.column,
                          })
                          .then((response) => {
                            const destination = response.locations[0];
                            if (response.enabled && destination) {
                              onNavigateToSymbol(destination, {
                                path: preview.path,
                                line: sourcePosition.lineNumber,
                                column: sourcePosition.column,
                              });
                            }
                          })
                          .catch((error) => {
                            console.error(
                              "Failed to resolve definition",
                              error,
                            );
                          })
                          .finally(() => {
                            pendingDefinitionRef.current = false;
                            updateLinkDecoration(
                              editor,
                              decorationCollectionRef.current,
                              {
                                enabled: previewEnabledRef.current,
                                modifierPressed: modifierPressedRef.current,
                                position: hoverPositionRef.current,
                              },
                            );
                          });
                      });
                    }}
                    onChange={(value) => {
                      if (!isEditingPreview) {
                        return;
                      }
                      setEditState((current) =>
                        updateFilePreviewDraft(current, value ?? ""),
                      );
                    }}
                    language={preview.language}
                    loading={
                      <div className="preview-empty">Loading editor…</div>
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
  error: string | null;
  loading: boolean;
}) {
  if (loading) {
    return <div className="preview-empty">Loading Git diff...</div>;
  }
  if (!diff) {
    return (
      <div className="preview-empty">{error ?? "No Git diff selected."}</div>
    );
  }

  const status = diff.status ?? "M";
  const canRenderSideBySide = diff.available && !diff.binary;
  return (
    <div className="preview-editor-shell git-diff-preview-shell">
      <div className="preview-utility-strip">
        <div className="preview-utility-primary">
          <span
            className={`preview-signal ${diff.available ? "ready" : "unavailable"}`}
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
                ? "staged"
                : "unstaged"}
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
      {!canRenderSideBySide ? (
        <div className="preview-git-diff-fallback">
          <div className="preview-empty">
            {error ??
              diff.error ??
              "This change cannot be shown as a side-by-side text diff."}
          </div>
          {diff.unifiedDiff ? (
            <Editor
              height="100%"
              language="diff"
              loading={<div className="preview-empty">Loading diff...</div>}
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
              <div className="preview-empty">Loading diff editor...</div>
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
  const expandedDirectoryLookup =
    buildCwdTreeExpandedDirectoryLookup(expandedDirectories);

  if (!rootPath) {
    return (
      <div className="preview-empty">
        <p>
          {hasThread
            ? "This chat has no project cwd to browse."
            : "Select a thread to browse its cwd file tree."}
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
    return <div className="preview-empty">Loading file tree…</div>;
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
          aria-label="Thread cwd file tree"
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
          <p>No files found in this cwd.</p>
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
            Loading…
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
            Empty directory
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

function formatSkillKind(kind: ThreadSkill["kind"]) {
  switch (kind) {
    case "explicit":
      return "Explicit";
    case "implicit":
      return "Implicit";
    case "all":
      return "All";
    default:
      return kind;
  }
}

function OverviewMetric({
  label,
  tone,
  value,
}: {
  label: string;
  tone: "open" | "doing" | "blocked";
  value: number | string;
}) {
  return (
    <div className={`overview-metric ${tone}`}>
      <span>{label}</span>
      <strong>{value}</strong>
    </div>
  );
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

function updateLinkDecoration(
  editor: Monaco.editor.IStandaloneCodeEditor | null,
  decorations: Monaco.editor.IEditorDecorationsCollection | null,
  options: {
    enabled: boolean;
    modifierPressed: boolean;
    position: Monaco.Position | null;
  },
) {
  const domNode = editor?.getDomNode();
  const model = editor?.getModel();
  if (
    !editor ||
    !decorations ||
    !domNode ||
    !model ||
    !options.enabled ||
    !options.modifierPressed ||
    !options.position
  ) {
    domNode?.classList.remove("preview-editor-link-mode");
    decorations?.set([]);
    return;
  }

  const word = model.getWordAtPosition(options.position);
  if (!word) {
    domNode.classList.remove("preview-editor-link-mode");
    decorations.set([]);
    return;
  }

  domNode.classList.add("preview-editor-link-mode");
  decorations.set([
    {
      range: {
        startLineNumber: options.position.lineNumber,
        startColumn: word.startColumn,
        endLineNumber: options.position.lineNumber,
        endColumn: word.endColumn,
      },
      options: {
        inlineClassName: "preview-symbol-link",
      },
    },
  ]);
}

export function resolvePreviewDefinitionPosition(
  editor: PreviewDefinitionPositionEditor,
  position: PreviewDefinitionPosition,
) {
  const word = editor.getModel()?.getWordAtPosition(position);
  if (!word) {
    return position;
  }

  return {
    lineNumber: position.lineNumber,
    column: Math.min(
      Math.max(position.column, word.startColumn),
      Math.max(word.startColumn, word.endColumn - 1),
    ),
  };
}
