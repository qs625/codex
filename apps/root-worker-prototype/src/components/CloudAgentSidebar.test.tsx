import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { localeStore } from "../i18n";
import type { CloudAgentRow } from "../lib/cloudAgent";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const { CloudAgentSidebarGroup } = await import("./CloudAgentSidebar");

function makeRow(
  threadId: string,
  name: string,
  parentThreadId?: string,
): CloudAgentRow {
  return {
    threadId,
    parentThreadId: parentThreadId ?? null,
    sandboxSessionId: "session",
    endpointUrl: "https://example.test",
    name,
    description: "",
    botName: "bot",
    appId: "app",
    profileName: "profile",
    identity: "bot",
    statusRaw: "running",
    status: "running",
    statusLabel: "running",
    createdAt: "2026-12-20T00:00:00Z",
  } as CloudAgentRow;
}

function renderSidebar(
  rows: CloudAgentRow[],
  state: "loading" | "ready" | "error" = "ready",
  selectedThreadId: string | null = null,
) {
  return renderToStaticMarkup(
    <CloudAgentSidebarGroup
      rows={rows}
      state={state}
      selectedThreadId={selectedThreadId}
      onSelect={() => {}}
      onRetry={() => {}}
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
  // No subtitle, count, or status dot in the redesigned cloud rows.
  assert.doesNotMatch(markup, /cloud-agent-sidebar-sub/);
  assert.doesNotMatch(markup, /cloud-agent-dot/);
  assert.doesNotMatch(markup, /cloud-agent-sidebar-head/);
});

test("cloud sidebar tree rows are keyboard focusable with roving tabindex", () => {
  const rows = [makeRow("parent", "客服助手"), makeRow("child", "报价子任务", "parent")];
  const markup = renderSidebar(rows, "ready", null);
  assert.match(markup, /data-thread-id="parent"[^>]*tabindex="0"|tabindex="0"[^>]*data-thread-id="parent"/);
  assert.match(markup, /data-thread-id="child"[^>]*tabindex="-1"|tabindex="-1"[^>]*data-thread-id="child"/);
});
