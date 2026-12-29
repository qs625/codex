import "../i18n/catalogs/composer";
import "../i18n/catalogs/cloudAgent";
import "../i18n/catalogs/initContext";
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
import { createResizeFrameCoalescer } from "./usePanelResizeController";
import {
  ApprovalRequestsPanel,
  ContextRow,
  ThinkingIndicator,
  UserInputRequestsPanel,
} from "./Conversation";
import type { InjectedContextItem } from "../lib/contextInspector";
import { buildInjectedContextConversationEntry } from "../lib/conversation";
import type { UserInputDraft } from "../lib/userInputRequests";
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
  formatGoalActionProgress,
  formatGoalStatus,
  getGoalPrimaryAction,
  type GoalActionKind,
} from "../lib/goalPresentation";
import {
  getRunModelKey,
  getRunModelLabel,
  resolveReasoningEffortForModel,
  type RunConfigSelection,
} from "../lib/runConfig";
import type { ConversationScrollMemory } from "../lib/conversationScroll";
import {
  isRetryWaitCountdownActive,
  placeRetryRowAfterAnchor,
} from "../lib/retryRowState";
import { formatCompactTokenCount, toErrorMessage } from "../lib/shared";
import {
  MarkdownImageBasePathProvider,
  type OpenUserLink,
} from "../lib/markdown";
import {
  DocumentIcon,
  GearIcon,
  OpenIcon,
  PlusIcon,
  SearchIcon,
  SendIcon,
  StopIcon,
  TrashIcon,
} from "./icons";
import { DisclosureChevron } from "./ui";
import {
  createClockTimeFormatter,
  getThreadPath,
  getThreadProviderBadge,
  isThreadThinking,
  getInterruptibleTurn,
  trimPath,
} from "../lib/thread";
import { useCloudAuthStatus } from "../lib/useCloudAuthStatus";
import {
  buildConversationSearchResultsAsync,
  emptyConversationSearchResponse,
  getNextConversationSearchIndex,
  type ConversationSearchResult,
  type ConversationSearchResponse,
} from "../lib/conversationSearch";
import type {
  ConversationAnnotationDraft,
} from "../lib/browserAnnotation";
import { isAppDomAnnotationDraft } from "../lib/browserAnnotation";
import { hasComposerContent, type ComposerDraft } from "../lib/composerDraft";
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
  PendingUserInputRequest,
  NewThreadDraft,
  LocalAgentSidebar,
  RunModel,
  SidebarTab,
  Thread,
  ThreadProviderDescriptor,
  ThreadProviderListResponse,
  ThreadGoal,
  ThreadPendingInput,
  ThreadSkill,
  TreeNode,
} from "../types";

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

