import React, { memo, useEffect, useMemo, useReducer, useRef, useState } from "react";
import { createRoot } from "react-dom/client";

import {
  ConversationPanel,
  ConversationPanelImpl,
  SidebarPanel,
  SidebarPanelImpl,
} from "../components/Panels";
import { useAppAnnotationController } from "../components/AppAnnotation";
import { filterConversationCellsForDisplay } from "../lib/conversationPresentation";
import {
  applyInitializedThreadUpdate,
  buildProjectAgentSidebar,
  buildSidebarStructureKey,
  getAgentRoleLabel,
  getThreadLabel,
  getThreadPresenceLabel,
  isRootThread,
  resolveSelectedThread,
  type SelectedThreadHint,
} from "../lib/thread";
import { syncConversationWorkspaceTabs, type WorkspaceObjectTab } from "../lib/workspaceTabs";
import type { ComposerDraft } from "../lib/composerDraft";
import type { ConversationCell, ConversationEntry, Thread } from "../types";
import "../styles.css";

function makeThread(id: string, name: string): Thread {
  return {
    id,
    sessionId: `session-${id}`,
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "active", activeFlags: [] },
    path: null,
    cwd: "/work/alpha",
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name,
    skills: [],
    turns: [],
  };
}

const EMPTY_DRAFT: ComposerDraft = { text: "", skills: [], images: [] };

function messageCell(id: string, text: string): ConversationCell {
  const entry: ConversationEntry = {
    id,
    kind: "message",
    author: "Morpheus",
    role: "agent",
    text,
    timestamp: "2026-01-01T00:00:00Z",
    attachments: [],
  };
  return { id, kind: "message", entries: [entry] };
}

function stableHandlers() {
  const noop = () => {};
  return {
    onAddDraftSkill: noop,
    onCancelGoal: noop,
    onConversationScroll: noop,
    onDraftChange: noop,
    onHandleComposerPaste: noop,
    onHandleImageSelection: noop,
    onOpenFilePicker: noop,
    onRemoveDraftFile: noop,
    onOpenLocalFile: noop,
    onOpenArtifactUrl: noop,
    onNavigateToAgent: noop,
    onPauseGoal: noop,
    onEditDraftAnnotationComment: noop,
    onRemoveDraftAnnotation: noop,
    onRemoveDraftImage: noop,
    onRemoveDraftSkill: noop,
    onReopenDraftAnnotation: noop,
    onRespondApproval: noop,
    onResumeGoal: noop,
    onRunSlashCommand: noop,
    onUpdateRunConfig: noop,
    onSendMessage: noop,
    onSelectInjectedContext: noop,
    onSelectToolTransaction: noop,
    onStopInjectedContext: noop,
    onStopTurn: noop,
    onToggleVoiceCapture: noop,
  };
}

const HANDLERS = stableHandlers();

const counters = {
  appRenders: 0,
  sidebarRenders: 0,
  panelRenders: 0,
  workspaceTabSyncs: 0,
};

// Referentially stable sidebar handlers, mirroring App after stabilization.
const noop = () => {};
const STABLE_SIDEBAR_HANDLERS = {
  onArchiveChatThread: noop,
  onArchiveProjectThread: noop,
  onCreateChatThread: noop,
  onCreateProjectThread: noop,
  onOpenMenu: noop,
  onSelectProject: noop,
  onSelectThread: noop,
  onSetNewProjectName: noop,
  onOpenSettings: noop,
  onSubmitNewThreadDraft: noop,
  onToggleProject: noop,
  onToggleTreeNode: noop,
};

// Same construct as the exported `SidebarPanel` (memo(SidebarPanelImpl)) but
// counts actual render-body executions, which React.Profiler would overcount on
// memo bailouts. Faithful proxy for the real sidebar.
const CountingSidebar = memo(function CountingSidebar(
  props: React.ComponentProps<typeof SidebarPanelImpl>,
) {
  counters.sidebarRenders += 1;
  return <SidebarPanelImpl {...props} />;
});

