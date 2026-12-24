import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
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
  const cloudCss = readFileSync(
    new URL("./CloudAgentConsole.css", import.meta.url),
    "utf8",
  );
  for (const [statusClass, color] of [
    ["doing", "#16a34a"],
    ["waiting-approval", "#ca8a04"],
    ["waiting-subagent", "#2563eb"],
    ["waiting-eventtool", "#9333ea"],
    ["waiting-subscription", "#0891b2"],
    ["blocked", "#d97706"],
    ["done", "#a8a29e"],
  ]) {
    assert.match(
      cloudCss,
      new RegExp(
        `\\.cloud-agent-sidebar-status-dot\\.${statusClass} \\{[\\s\\S]*background: ${color};`,
      ),
    );
  }
});

test("App passes loaded cloud thread lifecycle statuses to the cloud sidebar", () => {
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  assert.match(
    appSource,
    /cloudThreadStatusByThreadId = useMemo\(\(\) => \{[\s\S]*!cloudThreadIds\.has\(thread\.id\)[\s\S]*!loadedThreadIdsRef\.current\.has\(thread\.id\)[\s\S]*threadStatusClass\(thread\.lifecycleStatus\)/,
  );
  assert.match(
    appSource,
    /<CloudAgentSidebarGroup[\s\S]*threadStatusByThreadId=\{cloudThreadStatusByThreadId\}/,
  );
});

test("cloud agent styles are eagerly loaded with the app entry", () => {
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  assert.ok(appSource.includes('import "./components/CloudAgentConsole.css";'));
  const cloudCss = readFileSync(
    new URL("./CloudAgentConsole.css", import.meta.url),
    "utf8",
  );
  for (const selector of [
    ".cloud-agent-sidebar-row",
    ".cloud-thread-status",
    ".workspace-tab-panel.cloud-thread-panel",
    ".composer-blocked-reason",
    ".composer-input:disabled",
  ]) {
    assert.match(cloudCss, new RegExp(selector.replace(/\./g, "\\.")));
  }
});

test("cloud sidebar tree rows are keyboard focusable with roving tabindex", () => {
  const rows = [makeRow("parent", "客服助手"), makeRow("child", "报价子任务", "parent")];
  const markup = renderSidebar(rows, "ready", null);
  assert.match(markup, /data-thread-id="parent"[^>]*tabindex="0"|tabindex="0"[^>]*data-thread-id="parent"/);
  assert.match(markup, /data-thread-id="child"[^>]*tabindex="-1"|tabindex="-1"[^>]*data-thread-id="child"/);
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
  const cloudCss = readFileSync(
    new URL("./CloudAgentConsole.css", import.meta.url),
    "utf8",
  );
  const appCss = readFileSync(new URL("../styles.css", import.meta.url), "utf8");

  // Same 16px depth step and per-node guide/elbow geometry as the local tree.
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-list::before \{[\s\S]*left: 14px;[\s\S]*top: -22px;[\s\S]*height: 22px;/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-node \{[\s\S]*--cloud-guide-x: calc\(14px \+ var\(--cloud-depth, 0\) \* 16px\);/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-node::before \{[\s\S]*left: var\(--cloud-guide-x\);[\s\S]*top: 0;[\s\S]*bottom: 0;/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-node:last-child::before \{[\s\S]*bottom: auto;[\s\S]*height: 16px;/,
  );
  assert.doesNotMatch(cloudCss, /\.cloud-agent-sidebar-node::after \{/);
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-children::before \{[\s\S]*left: calc\(14px \+ \(var\(--cloud-depth, 0\) \+ 1\) \* 16px\);[\s\S]*top: -16px;[\s\S]*height: 16px;/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-row \{[\s\S]*width: calc\(100% - var\(--cloud-guide-x\) - 1px\);[\s\S]*margin-left: calc\(var\(--cloud-guide-x\) \+ 1px\);/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-status-dot\.running \{[\s\S]*background: #16a34a;/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-status-dot\.failed \{[\s\S]*background: #d97706;/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-status-dot\.stopped,[\s\S]*\.cloud-agent-sidebar-status-dot\.unknown \{[\s\S]*background: #a8a29e;/,
  );

  // Local and cloud add dialogs share one centered ~600px popup frame.
  assert.match(
    appCss,
    /\.new-thread-dialog-layer \{[\s\S]*position: fixed;[\s\S]*inset: 0;[\s\S]*place-items: center;[\s\S]*padding: 16px;[\s\S]*background: rgba\(12, 12, 14, 0\.32\);/,
  );
  assert.match(
    appCss,
    /\.new-thread-dialog-shell \{[\s\S]*width: min\(600px, calc\(100vw - 32px\)\);[\s\S]*max-height: min\(720px, calc\(100vh - 32px\)\);[\s\S]*overflow: auto;/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-create-dialog-root \.cloud-agent-wizard-layer \{[\s\S]*position: fixed;[\s\S]*inset: 0;[\s\S]*z-index: 95;[\s\S]*align-items: flex-start;[\s\S]*justify-content: center;[\s\S]*padding: 16px;[\s\S]*background: rgba\(12, 12, 14, 0\.32\);/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-create-dialog-root \.cloud-agent-wizard \{[\s\S]*width: min\(600px, calc\(100vw - 32px\)\);[\s\S]*max-height: min\(720px, calc\(100vh - 32px\)\);[\s\S]*margin: auto;[\s\S]*overflow: auto;/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-wizard-body \{[\s\S]*grid-template-columns: minmax\(0, 1fr\);/,
  );
  assert.doesNotMatch(cloudCss, /\.cloud-agent-wizard-aside/);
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
  const cloudCss = readFileSync(
    new URL("./CloudAgentConsole.css", import.meta.url),
    "utf8",
  );
  assert.match(cloudCss, /\.cloud-agent-sidebar-delete \{[\s\S]*opacity: 0;\n\s*pointer-events: none;/);
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-row:hover \+ \.cloud-agent-sidebar-delete,[\s\S]*\.cloud-agent-sidebar-row:focus-visible \+ \.cloud-agent-sidebar-delete \{[\s\S]*opacity: 1;[\s\S]*pointer-events: auto;/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-config \{[\s\S]*opacity: 0;\n\s*pointer-events: none;/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-row:hover \+ \.cloud-agent-sidebar-config,[\s\S]*\.cloud-agent-sidebar-row:focus-visible \+ \.cloud-agent-sidebar-config,[\s\S]*\.cloud-agent-sidebar-config:focus-visible \{[\s\S]*opacity: 1;[\s\S]*pointer-events: auto;/,
  );
  assert.match(
    cloudCss,
    /\.cloud-agent-sidebar-delete:hover,[\s\S]*\.cloud-agent-sidebar-delete:focus-visible \{[\s\S]*background: rgba\(185, 28, 28, 0\.1\);[\s\S]*color: #b91c1c;/,
  );
  // The row reserves a right gutter so the name never sits under the config + delete icons.
  assert.match(cloudCss, /\.cloud-agent-sidebar-row \{[\s\S]*padding: 4px 56px 4px 7px;/);
});
