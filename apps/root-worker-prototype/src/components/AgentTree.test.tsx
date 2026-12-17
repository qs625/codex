import test from "node:test";
import assert from "node:assert/strict";
import { localeStore } from "../i18n";
import { readFileSync } from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { buildLocalAgentSidebar } from "../lib/thread";
import type { Thread, ThreadLifecycleStatus, TreeNode } from "../types";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const { AgentTreeNode, formatAgentTreeDisplayLabel } = await import(
  "./AgentTree"
);

function makeThread(
  id: string,
  lifecycleStatus: ThreadLifecycleStatus,
  agentRole = "feature-owner",
): Thread {
  return {
    id,
    sessionId: `session-${id}`,
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus,
    path: null,
    cwd: "/work/project",
    cliVersion: "test",
    source: {
      subAgent: {
        thread_spawn: {
          parent_thread_id: "parent",
          depth: 1,
          agent_path: `/root/${id}`,
          agent_nickname: id,
          agent_role: agentRole,
        },
      },
    },
    threadSource: "subagent",
    agentNickname: null,
    agentRole,
    gitInfo: null,
    name: id,
    skills: [],
    turns: [],
  };
}

function makeNode(
  id: string,
  lifecycleStatus: ThreadLifecycleStatus,
  children: TreeNode[] = [],
  options?: { label?: string; role?: string },
): TreeNode {
  const role = options?.role ?? "feature-owner";
  const thread = makeThread(id, lifecycleStatus, role);
  return {
    key: id,
    label: options?.label ?? `/${id}`,
    path: role,
    thread,
    threadId: id,
    isPlaceholder: false,
    descendantCount: children.reduce(
      (count, child) => count + 1 + child.descendantCount,
      0,
    ),
    children,
  };
}

function renderNode(
  node: TreeNode,
  options?: {
    collapsed?: string[];
    deleting?: string[];
    depth?: number;
    selectedThreadId?: string | null;
  },
) {
  return renderToStaticMarkup(
    <AgentTreeNode
      collapsedSet={new Set(options?.collapsed ?? [])}
      deletingThreadIds={new Set(options?.deleting ?? [])}
      node={node}
      depth={options?.depth ?? 0}
      onArchive={() => {}}
      onSelect={() => {}}
      onToggle={() => {}}
      onOpenMenu={() => {}}
      selectedThreadId={options?.selectedThreadId ?? null}
    />,
  );
}

test("AgentTree accessible lifecycle and descendant counts follow locale while raw labels and nodes stay unchanged", () => {
  const node = makeNode("raw-owner", { type: "active", activeFlags: ["running"] },
    [makeNode("raw-child", { type: "waiting", reason: "command" })]);
  const raw = JSON.stringify(node);
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    for (const locale of ["zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      const markup = renderNode(node);
      assert.match(markup, locale === "en" ? /1 descendant/ : /1 个后代 Agent/);
      assert.match(markup, locale === "en" ? /aria-label="Active"/ : /aria-label="活跃"/);
      assert.ok(markup.includes("/raw-owner"));
      assert.equal(JSON.stringify(node), raw);
    }
  } finally { localeStore.setPreference(previousLocale); }
});

function assertSelectorsHaveNoAnimation(
  css: string,
  targetSelectors: string[],
) {
  for (const rule of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const [, selectorList, declarations] = rule;
    if (!/animation(?:-[a-z-]+)?\s*:/.test(declarations)) {
      continue;
    }

    for (const selector of selectorList.split(",")) {
      const rightmostCompound =
        selector
          .trim()
          .split(/\s+|[>+~]/)
          .at(-1) ?? "";
      const rightmostClasses = new Set(
        [...rightmostCompound.matchAll(/\.([_a-zA-Z][\w-]*)/g)].map(
          (match) => match[1],
        ),
      );
      for (const targetSelector of targetSelectors) {
        const targetClasses = [
          ...targetSelector.matchAll(/\.([_a-zA-Z][\w-]*)/g),
        ].map((match) => match[1]);
        assert.equal(
          targetClasses.every((className) => rightmostClasses.has(className)),
          false,
          `${targetSelector} must not declare a CSS animation`,
        );
      }
    }
  }
}

