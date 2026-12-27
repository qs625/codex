import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { ConversationPanel } from "../components/Panels";
import { ComposerUsageFooter } from "../components/ComposerUsageFooter";
import { RunConfigPicker } from "../components/RunConfigPicker";
import { TerminalOutputView } from "../components/TerminalOutputView";
import { localeStore } from "../i18n";
import type {
  CacheUsageSnapshot,
  ConversationCell,
  ConversationEntry,
  RunModel,
  Thread,
} from "../types";
import type { ComposerDraft } from "../lib/composerDraft";
import "../theme.css";
import "../styles.css";
import "../ui-primitives.css";

const known: CacheUsageSnapshot = {
  epochId: "epoch", reportedRequests: "3", endedRequests: "3",
  result: { status: "known", inputTokens: "30000", cachedInputTokens: "27900" },
};
const models: RunModel[] = ["provider-a", "provider-b"].flatMap((modelProvider) =>
  Array.from({ length: 8 }, (_, index) => ({
    id: `${modelProvider}-${index}`, model: `model-${index}`, modelProvider,
    displayName: `Shared model ${index} with a long catalog display name`,
    description: "Fixture model", hidden: false, isDefault: index === 0,
    supportedReasoningEfforts: ["low", "medium", "high", "xhigh"].map((reasoningEffort) => ({ reasoningEffort, description: "" })),
    defaultReasoningEffort: "medium", contextWindow: 500000,
    serviceTiers: [{ id: "priority", name: "Priority", description: "Fixture speed" }],
  })),
);
const tokenBreakdown = { totalTokens: 220800, inputTokens: 200000, cachedInputTokens: 0, outputTokens: 20800, reasoningOutputTokens: 0 };
const conversationEntry: ConversationEntry = {
  id: "width-check-message",
  kind: "message",
  author: "Morpheus",
  role: "agent",
  text: "Composer and transcript should share the same centered content width.",
  timestamp: "11:14",
  attachments: [],
};
const conversationCells: ConversationCell[] = [{
  id: conversationEntry.id,
  kind: "message",
  entries: [conversationEntry],
}];
const initial: Thread = {
  id: "thread-a", sessionId: "session", forkedFromId: null, preview: "", ephemeral: false,
  modelProvider: "provider-a", model: "model-0", reasoningEffort: "medium",
  createdAt: 1, updatedAt: 1, lifecycleStatus: { type: "active", activeFlags: [] },
  path: null, cwd: "/a/very/long/workspace/path/with/a/long/project/name", cliVersion: "fixture",
  source: "cli", threadSource: null, agentNickname: null, agentRole: null, gitInfo: null,
  name: null, skills: [], turns: [], cacheUsage: known,
  tokenUsage: { total: tokenBreakdown, last: tokenBreakdown, modelContextWindow: 500000 },
  contextUsage: {
    totalBytes: 3, budgetUsedPercent: null,
    categories: { compact: 0, skillsMetadata: 1, concreteSkills: 1, toolsMetadata: 1, toolCalls: 0, userMessages: 0, llmMessages: 0, reasoning: 0 },
    loadedSkills: { loadedCount: 0, totalCount: 0, skills: [] },
  },
};

declare global {
  interface Window {
    composerUsageHarness: {
      setLocale: (locale: "en" | "zh-CN") => void;
      setTerminalOutput: (text: string | null) => void;
      setCache: (snapshot: CacheUsageSnapshot | null) => void;
      setPending: (pending: boolean) => void;
      setMixKnown: (known: boolean) => void;
      setPaneWidth: (width: number) => void;
      setMaterials: (count: number) => void;
      setGuardHeight: (height: number | null) => void;
      snapshot: () => { draft: ComposerDraft; applied: number; sent: number; stopped: number; filesOpened: number; thread: Thread };
    };
  }
}

