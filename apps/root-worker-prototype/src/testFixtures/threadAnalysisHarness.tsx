import React, { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { RightPanel, ScheduleAgendaLayout, SkillLoadBadge } from "../components/RightPanel";
import type { Thread, ThreadGoal } from "../types";
import type { ScheduleAgendaGroup } from "../lib/threadAnalysis";
import "../styles.css";

const noop = () => {};
const desktop: Pick<Window["codexDesktop"], "readGitSnapshot" | "readGitCommitFileDiff" | "readGitFileDiff"> = {
  readGitSnapshot: async (cwd) => ({
    available: true, root: cwd, treeRoot: cwd, branch: null, selectedRef: null,
    refs: [], graph: [], changes: [], error: null,
  }),
  readGitCommitFileDiff: async () => { throw new Error("Git diff is outside this fixture."); },
  readGitFileDiff: async () => { throw new Error("Git diff is outside this fixture."); },
};
Object.assign(window, { codexDesktop: desktop });
const start = Math.floor(Date.now() / 1000) - 3 * 86400;
const base: Thread = {
  id: "fixture-thread", sessionId: "fixture", forkedFromId: null, preview: "", ephemeral: false,
  modelProvider: "fixture", model: "fixture", reasoningEffort: null, createdAt: start, updatedAt: start,
  lifecycleStatus: { type: "final", result: { type: "completed" } }, path: null, cwd: "/tmp",
  cliVersion: "fixture", source: "cli", threadSource: null, agentNickname: null, agentRole: null,
  gitInfo: null, name: null, skills: [], stats: { compactionCount: 25 },
  turns: [{ id: "turn", itemsView: "full", status: "completed", error: null, startedAt: start, completedAt: start, durationMs: 0,
    items: [{ type: "builtinToolCall", id: "schedule", tool: "schedule_subscribe",
      arguments: { schedule: { kind: "every_day_at", time: "01:00", timezone: "Asia/Shanghai" }, label: "Daily cleanup" },
      status: "completed", output: { subscription_id: "schedule-subscription" } }] }],
  contextUsage: {
    totalBytes: 100, budgetUsedPercent: 77.1,
    categories: { compact: 0, skillsMetadata: 10, concreteSkills: 10, toolsMetadata: 20, toolCalls: 20, userMessages: 20, llmMessages: 20, reasoning: 0 },
    loadedSkills: { loadedCount: 2, totalCount: 103, skills: [
      { name: "self-debug", path: "/fixture/self-debug", kind: "implicit", loadCount: 1 },
      { name: "ui-design", path: "/fixture/ui-design", kind: "implicit", loadCount: 1 },
    ] },
  },
};
const goal: ThreadGoal = {
  threadId: base.id, objective: "A long goal objective that remains fully readable while its original actions are available.",
  status: "active", tokenBudget: 50000, tokensUsed: 12000, timeUsedSeconds: 90, createdAt: start, updatedAt: start,
};

declare global {
  interface Window {
    analysisHarness: {
      setScenario: (scenario: "default" | "empty" | "rich" | "long" | "pending") => void;
      setWidth: (width: number) => void;
      setGoalFailure: (failure: boolean) => void;
      snapshot: () => { actions: string[] };
    };
  }
}

function Harness() {
  const [scenario, setScenario] = useState("default");
  const [width, setWidth] = useState(480);
  const [currentGoal, setGoal] = useState<ThreadGoal | null>(null);
  const [failure, setGoalFailure] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [actions, setActions] = useState<string[]>([]);
  useEffect(() => {
    window.analysisHarness = {
      setScenario: (value) => { setScenario(value); setGoal(value === "rich" || value === "pending" ? goal : null); setError(null); },
      setWidth, setGoalFailure, snapshot: () => ({ actions }),
    };
  }, [actions]);
  const thread: Thread = scenario === "empty" ? { ...base, turns: [], contextUsage: null, stats: undefined }
    : scenario === "rich" || scenario === "pending" ? { ...base,
      lifecycleStatus: { type: "active", activeFlags: ["running"] },
      activeCommandItems: [{ type: "commandExecution", id: "command", command: "tail -f /fixture/log", cwd: "/fixture",
        processId: "process", status: "running", aggregatedOutput: "", exitCode: null, durationMs: null }] }
    : base;
  function action(kind: string) {
    setActions((previous) => [...previous, kind]);
    if (failure) { setError("Fixture action failure; retry remains available."); return; }
    setGoal((previous) => kind === "cancel" ? null : previous ? { ...previous, status: kind === "pause" ? "paused" : "active" } : null);
    setError(null);
  }
  const longGroups: ScheduleAgendaGroup[] = [{
    dateKey: "retained", dateLabel: "Unused date heading",
    items: ["2026-12-31T15:30:00Z", "2026-12-31T16:30:00Z"].map((startsAt, index) => ({
      id: `long-${index}`, subscriptionId: "fixture-sub", startsAt, timeLabel: "Original",
      label: "A_very_long_unbroken_event_name_that_must_not_be_ellipsized_and_is_independently_readable",
      rule: "Original complete rule with explicit long metadata; never truncated or used to infer the display timezone.",
    })),
  }];
  return <>
    <style>{`body{margin:0;min-width:0}#root{height:100vh}.fixture-shell{height:100%;max-width:100%;margin:auto;display:flex}.fixture-shell>.right-panel{width:100%;height:100%;flex:1;min-width:0}.fixture-shell .panel-rail{display:none}`}</style>
    <div className="fixture-shell" style={{ width }}>
      {scenario === "long" ? <div className="context-usage-panel" style={{ width: "100%" }}>
        <div className="context-skill-row"><div className="context-skill-copy"><strong>A_very_long_unbroken_skill_name_which_must_remain_readable</strong></div><SkillLoadBadge skill={{ kind: "implicit", loadCount: 1000000 }} /></div>
        <div className="context-skill-row"><strong>Missing count</strong><SkillLoadBadge skill={{ kind: "explicit" }} /></div>
        <ScheduleAgendaLayout groups={longGroups} collapsed={false} onToggleCollapsed={noop} locale="en-US" timeZone="Asia/Shanghai" />
      </div> : <RightPanel activeView="skills" isCollapsed={false} availableSkillCount={103} availableWorkflows={[]}
        fileTreeEntriesByPath={{}} fileTreeErrorsByPath={{}} fileTreeLoadingPath={null} expandedTreeDirectories={[]}
        onNavigateToSymbol={noop} onOpenPreviewExternally={noop} onOpenPreviewInBrowser={noop} onOpenTreeFile={noop}
        onPreviewUpdated={noop} onSetActiveView={noop} onSetCollapsed={noop} onSetFilePanelView={noop} onToggleTreeDirectory={noop}
        onFocusCommandMonitor={(monitor) => setActions((old) => [...old, `terminal:${monitor.id}`])}
        onCancelGoal={() => action("cancel")} onPauseGoal={() => action("pause")} onResumeGoal={() => action("resume")}
        goal={currentGoal} goalAction={scenario === "pending" ? "pause" : null} goalActionError={error}
        planUpdate={scenario === "empty" ? null : { threadId: base.id, turnId: "turn", explanation: null,
          plan: [{ step: "Keep every plan step readable without changing its status or ownership.", status: "inProgress" },
            { step: "Review and verify the implementation.", status: "pending" }] }}
        runtimeRestartProgress={scenario === "rich" ? { status: "failed", requestId: "fixture-restart", stage: "failed",
          stageLabel: "Failed", message: "Fixture restart failure", reason: "Original retry feedback remains visible.",
          activationId: null, releaseId: null, updatedAtMs: Date.now() } : null}
        preview={null} previewError={null} previewLoading={false} previewRootId={null} thread={thread} todoItems={[]} />}
    </div>
  </>;
}
createRoot(document.getElementById("root")!).render(<Harness />);
