import test from "node:test";
import ts from "typescript";
import assert from "node:assert/strict";
import {
  assertCssPropertyAbsent,
  assertCssDeclarations,
  hasCssSelector,
  readCss,
} from "../test/cssSource";
import {
  compactText,
  findNodes,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
} from "../test/tsxSource";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { localeStore } from "../i18n";
import {
  buildCloudAgentTree,
  type CloudAgentRow,
  type CloudAgentTreeNode,
} from "../lib/cloudAgent";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const { CloudAgentSidebarGroup, resolveCloudAgentFocusableThreadId } =
  await import("./CloudAgentSidebar");

function makeNode(threadId: string, children: CloudAgentTreeNode[] = []): CloudAgentTreeNode {
  return { row: makeRow(threadId, threadId), depth: 0, children };
}

function makeRow(
  threadId: string,
  name: string,
  parentThreadId?: string,
): CloudAgentRow {
  return {
    threadId,
    parentThreadId: parentThreadId ?? null,
    name,
    status: "running",
    statusLabel: "running",
  } as CloudAgentRow;
}

function renderSidebar(
  rows: CloudAgentRow[],
  state: "loading" | "ready" | "error" = "ready",
  selectedThreadId: string | null = null,
  extra: Partial<React.ComponentProps<typeof CloudAgentSidebarGroup>> = {},
) {
  return renderToStaticMarkup(
    <CloudAgentSidebarGroup
      rows={rows}
      state={state}
      selectedThreadId={selectedThreadId}
      onSelect={() => {}}
      onRetry={() => {}}
      {...extra}
    />,
  );
}

test("cloud sidebar renders loading, error with retry, and empty states", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const loading = renderSidebar([], "loading");
    assert.match(loading, /Loading…/);

    const error = renderSidebar([], "error");
    assert.match(error, /role="alert"/);
    assert.match(error, /Could not load|Failed to load/);
    assert.match(error, /Retry/);

    const empty = renderSidebar([], "ready");
    assert.match(empty, /No cloud Agents yet\./);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("cloud sidebar renders a single-line parent/child tree with selected state and no subtitle", () => {
  const rows = [
    makeRow("parent", "客服助手"),
    makeRow("child", "报价子任务", "parent"),
    makeRow("sibling", "发布机器人"),
  ];
  const markup = renderSidebar(rows, "ready", "parent");

  assert.match(markup, /role="treeitem"[^>]*aria-level="2"[^>]*aria-selected="true"/);
  assert.match(markup, /aria-level="3"/);
  assert.match(markup, /class="cloud-agent-sidebar-row selected"/);
  assert.match(markup, /客服助手/);
  assert.match(markup, /报价子任务/);
  assert.match(markup, /发布机器人/);
  // No subtitle, count, or legacy head in the redesigned cloud rows.
  assert.doesNotMatch(markup, /cloud-agent-sidebar-sub/);
  assert.doesNotMatch(markup, /cloud-agent-dot/);
  assert.doesNotMatch(markup, /cloud-agent-sidebar-head/);
  // Without an onDelete handler no delete button is rendered.
  assert.doesNotMatch(markup, /cloud-agent-sidebar-delete/);
  assert.doesNotMatch(markup, /tree-delete-button/);
  assert.doesNotMatch(markup, /class="cloud-agent-sidebar-status"/);
  assert.match(markup, /class="cloud-agent-sidebar-list"/);
  assert.match(markup, /class="cloud-agent-sidebar-children"/);
  assert.match(
    markup,
    /class="ui-disclosure__chevron is-open cloud-agent-sidebar-chevron" data-disclosure-state="expanded"/,
  );
  // Every cloud row keeps a single-line status dot.
  assert.doesNotMatch(markup, /cloud-agent-sidebar-selected-dot/);
  assert.match(markup, /class="cloud-agent-sidebar-status-dot running" title="running" aria-hidden="true"/);
});

test("cloud sidebar status dot prefers loaded thread lifecycle and falls back to row status", () => {
  const rows = [
    makeRow("done-thread", "已完成"),
    makeRow("doing-thread", "运行中"),
    makeRow("unloaded-thread", "回退"),
  ];
  const markup = renderSidebar(rows, "ready", null, {
    threadStatusByThreadId: new Map([
      ["done-thread", "done"],
      ["doing-thread", "doing"],
    ]),
  });

  assert.match(
    markup,
    /data-thread-id="done-thread"[\s\S]*class="cloud-agent-sidebar-status-dot done"/,
  );
  assert.match(
    markup,
    /data-thread-id="doing-thread"[\s\S]*class="cloud-agent-sidebar-status-dot doing"/,
  );
  assert.match(
    markup,
    /data-thread-id="unloaded-thread"[\s\S]*class="cloud-agent-sidebar-status-dot running"/,
  );
});

test("cloud sidebar maps all thread lifecycle classes to workspace tab dot colors", () => {
  const cloudCss = readCss(new URL("./CloudAgentConsole.css", import.meta.url));
  for (const [statusClass, color] of [
    ["doing", "#16a34a"],
    ["waiting-approval", "#ca8a04"],
    ["waiting-subagent", "#2563eb"],
    ["waiting-eventtool", "#9333ea"],
    ["waiting-subscription", "#0891b2"],
    ["blocked", "#d97706"],
    ["done", "#a8a29e"],
  ] as const) {
    assertCssDeclarations(cloudCss, `.cloud-agent-sidebar-status-dot.${statusClass}`, {
      background: color,
    });
  }
});

test("App passes loaded cloud thread lifecycle statuses to the cloud sidebar", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const statusMap = findNodes(app, ts.isVariableDeclaration).find(
    (declaration) => declaration.name.getText() === "cloudThreadStatusByThreadId",
  );
  assert.ok(statusMap, "cloudThreadStatusByThreadId memo");
  const mapText = compactText(statusMap!.initializer!);
  assert.ok(mapText.includes("!cloudThreadIds.has(thread.id)"), "skips threads not in the cloud set");
  assert.ok(mapText.includes("!loadedThreadIdsRef.current.has(thread.id)"), "skips loaded threads");
  assert.ok(mapText.includes("threadStatusClass(thread.lifecycleStatus)"), "maps lifecycle to a status class");
  const group = jsxElements(app, "CloudAgentSidebarGroup")[0];
  assert.ok(group, "CloudAgentSidebarGroup render site");
  assert.equal(
    jsxPropExpression(group!, "threadStatusByThreadId")?.getText(),
    "cloudThreadStatusByThreadId",
  );
});