function SidebarPanelImpl({
  cloudOnly = false,
  globalAction,
  cloudAgentGroup,
  collapsedSet,
  deletingThreadIds,
  isCreatingChatThread,
  localSidebar,
  onArchiveRootThread,
  onArchiveThread,
  onArchiveChatThread,
  onCreateChatThread,
  onOpenThreadConfig,
  onSelectSidebarTab,
  onSelectThread,
  onOpenSettings,
  onOpenAccountSettings,
  onOpenCloudAgentCreate,
  settingsAction,
  sidebarTab,
  onSubmitNewThreadDraft,
  onToggleTreeNode,
  runModels,
  runModelsError,
  runModelsLoading,
  selectedThreadId,
  workspacePath,
}: {
  /// Web build: only the cloud tab exists; local tabs/entries are hidden.
  cloudOnly?: boolean;
  globalAction?: ReactNode;
  cloudAgentGroup?: ReactNode;
  collapsedSet: Set<string>;
  deletingThreadIds: Set<string>;
  isCreatingChatThread: boolean;
  localSidebar: LocalAgentSidebar;
  onArchiveRootThread: (threadId: string) => void;
  onArchiveThread: (threadId: string) => void;
  onArchiveChatThread: (threadId: string) => void;
  onCreateChatThread: () => void;
  onOpenThreadConfig?: (threadId: string) => void;
  onSelectSidebarTab: (tab: SidebarTab) => void;
  onSelectThread: (threadId: string) => void;
  onOpenSettings: () => void;
  onOpenAccountSettings?: () => void;
  onOpenCloudAgentCreate?: () => void;
  settingsAction?: ReactNode;
  sidebarTab: SidebarTab;
  onSubmitNewThreadDraft: (draft: NewThreadDraft) => void;
  onToggleTreeNode: (threadId: string) => void;
  runModels: RunModel[];
  runModelsError: string | null;
  runModelsLoading: boolean;
  selectedThreadId: string | null;
  workspacePath: string;
}) {
  const { t: tComposer } = useI18n("composer");
  const { t: tCloudAgent } = useI18n("cloudAgent");
  const cloudAuth = useCloudAuthStatus();
  const [isCreateMenuOpen, setIsCreateMenuOpen] = useState(false);
  const [localRootCollapsed, setLocalRootCollapsed] = useState(() =>
    readRootCollapsed("local"),
  );
  const [cloudRootCollapsed, setCloudRootCollapsed] = useState(() =>
    readRootCollapsed("cloud"),
  );
  const treeScrollRef = useRef<HTMLDivElement | null>(null);
  const createButtonRef = useRef<HTMLButtonElement | null>(null);
  const submitNewThreadDraftRef = useRef(onSubmitNewThreadDraft);
  submitNewThreadDraftRef.current = onSubmitNewThreadDraft;
  const closeCreateMenu = useCallback(() => {
    setIsCreateMenuOpen(false);
    window.setTimeout(() => createButtonRef.current?.focus(), 0);
  }, []);
  const toggleLocalRoot = useCallback(() => {
    setLocalRootCollapsed((current) => {
      const next = !current;
      storeRootCollapsed("local", next);
      return next;
    });
  }, []);
  const toggleCloudRoot = useCallback(() => {
    setCloudRootCollapsed((current) => {
      const next = !current;
      storeRootCollapsed("cloud", next);
      return next;
    });
  }, []);
  const openLocalCreate = useCallback(() => {
    setIsCreateMenuOpen(true);
  }, []);
  const openCloudCreate = useCallback(() => {
    if (cloudAuth.state !== "loggedIn") {
      onOpenAccountSettings?.();
      return;
    }
    onOpenCloudAgentCreate?.();
  }, [cloudAuth.state, onOpenAccountSettings, onOpenCloudAgentCreate]);
  const existingThreadPaths = localSidebar.roots
    .map((root) => root.thread?.cwd ?? "")
    .filter(Boolean);
  const existingPathsKey = existingThreadPaths.join("\u0000");
  const existingPathsRef = useRef<{ key: string; paths: string[] } | null>(null);
  if (existingPathsRef.current?.key !== existingPathsKey) {
    existingPathsRef.current = {
      key: existingPathsKey,
      paths: existingThreadPaths,
    };
  }
  const existingPaths = existingPathsRef.current?.paths ?? [];
  const submitNewThreadDraft = useCallback((draft: NewThreadDraft) => {
    setIsCreateMenuOpen(false);
    window.setTimeout(() => createButtonRef.current?.focus(), 0);
    submitNewThreadDraftRef.current(draft);
  }, []);

  useEffect(() => {
    if (!selectedThreadId || sidebarTab !== "local") {
      return;
    }
    const selectedRows =
      treeScrollRef.current?.querySelectorAll<HTMLElement>("[data-thread-id]");
    const selectedRow = [...(selectedRows ?? [])].find(
      (row) => row.dataset.threadId === selectedThreadId,
    );
    selectedRow?.scrollIntoView({ block: "nearest" });
  }, [selectedThreadId, sidebarTab]);

  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const onTabKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLDivElement>) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") {
        return;
      }
      event.preventDefault();
      const nextTab: SidebarTab = sidebarTab === "local" ? "cloud" : "local";
      onSelectSidebarTab(nextTab);
      const index = nextTab === "local" ? 0 : 1;
      tabRefs.current[index]?.focus();
    },
    [onSelectSidebarTab, sidebarTab],
  );

  return (
    <aside className="sidebar">
      <div className="sidebar-global-chrome">
        <div className="sidebar-window-drag-strip" aria-hidden="true" />
        <div className="sidebar-global-actions">{globalAction}</div>
      </div>
      <div className="sidebar-section-header sidebar-tree-header">
        {cloudOnly ? null : (
        <div
          className="sidebar-tab-list"
          role="tablist"
          aria-label={tComposer("sidebarTabs")}
          onKeyDown={onTabKeyDown}
        >
          {(["local", "cloud"] as const).map((tab, index) => (
            <button
              key={tab}
              ref={(element) => {
                tabRefs.current[index] = element;
              }}
              type="button"
              role="tab"
              aria-selected={sidebarTab === tab}
              tabIndex={sidebarTab === tab ? 0 : -1}
              className={`sidebar-tab${sidebarTab === tab ? " selected" : ""}`}
              onClick={() => onSelectSidebarTab(tab)}
            >
              {tab === "local" ? tComposer("localTab") : tComposer("cloudTab")}
            </button>
          ))}
        </div>
        )}
      </div>

      <div className="tree-scroll" ref={treeScrollRef}>
        {sidebarTab === "local" && !cloudOnly ? (
          <SidebarTreeContent
            localSidebar={localSidebar}
            rootCollapsed={localRootCollapsed}
            onToggleRoot={toggleLocalRoot}
            onCreateLocal={openLocalCreate}
            createButtonRef={createButtonRef}
            collapsedSet={collapsedSet}
            deletingThreadIds={deletingThreadIds}
            isCreatingChatThread={isCreatingChatThread}
            onArchiveRootThread={onArchiveRootThread}
            onArchiveThread={onArchiveThread}
            onArchiveChatThread={onArchiveChatThread}
            onCreateChatThread={onCreateChatThread}
            onOpenThreadConfig={onOpenThreadConfig}
            onSelectThread={onSelectThread}
            onToggleTreeNode={onToggleTreeNode}
            selectedThreadId={selectedThreadId}
          />
        ) : (
          <section className="sidebar-cloud-tab">
            <div role="tree" aria-label={tComposer("cloudAgentTree")}>
              <SidebarRootRow
                tab="cloud"
                label={tComposer("cloudTab")}
                collapsed={cloudRootCollapsed}
                onToggle={toggleCloudRoot}
                onCreate={openCloudCreate}
                createLabel={tCloudAgent("newAgent")}
              />
              {!cloudRootCollapsed ? (
                cloudAuth.state === "loading" ? (
                  <p className="sidebar-cloud-status">{tCloudAgent("loading")}</p>
                ) : cloudAuth.state === "loggedIn" ? (
                  cloudAgentGroup
                ) : (
                  <div className="sidebar-cloud-signed-out">
                    <span>{tCloudAgent("sidebarLoggedOut")}</span>
                    <button
                      type="button"
                      className="sidebar-cloud-account-link"
                      onClick={onOpenAccountSettings}
                    >
                      {cloudOnly
                        ? tCloudAgent("sidebarSignIn")
                        : tCloudAgent("sidebarGoAccount")}
                    </button>
                  </div>
                )
              ) : null}
            </div>
          </section>
        )}
      </div>

      {sidebarTab === "cloud" && cloudAuth.state !== "loading" ? (
        <div className="sidebar-cloud-account">
          <span className="sidebar-cloud-account-status">
            {cloudAuth.state === "loggedIn"
              ? cloudAuth.username?.trim()
                ? tCloudAgent("sidebarLoggedIn", { username: cloudAuth.username })
                : tCloudAgent("sidebarLoggedInAnonymous")
              : tCloudAgent("sidebarLoggedOut")}
          </span>
          <button
            type="button"
            className="sidebar-cloud-account-link"
            onClick={onOpenAccountSettings}
          >
            {cloudAuth.state === "loggedIn"
              ? cloudOnly
                ? tCloudAgent("sidebarSignOut")
                : tCloudAgent("sidebarAccountSettings")
              : cloudOnly
                ? tCloudAgent("sidebarSignIn")
                : tCloudAgent("sidebarGoAccount")}
          </button>
        </div>
      ) : null}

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
      {isCreateMenuOpen && !cloudOnly ? (
        <MemoizedNewThreadDialog
          existingProjectPaths={existingPaths}
          onCancel={closeCreateMenu}
          onSubmit={submitNewThreadDraft}
          runModels={runModels}
          runModelsError={runModelsError}
          runModelsLoading={runModelsLoading}
          workspacePath={workspacePath}
        />
      ) : null}
    </aside>
  );
}

