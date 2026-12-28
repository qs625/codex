import test from "node:test";
import assert from "node:assert/strict";
import { localeStore } from "../i18n";
import {
  assertCssDeclarations,
  assertCssPropertyAbsent,
  hasCssSelector,
  readCss,
} from "../test/cssSource";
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
  options?: {
    label?: string;
    role?: string;
    threadProviderId?: string | null;
    threadProviderKind?: "native" | "acp" | null;
  },
): TreeNode {
  const role = options?.role ?? "feature-owner";
  const thread: Thread = {
    ...makeThread(id, lifecycleStatus, role),
    ...(options?.threadProviderId !== undefined
      ? { threadProviderId: options.threadProviderId }
      : {}),
    ...(options?.threadProviderKind !== undefined
      ? { threadProviderKind: options.threadProviderKind }
      : {}),
  };
  return {
    key: id,
    label: options?.label ?? `/${id}`,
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
    onOpenConfig?: (threadId: string) => void;
  },
) {
  return renderToStaticMarkup(
    <AgentTreeNode
      collapsedSet={new Set(options?.collapsed ?? [])}
      deletingThreadIds={new Set(options?.deleting ?? [])}
      node={node}
      depth={options?.depth ?? 1}
      onArchiveRootThread={() => {}}
      onArchiveThread={() => {}}
      onSelect={() => {}}
      onToggle={() => {}}
      onOpenConfig={options?.onOpenConfig}
      selectedThreadId={options?.selectedThreadId ?? null}
    />,
  );
}

test("AgentTree keeps localized status and descendant counts in the accessible name while showing a status dot per node", () => {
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
      // Visible single-line row: chevron + status dot + name.
      assert.match(
        markup,
        locale === "en"
          ? /class="tree-inline-status doing" title="Active" aria-hidden="true"/
          : /class="tree-inline-status doing" title="活跃" aria-hidden="true"/,
      );
      assert.match(
        markup,
        locale === "en"
          ? /class="tree-inline-status waiting-eventtool" title="Waiting on event tool" aria-hidden="true"/
          : /class="tree-inline-status waiting-eventtool" title="等待事件 Tool" aria-hidden="true"/,
      );
      assert.doesNotMatch(markup, /tree-node-status/);
      assert.doesNotMatch(markup, /tree-count/);
      assert.doesNotMatch(markup, /tree-agent-icon/);
      assert.doesNotMatch(markup, /RobotIcon|robot-icon/);
      assert.equal(JSON.stringify(node), raw);
    }
  } finally { localeStore.setPreference(previousLocale); }
});