test("cloud agent styles are eagerly loaded with the app entry", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  // A static side-effect import keeps the stylesheet on the entry chunk.
  assert.ok(
    app.statements.some(
      (statement) =>
        ts.isImportDeclaration(statement) &&
        statement.moduleSpecifier.getText() === '"./components/CloudAgentConsole.css"',
    ),
    "CloudAgentConsole.css imported eagerly",
  );
  const cloudCss = readCss(new URL("./CloudAgentConsole.css", import.meta.url));
  for (const selector of [
    ".cloud-agent-sidebar-row",
    ".cloud-thread-status",
    ".workspace-tab-panel.cloud-thread-panel",
    ".composer-blocked-reason",
    ".composer-input:disabled",
  ]) {
    assert.ok(hasCssSelector(cloudCss, selector), `${selector} styled`);
  }
});

test("cloud sidebar tree rows are keyboard focusable with roving tabindex", () => {
  const rows = [makeRow("parent", "客服助手"), makeRow("child", "报价子任务", "parent")];
  const markup = renderSidebar(rows, "ready", null);
  assert.match(markup, /data-thread-id="parent"[^>]*tabindex="0"|tabindex="0"[^>]*data-thread-id="parent"/);
  assert.match(markup, /data-thread-id="child"[^>]*tabindex="-1"|tabindex="-1"[^>]*data-thread-id="child"/);
  assert.match(
    markup,
    /class="ui-disclosure__chevron is-open cloud-agent-sidebar-chevron" data-disclosure-state="expanded"/,
  );
});

test("collapsed cloud parents fall back to the first visible roving target", () => {
  const rows = [
    makeRow("parent", "客服助手"),
    makeRow("child", "报价子任务", "parent"),
    makeRow("sibling", "发布机器人"),
  ];
  const tree = buildCloudAgentTree(rows);

  assert.equal(
    resolveCloudAgentFocusableThreadId(tree, new Set(), "child"),
    "child",
  );
  assert.equal(
    resolveCloudAgentFocusableThreadId(tree, new Set(["parent"]), "child"),
    "parent",
  );
  assert.equal(
    resolveCloudAgentFocusableThreadId(tree, new Set(["parent"]), "sibling"),
    "sibling",
  );
  const nested = [
    makeNode("parent", [
      makeNode("child", [makeNode("grandchild")]),
    ]),
    makeNode("sibling"),
  ];
  assert.equal(
    resolveCloudAgentFocusableThreadId(nested, new Set(["child"]), "grandchild"),
    "child",
  );
  assert.equal(
    resolveCloudAgentFocusableThreadId(nested, new Set(["parent"]), "grandchild"),
    "parent",
  );
});

