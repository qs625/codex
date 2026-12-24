import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  ProjectTaskCard,
  ProjectTaskListView,
  TaskDetail,
} from "./ProjectTaskBoardPanel";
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

test("detail view renders the full, untruncated description and every progress entry", () => {
  // The renderer reads the full `snapshot` (not the model-facing lean `list`
  // projection), so the detail view must still show the complete description
  // and the entire progress timeline, not a summary or just the newest note.
  const longDescription = `first paragraph ${"d".repeat(1500)}`;
  const task: ProjectTask = {
    id: "t-full",
    title: "Full body",
    description: longDescription,
    status: "doing",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1_700_000_000_000,
    updatedAt: 1_700_000_000_000,
    progress: [
      { seq: 3, text: "third note", author: "agent", at: 1_700_000_300_000 },
      { seq: 2, text: "second note", author: "agent", at: 1_700_000_200_000 },
      { seq: 1, text: "first note", author: "agent", at: 1_700_000_100_000 },
    ],
  };
  const html = renderToStaticMarkup(<TaskDetail task={task} onBack={() => {}} />);
  // Full description text is present (the tail of the long body is rendered).
  assert.ok(html.includes("d".repeat(200)));
  // All three progress entries render, newest first.
  assert.ok(html.indexOf("third note") < html.indexOf("second note"));
  assert.ok(html.indexOf("second note") < html.indexOf("first note"));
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

test("an empty project still renders its section header and empty copy", () => {
  assert.equal(resolveProjectTaskTab([]), null);
  assert.equal(projectTaskListTab([], null), null);
  assert.equal(projectTaskListTab([], "doing"), null);
  // Zero tasks must keep the section (and its create entry) reachable instead
  // of vanishing, so a project with no tasks can still create the first one.
  const html = renderList([]);
  assert.match(html, /project-task-list-card/);
  assert.match(html, /project-task-list-empty/);
  assert.match(html, /No tasks in this project yet/);
  assert.doesNotMatch(html, /project-task-list-tabs/);
  assert.equal(renderList([], "done"), html);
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

test("the analysis list section exposes a create entry and a refresh control", () => {
  // The section owns the snapshot hook, so it cannot be rendered without a live
  // bridge; pin the create/refresh contract at the source instead. A regression
  // that drops the create entry (the whole point of moving it here) fails this.
  const source = readFileSync(
    new URL("./ProjectTaskBoardPanel.tsx", import.meta.url),
    "utf8",
  );
  const section = source.slice(
    source.indexOf("export function ProjectTaskListSection"),
  );
  // Create entry: a button that toggles the form open, labelled from the
  // existing catalog key, wired to the shared create helper.
  assert.match(section, /setCreateOpen/);
  assert.match(section, /projectTasksText\(\)\("newTask"\)/);
  assert.match(section, /createProjectTask\(/);
  assert.match(section, /<CreateTaskForm/);
  // Refresh control next to it, always enabled, calling the snapshot refresh.
  assert.match(section, /void refresh\(\)/);
  assert.match(section, /projectTasksText\(\)\("syncRetry"\)/);
  // Both live in the header actions passed to the pure view.
  assert.match(section, /headerActions=\{headerActions\}/);
  assert.match(source, /project-task-list-header-actions/);
});

test("the list view renders the header actions it is given", () => {
  const html = renderToStaticMarkup(
    <ProjectTaskListView
      tasks={[]}
      tab={null}
      selectedTaskId={null}
      onSelectTab={() => {}}
      onSelectTask={() => {}}
      onBack={() => {}}
      page={1}
      onSelectPage={() => {}}
      headerActions={<button type="button">New task</button>}
    />,
  );
  assert.match(html, /project-task-list-header-actions/);
  assert.match(html, /New task/);
});

test("the list container closes an open detail when the project changes", () => {
  // The container resets selection on cwd/thread change; pin that effect so
  // switching threads cannot leave a previous thread's task open in the
  // analysis panel.
  const source = readFileSync(
    new URL("./ProjectTaskBoardPanel.tsx", import.meta.url),
    "utf8",
  );
  const section = source.slice(
    source.indexOf("export function ProjectTaskListSection"),
  );
  const resetEffect = section.slice(
    section.indexOf("useLayoutEffect(() => {"),
    section.indexOf("}, [cwd, threadId]);"),
  );
  assert.match(resetEffect, /dispatch\(\{ type: "reset" \}\)/);
  assert.match(section, /}, \[cwd, threadId\]\);/);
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
    source.indexOf("if (loadedProjectRef.current !== null"),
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

test("the list section passes the selected thread so each thread sees its own tasks", () => {
  const source = readFileSync(
    new URL("./ProjectTaskBoardPanel.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /useProjectTaskSnapshot\(\{\s*cwd,\s*threadId,\s*isRootThread,/);
  assert.match(source, /createProjectTask\(\s*\{\s*cwd,\s*threadId,/);
  assert.match(source, /\[cwd, onSendTaskMessage, refresh, threadId\]/);
});

test("the shared snapshot hook filters the project snapshot down to the selected thread", () => {
  const source = readFileSync(
    new URL("./useProjectTaskSnapshot.ts", import.meta.url),
    "utf8",
  );
  assert.match(
    source,
    /filterProjectTasksForThread\(state\.tasks, \{ threadId, isRootThread \}\)/,
  );
  assert.match(source, /\[isRootThread, state, threadId\]/);
});