const ROOT_COLLAPSED_STORAGE_PREFIX = "morpheus:sidebar-root-collapsed:";

function rootCollapsedStorageKey(tab: SidebarTab): string {
  return `${ROOT_COLLAPSED_STORAGE_PREFIX}${tab}`;
}

function readRootCollapsed(tab: SidebarTab): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  try {
    return window.localStorage.getItem(rootCollapsedStorageKey(tab)) === "true";
  } catch {
    return false;
  }
}

function storeRootCollapsed(tab: SidebarTab, collapsed: boolean) {
  if (typeof window === "undefined") {
    return;
  }
  try {
    window.localStorage.setItem(
      rootCollapsedStorageKey(tab),
      collapsed ? "true" : "false",
    );
  } catch {
    /* preferences are optional */
  }
}

/// The single "/" root row at the top of each sidebar tab: chevron collapses
/// the whole tree, and the trailing "+" is the only create entry point.
export function SidebarRootRow({
  tab,
  label,
  collapsed,
  onToggle,
  onCreate,
  createLabel,
  createButtonRef,
}: {
  tab: SidebarTab;
  label: string;
  collapsed: boolean;
  onToggle: () => void;
  onCreate: () => void;
  createLabel: string;
  createButtonRef?: RefObject<HTMLButtonElement | null>;
}) {
  return (
    <div
      className={`sidebar-root-row${collapsed ? " collapsed" : ""}`}
      role="treeitem"
      aria-level={1}
      aria-expanded={!collapsed}
      data-sidebar-root={tab}
    >
      <button
        type="button"
        className="sidebar-root-toggle"
        aria-label={label}
        aria-expanded={!collapsed}
        onClick={onToggle}
      >
        <DisclosureChevron isOpen={!collapsed} className="sidebar-root-chevron" />
        <strong className="sidebar-root-slash">/</strong>
        <span className="sidebar-root-tag">{label}</span>
      </button>
      <button
        ref={createButtonRef}
        type="button"
        className="sidebar-root-add"
        aria-label={createLabel}
        title={createLabel}
        onClick={onCreate}
      >
        <PlusIcon />
      </button>
    </div>
  );
}

// Memoized so a streaming token on the selected thread — which only changes
// conversation content, not any sidebar prop — does not re-render the sidebar
// and its whole agent tree. All props (the metadata-gated localSidebar, the
// collapse/selection sets, the handler callbacks, and the memoized
// globalAction/settingsAction JSX) are stabilized by App for this to take
// effect. Metadata changes (new/removed/renamed/status/agent-tree) change
// localSidebar/selectedThreadId, so the sidebar still re-renders.
export const SidebarPanel = memo(SidebarPanelImpl);
// Exported for the render-profiler harness that counts sidebar render-body
// executions. Not used by the app shell.
export { SidebarPanelImpl };

