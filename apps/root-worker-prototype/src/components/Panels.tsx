import "../i18n/catalogs/composer";
import { useI18n } from "../i18n/react";
import { getTranslator } from "../i18n";
import { formatNumber } from "../i18n";
import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type ClipboardEvent,
  type CSSProperties,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";

import { AgentTreeNode } from "./AgentTree";
import { ApprovalRequestsPanel, ThinkingIndicator } from "./Conversation";
import {
  ConversationVirtualList,
  type ConversationVirtualExtraRow,
} from "./ConversationVirtualList";
import type { OpenRecordedPatch } from "./FileChangeRow";
import { RunConfigPicker } from "./RunConfigPicker";
import { ComposerUsageFooter } from "./ComposerUsageFooter";
import {
  QueuePendingInput,
  estimateQueuePendingInputHeight,
} from "./QueuePendingInput";
import {
  RETRY_ROW_HEIGHT,
  RetryStatusCard,
  type RetryRowState,
} from "./RetryStatusCard";
import {
  getRunModelLabel,
  resolveReasoningEffortForModel,
  type RunConfigSelection,
} from "../lib/runConfig";
import type { ConversationScrollMemory } from "../lib/conversationScroll";
import {
  isRetryWaitCountdownActive,
  placeRetryRowAfterAnchor,
} from "../lib/retryRowState";
import { toErrorMessage } from "../lib/shared";
import {
  MarkdownImageBasePathProvider,
  type OpenUserLink,
} from "../lib/markdown";
import {
  ChevronDownIcon,
  GearIcon,
  GridIcon,
  OpenIcon,
  PlusIcon,
  SearchIcon,
  SendIcon,
  StopIcon,
  TrashIcon,
} from "./icons";
import {
  getThreadSubtreeIds,
  getThreadPath,
  isRootThread,
  isThreadThinking,
  getInterruptibleTurn,
  treeThreadLifecycleStatusClass,
  treeThreadLifecycleStatusLabel,
  treeThreadLifecycleStatusLabelForNode,
  trimPath,
} from "../lib/thread";
import {
  buildConversationSearchResultsAsync,
  emptyConversationSearchResponse,
  getNextConversationSearchIndex,
  type ConversationSearchResult,
  type ConversationSearchResponse,
} from "../lib/conversationSearch";
import type {
  AppDomAnnotationDraft,
  ConversationAnnotationDraft,
} from "../lib/browserAnnotation";
import type { ComposerDraft } from "../lib/composerDraft";
import {
  buildComposerSlashSuggestions,
  getActiveComposerSlashQuery,
  type ComposerSlashCommandId,
  type ComposerSlashSuggestion,
} from "../lib/slashMenu";
import type {
  ConversationCell,
  DraftSkill,
  ApprovalDecision,
  ApprovalRequest,
  AgentTypeListResponse,
  AgentTypeOption,
  NewThreadDraft,
  ProjectAgentSidebar,
  RunModel,
  SidebarProjectNode,
  Thread,
  ThreadProviderDescriptor,
  ThreadProviderListResponse,
  ThreadGoal,
  ThreadPendingInput,
  ThreadSkill,
  TreeMenuState,
  TreeNode,
  WorkflowSummary,
} from "../types";

type GoalActionKind = "set" | "pause" | "resume" | "clear";
const EMPTY_MODEL_PROVIDERS: string[] = [];

export function restoreAnnotationEditButtonFocus(
  buttonsByAnnotationId: ReadonlyMap<
    string,
    Pick<HTMLButtonElement, "focus" | "isConnected">
  >,
  annotationId: string,
  focusToken: object,
  getCurrentFocusToken: () => object,
  schedule: (callback: () => void) => void = (callback) => {
    window.setTimeout(callback, 0);
  },
) {
  const button = buttonsByAnnotationId.get(annotationId);
  if (!button) {
    return;
  }
  schedule(() => {
    if (getCurrentFocusToken() === focusToken && button.isConnected) {
      button.focus();
    }
  });
}

function isAppDomAnnotationDraft(
  annotation: ConversationAnnotationDraft,
): annotation is AppDomAnnotationDraft {
  return annotation.source.type === "app_dom";
}

function SidebarPanelImpl({
  globalAction,
  cloudAgentGroup,
  collapsedSet,
  collapsedProjectSet,
  deletingThreadIds,
  isCreatingChatThread,
  newProjectName,
  onArchiveChatThread,
  onArchiveProjectThread,
  onCreateChatThread,
  onCreateProjectThread,
  onOpenMenu,
  onSelectProject,
  onSelectThread,
  onSetNewProjectName,
  onOpenSettings,
  settingsAction,
  onSubmitNewThreadDraft,
  onToggleProject,
  onToggleTreeNode,
  projectSidebar,
  runModels,
  runModelsError,
  runModelsLoading,
  selectedProjectId,
  selectedThreadId,
  workspacePath,
}: {
  globalAction?: ReactNode;
  cloudAgentGroup?: ReactNode;
  collapsedSet: Set<string>;
  collapsedProjectSet: Set<string>;
  deletingThreadIds: Set<string>;
  isCreatingChatThread?: boolean;
  newProjectName: string;
  onArchiveChatThread: (threadId: string) => void;
  onArchiveProjectThread: (threadId: string) => void;
  onCreateChatThread: () => void;
  onCreateProjectThread: () => void;
  onOpenMenu: (menu: TreeMenuState | null) => void;
  onSelectProject: (projectId: string, threadId: string) => void;
  onSelectThread: (threadId: string) => void;
  onSetNewProjectName: (value: string) => void;
  onOpenSettings: () => void;
  settingsAction?: ReactNode;
  onSubmitNewThreadDraft: (draft: NewThreadDraft) => void;
  onToggleProject: (projectId: string) => void;
  onToggleTreeNode: (threadId: string) => void;
  projectSidebar: ProjectAgentSidebar;
  runModels: RunModel[];
  runModelsError: string | null;
  runModelsLoading: boolean;
  selectedProjectId: string | null;
  selectedThreadId: string | null;
  workspacePath: string;
}) {
  const { t: tComposer } = useI18n("composer");
  const [isCreateMenuOpen, setIsCreateMenuOpen] = useState(false);
  const treeScrollRef = useRef<HTMLDivElement | null>(null);
  const projectCount = projectSidebar.projects.length;
  const chatCount = projectSidebar.chat.conversations.length;
  const submitNewThreadDraftRef = useRef(onSubmitNewThreadDraft);
  submitNewThreadDraftRef.current = onSubmitNewThreadDraft;
  const projectPathKey = projectSidebar.projects
    .map((project) => project.cwd)
    .join("\u0000");
  const projectPathsRef = useRef<{ key: string; paths: string[] } | null>(null);
  if (projectPathsRef.current?.key !== projectPathKey) {
    projectPathsRef.current = {
      key: projectPathKey,
      paths: projectSidebar.projects.map((project) => project.cwd),
    };
  }
  const projectPaths = projectPathsRef.current?.paths ?? [];
  const closeCreateMenu = useCallback(() => {
    setIsCreateMenuOpen(false);
  }, []);
  const submitNewThreadDraft = useCallback((draft: NewThreadDraft) => {
    setIsCreateMenuOpen(false);
    submitNewThreadDraftRef.current(draft);
  }, []);

  useEffect(() => {
    if (!selectedThreadId) {
      return;
    }
    const selectedRows =
      treeScrollRef.current?.querySelectorAll<HTMLElement>("[data-thread-id]");
    const selectedRow = [...(selectedRows ?? [])].find(
      (row) => row.dataset.threadId === selectedThreadId,
    );
    selectedRow?.scrollIntoView({ block: "nearest" });
  }, [selectedThreadId]);

  return (
    <aside className="sidebar">
      <div className="sidebar-global-chrome">
        <div className="sidebar-window-drag-strip" aria-hidden="true" />
        <div className="sidebar-global-actions">{globalAction}</div>
      </div>
      <div className="sidebar-section-header project-list-header">
        <div className="section-heading">
          <h2>{tComposer("projects")}</h2>
          <span>
            {tComposer("projectCount", { count: projectCount })} · {tComposer("chatCount", { count: chatCount })}
          </span>
        </div>
        <div className="sidebar-actions">
          <button
            type="button"
            className="sidebar-action-button project-create-button"
            onClick={() => setIsCreateMenuOpen((current) => !current)}
            aria-label={tComposer("newProjectChat")}
            aria-controls="new-thread-popover"
            aria-expanded={isCreateMenuOpen}
            title={tComposer("newProjectChat")}
          >
            <PlusIcon />
          </button>
          {isCreateMenuOpen ? (
            <MemoizedNewThreadDialog
              existingProjectPaths={projectPaths}
              onCancel={closeCreateMenu}
              onSubmit={submitNewThreadDraft}
              runModels={runModels}
              runModelsError={runModelsError}
              runModelsLoading={runModelsLoading}
              workspacePath={workspacePath}
            />
          ) : null}
        </div>
      </div>

      <div className="tree-scroll" ref={treeScrollRef}>
        <SidebarTreeContent
          projectSidebar={projectSidebar}
          collapsedProjectSet={collapsedProjectSet}
          collapsedSet={collapsedSet}
          deletingThreadIds={deletingThreadIds}
          isCreatingChatThread={isCreatingChatThread ?? false}
          newProjectName={newProjectName}
          onArchiveChatThread={onArchiveChatThread}
          onArchiveProjectThread={onArchiveProjectThread}
          onCreateChatThread={onCreateChatThread}
          onCreateProjectThread={onCreateProjectThread}
          onOpenMenu={onOpenMenu}
          onSelectProject={onSelectProject}
          onSelectThread={onSelectThread}
          onSetNewProjectName={onSetNewProjectName}
          onToggleProject={onToggleProject}
          onToggleTreeNode={onToggleTreeNode}
          selectedProjectId={selectedProjectId}
          selectedThreadId={selectedThreadId}
        />
        {cloudAgentGroup}
      </div>

      {settingsAction ?? <button
        type="button"
        className="sidebar-footer"
        onClick={onOpenSettings}
        aria-label={tComposer("openSettings")}
      >
        <div className="sidebar-footer-left">
          <GearIcon />
          <span>{tComposer("settings")}</span>
        </div>
        <span className="sidebar-footer-shortcut">⌘,</span>
      </button>}
    </aside>
  );
}

// Memoized so a streaming token on the selected thread — which only changes
// conversation content, not any sidebar prop — does not re-render the sidebar
// and its whole agent tree. All props (the metadata-gated projectSidebar, the
// collapse/selection sets, the handler callbacks, and the memoized
// globalAction/settingsAction JSX) are stabilized by App for this to take
// effect. Metadata changes (new/removed/renamed/status/agent-tree) change
// projectSidebar/selectedThreadId, so the sidebar still re-renders.
export const SidebarPanel = memo(SidebarPanelImpl);
// Exported for the render-profiler harness that counts sidebar render-body
// executions. Not used by the app shell.
export { SidebarPanelImpl };

