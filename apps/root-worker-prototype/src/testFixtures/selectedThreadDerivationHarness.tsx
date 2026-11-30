import React, { memo, useMemo, useReducer, useRef } from "react";
import { createRoot } from "react-dom/client";

import { ConversationPanel, ConversationPanelImpl } from "../components/Panels";
import { filterConversationCellsForDisplay } from "../lib/conversationPresentation";
import {
  applyInitializedThreadUpdate,
  type SelectedThreadHint,
} from "../lib/thread";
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
  return {
    onAddDraftSkill: () => {},
    onCancelGoal: () => {},
    onConversationScroll: () => {},
    onDraftChange: () => {},
    onHandleComposerPaste: () => {},
    onHandleImageSelection: () => {},
    onOpenFilePicker: () => {},
    onRemoveDraftFile: () => {},
    onOpenLocalFile: () => {},
    onOpenArtifactUrl: () => {},
    onNavigateToAgent: () => {},
    onPauseGoal: () => {},
    onEditDraftAnnotationComment: () => {},
    onRemoveDraftAnnotation: () => {},
    onRemoveDraftImage: () => {},
    onRemoveDraftSkill: () => {},
    onReopenDraftAnnotation: () => {},
    onRespondApproval: () => {},
    onResumeGoal: () => {},
    onRunSlashCommand: () => {},
    onUpdateRunConfig: () => {},
    onSendMessage: () => {},
    onSelectInjectedContext: () => {},
    onSelectToolTransaction: () => {},
    onStopTurn: () => {},
    onToggleVoiceCapture: () => {},
  };
}

const counters = {
  selectedThreadMemo: 0,
  conversationCellsMemo: 0,
  panelRenders: 0,
  // Threads inspected while resolving the selected thread (the O(N) work the
  // old `threads.find` paid on every token). The fixed path inspects O(1).
  selectedThreadInspections: 0,
};

const MODE =
  new URLSearchParams(window.location.search).get("mode") === "legacy"
    ? "legacy"
    : "fixed";

const HANDLERS = stableHandlers();

const PanelGate = memo(function PanelGate(
  props: React.ComponentProps<typeof ConversationPanel>,
) {
  counters.panelRenders += 1;
  return <ConversationPanelImpl {...props} />;
});

const SELECTED_ID = "selected";
// A realistic large sidebar: the selected thread sits near the end so the old
// O(N) scan inspects most of the list on every streaming token.
const OTHER_THREAD_COUNT = 200;
const BACKGROUND_ID = `background-${OTHER_THREAD_COUNT - 1}`;
const INITIAL_THREADS: Thread[] = [
  ...Array.from({ length: OTHER_THREAD_COUNT }, (_, i) =>
    makeThread(`background-${i}`, `Background ${i}`),
  ),
  makeThread(SELECTED_ID, "Selected chat"),
];
const INITIALIZED = new Set(INITIAL_THREADS.map((thread) => thread.id));

type Action =
  | { type: "background-token"; token: number }
  | { type: "selected-token"; token: number };

// Faithful to App: every streaming token runs the real
// applyInitializedThreadUpdate reducer over the whole list (returns a new array,
// preserving untouched thread object identities).
function threadsReducer(threads: Thread[], action: Action): Thread[] {
  if (action.type === "background-token") {
    return applyInitializedThreadUpdate(
      threads,
      INITIALIZED,
      BACKGROUND_ID,
      (thread) => ({
        ...thread,
        turns: [
          {
            id: "bg-turn",
            status: "running",
            itemsView: "full",
            error: null,
            startedAt: 1,
            completedAt: null,
            durationMs: null,
            items: [
              {
                id: "bg-item",
                type: "agentMessage",
                text: "token ".repeat(action.token),
                phase: null,
                memoryCitation: null,
              },
            ],
          },
        ],
      }),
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

function Harness() {
  const [threads, dispatch] = useReducer(threadsReducer, INITIAL_THREADS);
  const backgroundTokenRef = useRef(0);
  const selectedTokenRef = useRef(0);
  const selectedThreadId = SELECTED_ID;
  const selectedThreadHintRef = useRef<SelectedThreadHint>({ id: null, index: -1 });

  // === App.tsx's derivation, with counters, selectable legacy/fixed. ===
  const selectedThread = useMemo(() => {
    counters.selectedThreadMemo += 1;
    if (!selectedThreadId) return null;
    if (MODE === "legacy") {
      // Old code: full O(N) scan every time the memo runs.
      for (let i = 0; i < threads.length; i += 1) {
        counters.selectedThreadInspections += 1;
        if (threads[i].id === selectedThreadId) return threads[i];
      }
      return null;
    }
    // Fixed code: validated index hint. Count real element reads to expose the
    // O(1) fast path vs the legacy O(N) scan.
    const hint = selectedThreadHintRef.current;
    if (hint.id === selectedThreadId && hint.index >= 0 && hint.index < threads.length) {
      counters.selectedThreadInspections += 1; // probe hinted slot
      const candidate = threads[hint.index];
      if (candidate && candidate.id === selectedThreadId) {
        return candidate;
      }
    }
    let foundIndex = -1;
    for (let i = 0; i < threads.length; i += 1) {
      counters.selectedThreadInspections += 1;
      if (threads[i].id === selectedThreadId) {
        foundIndex = i;
        break;
      }
    }
    selectedThreadHintRef.current = { id: selectedThreadId, index: foundIndex };
    return foundIndex >= 0 ? threads[foundIndex] : null;
  }, [selectedThreadId, threads]);

  const conversationCells = useMemo(() => {
    counters.conversationCellsMemo += 1;
    const id = selectedThread?.turns[0]?.items[0]?.id ?? "empty";
    const text =
      selectedThread?.turns[0]?.items[0]?.type === "agentMessage"
        ? selectedThread.turns[0].items[0].text
        : "";
    return filterConversationCellsForDisplay([messageCell(id, text)]);
  }, [selectedThread]);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const imageInputRef = useRef<HTMLInputElement | null>(null);
  const emptySet = useMemo(() => new Set<string>(), []);
  const emptyArray = useMemo(() => [], []);

  const commonProps = {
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
        id="background-token"
        onClick={() => {
          backgroundTokenRef.current += 1;
          dispatch({ type: "background-token", token: backgroundTokenRef.current });
        }}
      >
        background token
      </button>
      <button
        id="selected-token"
        onClick={() => {
          selectedTokenRef.current += 1;
          dispatch({ type: "selected-token", token: selectedTokenRef.current });
        }}
      >
        selected token
      </button>
      <section id="panel-root">
        <PanelGate {...commonProps} />
      </section>
    </main>
  );
}

(window as unknown as { __readDerivation: () => typeof counters })
  .__readDerivation = () => ({ ...counters });
(window as unknown as { __resetDerivation: () => void }).__resetDerivation = () => {
  counters.selectedThreadMemo = 0;
  counters.conversationCellsMemo = 0;
  counters.panelRenders = 0;
  counters.selectedThreadInspections = 0;
};
(window as unknown as { __derivationMode: () => string }).__derivationMode = () => MODE;

const root = document.getElementById("root");
if (!root) throw new Error("Missing derivation harness root.");
createRoot(root).render(<Harness />);