test("AgentTreeNode renders a single-line row with a status dot per node and no icon or count", () => {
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

  assert.match(markup, /class="tree-node" style="--depth:1"/);
  assert.match(markup, /class="tree-node" style="--depth:2"/);
  assert.match(markup, /class="tree-node" style="--depth:3"/);
  assert.match(markup, /class="ui-row tree-node-button selected /);
  assert.doesNotMatch(markup, /tree-node-selected-dot/);
  assert.match(markup, /class="tree-inline-status doing" title="Active" aria-hidden="true"/);
  assert.match(markup, /class="tree-inline-status waiting-subscription" title="Waiting on subscription" aria-hidden="true"/);
  assert.match(markup, /class="tree-inline-status done" title="Done" aria-hidden="true"/);
  assert.match(
    markup,
    /class="tree-node-identity"[\s\S]*<strong title="\/root\/owner_with_a_long_node_name_that_must_truncate">owner_with_a_long_node_name_that_must_truncate<\/strong>[\s\S]*<\/span>/,
  );
  assert.doesNotMatch(markup, /class="tree-node-role"/);
  assert.doesNotMatch(markup, /feature-owner-with-a-long-role-name/);
  // No visible status text, robot icon, or descendant count.
  assert.doesNotMatch(markup, /class="tree-node-status"/);
  assert.doesNotMatch(markup, /class="tree-count"/);
  assert.doesNotMatch(markup, /tree-agent-icon/);
  assert.match(
    markup,
    /aria-label="\/root\/owner_with_a_long_node_name_that_must_truncate, Morpheus, Active, 2 descendants"/,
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
    /aria-label="\/self\/owner_dev\/reviewer, Morpheus, Done"/,
  );
  assert.match(
    markup,
    /aria-label="\/self, Morpheus, Active, 2 descendants"/,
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

test("AgentTreeNode maps the typed lifecycle status to the inline status dot class and accessible name", () => {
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
    assert.match(
      markup,
      new RegExp(`class="tree-inline-status ${statusClass}" title="${statusLabel}" aria-hidden="true"`),
    );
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

  assert.match(
    collapsed,
    /class="ui-disclosure__chevron tree-toggle" data-disclosure-state="collapsed"/,
  );
  assert.match(collapsed, /ui-row tree-node-button [^"]*deleting/);
  assert.match(
    collapsed,
    /aria-label="\/owner, Morpheus, Waiting on subagent, 1 descendant, Deleting"/,
  );
  assert.doesNotMatch(collapsed, /class="tree-node-status"/);
  assert.doesNotMatch(collapsed, /\/reviewer/);

  const placeholder: TreeNode = {
    key: "pending",
    label: "pending",
    placeholderStatus: "Starting worker…",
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
    /class="tree-inline-status todo" title="Starting worker…" aria-hidden="true"/,
  );
  assert.doesNotMatch(placeholderMarkup, /class="tree-node-status"/);
  assert.doesNotMatch(placeholderMarkup, /class="[^"]*tree-delete-button/);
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
  assert.match(
    markup,
    /class="ui-disclosure__chevron tree-toggle" data-disclosure-state="collapsed"/,
  );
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
  assert.equal(rootNode.placeholderStatus, undefined);
  const markup = renderNode(rootNode, { depth: 1 });

  assert.match(markup, /class="tree-node" style="--depth:1"/);
  assert.match(
    markup,
    /class="tree-node-identity"[\s\S]*<strong title="Canonical project">Canonical project<\/strong>[\s\S]*<\/span>/,
  );
  assert.doesNotMatch(markup, /class="tree-node-role"/);
  assert.doesNotMatch(markup, /project-pm/);
  assert.doesNotMatch(markup, /class="tree-node-status"/);
  assert.match(markup, /aria-label="Canonical project, Morpheus, Active"/);
  assert.match(markup, /class="[^"]*tree-delete-button"/);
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
      selectedThreadId: null,
    });
    return rendered.element;
  }
  const markup = renderToStaticMarkup(<Harness />);
  assert.match(markup, /class="[^"]*tree-delete-button"/);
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
  const css = readCss(new URL("../styles.css", import.meta.url));

  // Depth geometry is driven by two custom properties on the node.
  assertCssDeclarations(css, ".sidebar .tree-node", {
    "--tree-depth-step": "16px",
    "--tree-guide-x": "calc(14px + (var(--depth) - 1) * var(--tree-depth-step))",
  });

  // Every node owns a vertical-only guide segment at its own chevron center,
  // ending after one row when it is the last sibling. The root container and
  // each children group only bridge from the parent chevron center down to
  // their first node's guide segment.
  assertCssDeclarations(css, ".sidebar .tree-node::before", {
    display: "block",
    left: "var(--tree-guide-x)",
    top: "0",
    bottom: "0",
    width: "1px",
  });
  assertCssDeclarations(css, ".sidebar .tree-node:last-child::before", {
    bottom: "auto",
    height: "16px",
  });
  assertCssDeclarations(css, ".sidebar .local-agent-tree.has-roots::before", {
    left: "14px",
    top: "-22px",
    height: "22px",
  });
  assertCssDeclarations(css, ".sidebar .tree-node-children::before", {
    left: "calc(var(--tree-guide-x) + var(--tree-depth-step))",
    top: "-16px",
    height: "16px",
  });
  assert.equal(hasCssSelector(css, ".sidebar .tree-node::after"), false, "no ::after guide");

  // The row button leaves room for the guide only: the row actions are
  // absolutely positioned over the right end of the row, so at rest no right
  // gutter is reserved and the label keeps the full width.
  assertCssDeclarations(css, ".sidebar .tree-node > .tree-node-row > .tree-node-button", {
    width: "calc(100% - var(--tree-guide-x) - 1px)",
    "margin-left": "calc(var(--tree-guide-x) + 1px)",
    padding: "4px 8px 4px 7px",
  });
  assert.equal(
    css.some(
      (rule) =>
        rule.selector === ".sidebar .tree-node > .tree-node-row > .tree-node-button" &&
        /56px/.test(rule.declarations.get("padding") ?? ""),
    ),
    false,
    "no resting right gutter for the hover actions",
  );
  assert.equal(
    css.some((rule) => rule.selector === ".tree-node" && rule.declarations.has("padding-left")),
    false,
    "depth is not expressed through padding-left",
  );

  // Identity labels truncate on one line.
  assertCssDeclarations(css, ".sidebar .tree-node-identity strong", {
    flex: "0 1 auto",
    "min-width": "0",
    "text-overflow": "ellipsis",
    "white-space": "nowrap",
  });
  assert.equal(hasCssSelector(css, ".tree-node-role"), false, "legacy role row removed");

  // Hover reveals the row action buttons.
  assert.ok(
    css.some(
      (rule) =>
        rule.selector.includes(".tree-delete-button") &&
        rule.declarations.get("opacity") === "1",
    ),
    "hover reveals the delete action",
  );
  // No scrim overlay: the row's own hover/selected background is the only
  // surface, and the row button reserves a right gutter only while the
  // actions are revealed so the label never flows under the icons.
  assert.equal(
    css.some((rule) => rule.selector.includes(".tree-node-row") && rule.selector.includes("::after")),
    false,
    "no scrim ::after behind the row actions",
  );
  for (const selector of [
    ".sidebar .tree-node > .tree-node-row:has(> .tree-delete-button):hover > .tree-node-button",
    ".sidebar .tree-node > .tree-node-row:has(> .tree-delete-button):focus-within > .tree-node-button",
  ]) {
    assertCssDeclarations(css, selector, { "padding-right": "56px" });
  }
  // The row surface stays lit while the pointer/keyboard focus sits on the
  // overlaid buttons, so they never need a background of their own.
  assertCssDeclarations(
    css,
    ".sidebar .tree-node > .tree-node-row:hover > .tree-node-button:not(.selected)",
    {
      background: "var(--bg-hover)",
      color: "var(--text-primary)",
    },
  );
  assertCssDeclarations(
    css,
    ".sidebar .tree-node > .tree-node-row:focus-within > .tree-node-button:not(.selected)",
    {
      background: "var(--bg-hover)",
      color: "var(--text-primary)",
    },
  );
  // The config/delete buttons paint no background of their own: only the row
  // surface behind them shows.
  for (const selector of [".tree-config-button:hover", ".tree-delete-button:hover"]) {
    assertCssPropertyAbsent(css, selector, "background");
  }
  for (const selector of [
    ".sidebar .tree-node > .tree-node-row > .tree-config-button",
    ".sidebar .tree-node > .tree-node-row > .tree-delete-button",
  ]) {
    assertCssDeclarations(css, selector, { "z-index": "2" });
  }
  // The provider badge yields to the label when the row runs out of width.
  assertCssDeclarations(css, ".sidebar .tree-node-provider-badge--hidden", {
    display: "none",
  });
});

test("tree inline status CSS restores per-status colors while legacy dead CSS stays absent", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));
  const allSelectors = css.map((rule) => rule.selector).join(" ");

  // Legacy dead CSS stays gone.
  for (const legacy of [
    "--tree-status-neutral-indicator",
    ".status-dot",
    ".tree-node-root",
    ".tree-node-selected-dot",
    "@keyframes status-pulse",
    "@keyframes tree-status-waiting-pulse",
  ]) {
    assert.equal(allSelectors.includes(legacy), false, `legacy ${legacy} removed`);
  }
  assert.equal(
    css.some((rule) => rule.selector === ".status-dot" || rule.selector.startsWith(".status-dot.")),
    false,
    "no status-dot rules",
  );

  // The inline status dot is a 7px round marker, coloured per status.
  assertCssDeclarations(css, ".sidebar .tree-inline-status", {
    width: "7px",
    height: "7px",
    "border-radius": "999px",
  });
  for (const [selector, color] of [
    [".sidebar .tree-inline-status.todo", "#a8a29e"],
    [".sidebar .tree-inline-status.done", "#a8a29e"],
    [".sidebar .tree-inline-status.doing", "#16a34a"],
    [".sidebar .tree-inline-status.waiting-approval", "#ca8a04"],
    [".sidebar .tree-inline-status.waiting-subagent", "#2563eb"],
    [".sidebar .tree-inline-status.waiting-eventtool", "#9333ea"],
  ] as const) {
    assertCssDeclarations(css, selector, { background: color });
  }
});