/// The project/chat tree rendered inside the sidebar scroll area. Split out and
/// memoized so a snapshot that only updates conversation turn content (which
/// leaves every prop here referentially equal) does not re-render the full
/// agent tree. `projectSidebar`, the collapse/selection sets and the handler
/// callbacks are all stabilized by the parent for this to take effect.
const SidebarTreeContent = memo(function SidebarTreeContent({
  projectSidebar,
  collapsedProjectSet,
  collapsedSet,
  deletingThreadIds,
  isCreatingChatThread,
  newProjectName,
  onArchiveChatThread,
  onArchiveProjectThread,
  onCreateChatThread,
  onCreateProjectThread,
  onOpenMenu,
  onSelectProject,
  onSelectThread,
  onSetNewProjectName,
  onToggleProject,
  onToggleTreeNode,
  selectedProjectId,
  selectedThreadId,
}: {
  projectSidebar: ProjectAgentSidebar;
  collapsedProjectSet: Set<string>;
  collapsedSet: Set<string>;
  deletingThreadIds: Set<string>;
  isCreatingChatThread: boolean;
  newProjectName: string;
  onArchiveChatThread: (threadId: string) => void;
  onArchiveProjectThread: (threadId: string) => void;
  onCreateChatThread: () => void;
  onCreateProjectThread: () => void;
  onOpenMenu: (menu: TreeMenuState | null) => void;
  onSelectProject: (projectId: string, threadId: string) => void;
  onSelectThread: (threadId: string) => void;
  onSetNewProjectName: (value: string) => void;
  onToggleProject: (projectId: string) => void;
  onToggleTreeNode: (threadId: string) => void;
  selectedProjectId: string | null;
  selectedThreadId: string | null;
}) {
  const { t: tComposer } = useI18n("composer");
  return (
    <>
      {projectSidebar.projects.length > 0 ? (
        projectSidebar.projects.map((project) => (
          <ProjectSection
            key={project.id}
            collapsedProjectSet={collapsedProjectSet}
            collapsedSet={collapsedSet}
            deletingThreadIds={deletingThreadIds}
            onArchiveProjectThread={onArchiveProjectThread}
            onOpenMenu={onOpenMenu}
            onSelectProject={onSelectProject}
            onSelectThread={onSelectThread}
            onToggleProject={onToggleProject}
            onToggleTreeNode={onToggleTreeNode}
            project={project}
            selectedProjectId={selectedProjectId}
            selectedThreadId={selectedThreadId}
          />
        ))
      ) : (
        <div className="empty-card">
          <p>{tComposer("noProjects")}</p>
          <div className="empty-card-actions">
            <input
              value={newProjectName}
              onChange={(event) => onSetNewProjectName(event.target.value)}
              placeholder={tComposer("projectChat")}
            />
            <button type="button" onClick={onCreateProjectThread}>
              {tComposer("open")}
            </button>
          </div>
        </div>
      )}
      <ChatSection
        chatNodes={projectSidebar.chat.conversations}
        isCreatingChatThread={isCreatingChatThread}
        onArchiveChatThread={onArchiveChatThread}
        onCreateChatThread={onCreateChatThread}
        onOpenMenu={onOpenMenu}
        onSelectThread={onSelectThread}
        selectedThreadId={selectedThreadId}
      />
    </>
  );
});

export function NewThreadDialog({
  existingProjectPaths,
  onCancel,
  onSubmit,
  runModels,
  runModelsError,
  runModelsLoading,
  workspacePath,
}: {
  existingProjectPaths: string[];
  onCancel: () => void;
  onSubmit: (draft: NewThreadDraft) => void;
  runModels: RunModel[];
  runModelsError: string | null;
  runModelsLoading: boolean;
  workspacePath: string;
}) {
  const { t: tComposer } = useI18n("composer");
  const dialogRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onCancel();
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    window.setTimeout(() => dialogRef.current?.focus(), 0);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [onCancel]);

  const dialog = (
    <div
      className="new-thread-dialog-layer"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          onCancel();
        }
      }}
    >
      <div
        ref={dialogRef}
        aria-label={tComposer("newConversation")}
        aria-modal="true"
        className="new-thread-dialog-shell"
        role="dialog"
        tabIndex={-1}
      >
        <NewThreadPopover
          existingProjectPaths={existingProjectPaths}
          onCancel={onCancel}
          onSubmit={onSubmit}
          runModels={runModels}
          runModelsError={runModelsError}
          runModelsLoading={runModelsLoading}
          workspacePath={workspacePath}
        />
      </div>
    </div>
  );

  if (typeof document === "undefined") {
    return dialog;
  }
  return createPortal(dialog, document.body);
}

const MemoizedNewThreadDialog = memo(NewThreadDialog);

