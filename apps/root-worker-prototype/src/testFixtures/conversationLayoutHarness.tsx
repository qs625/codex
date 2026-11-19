import React, { useLayoutEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { ConversationVirtualList } from "../components/ConversationVirtualList";
import type { ConversationCell, ConversationEntry } from "../types";
import "../styles.css";
import { traceClientOutput } from "../lib/clientPerformance";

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
createRoot(document.getElementById("root")!).render(<Harness />);
