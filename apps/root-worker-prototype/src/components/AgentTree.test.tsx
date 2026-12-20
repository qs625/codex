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

function findElementByClassName(
  node: React.ReactNode,
  className: string,
): React.ReactElement<{ [key: string]: unknown; className?: string }> | null {
  if (!React.isValidElement(node)) return null;
  const element = node as React.ReactElement<{ [key: string]: unknown; className?: string }>;
  if (typeof element.props.className === "string" && element.props.className.split(" ").includes(className)) {
    return element;
  }
  let found: React.ReactElement<{ [key: string]: unknown; className?: string }> | null = null;
  React.Children.forEach(element.props.children as React.ReactNode, (child) => {
    if (!found) found = findElementByClassName(child, className);
  });
  return found;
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
      onArchiveRootThread={() => {}}
      onArchiveThread={() => {}}
      onSelect={() => {}}
      onToggle={() => {}}
      onOpenMenu={() => {}}
      selectedThreadId={options?.selectedThreadId ?? null}
    />,
  );
}

test("AgentTree keeps localized status and descendant counts in the accessible name only, with no visible status DOM", () => {
  const node = makeNode("raw-owner", { type: "active", activeFlags: ["running"] },
    [makeNode("raw-child", { type: "waiting", reason: "command" })]);
  const raw = JSON.stringify(node);
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    for (const locale of ["zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      const markup = renderNode(node);
      assert.match(markup, locale === "en" ? /1 descendant/ : /1 个后代 Agent/);
      assert.match(markup, locale === "en" ? /, Active, 1 descendant/ : /, 活跃, 1 个后代 Agent/);
      assert.ok(markup.includes("/raw-owner"));
      // Visible single-line row: chevron + name only.
      assert.doesNotMatch(markup, /tree-inline-status/);
      assert.doesNotMatch(markup, /tree-node-status/);
      assert.doesNotMatch(markup, /tree-count/);
      assert.doesNotMatch(markup, /tree-agent-icon/);
      assert.doesNotMatch(markup, /RobotIcon|robot-icon/);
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

test("AgentTreeNode renders a single-line row with selected dot and no visible status, icon, or count", () => {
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
  assert.match(markup, /class="tree-node-selected-dot" aria-hidden="true"/);
  assert.match(
    markup,
    /class="tree-node-identity"[\s\S]*<strong title="\/root\/owner_with_a_long_node_name_that_must_truncate">owner_with_a_long_node_name_that_must_truncate<\/strong>[\s\S]*<\/span>/,
  );
  assert.doesNotMatch(markup, /class="tree-node-role"/);
  assert.doesNotMatch(markup, /feature-owner-with-a-long-role-name/);
  // No visible status text, status dot, robot icon, or descendant count.
  assert.doesNotMatch(markup, /class="tree-node-status"/);
  assert.doesNotMatch(markup, /class="tree-count"/);
  assert.doesNotMatch(markup, /tree-inline-status/);
  assert.doesNotMatch(markup, /tree-agent-icon/);
  assert.match(
    markup,
    /aria-label="\/root\/owner_with_a_long_node_name_that_must_truncate, Active, 2 descendants"/,
  );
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
    /aria-label="\/self\/owner_dev\/reviewer, Done"/,
  );
  assert.match(
    markup,
    /aria-label="\/self, Active, 2 descendants"/,
  );
  assert.doesNotMatch(markup, /code-review|project-pm/);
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

test("AgentTreeNode keeps the typed lifecycle status only in the accessible name, never as visible status text or dot", () => {
  const cases: Array<[ThreadLifecycleStatus, string, string]> = [
    [{ type: "active", activeFlags: ["running"] }, "doing", "Active"],
    [
      { type: "active", activeFlags: ["waitingOnApproval"] },
      "waiting-approval",
      "Waiting on approval",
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
      new RegExp(`aria-label="[^"]*${statusLabel}`),
    );
    assert.doesNotMatch(markup, /tree-inline-status/);
    assert.doesNotMatch(markup, /class="tree-node-status"/);
    assert.doesNotMatch(markup, new RegExp(`>${statusLabel}<`));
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
    /aria-label="\/owner, Waiting on subagent, 1 descendant, Deleting"/,
  );
  assert.doesNotMatch(collapsed, /class="tree-node-status"/);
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
  assert.doesNotMatch(placeholderMarkup, /class="tree-node-status"/);
  assert.doesNotMatch(placeholderMarkup, /class="tree-delete-button"/);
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

test("local root rows keep depth-one single-line layout and a delete action", () => {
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
    /class="tree-node-identity"[\s\S]*<strong title="Canonical project">Canonical project<\/strong>[\s\S]*<\/span>/,
  );
  assert.doesNotMatch(markup, /class="tree-node-role"/);
  assert.doesNotMatch(markup, /project-pm/);
  assert.doesNotMatch(markup, /class="tree-node-status"/);
  assert.match(markup, /aria-label="Canonical project, Active"/);
  assert.match(markup, /class="tree-delete-button"/);
  assert.match(markup, /aria-label="Delete thread Canonical project"/);
});

test("local subagent rows expose the agent delete button routed to onArchiveThread, not root archive", () => {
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
  const archivedRoots: string[] = [];
  const archivedAgents: string[] = [];
  const rendered: { element: React.ReactNode } = { element: null };
  function Harness() {
    rendered.element = AgentTreeNode({
      collapsedSet: new Set(),
      deletingThreadIds: new Set(),
      node: childNode,
      depth: 2,
      onArchiveRootThread: (threadId) => archivedRoots.push(threadId),
      onArchiveThread: (threadId) => archivedAgents.push(threadId),
      onSelect: () => {},
      onToggle: () => {},
      onOpenMenu: () => {},
      selectedThreadId: null,
    });
    return rendered.element;
  }
  const markup = renderToStaticMarkup(<Harness />);
  assert.match(markup, /class="tree-delete-button"/);
  assert.match(markup, /aria-label="Delete Agent"/);
  const deleteButton = findElementByClassName(rendered.element, "tree-delete-button");
  assert.ok(deleteButton);
  (deleteButton.props.onClick as (event: { stopPropagation: () => void }) => void)({
    stopPropagation: () => {},
  });
  assert.deepEqual(archivedRoots, []);
  assert.deepEqual(archivedAgents, ["child"]);
});

test("local root rows route the delete button to onArchiveRootThread", () => {
  const rootNode = makeNode(
    "root-alpha",
    { type: "final", result: { type: "completed" } },
    [makeNode("owner-alpha", { type: "final", result: { type: "completed" } })],
    { label: "Alpha project" },
  );
  const archivedRoots: string[] = [];
  const archivedAgents: string[] = [];
  const rendered: { element: React.ReactNode } = { element: null };
  function Harness() {
    rendered.element = AgentTreeNode({
      collapsedSet: new Set(),
      deletingThreadIds: new Set(),
      node: rootNode,
      depth: 1,
      onArchiveRootThread: (threadId) => archivedRoots.push(threadId),
      onArchiveThread: (threadId) => archivedAgents.push(threadId),
      onSelect: () => {},
      onToggle: () => {},
      onOpenMenu: () => {},
      selectedThreadId: null,
    });
    return rendered.element;
  }
  const markup = renderToStaticMarkup(<Harness />);
  assert.match(markup, /aria-label="Delete thread Alpha project"/);
  const deleteButton = findElementByClassName(rendered.element, "tree-delete-button");
  assert.ok(deleteButton);
  (deleteButton.props.onClick as (event: { stopPropagation: () => void }) => void)({
    stopPropagation: () => {},
  });
  assert.deepEqual(archivedRoots, ["root-alpha"]);
  assert.deepEqual(archivedAgents, []);
});

test("thread tree depth, VS Code guide geometry, and single-line truncation use one stable formula", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");

  assert.match(css, /\.sidebar \.tree-node \{[\s\S]*--tree-depth-step: 16px;/);
  assert.match(
    css,
    /\.sidebar \.tree-node \{[\s\S]*--tree-guide-x: calc\(14px \+ \(var\(--depth\) - 1\) \* var\(--tree-depth-step\)\);/,
  );
  // Every node owns its guide segment at its own chevron center, ending at
  // its elbow when it is the last sibling. The root container and each
  // children group only bridge from the parent chevron center down to their
  // first node's guide segment.
  assert.match(
    css,
    /\.sidebar \.tree-node-root::before,[\s\S]*\.sidebar \.tree-node-root::after \{[\s\S]*display: none;/,
  );
  assert.match(
    css,
    /\.sidebar \.tree-node::before \{[\s\S]*display: block;[\s\S]*left: var\(--tree-guide-x\);[\s\S]*top: 0;[\s\S]*bottom: 0;[\s\S]*width: 1px;/,
  );
  assert.match(
    css,
    /\.sidebar \.tree-node:last-child::before \{[\s\S]*bottom: auto;[\s\S]*height: 16px;/,
  );
  assert.match(
    css,
    /\.sidebar \.local-agent-tree\.has-roots::before \{[\s\S]*left: 14px;[\s\S]*top: -22px;[\s\S]*height: 22px;/,
  );
  assert.match(
    css,
    /\.sidebar \.tree-node-children::before \{[\s\S]*left: calc\(var\(--tree-guide-x\) \+ var\(--tree-depth-step\)\);[\s\S]*top: -16px;[\s\S]*height: 16px;/,
  );
  assert.match(
    css,
    /\.sidebar \.tree-node::after \{[\s\S]*left: var\(--tree-guide-x\);[\s\S]*top: 16px;[\s\S]*width: 6px;/,
  );
  assert.match(
    css,
    /\.sidebar \.tree-node > \.tree-node-row > \.tree-node-button \{[\s\S]*width: calc\(100% - var\(--tree-guide-x\) - 6px\);[\s\S]*margin-left: calc\(var\(--tree-guide-x\) \+ 6px\);/,
  );
  assert.doesNotMatch(
    css,
    /\.tree-node \{[^}]*padding-left: calc\(var\(--depth\)/,
  );
  assert.match(
    css,
    /\.sidebar \.tree-node-identity strong \{[\s\S]*flex: 0 1 auto;[\s\S]*min-width: 0;[\s\S]*text-overflow: ellipsis;[\s\S]*white-space: nowrap;/,
  );
  assert.doesNotMatch(css, /\.tree-node-role \{/);
  // Every tree row reserves the right gutter for the hover delete button.
  assert.match(
    css,
    /\.sidebar \.tree-node > \.tree-node-row > \.tree-node-button \{[\s\S]*padding: 4px 30px 4px 2px;/,
  );
  assert.match(
    css,
    /\.sidebar \.tree-node > \.tree-node-row:hover > \.tree-delete-button,[\s\S]*opacity: 1;/,
  );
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
