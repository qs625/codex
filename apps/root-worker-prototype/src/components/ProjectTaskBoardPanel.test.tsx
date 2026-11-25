import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  ProjectTaskBoardPanel,
  TaskDetail,
  projectTaskMessageForCreate,
} from "./ProjectTaskBoardPanel";
import { isChatCompatCwd } from "../lib/chatCompat";
import type { ProjectTask } from "../types";

(globalThis as typeof globalThis & { React: typeof React }).React = React;

// The panel reads snapshots over IPC; with no bridge it renders the loading
// state, which is enough to assert the static header/controls contract.
function renderPanel(overrides: Partial<Parameters<typeof ProjectTaskBoardPanel>[0]> = {}) {
  return renderToStaticMarkup(
    <ProjectTaskBoardPanel
      cwd="/work/project"
      active={false}
      isWidened={false}
      widenHintVisible={false}
      onToggleWiden={() => {}}
      onRequestCreate={() => {}}
      createFormOpen={false}
      onCloseCreate={() => {}}
      onTaskCreated={() => {}}
      onTaskCountChange={() => {}}
      {...overrides}
    />,
  );
}

test("board renders the header, project scope, and both actions", () => {
  const html = renderPanel();
  // Title and scope come from the projectTasks catalog.
  assert.match(html, /Project tasks/);
  assert.match(html, /\/work\/project/);
  assert.match(html, /New task/);
  assert.match(html, /Temporarily widen task board/);
});

test("widen action exposes the restore label and pressed state when widened", () => {
  const html = renderPanel({ isWidened: true, widenHintVisible: true });
  assert.match(html, /Restore task board width/);
  assert.match(html, /aria-pressed="true"/);
  // The widen hint is announced, not color-only.
  assert.match(html, /role="status"/);
});

test("create form renders title and optional description fields", () => {
  const html = renderPanel({ createFormOpen: true });
  assert.match(html, /Task title/);
  assert.match(html, /Description \(optional\)/);
  assert.match(html, /Create task/);
  // Submit is disabled while the required title is empty.
  assert.match(html, /disabled/);
});

test("auto message body has no prefix and no auto marker", () => {
  // SSR does not run effects, so the count effect is covered by the pure
  // helper tests; here we pin the message contract at the component boundary.
  const text = projectTaskMessageForCreate({
    id: "t1",
    title: "Fix login",
    description: "SSO path",
    status: "todo",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1,
    updatedAt: 1,
    progress: [],
  });
  assert.equal(text, "Fix login\n\nSSO path");
  assert.doesNotMatch(text, /新建任务|New task|auto/i);
});

test("a task with a decision prompt renders the warning text, not just color", () => {
  const task: ProjectTask = {
    id: "t1",
    title: "Pick a schema",
    description: "Need to choose",
    status: "doing",
    needsDecision: true,
    decisionPrompt: "Which shape?",
    createdAt: 1_700_000_000_000,
    updatedAt: 1_700_000_000_000,
    progress: [
      { seq: 2, text: "chose option B", author: "agent", at: 1_700_000_100_000 },
      { seq: 1, text: "reviewed options", author: null, at: 1_700_000_050_000 },
    ],
  };
  const html = renderToStaticMarkup(
    <TaskDetail task={task} onBack={() => {}} />,
  );
  // Decision block carries the concrete question as text.
  assert.match(html, /Needs your decision/);
  assert.match(html, /Which shape\?/);
  // Status stays "In progress": a decision is an overlay, not a 4th status.
  assert.match(html, /In progress/);
  // Progress is newest-first.
  assert.ok(html.indexOf("chose option B") < html.indexOf("reviewed options"));
  // Read-only note is present.
  assert.match(html, /read-only/);
});

test("detail view shows an explicit empty-progress message", () => {
  const task: ProjectTask = {
    id: "t2",
    title: "Nothing yet",
    description: "",
    status: "todo",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1_700_000_000_000,
    updatedAt: 1_700_000_000_000,
    progress: [],
  };
  const html = renderToStaticMarkup(<TaskDetail task={task} onBack={() => {}} />);
  assert.match(html, /No progress recorded yet\./);
  assert.match(html, /No description\./);
  // No decision block when the overlay is clear.
  assert.doesNotMatch(html, /Needs your decision/);
});

test("a chat thread (no project cwd) renders the noProject empty state", () => {
  // RightPanel passes null for chat-compat cwds, so the panel must show the
  // dedicated empty state rather than a perpetual "Loading".
  const html = renderPanel({ cwd: null });
  assert.match(html, /No project selected/);
  assert.doesNotMatch(html, /Loading tasks/);
});

test("chat-compat cwd is filtered before reaching the board", () => {
  // The board itself receives null for chat threads; this pins the helper the
  // RightPanel call site uses so the internal chat directory is never a scope.
  assert.equal(
    isChatCompatCwd("/Users/me/.my-codex-root-worker-chat-cwd"),
    true,
  );
  assert.equal(isChatCompatCwd("/Users/me/project"), false);
  const scopeCwd =
    "/Users/me/.my-codex-root-worker-chat-cwd";
  const boardCwd = isChatCompatCwd(scopeCwd) ? null : scopeCwd;
  assert.equal(boardCwd, null);
});

test("RightPanel never passes a chat-compat cwd to the task board", () => {
  // Pin the call site: a regression here would silently scope tasks to the
  // internal chat directory.
  const source = readFileSync(
    new URL("./RightPanel.tsx", import.meta.url),
    "utf8",
  );
  const boardBlock = source.slice(
    source.indexOf("<ProjectTaskBoardPanel"),
    source.indexOf("<ProjectTaskBoardPanel") + 400,
  );
  assert.match(boardBlock, /isChatCompatCwd\(thread\.cwd\)/);
  assert.doesNotMatch(boardBlock, /cwd=\{thread\?\.cwd \?\? null\}/);
});

test("the no-project branch invalidates the refresh gate", () => {
  // Pin the fix for the "A -> chat -> A stuck on Loading" regression: the null
  // branch must reset the gate so returning to the project refetches.
  const source = readFileSync(
    new URL("./ProjectTaskBoardPanel.tsx", import.meta.url),
    "utf8",
  );
  const nullBranch = source.slice(
    source.indexOf("if (!cwd) {"),
    source.indexOf("setHasProject(true);"),
  );
  assert.match(nullBranch, /refreshGateRef\.current\.invalidate\(\)/);
});
