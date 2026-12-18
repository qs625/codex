import React, { memo, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";

import { ConversationPanel, ConversationPanelImpl } from "../components/Panels";
import { filterConversationCellsForDisplay } from "../lib/conversationPresentation";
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

// Build conversation cells directly instead of importing lib/conversation,
// whose `electron/artifactTool.cjs` import cannot be loaded by vite's browser
// dev server. The panel only needs well-formed cells; identity semantics are
// what this harness exercises.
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

// App-like handler ref pattern: refs always hold the latest closures, wrappers
// are referentially stable across renders (matches App.tsx after stage 2).
function useStableHandlers() {
  return useMemo(
    () => ({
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
    onRespondUserInput: () => {},
    onCancelUserInput: () => {},
      onResumeGoal: () => {},
      onRunSlashCommand: () => {},
      onUpdateRunConfig: () => {},
      onSendMessage: () => {},
      onQueueMessage: () => {},
      onSelectInjectedContext: () => {},
      onSelectToolTransaction: () => {},
      onStopTurn: () => {},
    }),
    [],
  );
}

function Harness() {
  // Two threads; thread "selected" is the selected one, "background" streams.
  const [backgroundToken, setBackgroundToken] = useState(0);
  // Changing the selected thread's own content must still re-render the panel.
  const [selectedToken, setSelectedToken] = useState(0);
  // The selected thread object is created once and preserved across background
  // updates, exactly like App's `current.map(...)` which returns the same object
  // for every thread that did not change.
  const selectedThreadRef = useRef<Thread | null>(null);
  if (!selectedThreadRef.current) {
    selectedThreadRef.current = makeThread("selected", "Selected chat");
  }
  const threads = useMemo(() => {
    const selected = selectedThreadRef.current as Thread;
    const background = makeThread("background", "Background chat");
    // Simulate a streaming token on the background thread: its turn content
    // grows, but the selected thread object is untouched.
    background.turns = [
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
            text: "token ".repeat(backgroundToken + 1),
            phase: null,
            memoryCitation: null,
          },
        ],
      },
    ];
    return [selected, background];
  }, [backgroundToken]);

  const selectedThreadId = "selected";
  // Mirror App: find returns the same selected thread object even though the
  // threads array identity changed because the background thread updated.
  const selectedThread = threads.find((t) => t.id === selectedThreadId) ?? null;
  // The selected thread has fixed content; its cells must stay referentially
  // stable across a background-thread token so memo can skip the panel.
  const conversationCells = useMemo(
    () =>
      filterConversationCellsForDisplay([
        messageCell("selected-cell", `hello ${selectedToken}`),
      ]),
    [selectedToken],
  );

  const handlers = useStableHandlers();

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const imageInputRef = useRef<HTMLInputElement | null>(null);
  const emptySet = useMemo(() => new Set<string>(), []);
  // Stable empty arrays, mirroring App's useState/useMemo-backed props. Passing
  // fresh [] literals would defeat memo in the harness but not in the app.
  const emptyArray = useMemo(() => [], []);

  const commonProps = {
    modelContextWindowOverride: null,
    availableSkills: emptyArray,
    availableWorkflows: emptyArray,
    approvalRequests: emptyArray,
    userInputRequests: emptyArray,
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
    retryRow: null,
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
    ...handlers,
  };

  return (
    <main>
      <button
        id="stream-token"
        onClick={() => setBackgroundToken((value) => value + 1)}
      >
        stream background token
      </button>
      <button
        id="stream-selected-token"
        onClick={() => setSelectedToken((value) => value + 1)}
      >
        stream selected token
      </button>
      <section id="memoized-root">
        <MemoGate {...commonProps} />
      </section>
      <section id="unmemoized-root">
        <PlainGate {...commonProps} />
      </section>
    </main>
  );
}

// Count actual render-body executions. React.Profiler.onRender fires for the
// profiler subtree on every parent commit even when a memo child bails out, so
// it cannot measure whether the panel re-rendered. These gates increment only
// when React actually invokes the component body.
//
// `MemoGate` is the exact same construct as the exported `ConversationPanel`
// (`memo(ConversationPanelImpl)` with default shallow compare over the same
// props), so its bailout behavior is a faithful proxy for the real panel.
const counts: Record<string, number> = { memoized: 0, unmemoized: 0 };

const MemoGate = memo(function MemoGate(
  props: React.ComponentProps<typeof ConversationPanel>,
) {
  counts.memoized += 1;
  return <ConversationPanelImpl {...props} />;
});

function PlainGate(props: React.ComponentProps<typeof ConversationPanel>) {
  counts.unmemoized += 1;
  return <ConversationPanelImpl {...props} />;
}

(window as unknown as { __readCounts: () => Record<string, number> }).__readCounts =
  () => ({ ...counts });

// Static proof that the exported panel is the memo wrapper over the impl.
const exportedIsMemoized =
  (ConversationPanel as unknown as { $$typeof?: symbol }).$$typeof ===
  Symbol.for("react.memo");
const exportedWrapsImpl =
  (ConversationPanel as unknown as { type?: unknown }).type === ConversationPanelImpl;
(window as unknown as { __readExportChecks: () => Record<string, boolean> }).__readExportChecks =
  () => ({ exportedIsMemoized, exportedWrapsImpl });

const root = document.getElementById("root");
if (!root) throw new Error("Missing profiler harness root.");
createRoot(root).render(<Harness />);