test("thread rows expose a config button routed to onOpenConfig and no context menu", () => {
  const node = makeNode("root-alpha", { type: "final", result: { type: "completed" } }, [], { label: "Alpha project" });
  const opened: string[] = [];
  const markup = renderNode(node, { onOpenConfig: (threadId) => opened.push(threadId) });
  assert.match(markup, /class="ui-row__act tree-config-button"/);
  assert.match(markup, /aria-label="Configure thread Alpha project"/);
  assert.match(markup, /class="ui-row__act ui-row__act--danger tree-delete-button"/);
  assert.doesNotMatch(markup, /oncontextmenu/i);
  const rendered: { element: React.ReactNode } = { element: null };
  function Harness() {
    rendered.element = AgentTreeNode({
      collapsedSet: new Set(),
      deletingThreadIds: new Set(),
      node,
      depth: 1,
      onArchiveRootThread: () => {},
      onArchiveThread: () => {},
      onSelect: () => {},
      onToggle: () => {},
      onOpenConfig: (threadId) => opened.push(threadId),
      selectedThreadId: null,
    });
    return rendered.element;
  }
  renderToStaticMarkup(<Harness />);
  const configButton = findElementByClassName(rendered.element, "tree-config-button");
  assert.ok(configButton);
  (configButton.props.onClick as (event: { stopPropagation: () => void }) => void)({ stopPropagation: () => {} });
  assert.deepEqual(opened, ["root-alpha"]);
});

