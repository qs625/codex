import React, { useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { ConversationVirtualList } from "../components/ConversationVirtualList";
import { GitDiffPreviewPanel } from "../components/RightPanel";
import { recordedFileChangePreview, type GitDiffPreviewState } from "../components/useGitDiffPreviewController";
import type { OpenRecordedPatch } from "../components/FileChangeRow";
import { buildConversationCells } from "../lib/conversationCompact";
import { upsertWorkspaceTab, type WorkspaceObjectTab } from "../lib/workspaceTabs";
import { localeStore } from "../i18n";
import type { ConversationEntry } from "../types";
import type { RecordedFileChange } from "../lib/recordedFileChange";
import { restoreRecordedPatchOrigin } from "../lib/recordedPatchReturn";
import "../styles.css";

localeStore.setPreference("en");
Object.assign(window, { codexDesktop: {
  readGitFileDiff: () => { throw new Error("No worktree reads permitted"); },
  readGitCommitFileDiff: () => { throw new Error("No commit reads permitted"); },
} });
const files: RecordedFileChange["changes"] = [
  { kind: "update", path: "src/checkpoint.ts", diff: "@@ -1,3 +1,4 @@\n export function checkpoint() {\n-  return false;\n+  const saved = true;\n+  return saved;\n }\n" },
  { kind: "add", path: "README.md", diff: "Guide\nStart here.\n" },
  { kind: "delete", path: "obsolete.txt", diff: "old\nline\n" },
  { kind: "update", path: "src/features/checkpoint/legacy/old-checkpoint-handler.ts", move_path: "src/features/checkpoint/implementation/new-checkpoint-handler.ts", diff: "@@ -1 +1 @@\n-export const name = 'old';\n+export const name = 'new';\n\n\nMoved to: src/features/checkpoint/implementation/new-checkpoint-handler.ts" },
];
const gitFixture: NonNullable<GitDiffPreviewState["diff"]> = {
  available: true, binary: false, root: "/fixture", path: "src/checkpoint.ts",
  originalPath: null, staged: false, status: "M", language: "typescript",
  oldLabel: "old", newLabel: "new", error: null,
  oldContent: "export function checkpoint() {\n  return false;\n}\n",
  newContent: "export function checkpoint() {\n  const saved = true;\n  return saved;\n}\n",
  unifiedDiff: `diff --git a/src/checkpoint.ts b/src/checkpoint.ts\nindex 111..222 100644\n--- a/src/checkpoint.ts\n+++ b/src/checkpoint.ts\n${files[0].diff}`,
};
const multiHunk = "@@ -10,2 +10,3 @@ first recorded range\n same\n-old\n+new\n+more\n@@ -50 +51 @@ second recorded range\n-last\n+final\n\\ No newline at end of file\n";
function Harness() {
  const [status, setStatus] = useState("completed");
  const [mode, setMode] = useState("normal");
  const [reload, setReload] = useState(0);
  const [tabs, setTabs] = useState<WorkspaceObjectTab[]>([]);
  const [active, setActive] = useState("conversation");
  const [diff, setDiff] = useState<GitDiffPreviewState | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const origin = useRef<{ scrollTop: number; trigger: HTMLElement; itemId: string; path: string; index: number } | null>(null);
  const item: RecordedFileChange = { type: "fileChange", id: "recorded-patch", status, changes: mode === "no-files" ? [] : files.map((file, index) => {
    if (index === 0 && mode === "multi-hunk") return { ...file, diff: multiHunk };
    if (index === 0 && mode === "long-lines") return { ...file, diff: `@@ -100 +100 @@\n-${"old text ".repeat(60)}\n+${"new text ".repeat(60)}\n` };
    if (index === 0 && mode === "malformed") return { ...file, diff: "@@ -1,5 +1 @@\n-old\n+new" };
    if (index === 3 && mode === "rename-only") return { ...file, diff: `\n\nMoved to: ${file.move_path}` };
    return index !== 1 ? file : mode === "missing" ? { ...file, diff: undefined } : mode === "empty" ? { ...file, diff: "" } : file;
  }) };
  const entry = (id: string, text: string): ConversationEntry => ({ id, kind: "message", role: "agent", author: "Assistant", text, timestamp: "", attachments: [] });
  const entries: ConversationEntry[] = [
    entry("before", "Before patch: ordinary message stays visible."),
    { ...entry(item.id, "apply_patch"), kind: "tool", fileChange: item },
    { ...entry("second-patch", "apply_patch"), kind: "tool", fileChange: { ...item, id: "second-patch", changes: files.slice(0, 1) } },
    entry("after", "After patch: ordinary message stays visible."),
  ];
  const open: OpenRecordedPatch = (record, index, trigger) => {
    const state = recordedFileChangePreview("fixture-thread", record, index);
    if (!state) return;
    origin.current = { scrollTop: scrollRef.current?.scrollTop ?? 0, trigger, itemId: record.id, path: record.changes[index].path, index };
    const tab: WorkspaceObjectTab = { id: `diff:${state.targetId}`, kind: "diff", title: state.title!, gitDiffTargetId: state.targetId };
    setTabs(current => upsertWorkspaceTab(current, tab));
    setDiff(state); setActive(tab.id);
  };
  function back() {
    setActive("conversation");
    requestAnimationFrame(() => {
      if (scrollRef.current && origin.current) restoreRecordedPatchOrigin({
        ...origin.current, container: scrollRef.current, onDone: () => { origin.current = null; },
      });
    });
  }
  return <>
    <style>{`body{min-width:0;margin:0;background:white}.fixture-controls{display:flex;gap:6px;flex-wrap:wrap;font-size:12px}.fixture-scroll{height:720px;overflow:auto;position:relative}.fixture-shell{width:min(760px,100%);margin:auto}.fixture-shell .tool-row{grid-template-columns:0 minmax(0,1fr);gap:0}.fixture-shell .message-row{grid-template-columns:0 minmax(0,1fr);gap:0}.fixture-shell .conversation-leading-column{display:none}.fixture-diff{height:650px}.fixture-shell .tool-v3-header{min-width:0}`}</style>
    <div className="fixture-shell">
      <p>Source fixture · recorded data only · no disk/Git access</p>
      <div className="fixture-controls">
        <select aria-label="Patch status" value={status} onChange={e => setStatus(e.target.value)}>{["inProgress", "completed", "failed", "declined", "unknown"].map(s => <option key={s}>{s}</option>)}</select>
        <select aria-label="Record mode" value={mode} onChange={e => setMode(e.target.value)}>{["normal", "missing", "empty", "no-files", "multi-hunk", "long-lines", "malformed", "rename-only"].map(s => <option key={s}>{s}</option>)}</select>
        <button onClick={() => { setDiff({ loading: false, error: null, diff: gitFixture }); setActive("git-full"); }}>Git old/new fixture</button>
        <button onClick={() => { setDiff({ loading: false, error: null, diff: { ...gitFixture, available: false, oldContent: "", newContent: "" } }); setActive("git-patch"); }}>Git patch-only fixture</button>
        <button onClick={() => setReload(value => value + 1)}>History reload</button>
        <button role="tab" onClick={back}>Conversation</button>
        {tabs.map(tab => <button key={tab.id} onClick={() => setActive(tab.id)}>{tab.title}</button>)}
        <output aria-label="Diff tab count">{tabs.length}</output>
      </div>
      <div hidden={active !== "conversation"} ref={scrollRef} className="fixture-scroll" tabIndex={-1}>
        <ConversationVirtualList key={reload} cells={buildConversationCells(entries)} containerRef={scrollRef} conversationKey="fixture-thread" focusedItem={null} onOpenLocalFile={() => { throw new Error("No file reads"); }} onOpenArtifactUrl={() => {}} searchCurrentCellId={null} searchMatchCellIds={new Set()} onOpenRecordedPatch={open} />
      </div>
      {active !== "conversation" ? <div className="fixture-diff preview-panel diff-panel-workspace"><GitDiffPreviewPanel diff={diff?.diff ?? null} error={diff?.error ?? null} loading={false} /></div> : null}
    </div>
  </>;
}
createRoot(document.getElementById("root")!).render(<Harness />);
