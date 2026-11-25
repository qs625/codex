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
      onRequestCreate={() => {}}
      createFormOpen={false}
      onCloseCreate={() => {}}
      onTaskCreated={() => {}}
      onTaskCountChange={() => {}}
      {...overrides}
    />,
  );
}

test("board header keeps the new-task action but no widen action", () => {
  const html = renderPanel();
  // Title and scope come from the projectTasks catalog.
  assert.match(html, /Project tasks/);
  assert.match(html, /\/work\/project/);
  // The header's create entry stays; the temporary widen control is gone.
  assert.match(html, /New task/);
  assert.doesNotMatch(html, /Temporarily widen task board/);
  assert.doesNotMatch(html, /Restore task board width/);
  // No widen toggle (which carried aria-pressed) in the header.
  const headerBlock = html.slice(
    html.indexOf("project-task-header-actions"),
    html.indexOf("</header>"),
  );
  assert.doesNotMatch(headerBlock, /aria-pressed/);
});

test("the uninitialized empty state no longer offers a create button", () => {
  // renderToStaticMarkup with no bridge renders "loading"; drive the empty
  // branch by pinning the source contract: the uninitialized/empty block must
  // not render a create button, while the header still does.
  const source = readFileSync(
    new URL("./ProjectTaskBoardPanel.tsx", import.meta.url),
    "utf8",
  );
  const formStart = source.indexOf("function CreateTaskForm");
  // Anchor on the last empty-state container before the form: that is the
  // uninitialized/empty branch, not the loading or no-project ones.
  const emptyStart = source.lastIndexOf("project-task-empty", formStart);
  const emptyBlock = source.slice(emptyStart, formStart);
  assert.doesNotMatch(emptyBlock, /onRequestCreate/);
  // The empty branch still renders its title/body; only the button is gone.
  assert.match(emptyBlock, /uninitializedTitle/);
  assert.doesNotMatch(emptyBlock, /t\("newTask"\)/);
  // Header still wires the create entry.
  const headerBlock = source.slice(
    source.indexOf("project-task-header-actions"),
    source.indexOf("</header>"),
  );
  assert.match(headerBlock, /onClick=\{onRequestCreate\}/);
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

test("detail view exposes a message composer above the read-only note", () => {
  const task: ProjectTask = {
    id: "t3",
    title: "Refine scope",
    description: "",
    status: "doing",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1,
    updatedAt: 1,
    progress: [],
  };
  const html = renderToStaticMarkup(
    <TaskDetail task={task} onBack={() => {}} onSendTaskMessage={async () => {}} />,
  );
  // The composer is a real form with a labelled textarea and a submit button.
  assert.match(html, /Message the model/);
  assert.match(html, /<textarea/);
  assert.match(html, /Ask or tell the model about this task/);
  assert.match(html, /<button[^>]*type="submit"/);
  // Empty composer: submit starts disabled.
  assert.match(html, /<button[^>]*disabled[^>]*>Send<\/button>/);
  // Composer sits above the read-only note, which now describes messaging.
  assert.ok(html.indexOf("project-task-composer") < html.indexOf("project-task-readonly"));
  assert.match(html, /delivered to the model as a message/);
});

test("read-only note no longer claims the board alone is read-only", () => {
  const task: ProjectTask = {
    id: "t4",
    title: "x",
    description: "",
    status: "todo",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1,
    updatedAt: 1,
    progress: [],
  };
  const html = renderToStaticMarkup(<TaskDetail task={task} onBack={() => {}} />);
  assert.match(html, /board data is read-only/);
  assert.doesNotMatch(html, /This board is read-only\./);
});

test("detail composer ignores Enter that confirms an IME candidate", () => {
  // Pin the convention shared with the main composer (Panels.tsx): Enter during
  // composition must not send, or pinyin/Japanese input would fire early.
  const source = readFileSync(
    new URL("./ProjectTaskBoardPanel.tsx", import.meta.url),
    "utf8",
  );
  assert.match(
    source,
    /onKeyDown=\{\(event\) => \{\s+\/\/[^\n]*\n\s+\/\/[^\n]*\n\s+if \(event\.nativeEvent\.isComposing\) \{\s+return;/,
  );
});

test("RightPanel scopes the task board by agent path, not the dev cwd", () => {
  // Pin the call site: a sub-agent's cwd is its dev checkout, but its board is
  // its parent project. A regression to raw thread.cwd would split the board.
  const source = readFileSync(
    new URL("./RightPanel.tsx", import.meta.url),
    "utf8",
  );
  const boardStart = source.indexOf("<ProjectTaskBoardPanel");
  const boardBlock = source.slice(boardStart, boardStart + 500);
  assert.match(boardBlock, /resolveProjectTaskScope\(thread\.agentPath, thread\.cwd\)/);
});