test("AgentTreeNode shows provider badges for acp and native Morpheus threads", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("en");
    const acpNode = makeNode(
      "codex-agent",
      { type: "active", activeFlags: ["running"] },
      [],
      {
        label: "/codex-agent",
        threadProviderId: "codex-acp",
        threadProviderKind: "acp",
      },
    );
    const acpMarkup = renderNode(acpNode);
    assert.match(
      acpMarkup,
      /<strong title="\/codex-agent">codex-agent<\/strong><span class="tree-node-provider-badge" title="Agent: Codex" aria-label="Agent: Codex">Codex<\/span>/,
    );
    assert.match(acpMarkup, /aria-label="\/codex-agent, Codex, Active"/);
    assert.match(acpMarkup, /class="tree-node-provider-badge"/);

    const nativeNode = makeNode(
      "native-agent",
      { type: "active", activeFlags: ["running"] },
      [],
      { label: "/native-agent", threadProviderId: "native", threadProviderKind: "native" },
    );
    const nativeMarkup = renderNode(nativeNode);
    assert.match(
      nativeMarkup,
      /<strong title="\/native-agent">native-agent<\/strong><span class="tree-node-provider-badge" title="Agent: Morpheus" aria-label="Agent: Morpheus">Morpheus<\/span>/,
    );
    assert.match(nativeMarkup, /aria-label="\/native-agent, Morpheus, Active"/);
    // Legacy payloads without provider metadata are native too and show the
    // Morpheus badge.
    const legacyMarkup = renderNode(
      makeNode("legacy-agent", { type: "active", activeFlags: ["running"] }, [], {
        label: "/legacy-agent",
      }),
    );
    assert.match(
      legacyMarkup,
      /<span class="tree-node-provider-badge" title="Agent: Morpheus" aria-label="Agent: Morpheus">Morpheus<\/span>/,
    );
    // Placeholder rows have no thread and never render a badge.
    const placeholderMarkup = renderNode({
      key: "pending",
      label: "pending",
      placeholderStatus: "Starting worker…",
      thread: null,
      threadId: "pending",
      isPlaceholder: true,
      descendantCount: 0,
      children: [],
    });
    assert.doesNotMatch(placeholderMarkup, /tree-node-provider-badge/);
  } finally {
    localeStore.setPreference(previousLocale);
  }
});