const CountingPanel = memo(function CountingPanel(
  props: React.ComponentProps<typeof ConversationPanel>,
) {
  counters.panelRenders += 1;
  return <ConversationPanelImpl {...props} />;
});

const SELECTED_ID = "selected";
const OTHER_THREAD_COUNT = 60;
const INITIAL_THREADS: Thread[] = [
  ...Array.from({ length: OTHER_THREAD_COUNT }, (_, i) =>
    makeThread(`bg-${i}`, `Background ${i}`),
  ),
  // Selected thread uses the chat-compat cwd so its sidebar/tab label comes
  // from `name`; a rename then changes the label (real metadata change).
  {
    ...makeThread(SELECTED_ID, "Selected chat"),
    cwd: "/work/.my-codex-root-worker-chat-cwd",
  },
];
const INITIALIZED = new Set(INITIAL_THREADS.map((thread) => thread.id));

type ThreadAction =
  | { kind: "token"; token: number }
  | { kind: "rename"; name: string };

function threadsReducer(threads: Thread[], action: ThreadAction): Thread[] {
  if (action.kind === "rename") {
    // Metadata change: rename the selected thread (affects sidebar label).
    return threads.map((thread) =>
      thread.id === SELECTED_ID ? { ...thread, name: action.name } : thread,
    );
  }
  return applyInitializedThreadUpdate(
    threads,
    INITIALIZED,
    SELECTED_ID,
    (thread) => ({
      ...thread,
      turns: [
        {
          id: "sel-turn",
          status: "running",
          itemsView: "full",
          error: null,
          startedAt: 1,
          completedAt: null,
          durationMs: null,
          items: [
            {
              id: "sel-item",
              type: "agentMessage",
              text: `selected ${action.token}`,
              phase: null,
              memoryCitation: null,
            },
          ],
        },
      ],
    }),
  );
}

function workspaceTabForThread(thread: Thread): WorkspaceObjectTab {
  return {
    id: `conversation:${thread.id}`,
    kind: "conversation",
    title: getThreadLabel(thread),
    subtitle: isRootThread(thread)
      ? getAgentRoleLabel(thread)
      : getThreadPresenceLabel(thread),
    threadId: thread.id,
  };
}

function workspaceTabThreadKey(thread: Thread): string {
  const tab = workspaceTabForThread(thread);
  return JSON.stringify([tab.id, tab.title, tab.subtitle ?? null, tab.threadId ?? null]);
}