/// The local agent tree rendered inside the sidebar scroll area. Split out and
/// memoized so a snapshot that only updates conversation turn content (which
/// leaves every prop here referentially equal) does not re-render the full
/// agent tree. localSidebar, the collapse/selection sets and the handler
/// callbacks are all stabilized by the parent for this to take effect.
const SidebarTreeContent = memo(function SidebarTreeContent({
  localSidebar,
  rootCollapsed,
  onToggleRoot,
  onCreateLocal,
  createButtonRef,
  collapsedSet,
  deletingThreadIds,
  isCreatingChatThread,
  onArchiveRootThread,
  onArchiveThread,
  onArchiveChatThread,
  onCreateChatThread,
  onOpenThreadConfig,
  onSelectThread,
  onToggleTreeNode,
  selectedThreadId,
}: {
  localSidebar: LocalAgentSidebar;
  rootCollapsed: boolean;
  onToggleRoot: () => void;
  onCreateLocal: () => void;
  createButtonRef?: RefObject<HTMLButtonElement | null>;
  collapsedSet: Set<string>;
  deletingThreadIds: Set<string>;
  isCreatingChatThread: boolean;
  onArchiveRootThread: (threadId: string) => void;
  onArchiveThread: (threadId: string) => void;
  onArchiveChatThread: (threadId: string) => void;
  onCreateChatThread: () => void;
  onOpenThreadConfig?: (threadId: string) => void;
  onSelectThread: (threadId: string) => void;
  onToggleTreeNode: (threadId: string) => void;
  selectedThreadId: string | null;
}) {
  const { t: tComposer } = useI18n("composer");
  const treeRef = useRef<HTMLDivElement | null>(null);
  const focusableThreadId = useMemo(() => {
    const firstVisible = (nodes: TreeNode[]): string | null => {
      for (const node of nodes) {
        if (node.threadId === selectedThreadId) return selectedThreadId;
        if (!collapsedSet.has(node.threadId)) {
          const child = firstVisible(node.children);
          if (child) return child;
        }
      }
      return null;
    };
    return firstVisible(localSidebar.roots) ?? localSidebar.roots[0]?.threadId ?? null;
  }, [collapsedSet, localSidebar.roots, selectedThreadId]);
  const onTreeKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLDivElement>) => {
      const items = [
        ...(treeRef.current?.querySelectorAll<HTMLButtonElement>(
          ".sidebar-root-toggle, .tree-node-button:not(:disabled)",
        ) ?? []),
      ].filter((item) => item.getClientRects().length > 0);
      if (items.length === 0) {
        return;
      }
      const index = items.indexOf(document.activeElement as HTMLButtonElement);
      if (event.key === "ArrowDown") {
        event.preventDefault();
        items[Math.min(items.length - 1, index + 1)]?.focus();
      } else if (event.key === "ArrowUp") {
        event.preventDefault();
        items[Math.max(0, index - 1)]?.focus();
      } else if (event.key === "Home") {
        event.preventDefault();
        items[0]?.focus();
      } else if (event.key === "End") {
        event.preventDefault();
        items[items.length - 1]?.focus();
      } else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault();
        const current = items[index];
        const threadId = current?.dataset.threadId;
        if (!threadId) {
          if (event.key === "ArrowLeft") {
            items[0]?.focus();
          }
          return;
        }
        const isCollapsed = collapsedSet.has(threadId);
        if (event.key === "ArrowLeft" && !isCollapsed) {
          onToggleTreeNode(threadId);
        } else if (event.key === "ArrowRight" && isCollapsed) {
          onToggleTreeNode(threadId);
        }
      }
    },
    [collapsedSet, onToggleTreeNode],
  );
  return (
    <>
      <div
        ref={treeRef}
        className="sidebar-local-tree"
        role="tree"
        aria-label={tComposer("localAgentTree")}
        onKeyDown={onTreeKeyDown}
      >
        <SidebarRootRow
          tab="local"
          label={tComposer("localTab")}
          collapsed={rootCollapsed}
          onToggle={onToggleRoot}
          onCreate={onCreateLocal}
          createLabel={tComposer("newLocalAgent")}
          createButtonRef={createButtonRef}
        />
        <section
          className={`local-agent-tree${localSidebar.roots.length > 0 ? " has-roots" : ""}`}
          aria-label={tComposer("localTab")}
          role="group"
          hidden={rootCollapsed}
        >
          <div className="agent-tree-list" role="none">
            {localSidebar.roots.length > 0 ? (
              localSidebar.roots.map((root) => (
                <AgentTreeNode
                  key={root.key}
                  collapsedSet={collapsedSet}
                  deletingThreadIds={deletingThreadIds}
                  depth={1}
                  node={root}
                  onArchiveRootThread={onArchiveRootThread}
                  onArchiveThread={onArchiveThread}
                  onSelect={onSelectThread}
                  onToggle={onToggleTreeNode}
                  onOpenConfig={onOpenThreadConfig}
                  selectedThreadId={selectedThreadId}
                  focusableThreadId={focusableThreadId}
                />
              ))
            ) : (
              <div className="empty-card">
                <p>{tComposer("noThreads")}</p>
              </div>
            )}
          </div>
        </section>
      </div>
      <ChatSection
        chatNodes={localSidebar.chats}
        isCreatingChatThread={isCreatingChatThread}
        onArchiveChatThread={onArchiveChatThread}
        onCreateChatThread={onCreateChatThread}
        onOpenThreadConfig={onOpenThreadConfig}
        onSelectThread={onSelectThread}
        selectedThreadId={selectedThreadId}
      />
    </>
  );
});