function Harness() {
  const [terminalOutput, setTerminalOutput] = useState<string | null>(null);
  const [thread, setThread] = useState(initial);
  const [draft, setDraft] = useState<ComposerDraft>({ text: "", files: [], skills: [], images: [] });
  const [width, setWidth] = useState(560);
  const [applied, setApplied] = useState(0);
  const [sent, setSent] = useState(0);
  const [stopped, setStopped] = useState(0);
  const [filesOpened, setFilesOpened] = useState(0);
  const [guardHeight, setGuardHeight] = useState<number | null>(null);
  const [guardPanel, setGuardPanel] = useState<"config" | "context" | "cache" | "generation" | null>(null);
  const guardRef = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const imageRef = useRef<HTMLInputElement>(null);
  const noop = () => {};
  useEffect(() => {
    window.composerUsageHarness = {
      setLocale: (locale) => { localeStore.setPreference(locale); },
      setTerminalOutput,
      setCache: (cacheUsage) => setThread((current) => ({ ...current, cacheUsage })),
      setPending: (pending) => setThread((current) => ({
        ...current,
        lifecycleStatus: { type: "active", activeFlags: pending ? ["running"] : [] },
        turns: pending ? [{ id: "pending", items: [], itemsView: "full", status: "running", error: null, startedAt: 1, completedAt: null, durationMs: null }] : [],
      })),
      setMixKnown: (value) => setThread((current) => ({ ...current, contextUsage: value ? initial.contextUsage : null })),
      setPaneWidth: setWidth,
      setGuardHeight,
      setMaterials: (count) => setDraft((current) => ({
        ...current,
        files: Array.from({ length: count }, (_, index) => ({
          id: `file-${index}`, name: `notes-${index}.md`, byteSize: 8,
          file: new File(["contents"], `notes-${index}.md`, { type: "text/plain" }),
        })),
      })),
      snapshot: () => ({ draft, applied, sent, stopped, filesOpened, thread }),
    };
  }, [draft, applied, sent, stopped, filesOpened, thread]);
  return <>
    <style>{`body{min-width:0;margin:0}#root{height:100vh}.fixture-controls{height:40px;padding:4px}.fixture-controls button{height:32px}.fixture-region{height:calc(100vh - 40px);margin:auto;max-width:100vw}.fixture-region>.conversation-panel{height:100%}.fixture-guard{position:relative;display:flex;flex-direction:column;justify-content:space-between}`}</style>
    <div className="fixture-controls"><button id="fixture-outside">Outside fixture</button> Real composer components · fixture data only · no provider or native picker calls</div>
    {guardHeight != null ? <div className="fixture-region fixture-guard" ref={guardRef} style={{ width, height: guardHeight }}>
      <RunConfigPicker boundaryRef={guardRef} open={guardPanel === "config"}
        onOpenChange={(open) => setGuardPanel(open ? "config" : null)} disabled={false}
        models={models} modelsError={null} modelsLoading={false} onApply={noop} selectedThread={thread} />
      <ComposerUsageFooter shellRef={guardRef} thread={thread}
        open={guardPanel === "context" || guardPanel === "cache" || guardPanel === "generation" ? guardPanel : null}
        onOpenChange={setGuardPanel} />
    </div> :
    <div className="fixture-region" style={{ width }}>
      <ConversationPanel
        availableSkills={[]} approvalRequests={[]}
      userInputRequests={[]}
        conversationCells={conversationCells} conversationScrollRef={scrollRef} composerDraft={draft}
        pendingComposerSnapshot={null} focusedConversationItem={null} imageInputRef={imageRef}
        isHydrationStale={false} isLoadingThread={false} isApplyingRunConfig={false}
        isSending={false} isStoppingTurn={false} runModels={models}
        runModelsError={null} runModelsLoading={false} goal={null} goalAction={null} goalActionError={null}
        onAddDraftSkill={noop} onCancelGoal={noop} onConversationScroll={noop}
        onDraftChange={(text) => setDraft((current) => ({ ...current, text }))}
        onHandleComposerPaste={noop} onHandleImageSelection={noop}
        onOpenFilePicker={() => setFilesOpened((count) => count + 1)}
        onRemoveDraftFile={(id) => setDraft((current) => ({ ...current, files: current.files?.filter((file) => file.id !== id) }))}
        onOpenLocalFile={noop} onOpenArtifactUrl={noop} onNavigateToAgent={noop} onPauseGoal={noop}
        onEditDraftAnnotationComment={noop} onRemoveDraftAnnotation={noop} onRemoveDraftImage={noop}
        onRemoveDraftSkill={noop} onReopenDraftAnnotation={noop} onRespondApproval={noop} onRespondUserInput={noop} onCancelUserInput={noop} onResumeGoal={noop}
        onRunSlashCommand={noop}
        onUpdateRunConfig={(selection) => {
          setApplied((count) => count + 1);
          setThread((current) => ({ ...current, model: selection.model, modelProvider: selection.modelProvider,
            reasoningEffort: selection.reasoningEffort, serviceTier: selection.serviceTier }));
        }}
        onSendMessage={() => setSent((count) => count + 1)} onQueueMessage={() => setSent((count) => count + 1)} onSelectInjectedContext={noop}
        onSelectToolTransaction={noop} inspectableToolTransactionIds={new Set()} isToolInspectorOpen={false}
        onStopTurn={() => setStopped((count) => count + 1)}
        selectedThread={thread} selectedThreadId={thread.id} selectedInjectedContextItemId={null}
        selectedToolTransactionId={null}
      />
    </div>}
    {terminalOutput !== null ? <TerminalOutputView text={terminalOutput} variant="inspector" /> : null}
  </>;
}

createRoot(document.getElementById("root")!).render(<Harness />);