export function NewThreadPopover({
  existingProjectPaths,
  onCancel,
  onSubmit,
  runModels,
  runModelsError,
  runModelsLoading,
  workspacePath,
}: {
  existingProjectPaths: string[];
  onCancel: () => void;
  onSubmit: (draft: NewThreadDraft) => void;
  runModels: RunModel[];
  runModelsError: string | null;
  runModelsLoading: boolean;
  workspacePath: string;
}) {
  const { t: tComposer } = useI18n("composer");
  const [mode, setMode] = useState<NewThreadDraft["mode"]>("project");
  const [projectPath, setProjectPath] = useState(workspacePath);
  const initialThreadStartParams = defaultNewThreadStartParams(workspacePath);
  const [taskName, setTaskName] = useState(initialThreadStartParams.taskName);
  const [threadProvider, setThreadProvider] = useState("native");
  const [agentType, setAgentType] = useState("");
  const [model, setModel] = useState("");
  const [modelProvider, setModelProvider] = useState("");
  const [threadProviders, setThreadProviders] = useState<
    ThreadProviderDescriptor[]
  >([]);
  const [threadProvidersProjectPath, setThreadProvidersProjectPath] =
    useState("");
  const [threadProvidersError, setThreadProvidersError] = useState<
    string | null
  >(null);
  const [isLoadingThreadProviders, setIsLoadingThreadProviders] =
    useState(false);
  const [agentTypes, setAgentTypes] = useState<AgentTypeOption[]>([]);
  const [agentTypesProjectPath, setAgentTypesProjectPath] = useState("");
  const [agentTypesError, setAgentTypesError] = useState<string | null>(null);
  const [isLoadingAgentTypes, setIsLoadingAgentTypes] = useState(false);
  const [isChoosingProjectPath, setIsChoosingProjectPath] = useState(false);
  const [reasoningEffort, setReasoningEffort] = useState("");
  const [serviceTier, setServiceTier] = useState("");
  const hasSeededWorkspacePathRef = useRef(Boolean(workspacePath.trim()));
  const hasManualThreadStartParamsRef = useRef(false);
  const trimmedProjectPath = projectPath.trim();
  const defaultThreadStartParams =
    defaultNewThreadStartParams(trimmedProjectPath);
  const trimmedTaskName = taskName.trim();
  const pathPreview = trimmedTaskName ? `/${trimmedTaskName}` : "";
  const scopedThreadProviders = resolveNewThreadProjectScopedOptions({
    options: threadProviders,
    optionsProjectPath: threadProvidersProjectPath,
    projectPath: trimmedProjectPath,
  });
  const scopedAgentTypes = resolveNewThreadProjectScopedOptions({
    options: agentTypes,
    optionsProjectPath: agentTypesProjectPath,
    projectPath: trimmedProjectPath,
  });
  const selectedThreadProvider =
    scopedThreadProviders.find((provider) => provider.id === threadProvider) ??
    null;
  const providerControls = resolveNewThreadProviderControls({
    fallbackAgentTypes: scopedAgentTypes,
    selectedThreadProvider,
  });
  const effectiveThreadProvider = providerControls.effectiveThreadProvider;
  const providerAgentTypes = providerControls.agentTypes;
  const providerModelProviders = providerControls.modelProviders;
  const canSelectModel = providerControls.canSelectModel;
  const hasProjectPath = trimmedProjectPath.length > 0;
  const isLoadingProjectThreadOptions =
    hasProjectPath &&
    (isLoadingThreadProviders ||
      isLoadingAgentTypes ||
      threadProvidersProjectPath !== trimmedProjectPath ||
      agentTypesProjectPath !== trimmedProjectPath);
  const validatedAgentType = resolveNewThreadAgentTypeSelection({
    agentType,
    effectiveThreadProvider,
    providerAgentTypes,
  });
  const displayedAgentType = isLoadingProjectThreadOptions
    ? ""
    : validatedAgentType;
  const modelProviders = useMemo(
    () =>
      [
        ...new Set(
          runModels
            .map((modelOption) => modelOption.modelProvider)
            .filter((provider): provider is string => Boolean(provider)),
        ),
      ].sort(),
    [runModels],
  );
  const selectableModelProviders = useMemo(
    () =>
      providerModelProviders.length > 0
        ? modelProviders.filter((provider) =>
            providerModelProviders.includes(provider),
          )
        : modelProviders,
    [modelProviders, providerModelProviders],
  );
  const selectableModels = useMemo(
    () =>
      modelProvider
        ? runModels.filter(
            (modelOption) => modelOption.modelProvider === modelProvider,
          )
        : runModels.filter(
            (modelOption) =>
              selectableModelProviders.length === 0 ||
              !modelOption.modelProvider ||
              selectableModelProviders.includes(modelOption.modelProvider),
          ),
    [modelProvider, runModels, selectableModelProviders],
  );
  const selectedRunModel =
    runModels.find(
      (modelOption) => getNewThreadModelKey(modelOption) === model,
    ) ??
    null;
  const taskNameError =
    trimmedTaskName && !isValidAgentPathSegment(trimmedTaskName)
      ? tComposer("invalidAgentName")
      : "";
  const canCreate =
    (mode === "chat" || trimmedProjectPath.length > 0) &&
    trimmedTaskName.length > 0 &&
    !taskNameError &&
    providerControls.canStartThread;

  useEffect(() => {
    if (
      !hasSeededWorkspacePathRef.current &&
      !projectPath.trim() &&
      workspacePath.trim()
    ) {
      hasSeededWorkspacePathRef.current = true;
      setProjectPath(workspacePath);
    }
  }, [projectPath, workspacePath]);

  useEffect(() => {
    const nextParams = resolveNewThreadStartParamsForProject({
      currentTaskName: taskName,
      hasManualThreadStartParams: hasManualThreadStartParamsRef.current,
      projectPath: trimmedProjectPath,
    });
    if (nextParams.taskName !== taskName) {
      setTaskName(nextParams.taskName);
    }
  }, [taskName, trimmedProjectPath]);

  useEffect(() => {
    setThreadProviders([]);
    setThreadProvidersProjectPath("");
    setThreadProvidersError(null);
    setIsLoadingThreadProviders(false);
    setAgentTypes([]);
    setAgentTypesProjectPath("");
    setAgentTypesError(null);
    setIsLoadingAgentTypes(false);

    if (!trimmedProjectPath) {
      return;
    }

    let cancelled = false;
    setIsLoadingThreadProviders(true);
    setThreadProvidersError(null);
    setIsLoadingAgentTypes(true);
    setAgentTypesError(null);
    window.codexDesktop
      .listThreadProviders(trimmedProjectPath)
      .then((response: ThreadProviderListResponse) => {
        if (!cancelled) {
          const providers = response.data ?? [];
          setThreadProviders(providers);
          setThreadProvidersProjectPath(trimmedProjectPath);
          if (!providers.some((provider) => provider.id === threadProvider)) {
            setThreadProvider(providers[0]?.id ?? "native");
          }
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setThreadProviders([]);
          setThreadProvidersProjectPath(trimmedProjectPath);
          setThreadProvidersError(toErrorMessage(error));
        }
      })
      .finally(() => {
        if (!cancelled) {
          setIsLoadingThreadProviders(false);
        }
      });
    window.codexDesktop
      .listAgentTypes(trimmedProjectPath)
      .then((response: AgentTypeListResponse) => {
        if (!cancelled) {
          setAgentTypes(response.data ?? []);
          setAgentTypesProjectPath(trimmedProjectPath);
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setAgentTypes([]);
          setAgentTypesProjectPath(trimmedProjectPath);
          setAgentTypesError(toErrorMessage(error));
        }
      })
      .finally(() => {
        if (!cancelled) {
          setIsLoadingAgentTypes(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [trimmedProjectPath]);

  useEffect(() => {
    if (isLoadingProjectThreadOptions) {
      return;
    }
    const nextAgentType = validatedAgentType;
    if (nextAgentType !== agentType) {
      setAgentType(nextAgentType);
    }
  }, [agentType, isLoadingProjectThreadOptions, validatedAgentType]);

  useEffect(() => {
    if (effectiveThreadProvider !== "native") {
      setAgentType("");
      setModel("");
      setModelProvider("");
      setReasoningEffort("");
      setServiceTier("");
      return;
    }
    if (modelProvider && !selectableModelProviders.includes(modelProvider)) {
      setModelProvider("");
      setModel("");
    }
  }, [effectiveThreadProvider, modelProvider, selectableModelProviders]);

  const chooseProjectPath = async () => {
    if (isChoosingProjectPath) {
      return;
    }
    setIsChoosingProjectPath(true);
    try {
      const response = await window.codexDesktop.selectProjectDirectory(
        trimmedProjectPath || workspacePath,
      );
      if (response.path) {
        setProjectPath(response.path);
      }
    } finally {
      setIsChoosingProjectPath(false);
    }
  };

  const selectModel = (nextModelKey: string) => {
    const nextModel =
      runModels.find(
        (modelOption) => getNewThreadModelKey(modelOption) === nextModelKey,
      ) ?? null;
    if (!nextModel) {
      setModel("");
      return;
    }
    setModel(getNewThreadModelKey(nextModel));
    setModelProvider(nextModel.modelProvider ?? "");
    setReasoningEffort(
      resolveReasoningEffortForModel(nextModel, reasoningEffort),
    );
  };

  const submitDraft = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!canCreate) {
      return;
    }
    onSubmit(
      buildNewThreadDraft(mode, trimmedProjectPath, {
        taskName,
        threadProvider:
          effectiveThreadProvider === "native" ? "" : effectiveThreadProvider,
        agentType: displayedAgentType,
        model: canSelectModel ? (selectedRunModel?.model ?? "") : "",
        modelProvider: canSelectModel
          ? (selectedRunModel?.modelProvider ?? modelProvider)
          : "",
        reasoningEffort: canSelectModel ? reasoningEffort : "",
        serviceTier: canSelectModel ? serviceTier : "",
      }),
    );
  };

  return (
    <form
      id="new-thread-popover"
      className="sidebar-create-popover"
      onSubmit={submitDraft}
    >
      <header className="sidebar-create-popover-header">
        <strong>{tComposer("newConversation")}</strong>
        <span>{tComposer("chooseConversation")}</span>
      </header>

      <fieldset className="sidebar-create-mode">
        <legend>{tComposer("target")}</legend>
        <label>
          <input
            checked={mode === "project"}
            name="new-thread-mode"
            onChange={() => setMode("project")}
            type="radio"
            value="project"
          />
          <span>{tComposer("projectChat")}</span>
        </label>
        <label>
          <input
            checked={mode === "chat"}
            name="new-thread-mode"
            onChange={() => setMode("chat")}
            type="radio"
            value="chat"
          />
          <span>{tComposer("noProjectChat")}</span>
        </label>
        <p>
          {tComposer("grouping")}
        </p>
      </fieldset>

      <label className="sidebar-create-field">
        <span>{tComposer("projectPath")}</span>
        <div className="sidebar-create-path-control">
          <input
            list="sidebar-existing-projects"
            onChange={(event) => setProjectPath(event.target.value)}
            placeholder="/path/to/project"
            value={projectPath}
          />
          <button
            aria-label={tComposer("chooseFolder")}
            className="icon-button"
            disabled={isChoosingProjectPath}
            onClick={chooseProjectPath}
            title={tComposer("chooseFolder")}
            type="button"
          >
            <OpenIcon />
          </button>
        </div>
        <datalist id="sidebar-existing-projects">
          {[
            ...new Set(
              [workspacePath, ...existingProjectPaths].filter(Boolean),
            ),
          ].map((path) => (
            <option key={path} value={path} />
          ))}
        </datalist>
      </label>

      <label className="sidebar-create-field">
        <span>{tComposer("agentName")}</span>
        <input
          onChange={(event) => {
            const nextTaskName = event.target.value;
            hasManualThreadStartParamsRef.current = true;
            setTaskName(nextTaskName);
          }}
          placeholder={defaultThreadStartParams.taskName}
          value={taskName}
        />
        {taskNameError ? (
          <em className="sidebar-create-error">{taskNameError}</em>
        ) : null}
      </label>

      <label className="sidebar-create-field">
        <span>{tComposer("pathPreview")}</span>
        <input readOnly value={pathPreview} />
      </label>

      <label className="sidebar-create-field">
        <span>threadProvider</span>
        <select
          onChange={(event) => setThreadProvider(event.target.value)}
          value={effectiveThreadProvider}
        >
          <option value="native">
            {isLoadingThreadProviders ? tComposer("loadingProviders") : "Morpheus"}
          </option>
          {scopedThreadProviders
            .filter((provider) => provider.id !== "native")
            .map((provider) => (
              <option key={provider.id} value={provider.id}>
                {provider.displayName}
              </option>
            ))}
        </select>
        {threadProvidersError ? (
          <em className="sidebar-create-error">{threadProvidersError}</em>
        ) : null}
      </label>

      <label className="sidebar-create-field">
        <span>agentType</span>
        <select
          disabled={effectiveThreadProvider !== "native"}
          onChange={(event) => setAgentType(event.target.value)}
          value={displayedAgentType}
        >
          <option value="">
            {isLoadingAgentTypes ? tComposer("loadingAgents") : tComposer("useDefault")}
          </option>
          {providerAgentTypes.map((agentTypeOption) => (
            <option key={agentTypeOption.name} value={agentTypeOption.name}>
              {agentTypeOption.name}
              {agentTypeOption.description
                ? ` - ${agentTypeOption.description}`
                : ""}
            </option>
          ))}
        </select>
        {agentTypesError ? (
          <em className="sidebar-create-error">{agentTypesError}</em>
        ) : null}
      </label>

      <div className="sidebar-create-disabled-grid">
        <label className="sidebar-create-field">
          <span>modelProvider</span>
          <select
            disabled={!canSelectModel}
            onChange={(event) => {
              setModelProvider(event.target.value);
              setModel("");
            }}
            value={modelProvider}
          >
            <option value="">
              {!canSelectModel
                ? tComposer("providerDefault")
                : runModelsLoading
                  ? tComposer("loadingProviders")
                  : tComposer("useDefault")}
            </option>
            {selectableModelProviders.map((provider) => (
              <option key={provider} value={provider}>
                {provider}
              </option>
            ))}
          </select>
        </label>
        <label className="sidebar-create-field">
          <span>model</span>
          <select
            disabled={!canSelectModel}
            onChange={(event) => selectModel(event.target.value)}
            value={model}
          >
            <option value="">
              {!canSelectModel
                ? tComposer("providerDefault")
                : runModelsLoading
                  ? tComposer("loadingModels")
                  : tComposer("useDefault")}
            </option>
            {selectableModels.map((modelOption) => (
              <option
                key={getNewThreadModelKey(modelOption)}
                value={getNewThreadModelKey(modelOption)}
              >
                {getRunModelLabel(modelOption)}
              </option>
            ))}
          </select>
          {runModelsError ? (
            <em className="sidebar-create-error">{runModelsError}</em>
          ) : null}
        </label>
      </div>

      <div className="sidebar-create-disabled-grid">
        <label className="sidebar-create-field">
          <span>reasoningEffort</span>
          <select
            onChange={(event) => setReasoningEffort(event.target.value)}
            value={reasoningEffort}
          >
            <option value="">{tComposer("useDefault")}</option>
            <option value="low">low</option>
            <option value="medium">medium</option>
            <option value="high">high</option>
            <option value="xhigh">xhigh</option>
          </select>
        </label>
        <label className="sidebar-create-field">
          <span>serviceTier</span>
          <select
            onChange={(event) => setServiceTier(event.target.value)}
            value={serviceTier}
          >
            <option value="">{tComposer("useDefault")}</option>
            <option value="priority">priority</option>
          </select>
        </label>
      </div>

      <footer className="sidebar-create-actions">
        <button type="button" onClick={onCancel}>
          {tComposer("cancel")}
        </button>
        <button type="submit" disabled={!canCreate}>
          {tComposer("createOpen")}
        </button>
      </footer>
    </form>
  );
}

export function buildNewThreadDraft(
  mode: NewThreadDraft["mode"],
  projectPath: string,
  params: Partial<
    Pick<
      NewThreadDraft,
      | "taskName"
      | "threadProvider"
      | "agentType"
      | "model"
      | "modelProvider"
      | "reasoningEffort"
      | "serviceTier"
    >
  > = {},
): NewThreadDraft {
  const requestedTaskName = params.taskName?.trim();
  const defaultParams = defaultNewThreadStartParams(projectPath);
  const taskName = requestedTaskName ?? defaultParams.taskName;
  return {
    mode,
    projectPath: projectPath.trim(),
    taskName,
    threadProvider: optionalThreadStartParam(params.threadProvider),
    agentType: optionalThreadStartParam(params.agentType),
    model: optionalThreadStartParam(params.model),
    modelProvider: optionalThreadStartParam(params.modelProvider),
    reasoningEffort: optionalThreadStartParam(params.reasoningEffort),
    serviceTier: optionalThreadStartParam(params.serviceTier),
  };
}

export function resolveNewThreadProviderControls({
  fallbackAgentTypes,
  selectedThreadProvider,
}: {
  fallbackAgentTypes: AgentTypeOption[];
  selectedThreadProvider: ThreadProviderDescriptor | null;
}) {
  const effectiveThreadProvider = selectedThreadProvider?.id ?? "native";
  const isNative = effectiveThreadProvider === "native";
  const modelSelectionMode =
    selectedThreadProvider?.modelSelection?.mode ??
    (isNative ? "catalog" : "providerDefault");
  return {
    effectiveThreadProvider,
    agentTypes:
      selectedThreadProvider?.agentTypes ??
      (isNative ? fallbackAgentTypes : []),
    modelProviders:
      selectedThreadProvider?.modelSelection?.modelProviders ??
      EMPTY_MODEL_PROVIDERS,
    canSelectModel: modelSelectionMode === "catalog",
    canStartThread: selectedThreadProvider?.capabilities.startThread ?? true,
  };
}

export function resolveNewThreadProjectScopedOptions<T>({
  options,
  optionsProjectPath,
  projectPath,
}: {
  options: T[];
  optionsProjectPath: string;
  projectPath: string;
}) {
  const normalizedProjectPath = projectPath.trim();
  return normalizedProjectPath && optionsProjectPath === normalizedProjectPath
    ? options
    : [];
}

export function resolveNewThreadAgentTypeSelection({
  agentType,
  effectiveThreadProvider,
  providerAgentTypes,
}: {
  agentType: string;
  effectiveThreadProvider: string;
  providerAgentTypes: AgentTypeOption[];
}) {
  const trimmedAgentType = agentType.trim();
  if (!trimmedAgentType || effectiveThreadProvider !== "native") {
    return "";
  }
  return providerAgentTypes.some((option) => option.name === trimmedAgentType)
    ? trimmedAgentType
    : "";
}

export function buildBlankChatThreadDraft(): NewThreadDraft {
  return {
    mode: "chat",
    projectPath: "",
    taskName: "",
    threadProvider: null,
    agentType: null,
    model: null,
    modelProvider: null,
    reasoningEffort: null,
    serviceTier: null,
  };
}

function optionalThreadStartParam(value: string | null | undefined) {
  const trimmed = value?.trim();
  return trimmed ? trimmed : null;
}

function getNewThreadModelKey(model: RunModel) {
  return `${model.modelProvider ?? ""}:${model.model}`;
}

export function isValidAgentPathSegment(segment: string) {
  return /^[a-z0-9_]+$/.test(segment) && segment !== "root";
}

export function isValidNewThreadAgentPath(path: string) {
  if (!path.startsWith("/")) {
    return false;
  }
  if (path === "/" || path.endsWith("/")) {
    return false;
  }
  const segments = path.split("/").slice(1);
  const root = segments[0];
  if (root === "root") {
    return segments.slice(1).every(isValidAgentPathSegment);
  }
  return segments.every(isValidAgentPathSegment);
}

export function defaultNewThreadStartParams(projectPath: string) {
  const normalizedProjectPath = projectPath.trim();
  const basename =
    normalizedProjectPath
      .split(/[\\/]+/)
      .filter(Boolean)
      .pop() ?? "";
  const taskName = sanitizeAgentPathSegment(basename) || "project";
  return {
    taskName,
    pathPreview: `/${taskName}`,
  };
}

export function resolveNewThreadStartParamsForProject({
  currentTaskName,
  hasManualThreadStartParams,
  projectPath,
}: {
  currentTaskName: string;
  hasManualThreadStartParams: boolean;
  projectPath: string;
}) {
  if (hasManualThreadStartParams) {
    return {
      taskName: currentTaskName,
      pathPreview: currentTaskName.trim() ? `/${currentTaskName.trim()}` : "",
    };
  }
  return defaultNewThreadStartParams(projectPath);
}

function sanitizeAgentPathSegment(value: string) {
  const sanitized = value.toLowerCase().replace(/[^a-z0-9_]+/g, "_");
  const trimmed = sanitized.replace(/^_+|_+$/g, "").replace(/_+/g, "_");
  return isValidAgentPathSegment(trimmed) ? trimmed : "";
}

export function ProjectSection({
  collapsedProjectSet,
  collapsedSet,
  deletingThreadIds,
  onOpenMenu,
  onArchiveProjectThread,
  onSelectProject,
  onSelectThread,
  onToggleProject,
  onToggleTreeNode,
  project,
  selectedProjectId,
  selectedThreadId,
}: {
  collapsedProjectSet: Set<string>;
  collapsedSet: Set<string>;
  deletingThreadIds: Set<string>;
  onOpenMenu: (menu: TreeMenuState | null) => void;
  onArchiveProjectThread: (threadId: string) => void;
  onSelectProject: (projectId: string, threadId: string) => void;
  onSelectThread: (threadId: string) => void;
  onToggleProject: (projectId: string) => void;
  onToggleTreeNode: (threadId: string) => void;
  project: SidebarProjectNode;
  selectedProjectId: string | null;
  selectedThreadId: string | null;
}) {
  const isCollapsed = collapsedProjectSet.has(project.id);
  const isSelected = project.tree.threadId === selectedThreadId;
  const containsSelected =
    selectedThreadId != null && selectedProjectId === project.id;
  const buttonClassName = [
    "tree-node-button",
    "project-tree-button",
    isSelected ? "selected" : null,
    !isSelected && containsSelected ? "contains-selected" : null,
  ]
    .filter(Boolean)
    .join(" ");
  const counts = [
    project.failedCount > 0 ? getTranslator("composer")("failedCount", { count: project.failedCount }) : null,
    project.activeCount > 0 ? getTranslator("composer")("activeCount", { count: project.activeCount }) : null,
    project.waitingCount > 0 ? getTranslator("composer")("waitingCount", { count: project.waitingCount }) : null,
    project.descendantCount > 0 ? getTranslator("composer")("agentCount", { count: project.descendantCount }) : null,
  ].filter(Boolean);
  const statusLabel = treeThreadLifecycleStatusLabelForNode(project.tree);
  const accessibleLabel = [
    project.label,
    project.subtitle,
    statusLabel,
    ...counts,
  ]
    .filter(Boolean)
    .join(", ");

  return (
    <section className="project-section">
      <div
        className={[
          "tree-node tree-node-root project-tree-root",
          isSelected ? "selected" : null,
          !isSelected && containsSelected ? "contains-selected" : null,
        ]
          .filter(Boolean)
          .join(" ")}
        onContextMenu={(event) => {
          event.preventDefault();
          event.stopPropagation();
          onOpenMenu({
            threadId: project.tree.threadId,
            kind: "project",
            x: event.clientX,
            y: event.clientY,
          });
        }}
        style={{ "--depth": 0 } as CSSProperties}
      >
        <button
          type="button"
          className={buttonClassName}
          data-thread-id={project.tree.threadId}
          aria-label={accessibleLabel}
          aria-expanded={!isCollapsed}
          onClick={() => onSelectProject(project.id, project.tree.threadId)}
        >
          <span className="tree-node-leading">
            <span
              className={`tree-toggle ${isCollapsed ? "collapsed" : ""}`}
              onClick={(event) => {
                event.stopPropagation();
                onToggleProject(project.id);
              }}
            >
              <ChevronDownIcon />
            </span>
            <span className="tree-agent-column">
              <span className="tree-agent-icon project-agent-icon">
                <GridIcon />
              </span>
              <span
                className={`tree-inline-status ${project.statusClass}`}
                title={statusLabel}
                aria-label={statusLabel}
              />
            </span>
          </span>
          <span className="tree-node-copy project-tree-copy">
            <span className="tree-node-identity">
              <strong title={project.label}>{project.label}</strong>
              {project.subtitle ? (
                <span className="tree-node-role" title={project.subtitle}>
                  {project.subtitle}
                </span>
              ) : null}
            </span>
            <span className="tree-node-status">{statusLabel}</span>
          </span>
          {counts.length > 0 ? (
            <span className="tree-count project-tree-count">
              {counts.join(" · ")}
            </span>
          ) : null}
        </button>
        <button
          type="button"
          className="project-delete-button"
          aria-label={getTranslator("composer")("deleteNamedProject", { name: project.label })}
          title={getTranslator("composer")("deleteNamedProject", { name: project.label })}
          onClick={(event) => {
            event.stopPropagation();
            onArchiveProjectThread(project.tree.threadId);
          }}
        >
          <TrashIcon />
        </button>
      </div>
      {!isCollapsed
        ? project.tree.children.length > 0
          ? project.tree.children.map((child) => (
              <AgentTreeNode
                key={child.key}
                collapsedSet={collapsedSet}
                deletingThreadIds={deletingThreadIds}
                depth={1}
                node={child}
                onSelect={onSelectThread}
                onToggle={onToggleTreeNode}
                onOpenMenu={onOpenMenu}
                selectedThreadId={selectedThreadId}
              />
            ))
          : null
        : null}
    </section>
  );
}

function ChatSection({
  chatNodes,
  isCreatingChatThread = false,
  onArchiveChatThread,
  onCreateChatThread,
  onOpenMenu,
  onSelectThread,
  selectedThreadId,
}: {
  chatNodes: TreeNode[];
  isCreatingChatThread?: boolean;
  onArchiveChatThread: (threadId: string) => void;
  onCreateChatThread: () => void;
  onOpenMenu: (menu: TreeMenuState | null) => void;
  onSelectThread: (threadId: string) => void;
  selectedThreadId: string | null;
}) {
  const { t: tComposer } = useI18n("composer");
  return (
    <section className="chat-section" aria-label={tComposer("chatConversations")}>
      <div className="chat-list-header">
        <div className="chat-list-title">
          <span>{tComposer("chat")}</span>
        </div>
        <button
          type="button"
          className="chat-create-button"
          aria-label={tComposer("newChat")}
          disabled={isCreatingChatThread}
          onClick={onCreateChatThread}
        >
          <PlusIcon />
        </button>
      </div>
      <div className="chat-list">
        {chatNodes.length > 0 ? (
          chatNodes.map((node) => {
            const statusClass = treeThreadLifecycleStatusClass(node);
            const statusLabel = treeThreadLifecycleStatusLabel(statusClass);
            return (
              <div
                key={node.key}
                className={`chat-list-row-shell${node.threadId === selectedThreadId ? " selected" : ""}`}
                onContextMenu={(event) => {
                  event.preventDefault();
                  onOpenMenu({
                    threadId: node.threadId,
                    x: event.clientX,
                    y: event.clientY,
                  });
                }}
              >
                <button
                  type="button"
                  className="chat-list-row"
                  data-thread-id={node.threadId}
                  onClick={() => onSelectThread(node.threadId)}
                  title={node.label}
                >
                  <span
                    className={`tree-inline-status chat-inline-status ${statusClass}`}
                    title={statusLabel}
                    aria-label={statusLabel}
                  />
                  <span className="chat-row-label">{node.label}</span>
                </button>
                <button
                  type="button"
                  className="chat-delete-button"
                  aria-label={tComposer("deleteNamedChat", { name: node.label })}
                  title={tComposer("deleteNamedChat", { name: node.label })}
                  onClick={(event) => {
                    event.stopPropagation();
                    onArchiveChatThread(node.threadId);
                  }}
                >
                  <TrashIcon />
                </button>
              </div>
            );
          })
        ) : (
          <div className="chat-empty">{tComposer("noChats")}</div>
        )}
      </div>
    </section>
  );
}

/// Current time for the retry-wait countdown check. Ticks once a second only
/// while a retry countdown is actually running, so the conversation panel does
/// not re-render on a timer during ordinary turns or after the retry elapsed.
function useRetryWaitNow(retryRow: RetryRowState | null | undefined): number {
  const [now, setNow] = useState(() => Date.now());
  const waitingPhase =
    retryRow?.phase === "waiting" || retryRow?.phase === "cancelFailed";
  const nextAttemptAtMs = retryRow?.nextAttemptAtMs ?? null;
  const countdownActive =
    waitingPhase && nextAttemptAtMs != null && nextAttemptAtMs > now;
  useEffect(() => {
    if (!countdownActive) {
      return;
    }
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [countdownActive, nextAttemptAtMs]);
  // Re-anchor when a new wait starts so a row created after an idle period is
  // judged against the real clock instead of a stale render time.
  useEffect(() => {
    if (waitingPhase) {
      setNow(Date.now());
    }
  }, [waitingPhase, nextAttemptAtMs]);
  return now;
}

function ConversationPanelImpl({
  onOpenRecordedPatch,
  modelContextWindowOverride,
  availableSkills,
  availableWorkflows,
  approvalRequests,
  conversationCells,
  conversationScrollRef,
  conversationRestoreScroll,
  composerDraft,
  pendingComposerSnapshot,
  focusedConversationItem,
  imageInputRef,
  isHydrationStale,
  isLoadingThread,
  isApplyingRunConfig,
  isSending,
  isStoppingTurn,
  retryRow,
  pendingInput,
  runModels,
  runModelsError,
  runModelsLoading,
  goal,
  goalAction,
  goalActionError,
  onAddDraftSkill,
  onCancelGoal,
  onConversationScroll,
  onDraftChange,
  onHandleComposerPaste,
  onHandleImageSelection,
  onOpenFilePicker,
  onRemoveDraftFile,
  onOpenLocalFile,
  onOpenArtifactUrl,
  onNavigateToAgent,
  onPauseGoal,
  onEditDraftAnnotationComment,
  onRemoveDraftAnnotation,
  onRemoveDraftImage,
  onRemoveDraftSkill,
  onReopenDraftAnnotation,
  onRespondApproval,
  onResumeGoal,
  onRunSlashCommand,
  onUpdateRunConfig,
  onSendMessage,
  onSelectInjectedContext,
  onSelectToolTransaction,
  onInspectAnnotation,
  inspectableToolTransactionIds,
  isToolInspectorOpen,
  onStopTurn,
  onQueueMessage,
  selectedThread,
  selectedThreadId,
  selectedInjectedContextItemId,
  selectedToolTransactionId,
}: {
  modelContextWindowOverride?: number | null;
  availableSkills: ThreadSkill[];
  availableWorkflows: WorkflowSummary[];
  approvalRequests: ApprovalRequest[];
  conversationCells: ConversationCell[];
  conversationScrollRef: RefObject<HTMLDivElement | null>;
  conversationRestoreScroll?: ConversationScrollMemory | null;
  composerDraft: ComposerDraft;
  pendingComposerSnapshot: ComposerDraft | null;
  focusedConversationItem: { itemId: string; token: number } | null;
  imageInputRef: RefObject<HTMLInputElement | null>;
  isHydrationStale: boolean;
  isLoadingThread: boolean;
  isApplyingRunConfig: boolean;
  isSending: boolean;
  isStoppingTurn: boolean;
  retryRow?: RetryRowState | null;
  pendingInput?: ThreadPendingInput | null;
  runModels: RunModel[];
  runModelsError: string | null;
  runModelsLoading: boolean;
  goal: ThreadGoal | null;
  goalAction: GoalActionKind | null;
  goalActionError: string | null;
  onAddDraftSkill: (skill: DraftSkill) => void;
  onCancelGoal: () => void;
  onConversationScroll: () => void;
  onDraftChange: (value: string) => void;
  onHandleComposerPaste: (event: ClipboardEvent<HTMLTextAreaElement>) => void;
  onHandleImageSelection: (event: ChangeEvent<HTMLInputElement>) => void;
  onOpenFilePicker: () => void;
  onRemoveDraftFile: (fileId: string) => void;
  onOpenLocalFile: (target: string) => void;
  onOpenRecordedPatch?: OpenRecordedPatch;
  onOpenArtifactUrl: (url: string) => void;
  onNavigateToAgent: (threadId: string, agentPath: string) => void;
  onPauseGoal: () => void;
  onEditDraftAnnotationComment: (
    annotation: ConversationAnnotationDraft,
    comment: string,
  ) => void;
  onRemoveDraftAnnotation: (annotation: ConversationAnnotationDraft) => void;
  onRemoveDraftImage: (imageId: string) => void;
  onRemoveDraftSkill: (path: string) => void;
  onReopenDraftAnnotation: (annotation: ConversationAnnotationDraft) => void;
  onRespondApproval: (
    request: ApprovalRequest,
    decision: ApprovalDecision,
  ) => void;
  onResumeGoal: () => void;
  onRunSlashCommand: (commandId: ComposerSlashCommandId) => void;
  onUpdateRunConfig: (selection: RunConfigSelection) => void;
  onSendMessage: () => void;
  onSelectInjectedContext: (
    itemId: string,
    sectionIndex?: number | null,
  ) => void;
  onSelectToolTransaction: (itemId: string, trigger: HTMLElement) => void;
  onInspectAnnotation?: (entryId: string, trigger: HTMLElement) => void;
  inspectableToolTransactionIds: ReadonlySet<string>;
  isToolInspectorOpen: boolean;
  onStopTurn: () => void;
  onQueueMessage: () => void;
  selectedThread: Thread | null;
  selectedThreadId: string | null;
  selectedInjectedContextItemId: string | null;
  selectedToolTransactionId: string | null;
}) {
  const { t: tComposer, locale } = useI18n("composer");
  const {
    text: draft,
    images: draftImages,
    files: draftFiles = [],
    skills: draftSkills,
    annotations: draftAnnotations = [],
  } = composerDraft;
  const activeTurnId = getInterruptibleTurn(selectedThread)?.id ?? null;
  // Only a live backoff countdown counts as a retry wait. The retry row stays
  // in `waiting` for the rest of the turn (until turn/completed), so keying the
  // queue affordance off the phase alone would treat the whole post-retry turn
  // as "still retrying" and route every normal message into the next-turn
  // queue. Re-render once a second only while a countdown is actually running.
  const retryWaitNow = useRetryWaitNow(retryRow);
  const isRetryWaiting = isRetryWaitCountdownActive(retryRow, retryWaitNow);
  const canQueueMessage = activeTurnId != null && isRetryWaiting;
  const isThinking = isThreadThinking(selectedThread, {
    isLoadingThread,
    isSending,
  });
  const [selectedSlashIndex, setSelectedSlashIndex] = useState(0);
  const [composerPopover, setComposerPopover] = useState<"add" | "config" | "context" | "cache" | "generation" | null>(null);
  const isAddOpen = composerPopover === "add";
  function setIsAddOpen(value: boolean | ((open: boolean) => boolean)) {
    setComposerPopover((current) => {
      const next = typeof value === "function" ? value(current === "add") : value;
      return next ? "add" : current === "add" ? null : current;
    });
  }
  const panelRef = useRef<HTMLElement>(null);
  const composerRef = useRef<HTMLElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const [paneHeight, setPaneHeight] = useState(600);
  useLayoutEffect(() => {
    const panel = panelRef.current;
    if (!panel) return;
    const update = () => setPaneHeight(panel.getBoundingClientRect().height);
    update();
    const observer = new ResizeObserver(update);
    observer.observe(panel);
    return () => observer.disconnect();
  }, []);
  useLayoutEffect(() => {
    const input = textareaRef.current;
    if (!input) return;
    input.style.height = "48px";
    input.style.height = `${Math.max(48, input.scrollHeight)}px`;
  }, [draft, selectedThreadId]);
  const addRef = useRef<HTMLDivElement | null>(null);
  const addTriggerRef = useRef<HTMLButtonElement | null>(null);
  const fileMenuItemRef = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    setComposerPopover(null);
  }, [selectedThreadId]);
  useEffect(() => {
    if (!isAddOpen) return;
    fileMenuItemRef.current?.focus();
    const dismiss = (event: PointerEvent) => {
      if (event.target instanceof Node && !addRef.current?.contains(event.target)) {
        setIsAddOpen(false);
      }
    };
    document.addEventListener("pointerdown", dismiss);
    return () => document.removeEventListener("pointerdown", dismiss);
  }, [isAddOpen]);
  const [dismissedSlashQuery, setDismissedSlashQuery] = useState<string | null>(
    null,
  );
  const [conversationSearchOpen, setConversationSearchOpen] = useState(false);
  const [conversationSearchQuery, setConversationSearchQuery] = useState("");
  const [conversationSearchResults, setConversationSearchResults] =
    useState<ConversationSearchResponse>(() =>
      emptyConversationSearchResponse(""),
    );
  const [conversationSearchPending, setConversationSearchPending] =
    useState(false);
  const [activeSearchIndex, setActiveSearchIndex] = useState(0);
  const [searchFocusToken, setSearchFocusToken] = useState(0);
  const [editingAnnotationId, setEditingAnnotationId] = useState<string | null>(
    null,
  );
  const [editingAnnotationComment, setEditingAnnotationComment] = useState("");
  const annotationEditButtonRefs = useRef(
    new Map<string, HTMLButtonElement>(),
  );
  const annotationFocusTokenRef = useRef({
    threadId: selectedThreadId,
    generation: 0,
  });
  if (annotationFocusTokenRef.current.threadId !== selectedThreadId) {
    annotationFocusTokenRef.current = {
      threadId: selectedThreadId,
      generation: annotationFocusTokenRef.current.generation + 1,
    };
  }
  const restoreAnnotationEditFocus = useCallback((annotationId: string) => {
    restoreAnnotationEditButtonFocus(
      annotationEditButtonRefs.current,
      annotationId,
      annotationFocusTokenRef.current,
      () => annotationFocusTokenRef.current,
    );
  }, []);
  const pendingAnnotationKeys = useMemo(
    () =>
      new Set(
        (pendingComposerSnapshot?.annotations ?? []).map(
          (annotation) => `${annotation.id}:${annotation.revision}`,
        ),
      ),
    [pendingComposerSnapshot],
  );
  useEffect(() => {
    setEditingAnnotationId(null);
    setEditingAnnotationComment("");
    annotationEditButtonRefs.current.clear();
  }, [selectedThreadId]);
  const [conversationFocusSource, setConversationFocusSource] = useState<
    "external" | "search"
  >("external");
  const selectedSlashOptionRef = useRef<HTMLButtonElement | null>(null);
  const conversationSearchInputRef = useRef<HTMLInputElement | null>(null);
  const openLocalFileRef = useRef(onOpenLocalFile);
  const openArtifactUrlRef = useRef(onOpenArtifactUrl);
  useLayoutEffect(() => {
    openLocalFileRef.current = onOpenLocalFile;
    openArtifactUrlRef.current = onOpenArtifactUrl;
  }, [onOpenArtifactUrl, onOpenLocalFile]);
  const openLocalFile = useCallback(
    (target: string) => openLocalFileRef.current(target),
    [],
  );
  const openArtifactUrl = useCallback(
    (url: string) => openArtifactUrlRef.current(url),
    [],
  );
  const openUserLink = useCallback<OpenUserLink>(
    (url, disposition) => {
      if (disposition === "external") {
        void window.codexDesktop.openLink(url);
        return;
      }
      openArtifactUrl(url);
    },
    [openArtifactUrl],
  );
  const slashQuery = getActiveComposerSlashQuery(draft);
  const slashSuggestions = useMemo(
    () =>
      buildComposerSlashSuggestions({
        availableSkills,
        availableWorkflows,
        commandsEnabled: draftImages.length === 0 && draftFiles.length === 0 && draftSkills.length === 0,
        draftSkills,
        query: slashQuery,
      }),
    [
      availableSkills,
      availableWorkflows,
      draftImages.length,
      draftFiles.length,
      draftSkills,
      slashQuery,
      locale,
    ],
  );
  // Inline retry row: insert once right after the last entry that existed when
  // the retry began, so it stays between the pre-retry item and any recovered
  // content. The anchor cell can absorb later entries, so the placement splits
  // it at the anchor entry and puts the row between the two halves.
  const retryRowPlacement = useMemo(
    () => placeRetryRowAfterAnchor(conversationCells, retryRow?.anchor),
    [retryRow?.anchor, conversationCells],
  );
  const displayedConversationCells = retryRowPlacement.cells;
  const conversationExtraRows = useMemo(() => {
    const rows: ConversationVirtualExtraRow[] = [];
    const retryIndex = retryRowPlacement.extraRowIndex;
    if (retryRow && retryIndex != null) {
      rows.push({
        index: retryIndex,
        id: `retry:${retryRow.turnId ?? "turn"}`,
        estimatedHeight: RETRY_ROW_HEIGHT,
        node: <RetryStatusCard state={retryRow} />,
      });
    }
    // Queued input stays in the transcript flow, after the last existing item
    // and after the retry row when both land at the tail. Rows are ordered by
    // enqueue time inside the component; the row is dropped as soon as the
    // retry phase ends or the backend snapshot empties.
    if (
      isRetryWaiting &&
      pendingInput &&
      pendingInput.count > 0 &&
      pendingInput.items.length > 0
    ) {
      rows.push({
        index: displayedConversationCells.length - 1,
        id: "queue-pending",
        estimatedHeight: estimateQueuePendingInputHeight(pendingInput),
        node: <QueuePendingInput pending={pendingInput} />,
      });
    }
    return rows.length > 0 ? rows : undefined;
  }, [
    displayedConversationCells.length,
    isRetryWaiting,
    pendingInput,
    retryRow,
    retryRowPlacement.extraRowIndex,
  ]);
  const hasConversationFlowRows =
    conversationCells.length > 0 || (conversationExtraRows?.length ?? 0) > 0;

  const conversationSearchMatches = conversationSearchResults.results;
  const safeActiveSearchIndex =
    conversationSearchMatches.length > 0
      ? Math.min(activeSearchIndex, conversationSearchMatches.length - 1)
      : 0;
  const activeSearchResult =
    conversationSearchMatches[safeActiveSearchIndex] ?? null;

  const conversationSearchMatchingCellIds = useMemo(
    () => new Set(conversationSearchMatches.map((result) => result.cellId)),
    [conversationSearchMatches],
  );
  const focusedSearchItem = useMemo(
    () =>
      activeSearchResult
        ? { itemId: activeSearchResult.entryId, token: searchFocusToken }
        : null,
    [activeSearchResult?.entryId, searchFocusToken],
  );
  const focusedConversationListItem =
    conversationFocusSource === "search" && focusedSearchItem
      ? focusedSearchItem
      : focusedConversationItem;
  const slashMenuVisible =
    composerPopover === null && slashQuery !== null && dismissedSlashQuery !== slashQuery;
  const commandSlashSuggestions = slashSuggestions.filter(
    (suggestion) => suggestion.type === "command",
  );
  const skillSlashSuggestions = slashSuggestions.filter(
    (suggestion) => suggestion.type === "skill",
  );
  useEffect(() => {
    const initialResponse = emptyConversationSearchResponse(
      conversationSearchQuery,
    );
    setConversationSearchResults(initialResponse);
    if (
      initialResponse.queryIssue ||
      !conversationSearchQuery.trim() ||
      !conversationSearchOpen
    ) {
      setConversationSearchPending(false);
      return;
    }

    const controller = new AbortController();
    setConversationSearchPending(true);
    const timer = globalThis.setTimeout(() => {
      void buildConversationSearchResultsAsync(
        displayedConversationCells,
        conversationSearchQuery,
        { signal: controller.signal },
      )
        .then((response) => {
          if (!controller.signal.aborted) {
            setConversationSearchResults(response);
            setConversationSearchPending(false);
          }
        })
        .catch((error: unknown) => {
          if (
            !controller.signal.aborted &&
            (!(error instanceof DOMException) || error.name !== "AbortError")
          ) {
            setConversationSearchPending(false);
          }
        });
    }, 75);

    return () => {
      globalThis.clearTimeout(timer);
      controller.abort();
    };
  }, [
    displayedConversationCells,
    conversationSearchOpen,
    conversationSearchQuery,
  ]);

  useEffect(() => {
    setSelectedSlashIndex(0);
  }, [slashQuery]);

  useEffect(() => {
    if (slashQuery !== dismissedSlashQuery) {
      setDismissedSlashQuery(null);
    }
  }, [dismissedSlashQuery, slashQuery]);

  useEffect(() => {
    if (slashSuggestions.length === 0) {
      setSelectedSlashIndex(0);
      return;
    }
    setSelectedSlashIndex((current) =>
      Math.min(current, slashSuggestions.length - 1),
    );
  }, [slashSuggestions]);

  useEffect(() => {
    if (!slashMenuVisible) {
      return;
    }
    selectedSlashOptionRef.current?.scrollIntoView({
      block: "nearest",
    });
  }, [selectedSlashIndex, slashMenuVisible]);

  useEffect(() => {
    setConversationSearchQuery("");
    setActiveSearchIndex(0);
    setConversationFocusSource("external");
  }, [selectedThreadId]);

  useEffect(() => {
    if (!focusedConversationItem) {
      return;
    }
    setConversationFocusSource("external");
  }, [focusedConversationItem?.itemId, focusedConversationItem?.token]);

  useEffect(() => {
    if (!conversationSearchOpen) {
      return;
    }
    window.requestAnimationFrame(() => {
      conversationSearchInputRef.current?.focus();
      conversationSearchInputRef.current?.select();
    });
  }, [conversationSearchOpen]);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f") {
        event.preventDefault();
        setConversationSearchOpen(true);
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, []);

  useEffect(() => {
    if (conversationSearchMatches.length === 0) {
      setActiveSearchIndex(0);
      return;
    }
    setActiveSearchIndex((current) =>
      Math.min(current, conversationSearchMatches.length - 1),
    );
  }, [conversationSearchMatches.length]);

  useEffect(() => {
    if (!activeSearchResult) {
      return;
    }
    setSearchFocusToken((current) => current + 1);
    setConversationFocusSource("search");
  }, [activeSearchResult?.id]);

  function selectSkill(skill: ThreadSkill) {
    onAddDraftSkill({
      name: skill.name,
      path: skill.path,
    });
    onDraftChange("");
    setDismissedSlashQuery(null);
    setSelectedSlashIndex(0);
  }

  function selectSlashSuggestion(suggestion: ComposerSlashSuggestion) {
    switch (suggestion.type) {
      case "command":
        onDraftChange(suggestion.draftText ?? "");
        if (suggestion.draftText) {
          setDismissedSlashQuery(null);
          setSelectedSlashIndex(0);
          return;
        }
        onRunSlashCommand(suggestion.commandId);
        setDismissedSlashQuery(null);
        setSelectedSlashIndex(0);
        return;
      case "skill":
        selectSkill(suggestion.skill);
        return;
      case "workflow":
        onDraftChange(suggestion.draftText);
        setDismissedSlashQuery(null);
        setSelectedSlashIndex(0);
        return;
    }
  }

  function openConversationSearch() {
    setConversationSearchOpen(true);
  }

  function clearConversationSearch() {
    if (conversationSearchQuery) {
      setConversationSearchQuery("");
      setActiveSearchIndex(0);
      return;
    }
    setConversationSearchOpen(false);
  }

  function moveConversationSearchResult(direction: -1 | 1) {
    if (conversationSearchMatches.length === 0) {
      return;
    }
    setActiveSearchIndex((current) =>
      getNextConversationSearchIndex(
        current,
        conversationSearchMatches.length,
        direction,
      ),
    );
  }

  function handleConversationSearchKeyDown(
    event: ReactKeyboardEvent<HTMLInputElement>,
  ) {
    if (event.key === "Enter") {
      event.preventDefault();
      moveConversationSearchResult(event.shiftKey ? -1 : 1);
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      clearConversationSearch();
    }
  }

  return (
    <section className="conversation-panel" ref={panelRef}>
      <GoalStrip
        goal={goal}
        action={goalAction}
        actionError={goalActionError}
        onCancel={onCancelGoal}
        onPause={onPauseGoal}
        onResume={onResumeGoal}
      />

      <ApprovalRequestsPanel
        requests={approvalRequests}
        onRespond={onRespondApproval}
      />

      <div
        ref={conversationScrollRef}
        className="conversation-scroll"
        tabIndex={-1}
        onScroll={onConversationScroll}
      >
        {isHydrationStale ? (
          <div
            className="conversation-empty conversation-hydration-placeholder"
            aria-busy={isLoadingThread}
          >
            <p>
              {isLoadingThread ? tComposer("loadingThread") : tComposer("threadRefresh")}
            </p>
          </div>
        ) : selectedThread ? (
          hasConversationFlowRows ? (
            <MarkdownImageBasePathProvider
              basePath={selectedThread?.cwd ?? null}
            >
              <ConversationVirtualList
                onOpenRecordedPatch={onOpenRecordedPatch}
                key={selectedThreadId}
                cells={displayedConversationCells}
                extraRows={conversationExtraRows}
                conversationKey={selectedThreadId}
                containerRef={conversationScrollRef}
                restoreScroll={conversationRestoreScroll ?? null}
                focusedItem={focusedConversationListItem}
                onOpenLocalFile={openLocalFile}
                onOpenArtifactUrl={openUserLink}
                onNavigateToAgent={onNavigateToAgent}
                searchCurrentCellId={activeSearchResult?.cellId ?? null}
                searchMatchCellIds={conversationSearchMatchingCellIds}
                selectedInjectedContextItemId={selectedInjectedContextItemId}
                selectedToolTransactionId={selectedToolTransactionId}
                inspectableToolTransactionIds={inspectableToolTransactionIds}
                isToolInspectorOpen={isToolInspectorOpen}
                onSelectInjectedContext={onSelectInjectedContext}
                onSelectToolTransaction={onSelectToolTransaction}
                onInspectAnnotation={onInspectAnnotation}
              />
            </MarkdownImageBasePathProvider>
          ) : (
            <div className="conversation-empty">
              <p>
                {tComposer("startBelow")}
              </p>
            </div>
          )
        ) : (
          <div className="conversation-empty">
            <p>{tComposer("begin")}</p>
          </div>
        )}
        {isThinking ? <ThinkingIndicator /> : null}
      </div>

      <footer className="composer-shell" ref={composerRef} style={{
        "--composer-max-height": `${Math.min(440, paneHeight * 0.45)}px`,
        "--composer-materials-max-height": `${Math.min(200, paneHeight * 0.2)}px`,
      } as CSSProperties}>
        <div className="composer-input-shell">
          <div className="composer-metadata-row">
            <div className="composer-thread-meta">
              {selectedThread?.cwd.trim() ? (
                <span
                  className="thread-chip thread-chip-cwd"
                  title={selectedThread.cwd}
                >
                  cwd: {trimPath(selectedThread.cwd)}
                </span>
              ) : null}
            </div>
            <div className="composer-search-slot">
              {conversationSearchOpen ? (
                <ConversationSearchControls
                  activeResult={activeSearchResult}
                  disabled={!selectedThread}
                  inputRef={conversationSearchInputRef}
                  onClear={clearConversationSearch}
                  onKeyDown={handleConversationSearchKeyDown}
                  onMoveNext={() => moveConversationSearchResult(1)}
                  onMovePrevious={() => moveConversationSearchResult(-1)}
                  onQueryChange={(value) => {
                    setConversationSearchQuery(value);
                    setActiveSearchIndex(0);
                  }}
                  query={conversationSearchQuery}
                  resultCount={conversationSearchMatches.length}
                  resultIndex={safeActiveSearchIndex}
                  searchResponse={conversationSearchResults}
                  searching={conversationSearchPending}
                />
              ) : (
                <button
                  type="button"
                  className="icon-button subtle"
                  aria-label={tComposer("search")}
                  disabled={!selectedThread}
                  onClick={openConversationSearch}
                >
                  <SearchIcon />
                </button>
              )}
            </div>
          </div>
          <input
            ref={imageInputRef}
            type="file"
            multiple
            className="composer-file-input"
            onChange={onHandleImageSelection}
          />
          <div className="composer-materials">
          {draftAnnotations.length > 0 ? (
            <div
              className="composer-annotation-strip"
              aria-label={tComposer("annotations")}
            >
              {draftAnnotations.map((annotation) => {
                const isEditing = editingAnnotationId === annotation.id;
                const isSnapshot = pendingAnnotationKeys.has(
                  `${annotation.id}:${annotation.revision}`,
                );
                const selectionText = isAppDomAnnotationDraft(annotation)
                  ? annotation.selections
                      .slice()
                      .sort((left, right) => left.ordinal - right.ordinal)
                      .map(
                        (selection) =>
                          `#${selection.ordinal} ${selection.summary}`,
                      )
                      .join(" · ")
                  : annotation.selections
                      .map((selection) => selection.summary)
                      .join(" · ");
                return (
                  <div
                    key={annotation.id}
                    className={`composer-annotation-card ${
                      isSnapshot ? "is-sending-snapshot" : "is-unsent"
                    }`}
                  >
                    <div className="composer-annotation-main">
                      <span className="composer-annotation-title">
                        {annotation.source.type === "browser_dom"
                          ? annotation.source.page.title || getTranslator("composer")("browser")
                          : "Morpheus UI"}
                      </span>
                      <span className="composer-annotation-meta">
                        {annotation.source.type === "browser_dom"
                          ? getTranslator("composer")("browser")
                          : "App"}{" "}
                        · {tComposer("selections", { count: annotation.selections.length })}
                        {pendingComposerSnapshot
                          ? isSnapshot
                            ? ` · ${tComposer("sendingSnapshot")}`
                            : ` · ${tComposer("unsent")}`
                          : ""}
                      </span>
                      <span className="composer-annotation-selections">
                        {selectionText || getTranslator("composer")("selectionUnavailable")}
                      </span>
                      {isEditing ? (
                        <div className="composer-annotation-edit">
                          <label>
                            <span>{getTranslator("composer")("editComment")}</span>
                            <textarea
                              autoFocus
                              maxLength={1_200}
                              value={editingAnnotationComment}
                              onChange={(event) =>
                                setEditingAnnotationComment(event.target.value)
                              }
                              onKeyDown={(event) => {
                                if (event.key !== "Escape") return;
                                event.preventDefault();
                                setEditingAnnotationId(null);
                                restoreAnnotationEditFocus(annotation.id);
                              }}
                            />
                          </label>
                          <div>
                            <button
                              type="button"
                              onClick={() => {
                                onEditDraftAnnotationComment(
                                  annotation,
                                  editingAnnotationComment,
                                );
                                setEditingAnnotationId(null);
                                restoreAnnotationEditFocus(annotation.id);
                              }}
                            >
                              {getTranslator("composer")("save")}
                            </button>
                            <button
                              type="button"
                              onClick={() => {
                                setEditingAnnotationId(null);
                                restoreAnnotationEditFocus(annotation.id);
                              }}
                            >
                              {getTranslator("composer")("cancel")}
                            </button>
                          </div>
                        </div>
                      ) : (
                        <span className="composer-annotation-comment">
                          {annotation.comment || getTranslator("composer")("noComment")}
                        </span>
                      )}
                    </div>
                    <div className="composer-annotation-actions">
                      <button
                        type="button"
                        className="composer-annotation-open"
                        aria-label={tComposer("reopenAnnotationFrom", { source:
                          annotation.source.type === "browser_dom"
                            ? getTranslator("composer")("browser")
                            : "App"
                        })}
                        onClick={() => onReopenDraftAnnotation(annotation)}
                      >
                        {getTranslator("composer")("reopen")}
                      </button>
                      <button
                        type="button"
                        className="composer-annotation-edit-button"
                        aria-label={tComposer("editAnnotationFor", { summary: annotation.selections[0]?.summary ?? tComposer("annotation") })}
                        disabled={isSnapshot}
                        ref={(button) => {
                          if (button) {
                            annotationEditButtonRefs.current.set(
                              annotation.id,
                              button,
                            );
                          } else {
                            annotationEditButtonRefs.current.delete(
                              annotation.id,
                            );
                          }
                        }}
                        onClick={() => {
                          setEditingAnnotationComment(annotation.comment);
                          setEditingAnnotationId(annotation.id);
                        }}
                      >
                        {getTranslator("composer")("edit")}
                      </button>
                      <button
                        type="button"
                        className="composer-annotation-remove"
                        aria-label={tComposer("removeAnnotationFor", { summary: annotation.selections[0]?.summary ?? tComposer("selection") })}
                        disabled={isSnapshot}
                        onClick={() => onRemoveDraftAnnotation(annotation)}
                      >
                        {getTranslator("composer")("remove")}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          ) : null}
          {draftImages.length > 0 ? (
            <div className="composer-image-strip">
              {draftImages.map((image) => (
                <div key={image.id} className="composer-image-card">
                  <img src={image.previewUrl} alt={image.name} />
                  <button
                    type="button"
                    className="composer-image-remove"
                    aria-label={tComposer("removeNamed", { name: image.name })}
                    onClick={() => onRemoveDraftImage(image.id)}
                  >
                    ×
                  </button>
                  <span>{image.name}</span>
                </div>
              ))}
            </div>
          ) : null}
          {draftFiles.length > 0 ? (
            <div className="composer-selected-files" aria-label={tComposer("attachments")}>
              {draftFiles.map((file) => (
                <div key={file.id} className="composer-selected-file">
                  {file.previewUrl ? <img src={file.previewUrl} alt={file.name} /> : null}
                  <span className="composer-selected-file-name" title={file.name}>{file.name}</span>
                  <span className="composer-selected-file-size">{tComposer("fileBytes", { count: file.byteSize, size: formatNumber(file.byteSize) })}</span>
                  <button type="button" className="tool-button" aria-label={tComposer("removeNamed", { name: file.name })}
                    onClick={() => onRemoveDraftFile(file.id)}>×</button>
                </div>
              ))}
            </div>
          ) : null}
          {draftSkills.length > 0 ? (
            <div className="composer-skill-strip">
              {draftSkills.map((skill) => (
                <span key={skill.path} className="composer-skill-chip">
                  <span>/{skill.name}</span>
                  <button
                    type="button"
                    className="composer-skill-remove"
                    aria-label={tComposer("removeNamed", { name: `/${skill.name}` })}
                    onClick={() => onRemoveDraftSkill(skill.path)}
                  >
                    ×
                  </button>
                </span>
              ))}
            </div>
          ) : null}
          </div>
          <textarea
            ref={textareaRef}
            className="composer-input"
            placeholder={
              selectedThread
                ? tComposer("messageThread", { path: getThreadPath(selectedThread) })
                : tComposer("selectAgent")
            }
            value={draft}
            onChange={(event) => {
              setComposerPopover(null);
              onDraftChange(event.target.value);
            }}
            onPaste={onHandleComposerPaste}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing) {
                return;
              }
              if (slashMenuVisible && !isAddOpen) {
                if (event.key === "ArrowDown") {
                  if (slashSuggestions.length === 0) {
                    return;
                  }
                  event.preventDefault();
                  setSelectedSlashIndex((current) =>
                    current + 1 >= slashSuggestions.length ? 0 : current + 1,
                  );
                  return;
                }
                if (event.key === "ArrowUp") {
                  if (slashSuggestions.length === 0) {
                    return;
                  }
                  event.preventDefault();
                  setSelectedSlashIndex((current) =>
                    current === 0 ? slashSuggestions.length - 1 : current - 1,
                  );
                  return;
                }
                if (event.key === "Enter" || event.key === "Tab") {
                  const suggestion = slashSuggestions[selectedSlashIndex];
                  if (suggestion) {
                    event.preventDefault();
                    selectSlashSuggestion(suggestion);
                  }
                  return;
                }
                if (event.key === "Escape") {
                  event.preventDefault();
                  setDismissedSlashQuery(slashQuery);
                  return;
                }
              }
              if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
                event.preventDefault();
                if (!isApplyingRunConfig) {
                  // The shortcut always sends now (steer into the active turn or
                  // start a new one). Explicit "send while retrying" stays on the
                  // dedicated queue-send button so normal input never lands in
                  // the pending queue by surprise.
                  onSendMessage();
                }
              }
            }}
          />
          {slashMenuVisible && !isAddOpen ? (
            <div
              className="composer-slash-menu"
              role="listbox"
              aria-label={tComposer("slashCommands")}
            >
              {slashSuggestions.length > 0 ? (
                <>
                  {commandSlashSuggestions.length > 0 ? (
                    <SlashMenuGroup
                      allSuggestions={slashSuggestions}
                      selectedIndex={selectedSlashIndex}
                      selectedOptionRef={selectedSlashOptionRef}
                      suggestions={commandSlashSuggestions}
                      title={tComposer("commands")}
                      onSelect={selectSlashSuggestion}
                      onSelectIndex={setSelectedSlashIndex}
                    />
                  ) : null}
                  {skillSlashSuggestions.length > 0 ? (
                    <SlashMenuGroup
                      allSuggestions={slashSuggestions}
                      selectedIndex={selectedSlashIndex}
                      selectedOptionRef={selectedSlashOptionRef}
                      suggestions={skillSlashSuggestions}
                      title={tComposer("skills")}
                      onSelect={selectSlashSuggestion}
                      onSelectIndex={setSelectedSlashIndex}
                    />
                  ) : null}
                </>
              ) : (
                <div className="composer-slash-empty">
                  {tComposer("noSlashMatches", { query: slashQuery ?? "" })}
                </div>
              )}
            </div>
          ) : null}
          <div className="composer-toolbar">
            <div className="composer-tools" ref={addRef}
              onBlur={(event) => {
                if (!(event.relatedTarget instanceof Node) ||
                  !event.currentTarget.contains(event.relatedTarget)) {
                  setIsAddOpen(false);
                }
              }}
              onKeyDown={(event) => {
                if (event.key === "Escape" && isAddOpen) {
                  event.preventDefault();
                  setIsAddOpen(false);
                  addTriggerRef.current?.focus();
                } else if (isAddOpen && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
                  event.preventDefault();
                  fileMenuItemRef.current?.focus();
                }
              }}>
              <button
                ref={addTriggerRef}
                type="button"
                className="tool-button"
                aria-label={tComposer("add")}
                title={tComposer("add")}
                aria-haspopup="menu"
                aria-expanded={isAddOpen}
                disabled={!selectedThreadId}
                onClick={() => setIsAddOpen((open) => !open)}
                onKeyDown={(event) => {
                  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
                    event.preventDefault();
                    setIsAddOpen(true);
                  }
                }}
              >
                <PlusIcon />
              </button>
              {isAddOpen ? (
                <div className="composer-add-menu" role="menu" aria-label={tComposer("add")}>
                  <button ref={fileMenuItemRef} type="button" role="menuitem"
                    onClick={() => {
                      setIsAddOpen(false);
                      addTriggerRef.current?.focus();
                      onOpenFilePicker();
                    }}>{tComposer("file")}</button>
                </div>
              ) : null}
            </div>
            <div className="composer-actions">
              <RunConfigPicker
                boundaryRef={panelRef}
                open={composerPopover === "config"}
                onOpenChange={(open) => setComposerPopover(open ? "config" : null)}
                disabled={isSending || isApplyingRunConfig}
                isApplying={isApplyingRunConfig}
                models={runModels}
                modelsError={runModelsError}
                modelsLoading={runModelsLoading}
                onApply={onUpdateRunConfig}
                selectedThread={selectedThread}
              />
              <button
                type="button"
                className={`send-button ${activeTurnId ? "is-stop-button" : ""}`}
                disabled={
                  activeTurnId
                    ? isStoppingTurn
                    : !selectedThreadId ||
                      isSending ||
                      isApplyingRunConfig ||
                      (!draft.trim() &&
                        draftImages.length === 0 &&
                        draftFiles.length === 0 &&
                        draftSkills.length === 0 &&
                        draftAnnotations.length === 0)
                }
                aria-label={
                  activeTurnId ? tComposer("stopTurn") : tComposer("sendMessage")
                }
                aria-busy={activeTurnId ? isStoppingTurn : undefined}
                onClick={activeTurnId ? onStopTurn : onSendMessage}
              >
                {activeTurnId ? <StopIcon /> : <SendIcon />}
              </button>
              {canQueueMessage ? (
                <button
                  type="button"
                  className="queue-send-button"
                  disabled={
                    isSending ||
                    isApplyingRunConfig ||
                    (!draft.trim() &&
                      draftImages.length === 0 &&
                      draftFiles.length === 0 &&
                      draftSkills.length === 0 &&
                      draftAnnotations.length === 0)
                  }
                  aria-label={tComposer("queueSend")}
                  title={tComposer("queueSend")}
                  onClick={onQueueMessage}
                >
                  <SendIcon />
                </button>
              ) : null}
            </div>
          </div>
        </div>
        <ComposerUsageFooter
          thread={selectedThread}
          modelContextWindowOverride={modelContextWindowOverride}
          shellRef={composerRef}
          open={composerPopover === "context" || composerPopover === "cache" || composerPopover === "generation" ? composerPopover : null}
          onOpenChange={setComposerPopover}
        />
      </footer>
    </section>
  );
}

