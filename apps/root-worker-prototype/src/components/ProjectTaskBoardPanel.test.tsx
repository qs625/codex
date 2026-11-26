import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  ProjectTaskCard,
  ProjectTaskBoardPanel,
  ProjectTaskListView,
  TaskDetail,
  projectTaskMessageForCreate,
} from "./ProjectTaskBoardPanel";
import { isChatCompatCwd } from "../lib/chatCompat";
import {
  clampProjectTaskTab,
  initialProjectTaskListSelection,
  PROJECT_TASK_LIST_PAGE_SIZE,
  projectTaskListPage,
  projectTaskListTab,
  projectTaskStatusCounts,
  reduceProjectTaskListSelection,
  resolveProjectTaskTab,
} from "../lib/projectTaskList";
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
  // The detail head shows the current agent from the latest progress author.
  assert.match(html, /Current agent/);
  assert.match(html, /agent/);
});

test("detail view with no progress shows no body copy and an unassigned agent", () => {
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
  assert.match(html, /No description\./);
  // Explanatory "no progress" copy was removed; the unassigned placeholder
  // stands in for a missing agent.
  assert.doesNotMatch(html, /No progress recorded yet\./);
  assert.match(html, /Unassigned/);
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

test("a create form opened in a project thread is not shown after switching to chat", () => {
  // Without the project gate the form survives the switch and its submit can
  // only fail with "No project selected." — the dead control this task fixes.
  const html = renderPanel({ cwd: null, createFormOpen: true });
  assert.doesNotMatch(html, /Task title/);
  assert.doesNotMatch(html, /Create task/);
  // The header action stays disabled rather than becoming a dead entry point.
  assert.match(html, /project-task-new-task[^>]*disabled/);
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
  // The scope is computed once and shared by the board and the analysis list.
  const scopeAssignment = source.slice(
    source.indexOf("const threadProjectTaskCwd ="),
    source.indexOf("const threadProjectTaskCwd =") + 300,
  );
  assert.match(scopeAssignment, /isChatCompatCwd\(thread\.cwd\)/);
  const boardBlock = source.slice(
    source.indexOf("<ProjectTaskBoardPanel"),
    source.indexOf("<ProjectTaskBoardPanel") + 300,
  );
  assert.match(boardBlock, /cwd=\{threadProjectTaskCwd\}/);
  assert.doesNotMatch(boardBlock, /cwd=\{thread\?\.cwd \?\? null\}/);
});

test("the no-project branch invalidates the refresh gate", () => {
  // Pin the fix for the "A -> chat -> A stuck on Loading" regression: the null
  // branch must reset the gate so returning to the project refetches.
  // The fetch/gate logic now lives in the shared snapshot hook.
  const source = readFileSync(
    new URL("./useProjectTaskSnapshot.ts", import.meta.url),
    "utf8",
  );
  const nullBranch = source.slice(
    source.indexOf("if (!cwd) {"),
    source.indexOf("setHasProject(true);"),
  );
  assert.match(nullBranch, /refreshGateRef\.current\.invalidate\(\)/);
});

test("detail view exposes a message composer", () => {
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
  // The explanatory read-only note is gone.
  assert.doesNotMatch(html, /project-task-readonly/);
  assert.doesNotMatch(html, /read-only/i);
});

test("explanatory copy is removed from the detail view", () => {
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
  // No explanatory read-only paragraph and no "no progress" body copy.
  assert.doesNotMatch(html, /read-only/i);
  assert.doesNotMatch(html, /No progress recorded yet\./);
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
  const scopeAssignment = source.slice(
    source.indexOf("const threadProjectTaskCwd ="),
    source.indexOf("const threadProjectTaskCwd =") + 300,
  );
  assert.match(
    scopeAssignment,
    /resolveProjectTaskScope\(thread\.agentPath, thread\.cwd\)/,
  );
});

test("header scope shows only the project path, no authority copy", () => {
  const html = renderPanel();
  const headerBlock = html.slice(html.indexOf("project-task-scope"), html.indexOf("</header>"));
  assert.match(headerBlock, /\/work\/project/);
  // The "client-owned store · live snapshot" explanatory suffix is gone.
  assert.doesNotMatch(html, /Client-owned store/);
  assert.doesNotMatch(html, /live snapshot/);
});

test("detail badge carries a decorative status glyph and the current agent", () => {
  const task: ProjectTask = {
    id: "t-glyph",
    title: "Working",
    description: "",
    status: "doing",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1,
    updatedAt: 1,
    progress: [{ seq: 1, text: "started", author: "owner_dev", at: 1 }],
  };
  const html = renderToStaticMarkup(<TaskDetail task={task} onBack={() => {}} />);
  // Glyph is decorative and the label still carries the meaning.
  assert.match(html, /aria-hidden="true"[^>]*class="project-task-status-glyph"|class="project-task-status-glyph"[^>]*aria-hidden="true"/);
  assert.match(html, /◐/);
  assert.match(html, /In progress/);
  assert.match(html, /owner_dev/);
});

function makeTask(overrides: Partial<ProjectTask> = {}): ProjectTask {
  return {
    id: "t",
    title: "Title",
    description: "",
    status: "todo",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1,
    updatedAt: 1,
    progress: [],
    ...overrides,
  };
}

function renderCard(task: ProjectTask) {
  return renderToStaticMarkup(<ProjectTaskCard task={task} onSelect={() => {}} />);
}

// The rendered assignee block, for comparing two cards' identity markup
// without depending on source-text offsets.
function actorBlock(html: string) {
  const start = html.indexOf("project-task-card-actor");
  const end = html.indexOf("project-task-card-title");
  assert.ok(start >= 0 && end > start, "card must render an actor block before its title");
  return html.slice(start, end);
}

/**
 * Flattens a stylesheet into `{ selector, body }` pairs by brace matching.
 *
 * Tests must not filter rules by selector prefix: a rule written as
 * `.project-task-column .project-task-card {…}` starts with the column, so a
 * prefix filter would drop exactly the ancestor-dependency case being checked
 * and the assertion would pass vacuously. Rules nested in a grouping at-rule
 * (`@media`/`@container`/`@supports`/`@layer`/…) are flattened too, so a
 * conditionally scoped card rule cannot slip past the check. Statement
 * at-rules such as `@keyframes` are skipped: their `0%`/`from` selectors are
 * not class rules.
 */
function parseCssRules(
  css: string,
  rules: { selector: string; body: string }[] = [],
) {
  // Comments would otherwise be glued onto the next selector's prelude. This
  // assumes no `content`/`url()` string contains a comment delimiter, which
  // holds for this stylesheet.
  css = css.replace(/\/\*[\s\S]*?\*\//g, "");
  let index = 0;
  while (index < css.length) {
    const open = css.indexOf("{", index);
    if (open < 0) break;
    // A statement at-rule (`@layer base, components;`) has no block of its own,
    // so the text before the next `{` starts with it. Drop everything up to the
    // last `;` or that at-rule would swallow the rule that follows it.
    let selector = css.slice(index, open);
    const lastSemicolon = selector.lastIndexOf(";");
    if (lastSemicolon >= 0) selector = selector.slice(lastSemicolon + 1);
    selector = selector.trim();
    let depth = 1;
    let cursor = open + 1;
    while (cursor < css.length && depth > 0) {
      const char = css[cursor];
      if (char === "{") depth += 1;
      else if (char === "}") depth -= 1;
      cursor += 1;
    }
    const body = css.slice(open + 1, cursor - 1);
    const atRule = selector.startsWith("@")
      ? selector.slice(1).split(/[\s(]/)[0]?.toLowerCase()
      : undefined;
    if (atRule && GROUPING_AT_RULES.has(atRule)) {
      parseCssRules(body, rules);
    } else if (selector && !selector.startsWith("@")) {
      rules.push({ selector, body });
    }
    index = cursor;
  }
  return rules;
}

// At-rules whose body holds nested style rules. Anything else (`@keyframes`,
// `@font-face`, `@property`, …) contains declarations or keyframe selectors.
const GROUPING_AT_RULES = new Set([
  "media",
  "container",
  "supports",
  "layer",
  "scope",
  "document",
  "starting-style",
]);

/**
 * Every class the card can actually render, read back out of real markup
 * instead of being hand-copied: a hand-written list silently drifts from the
 * component, which is exactly how `.project-task-decision-flag` went unchecked.
 * Two renders cover every branch: an assigned card carrying a description and
 * a decision prompt, and an unassigned card (the `unassigned` avatar/name
 * variants).
 */
const CARD_CLASS_NAMES = (() => {
  const assigned = renderCard(
    makeTask({
      status: "doing",
      description: "a description",
      needsDecision: true,
      decisionPrompt: "pick one",
      progress: [{ seq: 1, text: "started", author: "owner_dev_3", at: 1 }],
    }),
  );
  const unassigned = renderCard(makeTask({ progress: [] }));
  const names = new Set<string>();
  for (const match of [...assigned.matchAll(/class="([^"]*)"/g), ...unassigned.matchAll(/class="([^"]*)"/g)]) {
    for (const name of match[1].split(/\s+/)) {
      // Only the card's own namespace: a bare `unassigned` token would match
      // unrelated rules elsewhere in the stylesheet.
      if (name.startsWith("project-task")) names.add(name);
    }
  }
  return [...names];
})();

function ruleTouchesCard(selector: string) {
  return CARD_CLASS_NAMES.some((name) =>
    // Class-name boundary, so `.project-task-card` does not match a longer
    // name that merely starts with it (`.project-task-cardinal`).
    new RegExp(`\\.${name}(?![\\w-])`).test(selector),
  );
}

test("chat thread with no project disables the header create button", () => {
  const html = renderPanel({ cwd: null });
  const headerBlock = html.slice(
    html.indexOf("project-task-header-actions"),
    html.indexOf("</header>"),
  );
  // The dead control must be disabled so it can no longer open a form that
  // fails with "No project selected."
  assert.match(headerBlock, /<button[^>]*disabled[^>]*>/);
  assert.match(headerBlock, /aria-label="New task"/);
  assert.match(headerBlock, /project-task-new-task-label[^>]*>New task</);
});

test("project thread keeps the header create button enabled", () => {
  const html = renderPanel({ cwd: "/work/project" });
  const headerBlock = html.slice(
    html.indexOf("project-task-header-actions"),
    html.indexOf("</header>"),
  );
  assert.match(headerBlock, /project-task-new-task-label[^>]*>New task</);
  assert.doesNotMatch(headerBlock, /<button[^>]*disabled/);
});

test("detail timeline is newest-first, carries actor and time, and marks the latest node", () => {
  const task = makeTask({
    status: "doing",
    progress: [
      { seq: 1, text: "first", author: "owner_dev", at: 1_700_000_000_000 },
      { seq: 3, text: "third", author: "reviewer", at: 1_700_000_300_000 },
      { seq: 2, text: "second", author: "PM", at: 1_700_000_100_000 },
    ],
  });
  const html = renderToStaticMarkup(<TaskDetail task={task} onBack={() => {}} />);
  assert.match(html, /class="project-task-timeline"/);
  // Newest seq first, independent of array order.
  assert.ok(html.indexOf("third") < html.indexOf("second"));
  assert.ok(html.indexOf("second") < html.indexOf("first"));
  // Every entry shows its actor and a time.
  assert.match(html, /reviewer/);
  assert.match(html, /owner_dev/);
  assert.match(html, /<time>/);
  // The latest node is the accented one.
  const firstNode = html.slice(html.indexOf("project-task-timeline-node"));
  assert.match(firstNode, /project-task-timeline-node latest/);
});

test("detail timeline with a single entry draws no dangling connector", () => {
  const task = makeTask({
    progress: [{ seq: 1, text: "only", author: "owner_dev", at: 1 }],
  });
  const html = renderToStaticMarkup(<TaskDetail task={task} onBack={() => {}} />);
  assert.match(html, /class="project-task-timeline"/);
  // A single <li> is both first and last; CSS suppresses the connector via
  // :last-child, which the source must guarantee by rendering one li.
  const listItems = html.match(/<li>/g) ?? [];
  assert.equal(listItems.length, 1);
});

test("detail timeline with no progress shows only the empty copy, no list", () => {
  const html = renderToStaticMarkup(
    <TaskDetail task={makeTask({ progress: [] })} onBack={() => {}} />,
  );
  assert.match(html, /project-task-timeline-empty/);
  assert.match(html, /No progress yet\./);
  assert.doesNotMatch(html, /class="project-task-timeline"/);
});

test("done card shows the completed label instead of an actor", () => {
  const task = makeTask({
    status: "done",
    progress: [{ seq: 1, text: "finished", author: "owner_dev", at: 1 }],
  });
  const html = renderToStaticMarkup(<TaskDetail task={task} onBack={() => {}} />);
  assert.match(html, /Done/);
});

test("detail shows the current agent label, full path, and an unassigned placeholder", () => {
  const withPath = renderToStaticMarkup(
    <TaskDetail
      task={makeTask({
        status: "doing",
        progress: [
          {
            seq: 1,
            text: "x",
            author: "/self/owner_dev/reviewer",
            at: 1,
          },
        ],
      })}
      onBack={() => {}}
    />,
  );
  assert.match(withPath, /project-task-agent-path[^>]*>\/self\/owner_dev\/reviewer/);
  assert.match(withPath, /Current agent/);

  const unassigned = renderToStaticMarkup(
    <TaskDetail task={makeTask()} onBack={() => {}} />,
  );
  assert.match(unassigned, /project-task-agent-unassigned/);
  assert.match(unassigned, /Unassigned/);
});

test("history free-text author (PM) renders verbatim", () => {
  const html = renderToStaticMarkup(
    <TaskDetail
      task={makeTask({
        progress: [{ seq: 1, text: "created", author: "PM", at: 1 }],
      })}
      onBack={() => {}}
    />,
  );
  assert.match(html, /project-task-timeline-actor[^>]*>PM/);
});

test("detail title and description render restricted Markdown without HTML, images, or task boxes", () => {
  const html = renderToStaticMarkup(
    <TaskDetail
      task={makeTask({
        title: "**Bold** and `code`",
        description: [
          "[unsafe](javascript:alert(1))",
          "",
          "**bold** *italic* ~~gone~~ `inline`",
          "",
          "- one",
          "- two",
          "",
          "> quoted",
          "",
          "```ts",
          "const x = 1;",
          "```",
          "",
          "| A | B |",
          "| - | - |",
          "| 1 | 2 |",
          "",
          "[link](https://example.test)",
          "",
          "![alt text only](https://example.test/x.png)",
          "",
          "<script>alert(1)</script>",
          "",
          "- [ ] unchecked task",
        ].join("\n"),
      })}
      onBack={() => {}}
    />,
  );
  assert.match(html, /<strong>bold<\/strong>/);
  assert.match(html, /<em>italic<\/em>/);
  assert.match(html, /<del>gone<\/del>/);
  assert.match(html, /<code>inline<\/code>/);
  assert.match(html, /<ul>/);
  assert.match(html, /<blockquote>/);
  assert.match(html, /<table>/);
  assert.match(html, /markdown-code-block/);
  // Title Markdown is rendered too: no raw ** or backticks leak through.
  assert.match(html, /<strong>Bold<\/strong>/);
  // No HTML execution, no image loading, no interactive task list.
  assert.doesNotMatch(html, /<script/);
  assert.doesNotMatch(html, /<img/);
  assert.match(html, /alt text only/);
  assert.doesNotMatch(html, /<input[^>]*type="checkbox"/);
  // Links keep working (the design defers to MarkdownContent's open rules)...
  assert.match(html, /<a[^>]*href="https:\/\/example\.test"/);
  // ...while a stripped protocol must not leave a navigable href behind.
  assert.doesNotMatch(html, /href=""/);
  // ...and raw HTML is shown as escaped text rather than silently dropped.
  assert.match(html, /&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
  // Inline mode must not nest block elements inside the <h3>.
  const titleHtml = /<h3>(.*?)<\/h3>/s.exec(html)?.[1] ?? "";
  assert.doesNotMatch(titleHtml, /<(div|p|h[1-6]|ul|ol|li|blockquote|table)\b/);
});

function relativeLuminance(hex: string) {
  const value = hex.replace("#", "");
  const channels = [0, 2, 4].map((offset) => {
    const raw = parseInt(value.slice(offset, offset + 2), 16) / 255;
    return raw <= 0.03928 ? raw / 12.92 : ((raw + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
}

function contrastRatio(foreground: string, background: string) {
  const a = relativeLuminance(foreground);
  const b = relativeLuminance(background);
  const [light, dark] = a > b ? [a, b] : [b, a];
  return (light + 0.05) / (dark + 0.05);
}

test("status colour tokens match the design pairs and clear 4.5:1 in both themes", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  const token = (name: string) => {
    const match = css.match(new RegExp(`--${name}:\\s*(#[0-9a-fA-F]{6})`));
    assert.ok(match, `missing token --${name}`);
    return match[1].toLowerCase();
  };
  const pairs = [
    { name: "todo", ratio: 6.99 },
    { name: "doing", ratio: 6.07 },
    { name: "done", ratio: 5.73 },
    { name: "decision", ratio: 5.59 },
  ];
  for (const { name, ratio } of pairs) {
    const light = contrastRatio(token(`ptb-${name}-fg`), token(`ptb-${name}-bg`));
    // Values come straight from the design table, so the ratio must match it.
    assert.ok(
      Math.abs(light - ratio) < 0.06,
      `${name} light ratio ${light.toFixed(2)} != ${ratio}`,
    );
    const dark = contrastRatio(
      token(`ptb-${name}-fg-dark`),
      token(`ptb-${name}-bg-dark`),
    );
    assert.ok(dark >= 4.5, `${name} dark ratio ${dark.toFixed(2)} < 4.5`);
  }
  // Decision amber must be a distinct token from the doing blue.
  assert.notEqual(token("ptb-decision-fg"), token("ptb-doing-fg"));
});

test("timeline geometry matches the spec (10px node, 1px connector, 13px gap)", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  const timeline = css.slice(
    css.indexOf(".project-task-timeline {"),
    css.indexOf(".project-task-meta"),
  );
  assert.match(timeline, /gap:\s*13px/);
  assert.match(timeline, /\.project-task-timeline-node[\s\S]*?width:\s*10px[\s\S]*?height:\s*10px/);
  assert.match(timeline, /\.project-task-timeline li::before[\s\S]*?width:\s*1px/);
  assert.match(timeline, /li:last-child::before\s*\{\s*display:\s*none/);
  // The newest entry draws no line above its node.
  assert.match(timeline, /li:first-child::before\s*\{\s*top:\s*14px/);
  // The connector must reach the next node (node top = 4px), not stop short.
  assert.match(timeline, /li::before[\s\S]*?bottom:\s*calc\(-13px - 4px\)/);
});

test("long descriptions fold at 210px by clipping height only, with a native expand button", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  const fold = css.slice(
    css.indexOf(".project-task-description-body.collapsed"),
    css.indexOf(".project-task-meta"),
  );
  assert.match(fold, /max-height:\s*210px/);
  assert.match(fold, /overflow:\s*hidden/);
  // Clipping height only: no truncation of the text content.
  assert.doesNotMatch(fold, /text-overflow|white-space:\s*nowrap/);
  const source = readFileSync(
    new URL("./ProjectTaskBoardPanel.tsx", import.meta.url),
    "utf8",
  );
  const expand = source.slice(
    source.indexOf("project-task-expand"),
    source.indexOf("</button>", source.indexOf("project-task-expand")),
  );
  // A real <button type="button"> so Enter/Space work without extra handlers.
  assert.match(source, /<button\s+type="button"\s+className="project-task-link project-task-expand"/);
  assert.match(expand, /expandFullText/);
  // The toggle exposes its state to assistive tech.
  assert.match(expand, /aria-expanded=\{false\}/);
  assert.match(expand, /aria-controls=\{bodyId\}/);
});

test("card carries the assignee and no repeated status text", () => {
  const html = renderCard(
    makeTask({
      status: "doing",
      progress: [{ seq: 1, text: "started", author: "owner_dev_3", at: 1 }],
    }),
  );
  // The column header already states the status; the card must not repeat it.
  assert.doesNotMatch(html, /In progress/);
  assert.doesNotMatch(html, /To do/);
  assert.doesNotMatch(html, /Done/);
  assert.doesNotMatch(html, /project-task-status-glyph/);
  assert.doesNotMatch(html, /project-task-card-status/);
  // The identity line is the assignee: a leading initial plus the name, with no
  // "Assignee"/"处理人" text label above it.
  assert.match(html, /project-task-card-actor/);
  assert.doesNotMatch(html, /Assignee/);
  assert.doesNotMatch(html, /处理人/);
  assert.doesNotMatch(html, /project-task-card-actor-label/);
  assert.match(html, /owner_dev_3/);
  assert.match(html, /project-task-card-avatar/);
});

test("a done card shows the same real assignee as a doing card", () => {
  const progress = [
    { seq: 1, text: "finished", author: "owner_dev_3", at: 1 },
  ];
  const done = renderCard(makeTask({ status: "done", progress }));
  const doing = renderCard(makeTask({ status: "doing", progress }));
  // A finished task still names who handled it: no "Completed" substitution.
  assert.match(done, /owner_dev_3/);
  assert.doesNotMatch(done, /Completed/);
  assert.match(doing, /owner_dev_3/);
  // Same identity markup for both statuses.
  assert.equal(
    actorBlock(done),
    actorBlock(doing),
    "done and doing cards must render the same assignee block",
  );
});

test("an unassigned card renders a visible, non-empty placeholder", () => {
  const html = renderCard(makeTask({ progress: [] }));
  assert.match(html, /Unassigned/);
  assert.match(html, /project-task-agent-unassigned/);
  // Not an empty slot: the avatar still renders a glyph and is marked as such.
  assert.match(html, /project-task-card-avatar unassigned/);
  assert.match(html, /project-task-card-actor-name project-task-agent-unassigned/);
  // Still no text label, assigned or not.
  assert.doesNotMatch(html, /project-task-card-actor-label/);
  assert.doesNotMatch(html, /Assignee/);
});

test("the card stands on its own outside the column", () => {
  // The board is moving to a flat list inside the Thread analysis panel, so the
  // card must not depend on a column ancestor or on panel-scoped CSS vars.
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  // Parse every rule (selector + body) rather than filtering by prefix: a rule
  // such as `.project-task-column .project-task-card {…}` starts with the
  // column, so a prefix filter would silently drop the very case under test.
  const rules = parseCssRules(css).filter((rule) =>
    ruleTouchesCard(rule.selector),
  );
  assert.ok(rules.length > 0, "the card must have its own rules");

  for (const rule of rules) {
    for (const part of rule.selector.split(",")) {
      const trimmed = part.trim();
      if (!ruleTouchesCard(trimmed)) continue;
      // Split the selector into compounds on combinators. The card compound
      // must come first: anything before it is an ancestor requirement (a
      // column, the panel, a hover context...). Same-element qualifiers such as
      // `button.project-task-card` stay inside one compound and are allowed.
      const compounds = trimmed.split(/\s*[>+~]\s*|\s+/).filter(Boolean);
      const cardIndex = compounds.findIndex((compound) =>
        ruleTouchesCard(compound),
      );
      const ancestors = compounds.slice(0, cardIndex);
      assert.equal(
        ancestors.length,
        0,
        `card rule must not require an ancestor, saw "${trimmed}"`,
      );
    }
    // No panel-scoped custom property: the card renders outside `.project-task-panel`.
    assert.doesNotMatch(rule.body, /var\(--ptb-/);
  }

  const cardRules = rules.map((rule) => `${rule.selector}{${rule.body}}`).join("\n");
  // And it lays itself out: width/padding/radius live on the card itself.
  assert.match(cardRules, /display:\s*flex/);
  assert.match(cardRules, /width:\s*100%/);
  assert.match(cardRules, /border-radius:\s*12px/);
});

test("the card never substitutes a status word for the assignee", () => {
  // Guard against the regression this change removed: a `task.status === "done"`
  // branch that swaps the assignee for `t("taskCompleted")`. Rendering alone
  // cannot catch it if the branch is reintroduced with the same output, so pin
  // the source contract too — the card component must not branch on status.
  const source = readFileSync(
    new URL("./ProjectTaskBoardPanel.tsx", import.meta.url),
    "utf8",
  );
  const cardStart = source.indexOf("export function ProjectTaskCard");
  assert.ok(cardStart >= 0, "ProjectTaskCard must exist");
  const cardSource = source.slice(cardStart, source.indexOf("function CreateTaskForm"));
  assert.doesNotMatch(cardSource, /taskCompleted/);
  assert.doesNotMatch(cardSource, /task\.status === "done"/);
  assert.doesNotMatch(cardSource, /projectTaskStatusGlyph/);

  // And at the rendered level: a done card must show the author, not "Completed".
  const done = renderCard(
    makeTask({
      status: "done",
      progress: [{ seq: 1, text: "done", author: "owner_dev_3", at: 1 }],
    }),
  );
  assert.match(done, /owner_dev_3/);
  assert.doesNotMatch(done, /Completed/);
});

test("an empty column renders its own copy instead of nothing", () => {
  const source = readFileSync(
    new URL("./ProjectTaskBoardPanel.tsx", import.meta.url),
    "utf8",
  );
  const emptyBranch = source.slice(
    source.indexOf("column.tasks.length === 0"),
    source.indexOf("column.tasks.map"),
  );
  // The design requires every column to carry its own empty copy, not a
  // silently blank body.
  assert.match(emptyBranch, /project-task-column-empty/);
  assert.match(emptyBranch, /t\("columnEmpty"\)/);
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  const rule = css.slice(
    css.indexOf(".project-task-column-empty {"),
    css.indexOf("}", css.indexOf(".project-task-column-empty {")),
  );
  // 11px secondary text still has to clear 4.5:1 on the panel background.
  assert.match(rule, /color:\s*#78716c/);
});

test("the header collapses to the plus icon only below the default panel width", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  const query = /@container project-task-panel \(max-width: (\d+)px\)/.exec(css);
  assert.ok(query, "missing container query for the narrow header action");
  const threshold = Number(query[1]);
  // 1440 viewport at the default 31% panel leaves ~400px of content, so the
  // label must survive there and only collapse at the 271px minimum.
  assert.ok(threshold < 400, `threshold ${threshold}px would hide the label at the default width`);
  assert.ok(threshold > 271, `threshold ${threshold}px would not collapse at the 271px minimum`);
});

// --- Task list inside Thread analysis -------------------------------------

function renderList(
  tasks: ProjectTask[],
  requested: ProjectTask["status"] | null = null,
  page = 1,
) {
  // Same derivation the container uses, so these tests exercise the real
  // default/fallback rules instead of handing the view a tab directly.
  const tab = projectTaskListTab(tasks, requested);
  return renderToStaticMarkup(
    <ProjectTaskListView
      tasks={tasks}
      tab={tab}
      selectedTaskId={null}
      onSelectTab={() => {}}
      onSelectTask={() => {}}
      onBack={() => {}}
      page={page}
      onSelectPage={() => {}}
    />,
  );
}

function listTask(
  id: string,
  status: ProjectTask["status"],
  author: string | null = "owner_dev_3",
): ProjectTask {
  return makeTask({
    id,
    status,
    title: `Task ${id}`,
    progress: author ? [{ seq: 1, text: "x", author, at: 1 }] : [],
  });
}

test("the list defaults to In progress and counts every status", () => {
  const tasks = [
    listTask("a", "todo"),
    listTask("b", "doing"),
    listTask("c", "done"),
    listTask("d", "doing"),
  ];
  assert.equal(resolveProjectTaskTab(tasks), "doing");
  assert.deepEqual(projectTaskStatusCounts(tasks), { todo: 1, doing: 2, done: 1 });

  const html = renderList(tasks);
  assert.match(html, /project-task-list-card/);
  // Tabs render with their counts, and In progress is the selected one.
  assert.match(
    html,
    /<button[^>]*aria-selected="true"[^>]*class="project-task-list-tab doing selected"/,
  );
  assert.equal(
    (html.match(/aria-selected="false"/g) ?? []).length,
    2,
    "the other two tabs are not selected",
  );
  assert.match(html, /project-task-list-tab-count">2</);
  // Tabs and the list are wired as a real tablist/tabpanel pair.
  assert.match(html, /role="tabpanel"/);
  assert.match(html, /aria-labelledby="project-task-tab-doing"/);
  assert.match(html, /id="project-task-tab-doing"/);
  assert.match(html, /aria-controls="project-task-list-panel"/);
  assert.match(html, /data-task-id="b"/);
  assert.match(html, /data-task-id="d"/);
  // Only the selected status renders its tasks.
  assert.doesNotMatch(html, /data-task-id="a"/);
  assert.doesNotMatch(html, /data-task-id="c"/);
});

test("the list falls back to the first non-empty tab when nothing is in progress", () => {
  const tasks = [listTask("a", "todo"), listTask("b", "done")];
  assert.equal(resolveProjectTaskTab(tasks), "todo");

  const html = renderList(tasks);
  assert.match(
    html,
    /<button[^>]*aria-selected="true"[^>]*class="project-task-list-tab todo selected"/,
  );
  assert.match(html, /data-task-id="a"/);
  assert.doesNotMatch(html, /data-task-id="b"/);
});

test("the list hides itself when every status is empty", () => {
  assert.equal(resolveProjectTaskTab([]), null);
  assert.equal(projectTaskListTab([], null), null);
  assert.equal(projectTaskListTab([], "doing"), null);
  assert.equal(renderList([]), "");
  assert.equal(renderList([], "done"), "");
});

test("a remembered tab that empties out falls back to the first non-empty one", () => {
  // The last in-progress task was completed while "In progress" was selected.
  const tasks = [listTask("a", "todo"), listTask("b", "done")];
  assert.equal(clampProjectTaskTab(tasks, "doing"), "todo");
  // A tab that still has tasks must not be overridden.
  assert.equal(clampProjectTaskTab(tasks, "done"), "done");
  assert.equal(projectTaskListTab(tasks, "doing"), "todo");
  assert.equal(projectTaskListTab(tasks, "done"), "done");
  assert.equal(projectTaskListTab(tasks, null), "todo");

  const html = renderList(tasks, "doing");
  assert.match(
    html,
    /<button[^>]*aria-selected="true"[^>]*class="project-task-list-tab todo selected"/,
  );
  assert.match(html, /data-task-id="a"/);
});

test("the list row is title + assignee only, even for a described task", () => {
  // A task with both a description and a pending decision: the board card shows
  // both, the list row must show neither. The fixture is what makes this
  // assertion falsifiable — with the default empty task it would pass no matter
  // what the row rendered.
  const rich = makeTask({
    id: "a",
    status: "doing",
    title: "Task a",
    description: "A long description that must stay in the detail view.",
    needsDecision: true,
    decisionPrompt: "Pick a direction",
    progress: [{ seq: 1, text: "x", author: "owner_dev", at: 1 }],
  });
  const html = renderList([rich]);
  assert.match(html, /project-task-card/);
  assert.match(html, /project-task-card-actor-name/);
  assert.match(html, /owner_dev/);
  assert.match(html, /Task a/);
  assert.doesNotMatch(html, /project-task-card-desc/);
  assert.doesNotMatch(html, /project-task-decision-flag/);
  assert.doesNotMatch(html, /A long description/);

  // The same task on the board still shows both: the variant is what narrows
  // the row, not a change to the card.
  const board = renderCard(rich);
  assert.match(board, /project-task-card-desc/);
  assert.match(board, /project-task-decision-flag/);
  assert.doesNotMatch(board, /project-task-card compact/);

  // The row variant is a real, styled density change, not a dead class.
  assert.match(html, /project-task-card doing compact/);
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  assert.match(css, /\.project-task-card\.compact\s*\{[^}]*padding: 8px 10px;/);
});

test("the list container closes an open detail when the project changes", () => {
  // The container resets selection on cwd change; pin that effect so switching
  // threads cannot leave a previous project's task open in the analysis panel.
  const source = readFileSync(
    new URL("./ProjectTaskBoardPanel.tsx", import.meta.url),
    "utf8",
  );
  const section = source.slice(
    source.indexOf("export function ProjectTaskListSection"),
  );
  const resetEffect = section.slice(
    section.indexOf("useLayoutEffect(() => {"),
    section.indexOf("}, [cwd]);"),
  );
  assert.match(resetEffect, /dispatch\(\{ type: "reset" \}\)/);
  assert.match(section, /}, \[cwd\]\);/);
});

test("the shared snapshot hook keeps the refresh gate and null-scope reset", () => {
  const source = readFileSync(
    new URL("./useProjectTaskSnapshot.ts", import.meta.url),
    "utf8",
  );
  // Both views rely on the same gate; losing either half would let a re-render
  // storm start an IPC loop or leave a project stuck on "Loading".
  assert.match(source, /refreshGateRef\.current\.shouldRefresh\(active, cwd\)/);
  assert.match(source, /refreshGateRef\.current\.invalidate\(\)/);
  // The null-scope branch must reset state and the gate together.
  const nullBranch = source.slice(
    source.indexOf("if (!cwd) {"),
    source.indexOf("setHasProject(true);"),
  );
  assert.match(nullBranch, /setState\(\{ status: "loading" \}\)/);
  assert.match(nullBranch, /refreshGateRef\.current\.invalidate\(\)/);
  // Stale responses for a previous project are dropped.
  assert.match(source, /isProjectTaskSnapshotCurrent\(requestCwd, currentCwdRef\.current\)/);
});

// --- Paging ---------------------------------------------------------------

function doingTasks(count: number): ProjectTask[] {
  return Array.from({ length: count }, (_, index) =>
    listTask(`p${index + 1}`, "doing"),
  );
}

test("the list shows five rows per page and the rest on the next page", () => {
  assert.equal(PROJECT_TASK_LIST_PAGE_SIZE, 5);
  const tasks = doingTasks(7);

  const first = projectTaskListPage(tasks, 1);
  assert.equal(first.page, 1);
  assert.equal(first.pageCount, 2);
  assert.equal(first.items.length, 5);

  const second = projectTaskListPage(tasks, 2);
  assert.equal(second.page, 2);
  assert.equal(second.items.length, 2);

  const html = renderList(tasks, "doing", 1);
  assert.equal((html.match(/data-task-id=/g) ?? []).length, 5);
  assert.match(html, /project-task-list-pager/);
  assert.match(html, />1 \/ 2</);

  const pageTwo = renderList(tasks, "doing", 2);
  assert.equal((pageTwo.match(/data-task-id=/g) ?? []).length, 2);
  assert.match(pageTwo, />2 \/ 2</);
});

test("the pager disables the direction it cannot go", () => {
  const tasks = doingTasks(7);
  // "Enabled" has to exclude `disabled`, otherwise a permanently disabled
  // pager would still match and the guard would be vacuous.
  const enabled = (label: string) =>
    new RegExp(`<button(?![^>]*disabled)[^>]*class="project-task-pager-button"[^>]*>${label}<`);
  const disabled = (label: string) =>
    new RegExp(`<button[^>]*class="project-task-pager-button" disabled=""[^>]*>${label}<`);

  const first = renderList(tasks, "doing", 1);
  // Previous is disabled on page 1, Next stays available.
  assert.match(first, disabled("Previous"));
  assert.doesNotMatch(first, disabled("Next"));
  assert.match(first, enabled("Next"));

  const last = renderList(tasks, "doing", 2);
  assert.match(last, enabled("Previous"));
  assert.match(last, disabled("Next"));
  assert.doesNotMatch(last, disabled("Previous"));

  // Sanity: the "enabled" pattern really rejects a disabled button.
  assert.doesNotMatch(
    '<button type="button" class="project-task-pager-button" disabled="">Next</button>',
    enabled("Next"),
  );
});

test("a single page renders no pager at all", () => {
  const html = renderList(doingTasks(5), "doing", 1);
  assert.equal(projectTaskListPage(doingTasks(5), 1).pageCount, 1);
  assert.equal((html.match(/data-task-id=/g) ?? []).length, 5);
  assert.doesNotMatch(html, /project-task-list-pager/);
  assert.doesNotMatch(html, /Previous/);
  assert.doesNotMatch(html, /Next/);
});

test("an out-of-range page is clamped to the last page instead of going blank", () => {
  const tasks = doingTasks(7);
  const clamped = projectTaskListPage(tasks, 9);
  assert.equal(clamped.page, 2);
  assert.equal(clamped.pageCount, 2);
  assert.equal(clamped.items.length, 2);

  // The view honours the clamp: page 9 of 2 still renders rows.
  const html = renderList(tasks, "doing", 9);
  assert.equal((html.match(/data-task-id=/g) ?? []).length, 2);
  assert.match(html, />2 \/ 2</);
});

test("switching the status tab resets the page to the first one", () => {
  // Behaviour, not wiring: the reducer is what the container runs.
  let selection = reduceProjectTaskListSelection(
    initialProjectTaskListSelection,
    { type: "select-page", page: 3 },
  );
  assert.equal(selection.page, 3);
  selection = reduceProjectTaskListSelection(selection, {
    type: "select-tab",
    tab: "done",
  });
  assert.equal(selection.tab, "done");
  assert.equal(selection.page, 1);

  // Leaving the project forgets the tab, the page and the open task.
  selection = reduceProjectTaskListSelection(
    { tab: "done", page: 2, taskId: "p6" },
    { type: "reset" },
  );
  assert.deepEqual(selection, initialProjectTaskListSelection);
});

test("the card carries no Assignee text label in either locale", () => {
  const assigned = renderCard(
    makeTask({
      status: "doing",
      progress: [{ seq: 1, text: "started", author: "owner_dev_3", at: 1 }],
    }),
  );
  const unassigned = renderCard(makeTask({ progress: [] }));
  for (const html of [assigned, unassigned]) {
    assert.doesNotMatch(html, /Assignee/);
    assert.doesNotMatch(html, /处理人/);
    assert.doesNotMatch(html, /project-task-card-actor-label/);
  }
  // The identity line survives: avatar + name, or the italic placeholder.
  assert.match(assigned, /project-task-card-avatar/);
  assert.match(assigned, /project-task-card-actor-name">owner_dev_3/);
  assert.match(unassigned, /project-task-agent-unassigned/);
  // And the label's CSS and i18n key are gone from the source of truth.
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  assert.doesNotMatch(css, /project-task-card-actor-label/);
  const catalog = readFileSync(
    new URL("../i18n/catalogs/projectTasks.ts", import.meta.url),
    "utf8",
  );
  assert.doesNotMatch(catalog, /cardAssignee/);
});