function AppLike() {
  counters.appRenders += 1;
  const [threads, dispatch] = useReducer(threadsReducer, INITIAL_THREADS);
  const [workspaceTabs, setWorkspaceTabs] = useState<WorkspaceObjectTab[]>([]);
  const tokenRef = useRef(0);
  const renameRef = useRef(0);
  const selectedThreadId = SELECTED_ID;
  const selectedThreadHintRef = useRef<SelectedThreadHint>({ id: null, index: -1 });

  // Real annotation controller: its `.action` is the actual `globalAction` the
  // sidebar receives, so a non-stable action (e.g. depending on the per-render
  // translator) would defeat the sidebar memo — exactly what this test guards.
  const appAnnotation = useAppAnnotationController({
    threadId: selectedThreadId,
    threadPath: "/work/alpha",
    onAddToPrompt: () => {},
    onSendNow: async () => {},
    draftAnnotations: [],
    reopenRequest: null,
    confirmedConsumption: null,
  });

  // Memoized like App's sidebarSettingsAction so the sidebar's settingsAction
  // prop is referentially stable across streaming renders.
  const sidebarSettingsAction = useMemo(
    () => <span data-testid="settings-action" />,
    [],
  );

  const selectedThread = useMemo(() => {
    const resolved = resolveSelectedThread(
      threads,
      selectedThreadId,
      selectedThreadHintRef.current,
    );
    selectedThreadHintRef.current = resolved.hint;
    return resolved.thread;
  }, [selectedThreadId, threads]);

  const conversationCells = useMemo(() => {
    const item = selectedThread?.turns[0]?.items[0];
    const text = item?.type === "agentMessage" ? item.text : "";
    return filterConversationCellsForDisplay([messageCell(item?.id ?? "empty", text)]);
  }, [selectedThread]);

  // Sidebar derived exactly like App (metadata-gated).
  const sidebarStructureKey = useMemo(
    () => threads.map(buildSidebarStructureKey).join("\u0001"),
    [threads],
  );
  const rawProjectSidebar = useMemo(
    () => buildProjectAgentSidebar(threads),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [sidebarStructureKey],
  );
  const projectSidebar = useMemo(() => rawProjectSidebar, [rawProjectSidebar]);

  // Workspace-tab sync exactly like App (metadata-gated effect).
  const workspaceTabThreadsKey = useMemo(
    () => threads.map(workspaceTabThreadKey).join("\u0001"),
    [threads],
  );
  useEffect(() => {
    counters.workspaceTabSyncs += 1;
    const tabsByThreadId = new Map(
      threads.map((thread) => [thread.id, workspaceTabForThread(thread)]),
    );
    setWorkspaceTabs((current) => [
      ...syncConversationWorkspaceTabs(current, tabsByThreadId),
    ]);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [workspaceTabThreadsKey]);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const imageInputRef = useRef<HTMLInputElement | null>(null);
  const emptySet = useMemo(() => new Set<string>(), []);
  const emptyArray = useMemo(() => [], []);
  const emptyStringSet = useMemo(() => new Set<string>(), []);

  const panelProps = {
    modelContextWindowOverride: null,
    availableSkills: emptyArray,
    availableWorkflows: emptyArray,
    approvalRequests: emptyArray,
    conversationCells,
    conversationScrollRef: scrollRef,
    conversationRestoreScroll: null,
    composerDraft: EMPTY_DRAFT,
    pendingComposerSnapshot: null,
    focusedConversationItem: null,
    imageInputRef,
    isHydrationStale: false,
    isLoadingThread: false,
    isApplyingRunConfig: false,
    isSending: false,
    isStoppingTurn: false,
    retryCardState: null,
    runModels: emptyArray,
    runModelsError: null,
    runModelsLoading: false,
    goal: null,
    goalAction: null,
    goalActionError: null,
    inspectableToolTransactionIds: emptySet,
    isToolInspectorOpen: false,
    selectedThread,
    selectedThreadId,
    selectedInjectedContextItemId: null,
    selectedToolTransactionId: null,
    voiceCaptureMessage: null,
    voiceCaptureStatus: "idle" as const,
    ...HANDLERS,
  };

  return (
    <main>
      <button
        id="selected-token"
        onClick={() => {
          tokenRef.current += 1;
          dispatch({ kind: "token", token: tokenRef.current });
        }}
      >
        selected token
      </button>
      <button
        id="rename-selected"
        onClick={() => {
          renameRef.current += 1;
          dispatch({ kind: "rename", name: `Selected chat v${renameRef.current}` });
        }}
      >
        rename selected
      </button>
      <CountingSidebar
        globalAction={appAnnotation.action}
        collapsedSet={emptyStringSet}
        collapsedProjectSet={emptyStringSet}
        deletingThreadIds={emptyStringSet}
        isCreatingChatThread={false}
        newProjectName=""
        {...STABLE_SIDEBAR_HANDLERS}
        settingsAction={sidebarSettingsAction}
        projectSidebar={projectSidebar}
        runModels={emptyArray}
        runModelsError={null}
        runModelsLoading={false}
        selectedProjectId={null}
        selectedThreadId={selectedThreadId}
        workspacePath="/work/alpha"
      />
      <div data-workspace-tabs-count={workspaceTabs.length} hidden />
      <CountingPanel {...panelProps} />
    </main>
  );
}

(window as unknown as { __readAppStream: () => typeof counters }).__readAppStream =
  () => ({ ...counters });
(window as unknown as { __resetAppStream: () => void }).__resetAppStream = () => {
  counters.appRenders = 0;
  counters.sidebarRenders = 0;
  counters.panelRenders = 0;
  counters.workspaceTabSyncs = 0;
};

const root = document.getElementById("root");
if (!root) throw new Error("Missing app stream harness root.");
createRoot(root).render(<AppLike />);
