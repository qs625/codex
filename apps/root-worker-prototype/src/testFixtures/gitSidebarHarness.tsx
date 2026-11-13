import React, { useState } from "react";
import { createRoot } from "react-dom/client";
import { GitChangeGroup, RightPanel } from "../components/RightPanel";
import type { GitChange, GitSnapshot } from "../lib/gitPanelView";
import type { RightPanelView, Thread } from "../types";
import { localeStore } from "../i18n";
import "../styles.css";

localeStore.setPreference("zh-CN");
const changes: GitChange[] = Array.from({ length: 74 }, (_, index) => ({
  path: index === 0 ? ".morpheus/memory/pm-progress.md" : index === 1
    ? ".morpheus/memory/user-preferences.md"
    : `.morpheus/design/command-event/very-long-directory-name/baseline-workspace-with-long-file-name-${index}.png`,
  originalPath: null,
  stagedStatus: null,
  unstagedStatus: index < 2 ? "M" : "?",
  staged: false,
  unstaged: true,
}));
let mixedSnapshot = false;
let holdReads = false;
let reads = 0;
const pending: Array<() => void> = [];
const snapshots = (cwd: string): GitSnapshot => ({
  available: true, root: cwd, treeRoot: cwd, branch: "main", selectedRef: null,
  refs: [], graph: [], error: null,
  changes: cwd === "/fixture-b" ? changes.slice(0, 3) : changes.map((change, index) =>
    mixedSnapshot && index < 4 ? {
      ...change, staged: true, stagedStatus: "M",
      originalPath: index === 0 ? ".morpheus/memory/old-progress.md" : null,
    } : change),
});
const desktop: Pick<Window["codexDesktop"], "readGitSnapshot" | "readGitCommitFiles" | "readGitFileDiff" | "readGitCommitFileDiff"> = {
  readGitSnapshot: (cwd: string) => {
    reads++;
    const snapshot = snapshots(cwd);
    return holdReads ? new Promise<GitSnapshot>(resolve => pending.push(() => resolve(snapshot)))
      : Promise.resolve(snapshot);
  },
  readGitCommitFiles: async () => ({ available: true, files: [], error: null }),
  readGitFileDiff: async (cwd, options) => ({
    available: true, root: cwd, path: options.path, originalPath: options.originalPath ?? null,
    staged: options.staged ?? false, status: "M", language: "diff",
    oldLabel: options.path, newLabel: options.path, oldContent: "old\n", newContent: "new\n",
    unifiedDiff: "@@ -1 +1 @@\n-old\n+new", binary: false, error: null,
  }),
  readGitCommitFileDiff: async () => { throw new Error("No commit read expected"); },
};
Object.assign(window, { codexDesktop: desktop });
const thread: Thread = {
  id: "fixture-thread", sessionId: "fixture-session", forkedFromId: null, preview: "",
  ephemeral: false, modelProvider: "openai", model: "fixture", reasoningEffort: null,
  createdAt: 1, updatedAt: 1, lifecycleStatus: { type: "final", result: { type: "completed" } }, path: null,
  cwd: "/fixture-a", cliVersion: "fixture", source: "cli", threadSource: null,
  agentNickname: null, agentRole: null, gitInfo: null, name: null, skills: [], turns: [],
};

function Harness() {
  const [mixed, setMixed] = useState(false);
  const [collapsed, setCollapsed] = useState({ staged: false, unstaged: false });
  const [opened, setOpened] = useState("");
  const [full, setFull] = useState(false);
  const [active, setActive] = useState<RightPanelView>("skills");
  const [cwd, setCwd] = useState("/fixture-a");
  const [narrow, setNarrow] = useState(false);
  const [readInfo, setReadInfo] = useState("");
  return <>
    <style>{`body{margin:0;min-width:0;background:white}.fixture-controls{padding:12px;font:13px system-ui;display:flex;gap:8px;flex-wrap:wrap}.fixture-git{width:320px;height:260px;margin:12px;border:1px solid #ccc}.fixture-git .git-changes-section{flex:1;max-height:none;min-height:0}.fixture-full{height:540px;margin:12px;display:flex}.fixture-full>.right-panel{display:flex;flex:1;flex-direction:column}`}</style>
    <div className="fixture-controls">
      <button onClick={() => { mixedSnapshot = !mixed; setMixed(!mixed); }}>切换空/非空暂存</button>
      <button onClick={() => setFull(value => !value)}>完整/紧凑面板</button>
      <button onClick={() => setNarrow(value => !value)}>窄宽</button>
      <button onClick={() => setCwd(value => value === "/fixture-a" ? "/fixture-b" : "/fixture-a")}>切换仓库</button>
      <button onClick={() => { holdReads = !holdReads; setReadInfo(`hold:${holdReads}`); }}>延迟读取</button>
      <button onClick={() => pending.shift()?.()}>完成最旧读取</button>
      <button onClick={() => pending.pop()?.()}>完成最新读取</button>
      <button onClick={() => setReadInfo(`reads:${reads};pending:${pending.length}`)}>读取次数</button>
      <output>{readInfo}</output>
      <output>{opened}</output>
    </div>
    {full ? <div className="fixture-full" style={{ width: narrow ? 270 : 360 }}>
      <RightPanel activeView={active} availableSkillCount={0} availableWorkflows={[]} isCollapsed={false}
        expandedTreeDirectories={[]} filePanelView="preview" fileTreeEntriesByPath={{}}
        fileTreeErrorsByPath={{}} fileTreeLoadingPath={null} onNavigateToSymbol={() => {}}
        onOpenPreviewExternally={() => {}} onOpenPreviewInBrowser={() => {}} onOpenTreeFile={() => {}}
        onPreviewUpdated={() => {}} previewRootId="fixture" onSetActiveView={setActive}
        onSetCollapsed={() => {}} onSetFilePanelView={() => {}} onToggleTreeDirectory={() => {}}
        onCancelGoal={() => {}} onPauseGoal={() => {}} onResumeGoal={() => {}}
        planUpdate={null} goal={null} goalAction={null} goalActionError={null}
        preview={null} previewError={null} previewLoading={false} skills={[]} thread={{ ...thread, cwd }} todoItems={[]}
      />
    </div> : <div className="git-panel fixture-git" style={{ width: narrow ? 230 : 320 }}>
      <section className="git-section git-changes-section">
        <div className="git-section-header">Git 更改</div>
        <div className="git-changes-list drag-scroll-region">
          <GitChangeGroup changes={mixed ? changes.slice(0, 4).map(change => ({ ...change, staged: true, stagedStatus: "M" })) : []} collapsed={collapsed.staged} mode="staged" title="已暂存更改" onToggle={() => setCollapsed(value => ({ ...value, staged: !value.staged }))} onOpenDiff={(change, mode) => setOpened(`${mode}:${change.path}`)} />
          <GitChangeGroup changes={changes} collapsed={collapsed.unstaged} mode="unstaged" title="更改" onToggle={() => setCollapsed(value => ({ ...value, unstaged: !value.unstaged }))} onOpenDiff={(change, mode) => setOpened(`${mode}:${change.path}`)} />
        </div>
      </section>
    </div>}
  </>;
}
createRoot(document.getElementById("root")!).render(<Harness />);