test("cloud sidebar uses the local VS Code guide geometry and the shared centered popup frame", () => {
  const cloudCss = readCss(new URL("./CloudAgentConsole.css", import.meta.url));
  const appCss = readCss(new URL("../styles.css", import.meta.url));

  // Same 16px depth step and per-node guide/elbow geometry as the local tree.
  assertCssDeclarations(cloudCss, ".cloud-agent-sidebar-list::before", {
    left: "14px",
    top: "-22px",
    height: "22px",
  });
  assertCssDeclarations(cloudCss, ".cloud-agent-sidebar-node", {
    "--cloud-guide-x": "calc(14px + var(--cloud-depth, 0) * 16px)",
  });
  assertCssDeclarations(cloudCss, ".cloud-agent-sidebar-node::before", {
    left: "var(--cloud-guide-x)",
    top: "0",
    bottom: "0",
  });
  assertCssDeclarations(cloudCss, ".cloud-agent-sidebar-node:last-child::before", {
    bottom: "auto",
    height: "16px",
  });
  assert.equal(
    cloudCss.some((rule) => rule.selector.includes(".cloud-agent-sidebar-node::after")),
    false,
    "no ::after guide",
  );
  assertCssDeclarations(cloudCss, ".cloud-agent-sidebar-children::before", {
    left: "calc(14px + (var(--cloud-depth, 0) + 1) * 16px)",
    top: "-16px",
    height: "16px",
  });
  assertCssDeclarations(cloudCss, ".cloud-agent-sidebar-row", {
    width: "calc(100% - var(--cloud-guide-x) - 1px)",
    "margin-left": "calc(var(--cloud-guide-x) + 1px)",
  });
  assertCssDeclarations(cloudCss, ".cloud-agent-sidebar-status-dot.running", {
    background: "#16a34a",
  });
  assertCssDeclarations(cloudCss, ".cloud-agent-sidebar-status-dot.failed", {
    background: "#d97706",
  });
  for (const selector of [
    ".cloud-agent-sidebar-status-dot.stopped",
    ".cloud-agent-sidebar-status-dot.unknown",
  ]) {
    assertCssDeclarations(cloudCss, selector, { background: "#a8a29e" });
  }

  // Local and cloud add dialogs share one centered ~600px popup frame.
  assertCssDeclarations(appCss, ".new-thread-dialog-layer", {
    position: "fixed",
    inset: "0",
    "place-items": "center",
    padding: "16px",
    background: "rgba(12, 12, 14, 0.32)",
  });
  assertCssDeclarations(appCss, ".new-thread-dialog-shell", {
    width: "min(600px, calc(100vw - 32px))",
    "max-height": "min(720px, calc(100vh - 32px))",
    overflow: "auto",
  });
  assertCssDeclarations(cloudCss, ".cloud-agent-create-dialog-root .cloud-agent-wizard-layer", {
    position: "fixed",
    inset: "0",
    "z-index": "95",
    "align-items": "flex-start",
    "justify-content": "center",
    padding: "16px",
    background: "rgba(12, 12, 14, 0.32)",
  });
  assertCssDeclarations(cloudCss, ".cloud-agent-create-dialog-root .cloud-agent-wizard", {
    width: "min(600px, calc(100vw - 32px))",
    "max-height": "min(720px, calc(100vh - 32px))",
    margin: "auto",
    overflow: "auto",
  });
  assertCssDeclarations(cloudCss, ".cloud-agent-wizard-body", {
    "grid-template-columns": "minmax(0, 1fr)",
  });
  assert.equal(
    cloudCss.some((rule) => rule.selector.includes(".cloud-agent-wizard-aside")),
    false,
    "wizard aside removed",
  );
});

test("cloud sidebar rows expose a hover delete button only when onDelete is provided", () => {
  const rows = [makeRow("cloud-1", "客服助手")];
  const markup = renderSidebar(rows, "ready", null, {
    onDelete: () => {},
    deletingThreadIds: new Set<string>(),
  });
  assert.match(markup, /class="cloud-agent-sidebar-delete"/);
  assert.match(markup, /aria-label="(删除云端 Agent|Delete cloud Agent) 客服助手"/);
  assert.match(markup, /title="(删除云端 Agent|Delete cloud Agent) 客服助手"/);
  assert.match(markup, /<svg/);
});

