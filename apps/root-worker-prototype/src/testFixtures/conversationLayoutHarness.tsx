import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { ConversationVirtualList } from "../components/ConversationVirtualList";
import type { ConversationCell, ConversationEntry } from "../types";
import "../styles.css";
import { createOutputSummary, OutputWitnessContext, outputWitness, traceClientOutput, type OutputWitness } from "../lib/clientPerformance";

function SummaryFixture() {
  const [sample] = useState(() => createOutputSummary());
  const [output, setOutput] = useState<{ witness: OutputWitness; text: string } | null>(null);
  const [rendered, setRendered] = useState<typeof output>(null);
  const [hidden, setHidden] = useState(false);
  const id = { threadId: "fixture", turnId: "turn", itemId: "summary-item" };
  const ref = useRef<HTMLDivElement>(null);
  const cells: ConversationCell[] = rendered ? [{ id: id.itemId, kind: "message",
    entries: [Object.assign(entry(id.itemId, "message"), { text: rendered.text, [outputWitness]: rendered.witness })] }] : [];
  useLayoutEffect(() => { if (output) sample.observe(output.witness); }, [output, sample]);
  return <>
    <button onClick={() => {
      const start = sample.start(id)!;
      sample.ingress(id, 256);
      sample.ingress(id, 256);
      const next = { witness: { ...start, revision: 2, count: 2, length: 512 }, text: "old ".repeat(127) + "old." };
      setOutput(next);
      setRendered(next);
    }}>Summary start</button>
    <button onClick={() => setHidden(true)}>Summary hide</button>
    <button onClick={() => setHidden(false)}>Summary reveal</button>
    <button onClick={() => setRendered(output)}>Summary commit replacement</button>
    <button onClick={() => {
      if (!output) return;
      sample.complete(id, 512);
      setOutput({ ...output, witness: { ...output.witness, terminal: true } });
    }}>Summary unchanged</button>
    <button onClick={() => {
      if (!output) return;
      sample.complete(id, 512);
      setOutput({ text: output.text,
        witness: { ...output.witness, revision: 3, terminal: true, reconciled: true } });
    }}>Summary replace</button>
    <div className="conversation-panel" style={{ height: 440 }} hidden={hidden}>
      <div ref={ref} className="conversation-scroll">
        <OutputWitnessContext.Provider value={sample}>
          <ConversationVirtualList cells={cells} conversationKey="summary" containerRef={ref}
            focusedItem={null} onOpenLocalFile={() => {}} onOpenArtifactUrl={() => {}}
            searchCurrentCellId={null} searchMatchCellIds={new Set()} />
        </OutputWitnessContext.Provider>
      </div>
    </div>
  </>;
}

function entry(id: string, kind: ConversationEntry["kind"] = "tool"): ConversationEntry {
  return {
    id, kind, role: "agent", author: "Fixture agent",
    text: `Fixture ${id}`, timestamp: "11:14", attachments: [],
    toolName: "exec_command", toolStatus: "completed",
  };
}

function cellsForThread(thread: string): ConversationCell[] {
  const messages: ConversationCell[] = Array.from({ length: 14 }, (_, index) => ({
    id: `message-${index}`, kind: "message",
    entries: [{ ...entry(`message-${index}`, "message"),
      text: `${thread}: synthetic history ${index}. `.repeat(thread === "b" ? 12 : 4) }],
  }));
  const tool = (id: string): ConversationCell => ({
    id, kind: "tool", entries: [entry(id)],
  });
  return [
    ...messages, tool("tool-1"),
    { id: "failure", kind: "event", entries: [{
      ...entry("failure", "event"),
      inputFact: { kind: "command", status: "failed", title: "Command failed" },
    }] },
    tool("tool-2"), tool("tool-3"), tool("tool-4"),
  ];
}

