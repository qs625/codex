import React, { useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { ConversationVirtualList } from "../components/ConversationVirtualList";
import { buildConversationCells } from "../lib/conversationCompact";
import { recordedFileChangePreview } from "../components/useGitDiffPreviewController";
import type { ConversationEntry } from "../types";
import "../styles.css";

const searchMatches = new Set<string>();
const unexpectedLocalFile = () => { throw new Error("recorded patches must not use local-file opening"); };
const unexpectedUserLink = () => { throw new Error("recorded patches must not open a user link"); };

function patch(id: string, status: string): ConversationEntry {
  return {
    id, turnId: "turn", kind: "tool", author: "Agent", role: "agent",
    text: "", timestamp: "", attachments: [],
    fileChange: { type: "fileChange", id, status, changes: [
      { path: "same.ts", kind: "add", diff: id },
      { path: `${id}-only.ts`, kind: "add", diff: id },
    ] },
  };
}

function tool(id: string): ConversationEntry {
  return {
    id, turnId: "turn", kind: "tool", author: "Agent", role: "agent",
    text: `ran ${id}`, timestamp: "", attachments: [], toolStatus: "completed",
  };
}

function Harness() {
  const container = useRef<HTMLDivElement>(null);
  const [entries, setEntries] = useState(() => [
    tool("before"), patch("first", "completed"), patch("second", "inProgress"),
    patch("third", "failed"), tool("after"),
  ]);
  const cells = useMemo(() => buildConversationCells(entries), [entries]);
  const [revision, setRevision] = useState(0);
  const [opened, setOpened] = useState<object | null>(null);
  return <main>
    <button id="append" onClick={() => setEntries(previous => [...previous, patch("fourth", "completed")])}>Append patch</button>
    <button id="finish" onClick={() => setEntries(previous => previous.map(entry =>
      entry.id === "second" ? { ...entry, fileChange: { ...entry.fileChange!, status: "completed" } } : entry))}>Finish running patch</button>
    <button id="revision" onClick={() => setRevision(value => value + 1)}>Replace callback</button>
    <output id="opened">{JSON.stringify(opened)}</output>
    <div ref={container} className="conversation-scroll" style={{ height: 650, overflow: "auto" }}>
      <ConversationVirtualList
        conversationKey="patch-thread"
        cells={cells}
        containerRef={container}
        focusedItem={null}
        onOpenLocalFile={unexpectedLocalFile}
        onOpenArtifactUrl={unexpectedUserLink}
        onOpenRecordedPatch={(item, index, trigger) => setOpened({
          itemId: item.id, index, revision, connected: trigger.isConnected,
          triggerPath: trigger.dataset.patchFilePath,
          targetId: recordedFileChangePreview("patch-thread", item, index)?.targetId,
        })}
        searchCurrentCellId={null}
        searchMatchCellIds={searchMatches}
      />
    </div>
  </main>;
}

createRoot(document.getElementById("root")!).render(<Harness />);