/// Plain chat conversations, kept in a separate section below the agent tree
/// (never mixed into the agent tree as root rows).
function ChatSection({
  chatNodes,
  isCreatingChatThread = false,
  onArchiveChatThread,
  onCreateChatThread,
  onOpenThreadConfig,
  onSelectThread,
  selectedThreadId,
}: {
  chatNodes: TreeNode[];
  isCreatingChatThread?: boolean;
  onArchiveChatThread: (threadId: string) => void;
  onCreateChatThread: () => void;
  onOpenThreadConfig?: (threadId: string) => void;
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
            return (
              <div
                key={node.key}
                className={`ui-row chat-list-row-shell${node.threadId === selectedThreadId ? " selected" : ""}`}
              >
                <button
                  type="button"
                  className="chat-list-row"
                  data-thread-id={node.threadId}
                  onClick={() => onSelectThread(node.threadId)}
                  title={node.label}
                >
                  <span className="chat-row-label">{node.label}</span>
                </button>
                {onOpenThreadConfig ? (
                  <button
                    type="button"
                  className="ui-row__act chat-config-button"
                    aria-label={tComposer("threadConfigNamed", { name: node.label })}
                    title={tComposer("threadConfigNamed", { name: node.label })}
                    onClick={(event) => {
                      event.stopPropagation();
                      onOpenThreadConfig(node.threadId);
                    }}
                  >
                    <GearIcon />
                  </button>
                ) : null}
                <button
                  type="button"
                  className="ui-row__act ui-row__act--danger chat-delete-button"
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

type NewThreadFormProps = {
  existingProjectPaths: string[];
  onCancel: () => void;
  onSubmit: (draft: NewThreadDraft) => void;
  runModels: RunModel[];
  runModelsError: string | null;
  runModelsLoading: boolean;
  workspacePath: string;
};

export function NewThreadDialog({
  existingProjectPaths,
  onCancel,
  onSubmit,
  runModels,
  runModelsError,
  runModelsLoading,
  workspacePath,
}: NewThreadFormProps) {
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
        aria-label={tComposer("newThread")}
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
}: NewThreadFormProps) {
  const { t: tComposer } = useI18n("composer");
  const [projectPath, setProjectPath] = useState(workspacePath);
  const initialThreadStartParams = defaultNewThreadStartParams(workspacePath);
  const [taskName, setTaskName] = useState(initialThreadStartParams.taskName);
  const [threadProvider, setThreadProvider] = useState("native");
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
  const [isChoosingProjectPath, setIsChoosingProjectPath] = useState(false);
  const [reasoningEffort, setReasoningEffort] = useState("");
  const [serviceTier, setServiceTier] = useState("");
  const hasSeededWorkspacePathRef = useRef(Boolean(workspacePath.trim()));
  const hasManualThreadStartParamsRef = useRef(false);
  const trimmedProjectPath = projectPath.trim();
  // defaultNewThreadStartParams trims internally.
  const defaultThreadStartParams = defaultNewThreadStartParams(projectPath);
  const trimmedTaskName = taskName.trim();
  const pathPreview = trimmedTaskName ? `/${trimmedTaskName}` : "";
  const scopedThreadProviders = resolveNewThreadProjectScopedOptions({
    options: threadProviders,
    optionsProjectPath: threadProvidersProjectPath,
    projectPath: trimmedProjectPath,
  });
  const selectedThreadProvider =
    scopedThreadProviders.find((provider) => provider.id === threadProvider) ??
    null;
  const providerControls = resolveNewThreadProviderControls({
    selectedThreadProvider,
    requestedThreadProvider: threadProvider,
  });
  const effectiveThreadProvider = providerControls.effectiveThreadProvider;
  const providerModelProviders = providerControls.modelProviders;
  const canSelectModel = providerControls.canSelectModel;
  const showModelFields = providerControls.modelSelectionMode !== "none";
  const providerDefaultLabel =
    providerControls.providerKind === "acp"
      ? tComposer("providerDefaultAgent")
      : tComposer("providerDefault");
  // A requested non-native provider that is absent from the cwd-scoped catalog
  // has no option to render its reason on; surface the fallback here. Options
  // that are present but unavailable carry their own reason in the field.
  const providerMissingMessage =
    providerControls.available ||
    isLoadingThreadProviders ||
    selectedThreadProvider != null
      ? null
      : (providerControls.unavailableReason ??
        tComposer("providerUnavailableFallback"));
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
      (modelOption) => getRunModelKey(modelOption) === model,
    ) ??
    null;
  const taskNameError =
    trimmedTaskName && !isValidAgentPathSegment(trimmedTaskName)
      ? tComposer("invalidAgentName")
      : "";
  const canCreate =
    trimmedProjectPath.length > 0 &&
    trimmedTaskName.length > 0 &&
    !taskNameError &&
    providerControls.canStartThread;

  useEffect(() => {
    if (
      !hasSeededWorkspacePathRef.current &&
      !trimmedProjectPath &&
      workspacePath.trim()
    ) {
      hasSeededWorkspacePathRef.current = true;
      setProjectPath(workspacePath);
    }
  }, [projectPath, trimmedProjectPath, workspacePath]);

  useEffect(() => {
    const nextParams = resolveNewThreadStartParamsForProject({
      currentTaskName: taskName,
      hasManualThreadStartParams: hasManualThreadStartParamsRef.current,
      projectPath,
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
    if (!trimmedProjectPath) {
      return;
    }

    let cancelled = false;
    setIsLoadingThreadProviders(true);
    setThreadProvidersError(null);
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

    return () => {
      cancelled = true;
    };
  }, [trimmedProjectPath]);

  useEffect(() => {
    if (effectiveThreadProvider !== "native") {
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
        (modelOption) => getRunModelKey(modelOption) === nextModelKey,
      ) ?? null;
    if (!nextModel) {
      setModel("");
      return;
    }
    setModel(getRunModelKey(nextModel));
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
      buildNewThreadDraft(trimmedProjectPath, {
        taskName,
        threadProvider:
          effectiveThreadProvider === "native" ? "" : effectiveThreadProvider,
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
        <strong>{tComposer("newThread")}</strong>
      </header>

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

      <NewThreadProviderField
        error={threadProvidersError}
        isLoading={isLoadingThreadProviders}
        onChange={setThreadProvider}
        providers={scopedThreadProviders}
        selectedProviderId={effectiveThreadProvider}
      />
      {providerMissingMessage ? (
        <em className="sidebar-create-error">{providerMissingMessage}</em>
      ) : null}

      {showModelFields ? (
        <>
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
                    ? providerDefaultLabel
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
                    ? providerDefaultLabel
                    : runModelsLoading
                      ? tComposer("loadingModels")
                      : tComposer("useDefault")}
                </option>
                {selectableModels.map((modelOption) => (
                  <option
                    key={getRunModelKey(modelOption)}
                    value={getRunModelKey(modelOption)}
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
                disabled={!canSelectModel}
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
                disabled={!canSelectModel}
                onChange={(event) => setServiceTier(event.target.value)}
                value={serviceTier}
              >
                <option value="">{tComposer("useDefault")}</option>
                <option value="priority">priority</option>
              </select>
            </label>
          </div>
        </>
      ) : null}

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

export type NewThreadProviderOption = {
  id: string;
  label: string;
  description: string;
  isAcp: boolean;
  available: boolean;
  unavailableReason: string | null;
  disabled: boolean;
};

/**
 * Builds the provider <option> list for the new-thread form. The native
 * runtime is always offered first; ACP providers come from the cwd-scoped
 * catalog and carry their availability so unavailable options render disabled
 * with their reason instead of being silently dropped.
 */
export function resolveNewThreadProviderOptions({
  providers,
  isLoading,
}: {
  providers: ThreadProviderDescriptor[];
  isLoading: boolean;
}): NewThreadProviderOption[] {
  const t = getTranslator("composer");
  const nativeProvider =
    providers.find((provider) => provider.id === "native") ?? null;
  const options: NewThreadProviderOption[] = [
    {
      id: "native",
      label: isLoading
        ? t("loadingProviders")
        : (nativeProvider?.displayName ?? "Morpheus"),
      description: nativeProvider?.description ?? "",
      isAcp: false,
      available: true,
      unavailableReason: null,
      disabled: false,
    },
  ];
  for (const provider of providers) {
    if (provider.id === "native") {
      continue;
    }
    const isAcp = provider.kind === "acp";
    const available = provider.available !== false;
    const unavailableReason = available
      ? null
      : (provider.unavailableReason?.trim() || t("providerUnavailable"));
    const baseLabel = isAcp
      ? `${provider.displayName} · ${t("providerAcp")}`
      : provider.displayName;
    options.push({
      id: provider.id,
      label: unavailableReason
        ? `${baseLabel} — ${t("providerUnavailable")}`
        : baseLabel,
      description: provider.description,
      isAcp,
      available,
      unavailableReason,
      disabled: !available,
    });
  }
  return options;
}

export function NewThreadProviderField({
  error,
  isLoading,
  onChange,
  providers,
  selectedProviderId,
}: {
  error: string | null;
  isLoading: boolean;
  onChange: (providerId: string) => void;
  providers: ThreadProviderDescriptor[];
  selectedProviderId: string;
}) {
  const { t: tComposer } = useI18n("composer");
  const options = resolveNewThreadProviderOptions({ providers, isLoading });
  const selectedOption =
    options.find((option) => option.id === selectedProviderId) ??
    options[0] ??
    null;
  const unavailableText = selectedOption?.unavailableReason
    ? tComposer("providerUnavailableNamed", {
        reason: selectedOption.unavailableReason,
      })
    : null;
  return (
    <label className="sidebar-create-field">
      <span>threadProvider</span>
      <select
        onChange={(event) => onChange(event.target.value)}
        value={selectedOption?.id ?? "native"}
      >
        {options.map((option) => (
          <option key={option.id} value={option.id} disabled={option.disabled}>
            {option.label}
          </option>
        ))}
      </select>
      {selectedOption?.description ? (
        <em className="sidebar-create-provider-description">
          {selectedOption.description}
        </em>
      ) : null}
      {unavailableText ? (
        <em className="sidebar-create-error">{unavailableText}</em>
      ) : null}
      {error ? <em className="sidebar-create-error">{error}</em> : null}
    </label>
  );
}

export function buildNewThreadDraft(
  projectPath: string,
  params: Partial<
    Pick<
      NewThreadDraft,
      | "taskName"
      | "threadProvider"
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
    mode: "project",
    projectPath: projectPath.trim(),
    taskName,
    threadProvider: optionalThreadStartParam(params.threadProvider),
    model: optionalThreadStartParam(params.model),
    modelProvider: optionalThreadStartParam(params.modelProvider),
    reasoningEffort: optionalThreadStartParam(params.reasoningEffort),
    serviceTier: optionalThreadStartParam(params.serviceTier),
  };
}

export function resolveNewThreadProviderControls({
  selectedThreadProvider,
  requestedThreadProvider,
}: {
  selectedThreadProvider: ThreadProviderDescriptor | null;
  requestedThreadProvider?: string | null;
}) {
  const requestedProviderId = requestedThreadProvider?.trim() || null;
  const effectiveThreadProvider =
    selectedThreadProvider?.id ?? requestedProviderId ?? "native";
  const isNative = effectiveThreadProvider === "native";
  const modelSelectionMode =
    selectedThreadProvider?.modelSelection?.mode ??
    (isNative ? "catalog" : "providerDefault");
  const providerKind = selectedThreadProvider?.kind ?? "native";
  // Older app-servers omit `available`; missing means available. A non-native
  // provider that is absent from the cwd-scoped catalog is treated as
  // unavailable instead of silently falling back to native.
  const available =
    selectedThreadProvider != null
      ? selectedThreadProvider.available !== false
      : isNative;
  const unavailableReason = available
    ? null
    : (selectedThreadProvider?.unavailableReason ?? null);
  return {
    effectiveThreadProvider,
    providerKind,
    modelSelectionMode,
    available,
    unavailableReason,
    modelProviders:
      selectedThreadProvider?.modelSelection?.modelProviders ??
      EMPTY_MODEL_PROVIDERS,
    canSelectModel: modelSelectionMode === "catalog",
    canStartThread:
      available && (selectedThreadProvider?.capabilities.startThread ?? true),
  };
}

function resolveNewThreadProjectScopedOptions<T>({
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

export function buildBlankChatThreadDraft(): NewThreadDraft {
  return {
    mode: "chat",
    projectPath: "",
    taskName: "",
    threadProvider: null,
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

export function isValidAgentPathSegment(segment: string) {
  return /^[a-z0-9_]+$/.test(segment) && segment !== "root";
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
  approvalRequests,
  userInputRequests,
  conversationCells,
  conversationScrollRef,
  conversationRestoreScroll,
  composerDraft,
  pendingComposerSnapshot,
  focusedConversationItem,
  imageInputRef,
  isHydrationStale,
  isLoadingThread,
  isCloudThread = false,
  composerBlocked = false,
  composerBlockedReason = null,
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
  onRespondUserInput,
  onCancelUserInput,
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
  initContextItem = null,
  initContextRequested = false,
  initContextLoading = false,
  onRetryInitContext,
}: {
  modelContextWindowOverride?: number | null;
  availableSkills: ThreadSkill[];
  approvalRequests: ApprovalRequest[];
  userInputRequests: PendingUserInputRequest[];
  conversationCells: ConversationCell[];
  conversationScrollRef: RefObject<HTMLDivElement | null>;
  conversationRestoreScroll?: ConversationScrollMemory | null;
  composerDraft: ComposerDraft;
  pendingComposerSnapshot: ComposerDraft | null;
  focusedConversationItem: { itemId: string; token: number } | null;
  imageInputRef: RefObject<HTMLInputElement | null>;
  isHydrationStale: boolean;
  isLoadingThread: boolean;
  /// Cloud threads share this panel but never use the local-agent empty copy.
  isCloudThread?: boolean;
  /// Cloud thread composer gating: when true, the composer is read-only and
  /// explains why. Local threads leave this false.
  composerBlocked?: boolean;
  composerBlockedReason?: string | null;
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
  onRespondUserInput: (
    request: PendingUserInputRequest,
    drafts: Record<string, UserInputDraft>,
  ) => void;
  onCancelUserInput: (request: PendingUserInputRequest) => void;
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
  /// Blank-thread Init Context shown in place of the old start prompt.
  initContextItem?: InjectedContextItem | null;
  initContextRequested?: boolean;
  initContextLoading?: boolean;
  onRetryInitContext?: () => void;
}) {
  const { t: tComposer, locale } = useI18n("composer");
  const { t: tCloud } = useI18n("cloudAgent");
  const { t: tInitContext } = useI18n("initContext");
  const {
    text: draft,
    images: draftImages,
    files: draftFiles = [],
    skills: draftSkills,
    annotations: draftAnnotations = [],
  } = composerDraft;
  const hasDraftContent = hasComposerContent(composerDraft);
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
  const [composerPopover, setComposerPopover] = useState<"config" | "context" | "cache" | "generation" | null>(null);
  const panelRef = useRef<HTMLElement>(null);
  const composerRef = useRef<HTMLElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const [paneHeight, setPaneHeight] = useState(600);
  useLayoutEffect(() => {
    const panel = panelRef.current;
    if (!panel) return;
    const measure = () => {
      const next = panel.getBoundingClientRect().height;
      // A native resize fires many times per frame; only a real height change
      // should rewrite the composer CSS variables and re-render the panel.
      setPaneHeight((current) => (current === next ? current : next));
    };
    const coalescer = createResizeFrameCoalescer({
      requestFrame: (callback) => window.requestAnimationFrame(callback),
      cancelFrame: (frameId) => window.cancelAnimationFrame(frameId),
      apply: measure,
    });
    measure();
    const observer = new ResizeObserver(coalescer.schedule);
    observer.observe(panel);
    return () => {
      observer.disconnect();
      coalescer.cancel();
    };
  }, []);
  useLayoutEffect(() => {
    const input = textareaRef.current;
    if (!input) return;
    input.style.height = "48px";
    input.style.height = `${Math.max(48, input.scrollHeight)}px`;
  }, [draft, selectedThreadId]);
  useEffect(() => {
    setComposerPopover(null);
  }, [selectedThreadId]);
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
        commandsEnabled: draftImages.length === 0 && draftFiles.length === 0 && draftSkills.length === 0,
        draftSkills,
        query: slashQuery,
      }),
    [
      availableSkills,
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
  const retryAnchor = retryRow?.anchor ?? null;
  const retryTurnId = retryRow?.turnId ?? null;
  const retryRowPlacement = useMemo(
    () =>
      placeRetryRowAfterAnchor(
        conversationCells,
        // When no anchor was captured (the thread was not selected / had no
        // projected cells when the retry began) the retrying turn still gives
        // a verifiable position after that turn's own input.
        retryAnchor ??
          (retryRow
            ? { cellId: "", entryId: "", turnId: retryTurnId }
            : null),
      ),
    [conversationCells, retryAnchor, retryRow, retryTurnId],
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
  const blankInitContextEntry = useMemo(() => {
    if (!initContextItem) {
      return null;
    }
    const timestampMs =
      initContextItem.createdAtMs ??
      initContextItem.completedAtMs ??
      initContextItem.startedAtMs ??
      (selectedThread ? selectedThread.updatedAt * 1000 : null);
    const timestamp =
      timestampMs !== null
        ? createClockTimeFormatter(locale)(timestampMs / 1000)
        : "";
    return buildInjectedContextConversationEntry(initContextItem, timestamp);
  }, [initContextItem, locale, selectedThread?.updatedAt]);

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

      <UserInputRequestsPanel
        requests={userInputRequests}
        onRespond={onRespondUserInput}
        onCancel={onCancelUserInput}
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
        ) : selectedThread || isCloudThread ? (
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
          ) : isCloudThread && !initContextItem ? (
            <div className="conversation-empty">
              <p>{tCloud("conversationEmpty")}</p>
            </div>
          ) : initContextLoading ? (
            <div
              className="conversation-empty conversation-init-context-status"
              role="status"
              aria-busy="true"
            >
              <p>{tInitContext("loading")}</p>
            </div>
          ) : blankInitContextEntry ? (
            <div className="conversation-init-context-item">
              <ContextRow
                entry={blankInitContextEntry}
                isSelected={selectedInjectedContextItemId === initContextItem?.id}
                onSelect={(sectionIndex) => {
                  if (initContextItem) {
                    onSelectInjectedContext(initContextItem.id, sectionIndex ?? null);
                  }
                }}
              />
            </div>
          ) : initContextRequested ? (
            <div className="conversation-empty conversation-init-context-status" role="alert">
              <p>{tInitContext("unavailable")}</p>
              <button type="button" className="ui-btn ui-btn--sm ui-btn--secondary" onClick={onRetryInitContext}>
                {tInitContext("retryThread")}
              </button>
            </div>
          ) : (
            <div className="conversation-empty conversation-init-context-status">
              <p>{tInitContext("noCurrent")}</p>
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
              {(() => {
                const providerBadge = getThreadProviderBadge(selectedThread);
                if (!providerBadge) {
                  return null;
                }
                const providerLabel =
                  providerBadge.shortName ??
                  tComposer(
                    providerBadge.kind === "native"
                      ? "providerBadgeNative"
                      : "providerBadgeAcp",
                  );
                return (
                  <span
                    className="thread-chip thread-chip-provider"
                    title={tComposer("threadProviderBadge", {
                      provider: providerLabel,
                    })}
                    aria-label={tComposer("threadProviderBadge", {
                      provider: providerLabel,
                    })}
                  >
                    {providerLabel}
                  </span>
                );
              })()}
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
                <span key={file.id} className="composer-file-chip">
                  {file.previewUrl ? (
                    <img className="composer-file-chip-thumb" src={file.previewUrl} alt="" />
                  ) : (
                    <DocumentIcon />
                  )}
                  <span className="composer-selected-file-name" title={file.name}>{file.name}</span>
                  <span className="composer-selected-file-size">{tComposer("fileBytes", { count: file.byteSize, size: formatNumber(file.byteSize) })}</span>
                  <button type="button" className="composer-skill-remove" aria-label={tComposer("removeNamed", { name: file.name })}
                    onClick={() => onRemoveDraftFile(file.id)}>×</button>
                </span>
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
            disabled={composerBlocked}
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
              if (slashMenuVisible) {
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
          {slashMenuVisible ? (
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
          {composerBlocked && composerBlockedReason ? (
            <p className="composer-blocked-reason" role="status">
              {composerBlockedReason}
            </p>
          ) : null}
          <div className="composer-toolbar">
            <div className="composer-tools">
              <button
                type="button"
                className="tool-button"
                aria-label={tComposer("add")}
                title={tComposer("add")}
                disabled={!selectedThreadId}
                onClick={() => onOpenFilePicker()}
              >
                <PlusIcon />
              </button>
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
                  composerBlocked ||
                  (activeTurnId
                    ? isStoppingTurn
                    : !selectedThreadId ||
                      isSending ||
                      isApplyingRunConfig ||
                      !hasDraftContent)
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
                    composerBlocked ||
                    isSending ||
                    isApplyingRunConfig ||
                    !hasDraftContent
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

  const label = goal ? formatGoalStatus(goal.status, getTranslator("composer")) : tComposer("goalLabel");
  const objective = goal?.objective ?? tComposer("noGoal");
  const usage = goal ? formatGoalUsage(goal) : "";
  const primaryAction = getGoalPrimaryAction(goal, getTranslator("composer"));

  return (
    <section className="goal-strip" aria-label={tComposer("goal")}>
      <div className="goal-strip-main">
        <span className={`goal-status-badge ${goal?.status ?? "none"}`}>
          {action ? formatGoalActionProgress(action, getTranslator("composer")) : label}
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
            ? formatGoalActionProgress(action, getTranslator("composer"))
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

function formatGoalUsage(goal: ThreadGoal) {
  if (goal.tokenBudget && goal.tokenBudget > 0) {
    return getTranslator("composer")("goalTokenBudget", { used: formatCompactTokenCount(goal.tokensUsed), budget: formatCompactTokenCount(goal.tokenBudget) });
  }
  if (goal.tokensUsed > 0) {
    return getTranslator("composer")("goalTokens", { used: formatCompactTokenCount(goal.tokensUsed) });
  }
  return "";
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