function alignmentCells(): ConversationCell[] {
  return [
    {
      id: "alignment-agent",
      kind: "message",
      entries: [{
        ...entry("alignment-agent", "message"),
        role: "agent",
        author: "Codex",
        text: "Assistant column geometry check.",
      }],
    },
    {
      id: "alignment-user",
      kind: "message",
      entries: [{
        ...entry("alignment-user", "message"),
        role: "user",
        author: "You",
        text: "User message ".repeat(40),
      }],
    },
    {
      id: "alignment-mcp",
      kind: "mcpInput",
      entries: [{
        ...entry("alignment-mcp", "mcpInput"),
        role: "system",
        author: "system",
        text: "Inbound input geometry check.",
        mcpInput: {
          serverName: "lark",
          source: { kind: "external_app", label: "Lark" },
        },
      }],
    },
    {
      id: "alignment-client",
      kind: "mcpInput",
      entries: [{
        ...entry("alignment-client", "mcpInput"),
        role: "system",
        author: "You",
        text: "Client input geometry check.",
        mcpInput: {
          serverName: "client",
          source: { kind: "client" },
        },
      }],
    },
  ];
}

function foldChildCells(): ConversationCell[] {
  const tool = (id: string): ConversationCell => ({
    id,
    kind: "tool",
    entries: [entry(id)],
  });
  const first = tool("fold-tool-1");
  const second = tool("fold-tool-2");
  return [{
    id: "fold:first",
    kind: "activityFold",
    entries: [...first.entries, ...second.entries],
    activityFold: { cells: [first, second], inProgress: false },
  }];
}

function FoldChildFixture() {
  const containerRef = useRef<HTMLDivElement>(null);
  const [ready, setReady] = useState(false);
  useLayoutEffect(() => setReady(true), []);
  const cells = useMemo(foldChildCells, []);
  return (
    <div className="conversation-panel" style={{ height: 760, width: "100%" }}>
      <div ref={containerRef} className="conversation-scroll">
        {ready && (
          <ConversationVirtualList
            cells={cells}
            conversationKey="fold-child"
            containerRef={containerRef}
            focusedItem={null}
            onOpenLocalFile={() => {}}
            onOpenArtifactUrl={() => {}}
            searchCurrentCellId={null}
            searchMatchCellIds={new Set()}
          />
        )}
      </div>
    </div>
  );
}

function AlignmentFixture() {
  const containerRef = useRef<HTMLDivElement>(null);
  const [ready, setReady] = useState(false);
  useLayoutEffect(() => setReady(true), []);
  const cells = useMemo(alignmentCells, []);
  return (
    <div className="conversation-panel" style={{ height: 760, width: "100%" }}>
      <div ref={containerRef} className="conversation-scroll">
        {ready && (
          <ConversationVirtualList
            cells={cells}
            conversationKey="alignment"
            containerRef={containerRef}
            focusedItem={null}
            onOpenLocalFile={() => {}}
            onOpenArtifactUrl={() => {}}
            searchCurrentCellId={null}
            searchMatchCellIds={new Set()}
          />
        )}
      </div>
    </div>
  );
}