test("AgentTreeNode separates identity and lifecycle status while reserving count space", () => {
  const child = makeNode(
    "child-with-a-long-node-name",
    { type: "active", activeFlags: ["running"] },
    [
      makeNode(
        "grandchild",
        {
          type: "waiting",
          reason: "eventSubscription",
        },
        [
          makeNode("great-grandchild", {
            type: "final",
            result: { type: "completed" },
          }),
        ],
      ),
    ],
    {
      label: "/root/owner_with_a_long_node_name_that_must_truncate",
      role: "feature-owner-with-a-long-role-name",
    },
  );

  const markup = renderNode(child, {
    depth: 1,
    selectedThreadId: child.threadId,
  });

  assert.match(markup, /class="tree-node " style="--depth:1"/);
  assert.match(markup, /class="tree-node " style="--depth:2"/);
  assert.match(markup, /class="tree-node " style="--depth:3"/);
  assert.match(markup, /class="tree-node-button selected /);
  assert.match(
    markup,
    /class="tree-node-identity"[\s\S]*<strong title="\/root\/owner_with_a_long_node_name_that_must_truncate">owner_with_a_long_node_name_that_must_truncate<\/strong>[\s\S]*class="tree-node-role"[^>]*>feature-owner-with-a-long-role-name<\/span>/,
  );
  assert.match(
    markup,
    /class="tree-node-status">Active<\/span>[\s\S]*class="tree-count">2<\/span>/,
  );
  assert.match(
    markup,
    /aria-label="\/root\/owner_with_a_long_node_name_that_must_truncate, feature-owner-with-a-long-role-name, Active, 2 descendants"/,
  );
  assert.match(markup, /tree-inline-status doing[^>]*aria-label="Active"/);
});

test("AgentTreeNode shows local path segments while preserving canonical identity", () => {
  const reviewer = makeNode(
    "reviewer-thread",
    { type: "final", result: { type: "completed" } },
    [],
    { label: "/self/owner_dev/reviewer", role: "code-review" },
  );
  const owner = makeNode(
    "owner-thread",
    { type: "waiting", reason: "child" },
    [reviewer],
    { label: "/self/owner_dev", role: "feature-owner" },
  );
  const root = makeNode(
    "self-thread",
    { type: "active", activeFlags: ["running"] },
    [owner],
    { label: "/self", role: "project-pm" },
  );

  const markup = renderNode(root);

  assert.match(markup, /<strong title="\/self">self<\/strong>/);
  assert.match(markup, /<strong title="\/self\/owner_dev">owner_dev<\/strong>/);
  assert.match(
    markup,
    /<strong title="\/self\/owner_dev\/reviewer">reviewer<\/strong>/,
  );
  assert.match(markup, /data-thread-id="self-thread"/);
  assert.match(markup, /data-thread-id="owner-thread"/);
  assert.match(markup, /data-thread-id="reviewer-thread"/);
  assert.match(
    markup,
    /aria-label="\/self\/owner_dev\/reviewer, code-review, Done"/,
  );
  assert.match(
    markup,
    /aria-label="\/self, project-pm, Active, 2 descendants"/,
  );
});

test("AgentTreeNode keeps same leaf segments under distinct parent identities", () => {
  const left = makeNode(
    "left-reviewer",
    { type: "final", result: { type: "completed" } },
    [],
    { label: "/self/owner_a/reviewer", role: "code-review" },
  );
  const right = makeNode(
    "right-reviewer",
    { type: "final", result: { type: "completed" } },
    [],
    { label: "/self/owner_b/reviewer", role: "code-review" },
  );
  const root = makeNode(
    "self-thread",
    { type: "active", activeFlags: ["running"] },
    [
      makeNode("owner-a", { type: "waiting", reason: "child" }, [left], {
        label: "/self/owner_a",
      }),
      makeNode("owner-b", { type: "waiting", reason: "child" }, [right], {
        label: "/self/owner_b",
      }),
    ],
    { label: "/self" },
  );

  const markup = renderNode(root);

  assert.equal(
    [
      ...markup.matchAll(
        /<strong title="\/self\/owner_[ab]\/reviewer">reviewer<\/strong>/g,
      ),
    ].length,
    2,
  );
  assert.match(markup, /data-thread-id="left-reviewer"/);
  assert.match(markup, /data-thread-id="right-reviewer"/);
});

test("formatAgentTreeDisplayLabel handles roots, trailing slashes, and ordinary labels", () => {
  assert.equal(formatAgentTreeDisplayLabel("/self"), "self");
  assert.equal(formatAgentTreeDisplayLabel("/self/owner_dev/"), "owner_dev");
  assert.equal(formatAgentTreeDisplayLabel("/"), "/");
  assert.equal(formatAgentTreeDisplayLabel("Project Alpha"), "Project Alpha");
});

test("AgentTreeNode lifecycle text and status dot share the typed status label", () => {
  const cases: Array<[ThreadLifecycleStatus, string, string]> = [
    [{ type: "active", activeFlags: ["running"] }, "doing", "Active"],
    [
      { type: "active", activeFlags: ["waitingOnApproval"] },
      "waiting-approval",
      "Waiting on approval",
    ],
    [
      { type: "active", activeFlags: ["waitingOnUserInput"] },
      "waiting-input",
      "Waiting on input",
    ],
    [
      { type: "waiting", reason: "child" },
      "waiting-subagent",
      "Waiting on subagent",
    ],
    [
      { type: "waiting", reason: "command" },
      "waiting-eventtool",
      "Waiting on event tool",
    ],
    [
      { type: "waiting", reason: "eventSubscription" },
      "waiting-subscription",
      "Waiting on subscription",
    ],
    [{ type: "systemError", message: "failed" }, "blocked", "System error"],
    [{ type: "initializing" }, "doing", "Active"],
    [
      { type: "final", result: { type: "errored", message: "failed" } },
      "blocked",
      "Failed",
    ],
    [{ type: "final", result: { type: "completed" } }, "done", "Done"],
    [{ type: "final", result: { type: "interrupted" } }, "done", "Done"],
    [{ type: "final", result: { type: "shutdown" } }, "done", "Done"],
  ];

  for (const [lifecycleStatus, statusClass, statusLabel] of cases) {
    const markup = renderNode(makeNode(statusClass, lifecycleStatus));
    assert.match(
      markup,
      new RegExp(
        `tree-inline-status ${statusClass}[^>]*aria-label="${statusLabel}"`,
      ),
    );
    assert.match(
      markup,
      new RegExp(`class="tree-node-status">${statusLabel}</span>`),
    );
  }
});

test("AgentTreeNode preserves collapsed, deleting, and placeholder presentation", () => {
  const collapsible = makeNode("owner", { type: "waiting", reason: "child" }, [
    makeNode("reviewer", { type: "final", result: { type: "completed" } }),
  ]);
  const collapsed = renderNode(collapsible, {
    collapsed: ["owner"],
    deleting: ["owner"],
  });

  assert.match(collapsed, /tree-toggle collapsed/);
  assert.match(collapsed, /tree-node-button [^"]*deleting/);
  assert.match(
    collapsed,
    /aria-label="\/owner, feature-owner, Waiting on subagent, 1 descendant, Deleting"/,
  );
  assert.match(
    collapsed,
    /class="tree-node-status">Waiting on subagent<\/span>/,
  );
  assert.doesNotMatch(collapsed, /\/reviewer/);

  const placeholder: TreeNode = {
    key: "pending",
    label: "pending",
    path: "Starting worker…",
    thread: null,
    threadId: "pending",
    isPlaceholder: true,
    descendantCount: 0,
    children: [],
  };
  const placeholderMarkup = renderNode(placeholder);

  assert.match(placeholderMarkup, /aria-label="pending, Starting worker…"/);
  assert.match(placeholderMarkup, /<strong title="pending">pending<\/strong>/);
  assert.match(
    placeholderMarkup,
    /class="tree-node-status">Starting worker…<\/span>/,
  );
  assert.doesNotMatch(placeholderMarkup, /class="tree-node-role"/);
});

test("AgentTreeNode expands one level without recursively opening descendants", () => {
  const grandchild = makeNode("grandchild", {
    type: "final",
    result: { type: "completed" },
  });
  const child = makeNode(
    "child",
    { type: "final", result: { type: "completed" } },
    [grandchild],
  );
  const parent = makeNode(
    "parent",
    { type: "final", result: { type: "completed" } },
    [child],
  );

  const markup = renderNode(parent, { collapsed: ["child"] });

  assert.match(markup, /\/child/);
  assert.match(markup, /tree-toggle collapsed/);
  assert.doesNotMatch(markup, /\/grandchild/);
});

test("local root rows keep depth-one layout, cwd subtitle, and agent role identity", () => {
  const projectRoot = {
    ...makeThread(
      "project-root",
      { type: "active", activeFlags: ["running"] },
      "project-pm",
    ),
    source: "cli" as const,
    threadSource: null,
    name: "Canonical project",
    cwd: "/work/project",
    updatedAt: 20,
  };
  const sidebar = buildLocalAgentSidebar([projectRoot]);
  const rootNode = sidebar.roots[0];
  assert.ok(rootNode);
  assert.equal(rootNode.label, "Canonical project");
  assert.equal(rootNode.path, "project");
  const markup = renderNode(rootNode, { depth: 1 });

  assert.match(markup, /class="tree-node " style="--depth:1"/);
  assert.doesNotMatch(markup, /class="tree-node tree-node-root"/);
  assert.match(
    markup,
    /class="tree-node-identity"[\s\S]*<strong title="Canonical project">Canonical project<\/strong>[\s\S]*class="tree-node-role"[^>]*>project<\/span>/,
  );
  assert.match(markup, /class="tree-node-status">Active<\/span>/);
  assert.match(markup, /aria-label="Canonical project, project, Active"/);
  assert.match(markup, /class="tree-delete-button"/);
});

test("local subagent rows do not expose root delete action", () => {
  const root = {
    ...makeThread("root", { type: "final", result: { type: "completed" } }),
    source: "cli" as const,
    threadSource: null,
    name: "Root",
    cwd: "/work/project",
  };
  const child = {
    ...makeThread(
      "child",
      { type: "final", result: { type: "completed" } },
      "feature-owner",
    ),
    agentParentThreadId: "root",
    agentPath: "/root/child",
    threadSource: "subagent" as const,
  };
  const sidebar = buildLocalAgentSidebar([root, child]);
  const childNode = sidebar.roots[0]?.children[0];
  assert.ok(childNode);
  const markup = renderNode(childNode, { depth: 2 });
  assert.doesNotMatch(markup, /class="tree-delete-button"/);
});

test("thread tree depth and truncation use one stable layout formula", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");

  assert.match(css, /\.tree-node \{[\s\S]*--tree-depth-step: 18px;/);
  assert.match(
    css,
    /\.tree-node \{[\s\S]*--tree-depth-offset: calc\(var\(--depth\) \* var\(--tree-depth-step\)\);/,
  );
  assert.match(
    css,
    /\.tree-node:not\(\.tree-node-root\) > \.tree-node-button \{[\s\S]*width: calc\(100% - var\(--tree-depth-offset\)\);[\s\S]*margin-left: var\(--tree-depth-offset\);/,
  );
  assert.doesNotMatch(
    css,
    /\.tree-node \{[^}]*padding-left: calc\(var\(--depth\)/,
  );
  assert.match(
    css,
    /\.tree-node-identity strong \{[\s\S]*flex: 0 1 auto;[\s\S]*min-width: 0;[\s\S]*text-overflow: ellipsis;[\s\S]*white-space: nowrap;/,
  );
  assert.match(
    css,
    /\.tree-node-role \{[\s\S]*flex: 0 1 auto;[\s\S]*max-width: 42%;[\s\S]*min-width: 0;[\s\S]*text-overflow: ellipsis;/,
  );
  assert.match(css, /\.tree-count \{[\s\S]*flex: 0 0 auto;/);
});

test("Done indicators use the shared light neutral token in every row state", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");

  assert.match(css, /--tree-status-neutral-indicator: #a8a29e;/);
  assert.match(
    css,
    /\.tree-inline-status\.done \{\s*background: var\(--tree-status-neutral-indicator\);\s*\}/,
  );
  assert.match(
    css,
    /\.status-dot\.done \{\s*background: var\(--tree-status-neutral-indicator\);\s*\}/,
  );
  assert.doesNotMatch(css, /\.tree-inline-status\.done\s*\{[^}]*#4b5563/);
  assert.doesNotMatch(
    css,
    /\.(?:selected|contains-selected)[^{,]*\.tree-inline-status|:(?:hover|focus|focus-within)[^{,]*\.tree-inline-status/,
  );
});

test("Active and waiting indicators remain static while preserving status colors", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  const statusSelectors = [
    ".tree-inline-status.doing",
    ".tree-inline-status.waiting-subagent",
    ".tree-inline-status.waiting-eventtool",
    ".tree-inline-status.waiting-subscription",
    ".status-dot.doing",
    ".status-dot.waiting-subagent",
    ".status-dot.waiting-eventtool",
    ".status-dot.waiting-subscription",
  ];

  for (const selector of statusSelectors) {
    const escapedSelector = selector.replaceAll(".", "\\.");
    assert.match(css, new RegExp(`${escapedSelector} \\{[^}]*background:`));
    assert.doesNotMatch(
      css,
      new RegExp(`${escapedSelector} \\{[^}]*(?:animation|transition):`),
    );
  }

  assertSelectorsHaveNoAnimation(css, statusSelectors);
  assert.doesNotMatch(
    css,
    /@keyframes (?:status-pulse|tree-status-waiting-pulse)/,
  );
});