test("cloud sidebar rows expose a hover config button only when onOpenThreadConfig is provided", () => {
  const rows = [makeRow("cloud-1", "客服助手")];
  const without = renderSidebar(rows, "ready", null);
  assert.doesNotMatch(without, /cloud-agent-sidebar-config/);
  const markup = renderSidebar(rows, "ready", null, {
    onOpenThreadConfig: () => {},
    onDelete: () => {},
    deletingThreadIds: new Set<string>(),
  });
  assert.match(markup, /class="cloud-agent-sidebar-config"/);
  assert.match(markup, /aria-label="(配置 Thread|Configure thread) 客服助手"/);
  assert.match(markup, /title="(配置 Thread|Configure thread) 客服助手"/);
  assert.match(markup, /<svg/);
});

test("cloud sidebar delete button is disabled and labelled while deleting", () => {
  const rows = [makeRow("cloud-1", "客服助手")];
  const markup = renderSidebar(rows, "ready", null, {
    onDelete: () => {},
    deletingThreadIds: new Set(["cloud-1"]),
  });
  assert.match(
    markup,
    /class="cloud-agent-sidebar-delete" aria-label="(删除中|Deleting)" title="(删除中|Deleting)" disabled=""/,
  );
  // The row itself is also disabled while deleting.
  assert.match(markup, /class="cloud-agent-sidebar-row deleting"/);
});

test("cloud sidebar surfaces a delete error inline with a dismiss action", () => {
  const rows = [makeRow("cloud-1", "客服助手")];
  const markup = renderSidebar(rows, "ready", null, {
    onDelete: () => {},
    deleteError: { threadId: "cloud-1", message: "该云端 Agent 不存在或不属于当前账号。" },
    onDismissDeleteError: () => {},
  });
  assert.match(markup, /role="alert"/);
  assert.match(markup, /该云端 Agent 不存在或不属于当前账号/);
  assert.match(markup, /关闭提示|Dismiss/);
});

test("cloud sidebar delete CSS mirrors the local tree hover/focus reveal", () => {
  const cloudCss = readCss(new URL("./CloudAgentConsole.css", import.meta.url));
  for (const selector of [".cloud-agent-sidebar-delete", ".cloud-agent-sidebar-config"]) {
    assertCssDeclarations(cloudCss, selector, {
      opacity: "0",
      "pointer-events": "none",
    });
  }
  // Hover/focus on the row reveals the actions.
  const reveals = cloudCss.filter(
    (rule) =>
      rule.declarations.has("opacity") &&
      (rule.selector.includes("+ .cloud-agent-sidebar-delete") ||
        rule.selector.includes("+ .cloud-agent-sidebar-config") ||
        rule.selector === ".cloud-agent-sidebar-config:focus-visible"),
  );
  assert.ok(reveals.length >= 2, "row hover/focus reveals the action buttons");
  for (const rule of reveals) {
    assert.equal(rule.declarations.get("opacity"), "1", rule.selector);
    assert.equal(rule.declarations.get("pointer-events"), "auto", rule.selector);
  }
  for (const selector of [
    ".cloud-agent-sidebar-delete:hover",
    ".cloud-agent-sidebar-delete:focus-visible",
  ]) {
    assertCssDeclarations(cloudCss, selector, {
      color: "#b91c1c",
    });
    assertCssPropertyAbsent(cloudCss, selector, "background");
  }
  for (const selector of [
    ".cloud-agent-sidebar-config:hover",
    ".cloud-agent-sidebar-config:focus-visible",
  ]) {
    assertCssDeclarations(cloudCss, selector, {
      color: "#18181b",
    });
    assertCssPropertyAbsent(cloudCss, selector, "background");
  }
  // Hovering/focusing an overlaid action keeps the row's own hover surface
  // lit instead of giving the button a separate background.
  for (const selector of [
    ".cloud-agent-sidebar-node:has(> .cloud-agent-sidebar-config:hover) > .cloud-agent-sidebar-row:not(.selected)",
    ".cloud-agent-sidebar-node:has(> .cloud-agent-sidebar-delete:hover) > .cloud-agent-sidebar-row:not(.selected)",
    ".cloud-agent-sidebar-node:has(> .cloud-agent-sidebar-config:focus-visible) > .cloud-agent-sidebar-row:not(.selected)",
    ".cloud-agent-sidebar-node:has(> .cloud-agent-sidebar-delete:focus-visible) > .cloud-agent-sidebar-row:not(.selected)",
  ]) {
    assertCssDeclarations(cloudCss, selector, {
      background: "rgba(0, 0, 0, 0.04)",
    });
  }
  // The row reserves a right gutter so the name never sits under the config + delete icons.
  assertCssDeclarations(cloudCss, ".cloud-agent-sidebar-row", {
    padding: "4px 56px 4px 7px",
  });
});