function Harness() {
  const containerRef = useRef<HTMLDivElement>(null);
  const [ready, setReady] = useState(false);
  useLayoutEffect(() => setReady(true), []);
  const [thread, setThread] = useState("a");
  const [cells, setCells] = useState(() => cellsForThread("a"));
  const loadPair = (reuseIds: boolean) => {
    const next = thread === "pair-a" ? "pair-b" : "pair-a";
    setThread(next);
    setCells([0, 1].map((index) => {
      const id = `${reuseIds ? "pair" : next}-${index}`;
      return { id, kind: "tool", entries: [entry(id)] };
    }));
  };
  return <>
    <style>{`.measurement-pair .tool-v3-list:not([hidden]) { min-height: 1200px; }`}</style>
    <button onClick={() => loadPair(true)}>Load pair reused ids</button>
    <button onClick={() => loadPair(false)}>Load pair new ids</button>
    <button onClick={() => {
      traceClientOutput("delta_ingress", "fixture-stream", 5);
      setThread("stream-fixture");
      setCells([{ id: "fixture-stream", kind: "message",
        entries: [{ ...entry("fixture-stream", "message"), text: "Hello" }] }]);
    }}>Start fixture stream</button>
    <button onClick={() => {
      traceClientOutput("delta_ingress", "fixture-stream", 1);
      traceClientOutput("delta_ingress", "fixture-stream", 5);
      traceClientOutput("completion_ingress", "fixture-stream", 11);
      setCells([{ id: "fixture-stream", kind: "message",
        entries: [{ ...entry("fixture-stream", "message"), text: "Hello world" }] }]);
    }}>Finish fixture stream</button>
    <button onClick={() => {
      setThread("collapsed-history");
      setCells(Array.from({ length: 20 }, (_, index) => ({
        id: `long-tool-${index}`, kind: "tool",
        entries: [0, 1].map((part) => ({
          ...entry(`long-tool-${index}-${part}`),
          toolDetails: "Synthetic command detail\n".repeat(200),
        })),
      })));
    }}>Load collapsed history</button>
    <button onClick={() => setCells((current) => [...current, {
      id: `appended-${current.length}`, kind: "tool",
      entries: [entry(`appended-${current.length}`)],
    }])}>Append tool</button>
    <button onClick={() => setCells((current) => current.map((cell) =>
      cell.id === "tool-2" ? { ...cell, entries: [...cell.entries, {
        ...entry("async-result"), text: "Incremental completed tool result",
      }] } : cell,
    ))}>Deliver result</button>
    <button onClick={() => {
      const next = thread === "a" ? "b" : "a";
      setThread(next);
      setCells(cellsForThread(next));
    }}>Switch thread</button>
    <div data-testid="transcript-panel" className={`conversation-panel ${thread.startsWith("pair-") ? "measurement-pair" : ""}`}
      style={{ height: 440, width: "100%" }}>
      <div ref={containerRef} className="conversation-scroll">
        {ready && <ConversationVirtualList
          key={thread}
          cells={cells} conversationKey={thread} containerRef={containerRef}
          focusedItem={null} onOpenLocalFile={() => {}}
          onOpenArtifactUrl={() => {}}
          searchCurrentCellId={null} searchMatchCellIds={new Set()}
        />}
      </div>
    </div>
  </>;
}

document.body.style.minWidth = "0";

// Render-count fixture: a tall list of tool cells scrolled via scrollTop only.
// With the row-memo fix, a scroll-only change (same visible window) must not
// rebuild rows; the counter is bumped inside renderConversationCell.
function RowRenderCountFixture() {
  const containerRef = useRef<HTMLDivElement>(null);
  const [ready, setReady] = useState(false);
  useLayoutEffect(() => setReady(true), []);
  const cells = useMemo(
    () =>
      Array.from({ length: 40 }, (_, index): ConversationCell => ({
        id: `row-${index}`,
        kind: "tool",
        entries: [
          {
            ...entry(`row-${index}`),
            toolDetails: "Synthetic command detail line.\n".repeat(6),
          },
        ],
      })),
    [],
  );
  return (
    <>
      <div
        data-testid="render-count-panel"
        className="conversation-panel"
        style={{ height: 440, width: "100%" }}
      >
        <div ref={containerRef} className="conversation-scroll">
          {ready && (
            <ConversationVirtualList
              cells={cells}
              conversationKey="render-count"
              containerRef={containerRef}
              focusedItem={null}
              onOpenLocalFile={() => {}}
              onOpenArtifactUrl={() => {}}
              searchCurrentCellId={null}
              searchMatchCellIds={new Set()}
            />
          )}
        </div>
      </div>
      <button
        id="reset-row-count"
        onClick={() => {
          (window as unknown as { __morpheusRowRenderCount?: number })
            .__morpheusRowRenderCount = 0;
        }}
      >
        reset row count
      </button>
    </>
  );
}

createRoot(document.getElementById("root")!).render(
  new URLSearchParams(location.search).has("summary") ? (
    <SummaryFixture />
  ) : new URLSearchParams(location.search).has("row-render-count") ? (
    <RowRenderCountFixture />
  ) : new URLSearchParams(location.search).has("alignment") ? (
    <AlignmentFixture />
  ) : new URLSearchParams(location.search).has("fold-child") ? (
    <FoldChildFixture />
  ) : (
    <Harness />
  ),
);