// Memoized so a streaming update to a non-selected thread (which keeps every
// handler prop referentially stable and only changes the selected thread's
// conversation content) does not re-render the conversation panel. Props that
// do change — conversationCells, composerDraft, selectedThread, etc. — still
// trigger a normal re-render via the default shallow comparison.
export const ConversationPanel = memo(ConversationPanelImpl);
// Exported for the render-profiler harness that compares memoized vs unmemoized
// commits. Not used by the app shell.
export { ConversationPanelImpl };

function GoalStrip({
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
  const { t: tComposer } = useI18n("composer");
  if (!goal && !actionError) {
    return null;
  }

  const label = goal ? formatGoalStatus(goal.status) : tComposer("goalLabel");
  const objective = goal?.objective ?? tComposer("noGoal");
  const usage = goal ? formatGoalUsage(goal) : "";
  const primaryAction = getGoalPrimaryAction(goal);

  return (
    <section className="goal-strip" aria-label={tComposer("goal")}>
      <div className="goal-strip-main">
        <span className={`goal-status-badge ${goal?.status ?? "none"}`}>
          {action ? formatGoalActionProgress(action) : label}
        </span>
        <span className="goal-strip-objective" title={objective}>
          {objective}
        </span>
        {usage ? <span className="goal-strip-usage">{usage}</span> : null}
      </div>
      {actionError ? (
        <span className="goal-strip-error" role="status">
          {actionError}
        </span>
      ) : null}
      {primaryAction ? (
        <button
          type="button"
          className="goal-strip-cancel goal-strip-primary-action"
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
        className="goal-strip-cancel"
        disabled={!goal || !!action}
        title={goal ? tComposer("cancelGoal") : tComposer("noGoalTitle")}
        onClick={onCancel}
      >
        {action === "clear" ? tComposer("cancelling") : tComposer("cancel")}
      </button>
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
        label: getTranslator("composer")("pause"),
        title: getTranslator("composer")("pauseGoal"),
      };
    case "paused":
      return {
        kind: "resume" as const,
        label: getTranslator("composer")("resume"),
        title: getTranslator("composer")("resumeGoal"),
      };
    case "budgetLimited":
    case "complete":
      return null;
  }
}

function formatGoalActionProgress(action: GoalActionKind) {
  switch (action) {
    case "set":
      return getTranslator("composer")("setting");
    case "pause":
      return getTranslator("composer")("pausing");
    case "resume":
      return getTranslator("composer")("resuming");
    case "clear":
      return getTranslator("composer")("cancelling");
  }
}

function formatGoalStatus(status: ThreadGoal["status"]) {
  switch (status) {
    case "active":
      return getTranslator("composer")("goalActive");
    case "paused":
      return getTranslator("composer")("goalPaused");
    case "budgetLimited":
      return getTranslator("composer")("budgetLimited");
    case "complete":
      return getTranslator("composer")("goalComplete");
  }
}

function formatGoalUsage(goal: ThreadGoal) {
  if (goal.tokenBudget && goal.tokenBudget > 0) {
    return getTranslator("composer")("goalTokenBudget", { used: formatCompactNumber(goal.tokensUsed), budget: formatCompactNumber(goal.tokenBudget) });
  }
  if (goal.tokensUsed > 0) {
    return getTranslator("composer")("goalTokens", { used: formatCompactNumber(goal.tokensUsed) });
  }
  return "";
}

function formatCompactNumber(value: number) {
  if (value >= 1_000_000) {
    return `${Math.round((value / 1_000_000) * 10) / 10}M`;
  }
  if (value >= 1_000) {
    return `${Math.round(value / 100) / 10}K`;
  }
  return String(value);
}

export function ConversationSearchControls({
  activeResult,
  disabled,
  inputRef,
  onClear,
  onKeyDown,
  onMoveNext,
  onMovePrevious,
  onQueryChange,
  query,
  resultCount,
  resultIndex,
  searchResponse,
  searching,
}: {
  activeResult: ConversationSearchResult | null;
  disabled: boolean;
  inputRef: RefObject<HTMLInputElement | null>;
  onClear: () => void;
  onKeyDown: (event: ReactKeyboardEvent<HTMLInputElement>) => void;
  onMoveNext: () => void;
  onMovePrevious: () => void;
  onQueryChange: (value: string) => void;
  query: string;
  resultCount: number;
  resultIndex: number;
  searchResponse: Pick<ConversationSearchResponse, "limited" | "queryIssue">;
  searching: boolean;
}) {
  const { t: tComposer } = useI18n("composer");
  const hasResults = resultCount > 0;
  const countLabel = hasResults
    ? `${resultIndex + 1} / ${resultCount}`
    : "0 / 0";
  const title = activeResult
    ? tComposer("searchResult", { label: conversationSearchSourceLabel(activeResult), preview: activeResult.preview })
    : tComposer("noMatches");
  const statusMessage = searchResponse.queryIssue
    ? tComposer("queryTooLong", { count: searchResponse.queryIssue.maxChars })
    : searching
      ? tComposer("searching")
      : searchResponse.limited
        ? tComposer("queryLimited")
        : null;

  return (
    <div className="conversation-search-controls" title={title}>
      <SearchIcon />
      <input
        ref={inputRef}
        aria-label={tComposer("searchCurrent")}
        disabled={disabled}
        placeholder={tComposer("search")}
        value={query}
        aria-invalid={searchResponse.queryIssue ? "true" : undefined}
        onChange={(event) => onQueryChange(event.target.value)}
        onKeyDown={onKeyDown}
      />
      {statusMessage ? (
        <span className="conversation-search-notice" role="status">
          {statusMessage}
        </span>
      ) : null}
      <span className="conversation-search-count">{countLabel}</span>
      <button
        type="button"
        className="conversation-search-step"
        disabled={!hasResults}
        aria-label={tComposer("previousResult")}
        onClick={onMovePrevious}
      >
        {tComposer("previous")}
      </button>
      <button
        type="button"
        className="conversation-search-step"
        disabled={!hasResults}
        aria-label={tComposer("nextResult")}
        onClick={onMoveNext}
      >
        {tComposer("next")}
      </button>
      <button
        type="button"
        className="conversation-search-clear"
        aria-label={
          query ? tComposer("clearSearch") : tComposer("closeSearch")
        }
        onClick={onClear}
      >
        {tComposer("clear")}
      </button>
    </div>
  );
}

function formatSkillOptionMeta(skill: ThreadSkill) {
  return `${formatSkillKindLabel(skill.kind)} · ${trimPath(skill.path)}`;
}

function conversationSearchSourceLabel(result: ConversationSearchResult) {
  const labels = {
    text: "searchText", toolName: "searchTool", toolStatus: "searchStatus",
    toolOutput: "searchOutput", toolDetails: "searchDetails",
  } as const;
  const source = result.source;
  const key = Object.hasOwn(labels, source) ? labels[source as keyof typeof labels]
    : /^inter-agent-content-\d+$/.test(source) ? "searchInterAgent"
    : /^inter-agent-image-\d+$/.test(source) || /^attachment-\d+-label$/.test(source) ? "searchAttachment"
    : /^attachment-\d+-url$/.test(source) ? "searchAttachmentUrl"
    : /^attachment-\d+-path$/.test(source) ? "searchAttachmentPath" : null;
  return key ? getTranslator("composer")(key) : result.sourceLabel;
}

function getSlashSuggestionKey(suggestion: ComposerSlashSuggestion) {
  switch (suggestion.type) {
    case "command":
      return `command:${suggestion.commandId}`;
    case "skill":
      return `skill:${suggestion.skill.path}`;
    case "workflow":
      return `workflow:${suggestion.workflow.id}`;
  }
}

function SlashMenuGroup({
  allSuggestions,
  onSelect,
  onSelectIndex,
  selectedIndex,
  selectedOptionRef,
  suggestions,
  title,
}: {
  allSuggestions: ComposerSlashSuggestion[];
  onSelect: (suggestion: ComposerSlashSuggestion) => void;
  onSelectIndex: (index: number) => void;
  selectedIndex: number;
  selectedOptionRef: RefObject<HTMLButtonElement | null>;
  suggestions: ComposerSlashSuggestion[];
  title: string;
}) {
  return (
    <div className="composer-slash-group">
      <div className="composer-slash-group-title">{title}</div>
      {suggestions.map((suggestion) => {
        const index = allSuggestions.indexOf(suggestion);
        return (
          <button
            key={getSlashSuggestionKey(suggestion)}
            ref={index === selectedIndex ? selectedOptionRef : null}
            type="button"
            className={`composer-slash-option ${index === selectedIndex ? "selected" : ""}`}
            role="option"
            aria-selected={index === selectedIndex}
            onMouseDown={(event) => {
              event.preventDefault();
              onSelect(suggestion);
            }}
            onMouseEnter={() => onSelectIndex(index)}
          >
            {renderSlashSuggestion(suggestion)}
          </button>
        );
      })}
    </div>
  );
}

function renderSlashSuggestion(suggestion: ComposerSlashSuggestion) {
  switch (suggestion.type) {
    case "command":
      return (
        <>
          <span className="composer-slash-option-name">{suggestion.label}</span>
          <span className="composer-slash-option-meta">
            {getTranslator("composer")("commandDescription", { description: suggestion.description })}
          </span>
        </>
      );
    case "skill":
      return (
        <>
          <span className="composer-slash-option-name">
            ${suggestion.skill.name}
          </span>
          <span className="composer-slash-option-meta">
            {getTranslator("composer")("skillDescription", { description: formatSkillOptionMeta(suggestion.skill) })}
          </span>
        </>
      );
    case "workflow":
      return (
        <>
          <span className="composer-slash-option-name">
            /workflow {suggestion.workflow.id}
          </span>
          <span className="composer-slash-option-meta">
            {getTranslator("composer")("workflowDescription", { name: suggestion.workflow.name, source: formatWorkflowSourceLabel(suggestion.workflow.source) })}
          </span>
        </>
      );
  }
}

function formatSkillKindLabel(kind: ThreadSkill["kind"]) {
  switch (kind) {
    case "explicit":
      return getTranslator("composer")("skillExplicit");
    case "implicit":
      return getTranslator("composer")("skillImplicit");
    case "all":
      return getTranslator("composer")("skillAll");
    default:
      return "Skill";
  }
}

function formatWorkflowSourceLabel(source: WorkflowSummary["source"]) {
  switch (source) {
    case "home":
      return getTranslator("composer")("workflowHome");
    case "project":
      return getTranslator("composer")("workflowProject");
    default:
      return getTranslator("composer")("workflow");
  }
}

export function TreeContextMenu({
  deletingThreadIds,
  threads,
  treeMenu,
  onArchiveThread,
  onArchiveProjectThread,
}: {
  deletingThreadIds: Set<string>;
  threads: Thread[];
  treeMenu: TreeMenuState | null;
  onArchiveThread: (threadId: string) => void;
  onArchiveProjectThread: (threadId: string) => void;
}) {
  const { t: tComposer } = useI18n("composer");
  if (!treeMenu) {
    return null;
  }

  const thread = threads.find(
    (candidate) => candidate.id === treeMenu.threadId,
  );
  if (!thread) {
    return null;
  }

  const isProjectMenu = treeMenu.kind === "project";
  if (isProjectMenu && !isRootThread(thread)) {
    return null;
  }
  if (!isProjectMenu && isRootThread(thread)) {
    return null;
  }

  const descendantCount = getThreadSubtreeIds(threads, thread.id).size - 1;
  const isDeleting = deletingThreadIds.has(thread.id);

  return (
    <div
      className="tree-context-menu"
      style={{ left: treeMenu.x, top: treeMenu.y }}
      onClick={(event) => event.stopPropagation()}
    >
      <button
        type="button"
        className="tree-context-menu-item danger"
        disabled={isDeleting}
        onClick={() =>
          isProjectMenu
            ? onArchiveProjectThread(treeMenu.threadId)
            : onArchiveThread(treeMenu.threadId)
        }
      >
        {isDeleting
          ? tComposer("deleting")
          : isProjectMenu
            ? descendantCount > 0
              ? tComposer("deleteProjectTree")
              : tComposer("deleteProject")
            : descendantCount > 0
              ? tComposer("deleteAgentTree")
              : tComposer("deleteAgent")}
      </button>
    </div>
  );
}
