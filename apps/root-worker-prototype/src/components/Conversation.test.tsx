import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertCssDeclarations,
  cssRulesFor,
  readCss,
} from "../test/cssSource";
import {
  assertCompactAbsent,
  assertCompactContains,
  assertIdentifiersAbsent,
  compactText,
  findNodes,
  functionBody,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
  variableInitializer,
} from "../test/tsxSource";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  ActivityFoldRow,
  ApprovalRequestsPanel,
  UserInputRequestsPanel,
  ArtifactRow,
  CompactRow,
  ContextRow,
  EventRow,
  MessageRow,
  McpInputClusterRow,
  ReplyCardRow,
  ThinkingIndicator,
  ToolRow,
} from "./Conversation";
import {
  TERMINAL_OUTPUT_PREVIEW_RESET_SEQUENCE,
  planTerminalOutputPreviewWrite,
} from "./TerminalOutputView";
import { AnnotationInputInspector } from "./AnnotationInputInspector";
import {
  ConversationVirtualList,
  buildConversationRowClassName,
  classifyConversationContainerResize,
  conversationCellInstanceKey,
  createConversationCellMeasurementBatcher,
  createConversationResizeSettle,
  decideConversationCellMeasurement,
  defaultToolCellOpen,
  hasPendingPriorityScrollRequest,
  planConversationCellMeasurement,
  planFocusedItemScrollAttempt,
  resolveToolCellOpen,
  retainLiveToolCellOpenOverrides,
  shouldHandleFocusedItemRequest,
  updateToolCellOpenOverrides,
} from "./ConversationVirtualList";
import {
  buildConversationState,
} from "../lib/conversation";
import { filterConversationCellsForDisplay } from "../lib/conversationPresentation";
import { planConversationContentChangeScroll } from "../lib/conversationScroll";
import { normalizeThreadSnapshot } from "../lib/thread";
import { buildConversationCells } from "../lib/conversationCompact";
import { placeRetryRowAfterAnchor } from "../lib/retryRowState";
import type { ConversationCell, ConversationEntry, Thread } from "../types";

test("retry row stays after the anchor entry when later tools merge into the same cell", () => {
  const tool = (id: string, turnId: string): ConversationEntry => ({
    id,
    turnId,
    kind: "tool",
    author: "Agent",
    role: "agent",
    text: id,
    timestamp: "17:16",
    attachments: [],
    toolStatus: "completed",
  });
  // The retry fires after tool-b; tool-c arrives later in the same turn and is
  // merged into the same cell (cell id stays "tool-b", now the last cell).
  const cells = buildConversationCells([
    tool("tool-a", "turn-1"),
    tool("tool-b", "turn-2"),
    tool("tool-c", "turn-2"),
  ]);
  const placement = placeRetryRowAfterAnchor(cells, {
    cellId: "tool-b",
    entryId: "tool-b",
  });
  assert.equal(placement.extraRowIndex, 1);

  const markup = renderToStaticMarkup(
    <ConversationVirtualList
      cells={placement.cells}
      extraRows={[
        {
          index: placement.extraRowIndex!,
          id: "retry:turn-2",
          estimatedHeight: 19,
          node: <div data-test-retry-row="true" />,
        },
      ]}
      containerRef={React.createRef<HTMLDivElement>()}
      focusedItem={null}
      onOpenLocalFile={() => {}}
      onOpenArtifactUrl={() => {}}
      searchCurrentCellId={null}
      searchMatchCellIds={new Set()}
    />,
  );
  const anchorIndex = markup.indexOf('data-conversation-entry-ids="tool-b"');
  const retryIndex = markup.indexOf("data-test-retry-row");
  const laterIndex = markup.indexOf('data-conversation-entry-ids="tool-c"');
  assert.ok(anchorIndex >= 0 && retryIndex >= 0 && laterIndex >= 0);
  assert.ok(anchorIndex < retryIndex, "retry row must follow the anchor entry");
  assert.ok(retryIndex < laterIndex, "later merged entries must stay behind the retry row");
});

test("virtual list renders every grouped patch with its own file/status controls; singleton stays direct", () => {
  const patch = (id: string, status: string): ConversationEntry => ({
    id, turnId: "patch-turn", kind: "tool", author: "Agent", role: "agent",
    text: "", timestamp: "", attachments: [],
    fileChange: { type: "fileChange", id, status, changes: [
      { path: `${id}.ts`, kind: "add", diff: id },
      { path: "same.ts", kind: "add", diff: id },
    ] },
  });
  const entries = [patch("first", "completed"), patch("second", "inProgress"), patch("third", "failed")];
  const render = (values: ConversationEntry[]) => renderToStaticMarkup(
    <ConversationVirtualList
      cells={buildConversationCells(values)}
      containerRef={React.createRef<HTMLDivElement>()}
      focusedItem={null}
      onOpenLocalFile={() => {}}
      onOpenArtifactUrl={() => {}}
      onOpenRecordedPatch={() => {}}
      searchCurrentCellId={null}
      searchMatchCellIds={new Set()}
    />,
  );
  const group = render(entries);
  assert.match(group, /data-conversation-entry-count="3"/);
  assert.match(group, /tool-v3-summary-badge doing/);
  assert.match(group, /tool-v3-summary-badge blocked/);
  assert.match(group, /tool-v3-summary-badge done/);
  for (const id of ["first", "second", "third"]) {
    assert.match(group, new RegExp(`data-conversation-entry-ids="${id}"`));
    assert.match(group, new RegExp(`data-patch-file-path="${id}.ts"`));
  }
  // Counted from the entries, never from a copied sample number.
  const expectedFileRows = entries.reduce((sum, entry) => sum + (entry.fileChange?.changes.length ?? 0), 0);
  assert.equal((group.match(/data-patch-file-path=/g) ?? []).length, expectedFileRows);
  assert.equal((group.match(/aria-disabled="true"/g) ?? []).length, 2);
  assert.equal((group.match(/aria-disabled="false"/g) ?? []).length, 4);
  const single = render([entries[0]!]);
  assert.doesNotMatch(single, /data-tool-category="group"/);
  assert.equal((single.match(/data-patch-file-path=/g) ?? []).length, 2);
  assert.match(single, /aria-expanded="false"/);
});

test("a patch merged with ordinary tools renders as one peer row inside the group, not a nested group", () => {
  const patch: ConversationEntry = {
    id: "patch", turnId: "turn-1", kind: "tool", author: "Agent", role: "agent",
    text: "apply_patch · completed · a.ts", timestamp: "", attachments: [],
    fileChange: { type: "fileChange", id: "patch", status: "failed", changes: [
      { path: "a.ts", kind: "add", diff: "a" },
    ] },
  };
  const tool = (id: string): ConversationEntry => ({
    id, turnId: "turn-1", kind: "tool", author: "Agent", role: "agent",
    text: id, timestamp: "", attachments: [], toolStatus: "completed",
  });
  const markup = renderToStaticMarkup(
    <ConversationVirtualList
      cells={buildConversationCells([tool("before"), patch, tool("after")])}
      containerRef={React.createRef<HTMLDivElement>()}
      focusedItem={null}
      onOpenLocalFile={() => {}}
      onOpenArtifactUrl={() => {}}
      onOpenRecordedPatch={() => {}}
      searchCurrentCellId={null}
      searchMatchCellIds={new Set()}
    />,
  );
  // One group cell, three entries, order preserved.
  assert.match(markup, /data-conversation-entry-count="3"/);
  assert.match(markup, /data-tool-group-entry-ids="before patch after"/);
  // The group body's aria-label wording is unchanged.
  assert.match(markup, /aria-label="Tool transactions"/);
  // The patch still renders its per-file list (one row per recorded file).
  assert.match(markup, /data-patch-file-path="a.ts"/);
  assert.equal((markup.match(/data-patch-file-path=/g) ?? []).length, 1);
  // No nested group: exactly one article and one group header. The patch is a
  // peer `tool-v3-row` with its own single disclosure.
  assert.equal((markup.match(/<article\b/g) ?? []).length, 1);
  assert.equal((markup.match(/class="tool-v3-header"/g) ?? []).length, 1);
  const groupTitleIndex = markup.indexOf("<strong>Tools</strong>");
  const summaryIndex = markup.indexOf('class="tool-v3-summary"');
  const disclosureIndex = markup.indexOf(
    'class="ui-disclosure__chevron tool-v3-disclosure"',
  );
  const headerCopyIndex = markup.indexOf('class="tool-v3-header-copy"');
  assert.ok(groupTitleIndex >= 0 && disclosureIndex > groupTitleIndex);
  assert.ok(
    headerCopyIndex > disclosureIndex,
    "disclosure sits directly after the title, before the header copy",
  );
  assert.ok(summaryIndex > disclosureIndex, "summary stays right of the disclosure");
  assert.match(markup.slice(disclosureIndex), /<svg viewBox="0 0 24 24" aria-hidden="true">/);
  // The grouped patch row's own disclosure follows apply_patch; metadata stays right.
  const patchMarkup = markup.slice(markup.indexOf('data-conversation-entry-ids="patch"'));
  const patchMetaIndex = patchMarkup.indexOf('class="tool-v3-row-meta"');
  const patchDisclosureIndex = patchMarkup.indexOf(
    'class="ui-disclosure__chevron tool-v3-disclosure"',
  );
  assert.ok(patchDisclosureIndex >= 0 && patchMetaIndex > patchDisclosureIndex);
  assert.doesNotMatch(markup, /[⌄›]/);
  assert.match(markup, /class="tool-v3-row tool-v3-row-ordinary tool-v3-patch-row blocked"/);
  // The patch row is a direct child of the group body, not wrapped in a
  // cluster/second group, so it sits on the same row grid as its peers.
  assert.match(
    markup,
    /aria-label="Tool transactions" hidden=""><button type="button" class="tool-v3-row tool-v3-row-ordinary done"[^>]*>[\s\S]*?<div class="tool-v3-patch" data-conversation-entry-ids="patch">/,
  );
  // Only the group header and the patch row carry aria-expanded, both closed
  // by default: opening a group must not spill a full screen of file rows.
  assert.equal((markup.match(/aria-expanded="false"/g) ?? []).length, 2);
  assert.equal((markup.match(/aria-expanded="true"/g) ?? []).length, 0);
  // Failed patch maps to the blocked status and the failure label.
  assert.match(markup, /tool-v3-status-dot blocked/);
  assert.match(markup, /Failed/);
  // Both lists exist but are hidden until opened.
  assert.match(markup, /class="tool-v3-list" role="group" aria-label="Files in this patch" hidden=""/);
  assert.match(markup, /class="tool-v3-list" role="group" aria-label="Tool transactions" hidden=""/);
});

test("a patch with no files inside a group has no disclosure and cannot expand", () => {
  const patch: ConversationEntry = {
    id: "empty-patch", turnId: "turn-1", kind: "tool", author: "Agent", role: "agent",
    text: "", timestamp: "", attachments: [],
    fileChange: { type: "fileChange", id: "empty-patch", status: "completed", changes: [] },
  };
  const tool: ConversationEntry = {
    id: "tool", turnId: "turn-1", kind: "tool", author: "Agent", role: "agent",
    text: "tool", timestamp: "", attachments: [], toolStatus: "completed",
  };
  const markup = renderToStaticMarkup(
    <ConversationVirtualList
      cells={buildConversationCells([tool, patch])}
      containerRef={React.createRef<HTMLDivElement>()}
      focusedItem={null}
      onOpenLocalFile={() => {}}
      onOpenArtifactUrl={() => {}}
      onOpenRecordedPatch={() => {}}
      searchCurrentCellId={null}
      searchMatchCellIds={new Set()}
    />,
  );
  assert.match(markup, /File information unavailable/);
  // Only the group header exposes aria-expanded; the empty patch row does not.
  assert.equal((markup.match(/aria-expanded="false"/g) ?? []).length, 1);
  assert.doesNotMatch(markup, /data-patch-file-path=/);
  assert.doesNotMatch(markup, /aria-label="Files in this patch"/);
  assert.doesNotMatch(markup, /tool-v3-patch-row[^"]*"[^>]*aria-expanded/);
});

test("annotation input inspector renders typed input, captured model input, and provenance warning", () => {
  const annotation = {
    type: "conversationAnnotation" as const,
    id: "annotation-1",
    destinationThreadId: "thread-1",
    source: { type: "app_dom" as const, surface: "morpheus_app" },
    comment: "Clarify this.",
    selections: [],
  };
  const entry: ConversationEntry = {
    id: "user-1:annotation:0",
    kind: "message",
    author: "You",
    role: "user",
    text: "",
    timestamp: "now",
    attachments: [],
    annotation,
    structuredUserInput: annotation,
    modelInputContent: [
      { type: "input_text", text: "Conversation annotation: Clarify this." },
    ],
  };
  const markup = renderToStaticMarkup(
    <AnnotationInputInspector entry={entry} onClose={() => {}} />,
  );
  assert.match(markup, /Structured user input/);
  assert.match(markup, /Model input/);
  assert.match(markup, /Conversation annotation: Clarify this\./);
  assert.match(markup, /Display projection is not input\./);
});

test("annotation input inspector marks legacy model provenance unavailable", () => {
  const entry: ConversationEntry = {
    id: "legacy-annotation",
    kind: "message",
    author: "You",
    role: "user",
    text: "",
    timestamp: "now",
    attachments: [],
    annotation: {
      type: "conversationAnnotation",
      id: "annotation-legacy",
      destinationThreadId: "thread-1",
      source: { type: "app_dom", surface: "morpheus_app" },
      comment: "",
      selections: [],
    },
    modelInputContent: null,
  };
  const markup = renderToStaticMarkup(
    <AnnotationInputInspector entry={entry} onClose={() => {}} />,
  );
  assert.match(markup, /Unavailable for this historical item\./);
});
import { MarkdownImageBasePathProvider } from "../lib/markdown";

test("mcp input cluster shows right-aligned source header, body, and attachments without inline id", () => {
  const markup = renderToStaticMarkup(
    <McpInputClusterRow
      entries={[
        {
          id: "mcp-input-1",
          kind: "mcpInput",
          author: "system",
          role: "system",
          text: "iPad 上这个侧栏怎么收起？",
          timestamp: "16:31",
          attachments: [{ kind: "file", label: "侧栏交互说明.pdf", path: "/tmp/a.pdf" }],
          mcpInput: {
            serverName: "lark",
            source: { kind: "external_app", label: "飞书" },
          },
        },
      ]}
    />,
  );
  assert.match(markup, /data-conversation-row="mcp-input"/);
  assert.match(markup, /mcp-input-row-user/);
  assert.match(markup, /data-mcp-input-kind="external_app"/);
  assert.match(markup, /External app · 飞书/);
  assert.match(markup, /iPad 上这个侧栏怎么收起/);
  assert.match(markup, /侧栏交互说明\.pdf/);
  assert.doesNotMatch(markup, /role="button"/);
});

test("mcp input cluster renders client source as You with the user avatar", () => {
  const markup = renderToStaticMarkup(
    <McpInputClusterRow
      entries={[
        {
          id: "user-msg-1",
          kind: "mcpInput",
          author: "You",
          role: "system",
          text: "hello",
          timestamp: "09:00",
          attachments: [],
          mcpInput: {
            serverName: "client",
            source: { kind: "client" },
          },
        },
      ]}
    />,
  );
  assert.match(markup, /data-mcp-input-kind="client"/);
  assert.match(markup, /mcp-input-row-client/);
  assert.match(markup, /<div class="message-avatar user"><svg/);
  assert.match(markup, />You</);
  assert.doesNotMatch(markup, /mcp-input-source-icon/);
});

test("external mcp input clusters keep no avatar", () => {
  const markup = renderToStaticMarkup(
    <McpInputClusterRow
      entries={[
        {
          id: "mcp-input-external-avatar",
          kind: "mcpInput",
          author: "system",
          role: "system",
          text: "hello from lark",
          timestamp: "09:00",
          attachments: [],
          mcpInput: {
            serverName: "lark",
            source: { kind: "external_app", label: "飞书" },
          },
        },
      ]}
    />,
  );
  assert.match(markup, /data-mcp-input-kind="external_app"/);
  assert.doesNotMatch(markup, /message-avatar/);
});

test("mcp input cluster shows lark chat/thread chips and audit data attributes", () => {
  const markup = renderToStaticMarkup(
    <McpInputClusterRow
      entries={[
        {
          id: "mcp-input-thread",
          kind: "mcpInput",
          author: "system",
          role: "system",
          text: "话题里的正文",
          timestamp: "10:00",
          attachments: [],
          mcpInput: {
            serverName: "lark",
            source: { kind: "external_app", label: "飞书" },
            lark: {
              chatId: "oc_group",
              chatType: "group",
              threadId: "omt_1",
              senderType: "user",
            },
          },
        },
      ]}
    />,
  );
  assert.match(markup, /data-lark-chat-type="group"/);
  assert.match(markup, /data-lark-chat-id="oc_group"/);
  assert.match(markup, /data-lark-thread-id="omt_1"/);
  assert.match(markup, /data-lark-sender-type="user"/);
  assert.match(markup, /Group chat/);
  assert.match(markup, /Thread/);
  assert.match(markup, /话题里的正文/);
  // Raw ids stay in data-* only, never in the visible text.
  assert.doesNotMatch(markup, />oc_group</);
  assert.doesNotMatch(markup, />omt_1</);
});

test("mcp input cluster shows direct-message chip for p2p", () => {
  const markup = renderToStaticMarkup(
    <McpInputClusterRow
      entries={[
        {
          id: "mcp-input-p2p",
          kind: "mcpInput",
          author: "system",
          role: "system",
          text: "私聊正文",
          timestamp: "10:01",
          attachments: [],
          mcpInput: {
            serverName: "lark",
            source: { kind: "external_app", label: "飞书" },
            lark: { chatId: "oc_p2p", chatType: "p2p", threadId: null, senderType: "user" },
          },
        },
      ]}
    />,
  );
  assert.match(markup, /Direct message/);
  assert.doesNotMatch(markup, /Thread/);
});

test("mcp input cluster renders a compact quote block for a lark quoted message", () => {
  const markup = renderToStaticMarkup(
    <McpInputClusterRow
      entries={[
        {
          id: "mcp-input-quoted",
          kind: "mcpInput",
          author: "system",
          role: "system",
          text: "这条在回复上面那条",
          timestamp: "10:02",
          attachments: [],
          mcpInput: {
            serverName: "lark",
            source: { kind: "external_app", label: "飞书" },
            lark: {
              chatId: "oc_group",
              chatType: "group",
              threadId: "omt_1",
              senderType: "user",
              quoted: {
                messageId: "om_parent",
                senderName: "Bob",
                msgType: "text",
                createTime: "1700000000000",
                content: "被引用的原始消息",
              },
            },
          },
        },
      ]}
    />,
  );
  assert.match(markup, /data-conversation-quoted="lark"/);
  assert.match(markup, /class="lark-quoted"/);
  assert.match(markup, /<strong>Bob<\/strong>/);
  assert.match(markup, /被引用的原始消息/);
  assert.match(markup, /这条在回复上面那条/);
  // The short quote is not clamped and has no expand control.
  assert.doesNotMatch(markup, /lark-quoted-content is-clamped/);
  assert.doesNotMatch(markup, /lark-quoted-toggle/);
  // Message id stays out of the visible markup.
  assert.doesNotMatch(markup, />om_parent</);
});

test("mcp input cluster clamps a long lark quote to three lines and exposes full text", () => {
  const longContent = Array.from({ length: 8 }, (_, index) => `第 ${index + 1} 行引用内容`).join("\n");
  const markup = renderToStaticMarkup(
    <McpInputClusterRow
      entries={[
        {
          id: "mcp-input-quoted-long",
          kind: "mcpInput",
          author: "system",
          role: "system",
          text: "收到",
          timestamp: "10:03",
          attachments: [],
          mcpInput: {
            serverName: "lark",
            source: { kind: "external_app", label: "飞书" },
            lark: {
              chatId: "oc_group",
              chatType: "group",
              threadId: null,
              senderType: "user",
              quoted: {
                messageId: "om_long",
                senderName: "Carol",
                msgType: "text",
                createTime: null,
                content: longContent,
              },
            },
          },
        },
      ]}
    />,
  );
  assert.match(markup, /lark-quoted-content is-clamped/);
  assert.match(markup, /title="第 1 行引用内容/);
  // The toggle lives in the quote header, not below the quoted body.
  const metaStart = markup.indexOf('class="lark-quoted-meta"');
  const toggleStart = markup.indexOf("lark-quoted-toggle");
  const contentStart = markup.indexOf('class="lark-quoted-content');
  assert.ok(metaStart >= 0 && toggleStart > metaStart);
  assert.ok(contentStart > toggleStart);
  assert.match(
    markup,
    /<button[^>]*class="ui-icon-btn lark-quoted-toggle"[^>]*aria-label="Show full message"[^>]*>/,
  );
  assert.match(markup, /aria-expanded="false"/);
  assert.match(markup, /aria-controls="[^"]+"/);
  assert.match(markup, /title="Show full message"/);
  assert.match(markup, /aria-label="Show full message"/);
  // The control is icon-only: the i18n label is an accessible name, not text.
  assert.doesNotMatch(markup, />Show full message</);
  assert.doesNotMatch(markup, /class="ui-disclosure/);
  assert.match(
    markup,
    /class="ui-icon-btn lark-quoted-toggle"[^>]*><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m7 10 5 5 5-5"/,
  );
  assert.match(markup, /Carol/);
});

test("mcp input cluster without quoted keeps no quote block", () => {
  const markup = renderToStaticMarkup(
    <McpInputClusterRow
      entries={[
        {
          id: "mcp-input-plain-lark",
          kind: "mcpInput",
          author: "system",
          role: "system",
          text: "普通消息",
          timestamp: "10:04",
          attachments: [],
          mcpInput: {
            serverName: "lark",
            source: { kind: "external_app", label: "飞书" },
            lark: { chatId: "oc_group", chatType: "group", threadId: null, senderType: "user" },
          },
        },
      ]}
    />,
  );
  assert.doesNotMatch(markup, /data-conversation-quoted/);
  assert.doesNotMatch(markup, /lark-quoted/);
  assert.match(markup, /普通消息/);
});

test("activity fold renders a collapsed header with count and in-progress state", () => {
  const entries = [
    {
      id: "t1",
      kind: "tool" as const,
      author: "agent",
      role: "system" as const,
      text: "t1",
      timestamp: "12:00",
      attachments: [],
      toolName: "read_file",
      toolStatus: "completed",
    },
  ];
  const markup = renderToStaticMarkup(
    <ActivityFoldRow
      entries={entries}
      cells={[{ id: "tool-cell", kind: "tool", entries }]}
      inProgress
      isOpen={false}
      onToggleOpen={() => {}}
      selectedToolEntryId={null}
      inspectableToolTransactionIds={undefined}
      isToolInspectorOpen={false}
      onSelectToolTransaction={undefined}
      onNavigateToAgent={undefined}
      onOpenUserLink={() => {}}
    />,
  );
  assert.match(markup, /data-conversation-row="activity-fold"/);
  assert.match(markup, /aria-expanded="false"/);
  assert.match(markup, /1 activity/);
  assert.match(markup, /in progress/);
  // Collapsed: chevron points right (no `is-open`), and it is a hidden icon.
  assert.match(
    markup,
    /class="ui-disclosure__chevron fold-chevron" data-disclosure-state="collapsed" aria-hidden="true"/,
  );
  assert.doesNotMatch(markup, /fold-chevron is-open/);
  // Title, then chevron; time is pushed to the far right.
  const titleIndex = markup.indexOf('class="fold-title"');
  const timeIndex = markup.indexOf('class="fold-time"');
  const chevronIndex = markup.indexOf(
    'class="ui-disclosure__chevron fold-chevron"',
  );
  assert.ok(titleIndex >= 0 && chevronIndex > titleIndex && timeIndex > chevronIndex);
  assert.match(markup.slice(chevronIndex), /<svg viewBox="0 0 24 24" aria-hidden="true">/);
  assert.doesNotMatch(markup, /fold-dot/);
  // Collapsed: the child body is hidden.
  assert.match(markup, /class="fold-body" hidden=""/);
});

test("activity fold chevron points down when expanded", () => {
  const entries = [
    {
      id: "t1",
      kind: "tool" as const,
      author: "agent",
      role: "system" as const,
      text: "t1",
      timestamp: "12:00",
      attachments: [],
      toolName: "read_file",
      toolStatus: "completed",
    },
  ];
  const markup = renderToStaticMarkup(
    <ActivityFoldRow
      entries={entries}
      cells={[{ id: "tool-cell", kind: "tool", entries }]}
      inProgress={false}
      isOpen
      onToggleOpen={() => {}}
      selectedToolEntryId={null}
      inspectableToolTransactionIds={undefined}
      isToolInspectorOpen={false}
      onSelectToolTransaction={undefined}
      onNavigateToAgent={undefined}
      onOpenUserLink={() => {}}
    />,
  );
  assert.match(markup, /aria-expanded="true"/);
  // Expanded: chevron carries `is-open` (points down) and reports expanded.
  assert.match(
    markup,
    /class="ui-disclosure__chevron is-open fold-chevron" data-disclosure-state="expanded"/,
  );
  assert.match(
    markup,
    /<span class="ui-disclosure__chevron is-open fold-chevron" data-disclosure-state="expanded" aria-hidden="true">/,
  );
  assert.ok(
    markup.indexOf('class="ui-disclosure__chevron is-open fold-chevron"') <
      markup.indexOf('class="fold-time"'),
  );
});

test("activity fold opens the nested tool group for a focused entry", () => {
  const conversation = parseSourceFile(
    new URL("./Conversation.tsx", import.meta.url),
  );
  const activityFold = conversation.statements.find(
    (statement): statement is ts.VariableStatement =>
      ts.isVariableStatement(statement) &&
      statement.declarationList.declarations.some(
        (declaration) =>
          ts.isIdentifier(declaration.name) &&
          declaration.name.text === "ActivityFoldRow",
      ),
  );
  assert.ok(activityFold, "ActivityFoldRow production binding");
  const initializer = activityFold!.declarationList.declarations[0]!.initializer;
  assert.ok(initializer);
  const text = compactText(initializer);
  assert.ok(text.includes("focusedEntryId"));
  assert.ok(text.includes("focusedEntryToken"));
  assert.ok(text.includes("setToolOpenOverrides"));
  assert.ok(text.includes("current.get(targetCell.id)===true"));
  assert.ok(text.includes("newMap(current).set(targetCell.id,true)"));
});

test("conversation focus expands the outer activity fold and nested tool cell", () => {
  const list = parseSourceFile(
    new URL("./ConversationVirtualList.tsx", import.meta.url),
  );
  const focusEffect = namedCalls(list, "useEffect").find((call) =>
    compactText(call).includes("setFocusedEntryId(pendingRequest.itemId)"),
  );
  assert.ok(focusEffect, "focused item effect");
  const text = compactText(focusEffect!);
  assert.ok(text.includes('cell.kind==="activityFold"'));
  assert.ok(text.includes('cell.kind==="tool"'));
  assert.ok(text.includes("setFoldOpenOverrides"));
  assert.ok(text.includes("setToolCellOpenOverrides"));
  assert.ok(text.includes("setFocusedEntryId(pendingRequest.itemId)"));
  assert.ok(text.includes("setFocusedEntryToken(pendingRequest.token)"));
});

test("activity fold renders an agent message child cell as a message row", () => {
  const messageEntries = [
    {
      id: "a1",
      kind: "message" as const,
      author: "Agent",
      role: "agent" as const,
      text: "thinking about the problem",
      timestamp: "12:00",
      attachments: [],
    },
  ];
  const toolEntries = [
    {
      id: "t1",
      kind: "tool" as const,
      author: "agent",
      role: "system" as const,
      text: "t1",
      timestamp: "12:00",
      attachments: [],
      toolName: "read_file",
      toolStatus: "completed",
    },
  ];
  const markup = renderToStaticMarkup(
    <ActivityFoldRow
      entries={[...toolEntries, ...messageEntries]}
      cells={[
        { id: "tool-cell", kind: "tool", entries: toolEntries },
        { id: "message-cell", kind: "message", entries: messageEntries },
      ]}
      inProgress={false}
      isOpen
      onToggleOpen={() => {}}
      selectedToolEntryId={null}
      inspectableToolTransactionIds={undefined}
      isToolInspectorOpen={false}
      onSelectToolTransaction={undefined}
      onNavigateToAgent={undefined}
      onOpenUserLink={() => {}}
    />,
  );
  assert.match(markup, /data-conversation-row="message"/);
  assert.match(markup, /data-conversation-role="agent"/);
  assert.match(markup, /thinking about the problem/);
});

test("inbound input cluster is narrower than ordinary user messages", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));
  // The input row must join the flex row group, otherwise `flex-basis` /
  // `flex-direction` are inert and the bubble spans the full width.
  const inputRow = cssRulesFor(css, ".mcp-input-row");
  assert.ok(
    inputRow.some(
      (rule) =>
        rule.declarations.get("display") === "flex" &&
        rule.declarations.get("align-items") === "flex-start" &&
        rule.declarations.get("max-width") === "100%",
    ),
    "mcp-input-row joins the flex row group",
  );
  // The input cluster narrows to 62%; ordinary user messages mirror the
  // assistant main column at flex: 1.
  assertCssDeclarations(css, ".mcp-input-row.mcp-input-row-user .mcp-input-main", {
    flex: "0 1 62%",
  });
  assertCssDeclarations(css, ".mcp-input-row.mcp-input-row-client .mcp-input-main", {
    flex: "1",
  });
  assertCssDeclarations(css, ".mcp-input-row.mcp-input-row-client .mcp-input-head", {
    "align-items": "baseline",
    gap: "16px",
    "margin-bottom": "8px",
  });
  assertCssDeclarations(css, ".mcp-input-row.mcp-input-row-client .mcp-input-source", {
    "font-size": "15px",
    "font-weight": "700",
  });
  assertCssDeclarations(css, ".message-row-user .message-main", { flex: "1" });
  // Narrow screens keep the smaller basis too.
  const narrow = css.filter(
    (rule) =>
      rule.media?.includes("max-width: 720px") &&
      rule.selector === ".mcp-input-row.mcp-input-row-user .mcp-input-main",
  );
  assert.ok(narrow.length > 0, "narrow-screen input cluster rule");
  assert.ok(
    narrow.some((rule) => (rule.declarations.get("flex-basis") ?? "").startsWith("min(78%,")),
    "narrow screens keep the smaller basis",
  );
  const narrowClient = css.filter(
    (rule) =>
      rule.media?.includes("max-width: 720px") &&
      rule.selector === ".mcp-input-row.mcp-input-row-client .mcp-input-main",
  );
  assert.ok(
    narrowClient.some((rule) => rule.declarations.get("flex-basis") === "auto"),
    "narrow screens keep the client main column at flex: 1",
  );
});

test("expanded fold body reuses top-level rows without an indented container", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));
  // No nested-container styling: the fold body only toggles visibility.
  const foldRules = css.filter((rule) => rule.selector.includes(".fold-body"));
  for (const rule of foldRules) {
    for (const property of ["margin-left", "padding-left", "border-left"]) {
      assert.equal(
        rule.declarations.has(property),
        false,
        `fold body must not indent (${rule.selector} ${property})`,
      );
    }
  }
});

test("reply card renders delivered state with quote and no resend", () => {
  const markup = renderToStaticMarkup(
    <ReplyCardRow
      entry={{
        id: "reply-1",
        kind: "tool",
        author: "agent",
        role: "system",
        text: "reply · delivered",
        timestamp: "12:00",
        attachments: [],
        replyCard: {
          threadId: "thread-1",
          messageId: "om_1",
          status: "delivered",
          sourceLabel: "飞书",
          quotedText: "got it",
        },
      }}
    />,
  );
  assert.match(markup, /data-conversation-row="reply-card"/);
  assert.match(markup, /data-reply-status="delivered"/);
  assert.match(markup, /Delivered/);
  assert.match(markup, /飞书/);
  assert.match(markup, /got it/);
  assert.doesNotMatch(markup, /reply-card-resend/);
});

test("reply card has no resend action", () => {
  const markup = renderToStaticMarkup(
    <ReplyCardRow
      entry={{
        id: "reply-2",
        kind: "tool",
        author: "agent",
        role: "system",
        text: "reply · unavailable",
        timestamp: "12:00",
        attachments: [],
        replyCard: {
          threadId: "thread-1",
          messageId: "om_1",
          status: "unavailable",
          sourceLabel: "飞书",
          reason: "network down",
        },
      }}
    />,
  );
  assert.match(markup, /Not delivered/);
  assert.doesNotMatch(markup, /reply-card-resend/);
});

test("context row is selectable and does not borrow tool execution status", () => {
  const markup = renderToStaticMarkup(
    <ContextRow
      entry={{
        id: "context-1",
        kind: "context",
        author: "system",
        role: "system",
        text: "Restored context",
        timestamp: "09:41",
        attachments: [],
        injectedContext: {
          title: "Init Context",
          preview: "Restored after compaction",
          sections: [
            { label: "Skills", text: "skill-a" },
            { label: "Apps", text: "应用" },
          ],
        },
      }}
      isSelected
    />,
  );

  assert.match(markup, /data-conversation-row="context"/);
  assert.match(markup, /aria-controls="context-inspector-panel"/);
  assert.match(markup, /aria-expanded="true"/);
  assert.match(markup, /aria-pressed="true"/);
  assert.match(markup, /Init Context/);
  assert.match(markup, /2 sections/);
  assert.match(markup, /13 B captured/);
  assert.match(markup, /<button[^>]*>Skills<\/button>/);
  assert.match(markup, /<button[^>]*>Apps<\/button>/);
  assert.doesNotMatch(markup, /completed/);
});

function initializationToolsEntry(
  initializationToolsJson: string,
): ConversationEntry {
  return {
    id: "initialization-tools",
    kind: "tool",
    author: "system",
    role: "system",
    text: "57 tool specifications",
    timestamp: "09:41",
    attachments: [],
    toolName: "Initial Context · Tools",
    toolStatus: "completed",
    toolDetails: `Tools\n${initializationToolsJson}`,
    toolCategory: "context",
    initializationToolsJson,
  };
}

test("system tool rows retain the existing generic code icon presentation", () => {
  const entry: ConversationEntry = {
    id: "recovery-1",
    kind: "event",
    author: "/self",
    role: "system",
    text: "Model stream recovered.",
    timestamp: "09:41",
    attachments: [],
    toolName: "Model stream recovery",
    toolStatus: "completed",
    toolCategory: "system",
  };
  assert.equal(
    renderToStaticMarkup(<ToolRow entries={[entry]} isOpen />),
    renderToStaticMarkup(
      <ToolRow entries={[{ ...entry, toolCategory: "external" }]} isOpen />,
    ),
  );
});

test("image generation tool row keeps generated payload out of the v3 group", () => {
  const entry: ConversationEntry = {
    id: "image-call-1",
    kind: "tool",
    author: "system",
    role: "system",
    text: "Generated image.",
    timestamp: "09:41",
    attachments: [
      {
        kind: "image",
        label: "Generated image",
        url: "data:image/png;base64,cG5n",
      },
    ],
    toolName: "Image generation",
    toolStatus: "completed",
    toolDetails: "Arguments\nprompt: a lighthouse",
    toolCategory: "external",
  };

  const markup = renderToStaticMarkup(<ToolRow entries={[entry]} isOpen />);

  assert.match(markup, /data-conversation-row="tool"/);
  assert.match(markup, /Image generation/);
  assert.doesNotMatch(markup, /prompt: a lighthouse/);
  assert.doesNotMatch(markup, /src="data:image\/png;base64,cG5n"/);
});

test("conversation messages give project-relative Markdown images the thread cwd", () => {
  const entry: ConversationEntry = {
    id: "message-with-local-image",
    kind: "message",
    author: "assistant",
    role: "agent",
    text: "![Build result](artifacts/result.png)",
    timestamp: "09:41",
    attachments: [],
  };
  const markup = renderToStaticMarkup(
    <MarkdownImageBasePathProvider basePath="/tmp/project">
      <MessageRow entries={[entry]} />
    </MarkdownImageBasePathProvider>,
  );

  assert.match(markup, /class="message-bubble"/);
  assert.match(markup, /class="markdown-image-loading"/);
  assert.match(markup, /aria-label="Loading Build result"/);
});

test("initialization tools stay summarized in the v3 conversation row", () => {
  const tools = Array.from({ length: 57 }, (_, index) =>
    index === 1
      ? {
          type: "custom",
          name: `custom_${index}`,
          description: "Runs a custom grammar.",
          format: { type: "grammar", syntax: "lark" },
        }
      : index === 2
        ? {
            type: "namespace",
            name: `namespace_${index}`,
            description: "Groups related tools.",
            tools: ["weather", "forecast"],
          }
        : {
            type: "function",
            name: `function_${index}`,
            description: `Function ${index} description.`,
            parameters: { type: "object", properties: {} },
          },
  );
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[initializationToolsEntry(JSON.stringify(tools))]}
      isOpen
    />,
  );

  assert.match(markup, /57 tool specifications/);
  assert.match(markup, /tool-v3-row-ordinary/);
  assert.doesNotMatch(markup, /function_0|custom_1|namespace_2/);
  assert.doesNotMatch(markup, /class="initialization-tool-json"/);
});

test("ordinary context tool details do not expand inline", () => {
  const entry = initializationToolsEntry('[{"type":"function"}]');
  delete entry.initializationToolsJson;
  entry.toolDetails = "User Preferences\nKeep replies concise.";
  const markup = renderToStaticMarkup(<ToolRow entries={[entry]} isOpen />);

  assert.doesNotMatch(markup, /User Preferences|Keep replies concise/);
  assert.doesNotMatch(markup, /class="initialization-tools"/);
});

test("thinking status remains accessible and uses static visual feedback", () => {
  const markup = renderToStaticMarkup(<ThinkingIndicator />);
  const css = readCss(new URL("../styles.css", import.meta.url));
  const staticSelectors = [
    ".thinking-avatar",
    ".thinking-dot",
    ".thinking-label",
  ];

  assert.match(markup, /class="thinking-row" role="status" aria-live="polite"/);
  assert.equal(markup.match(/class="thinking-dot"/g)?.length, 3);
  assert.match(markup, />Thinking<\/span>/);

  // Each part is styled, and none of them animates or transitions.
  for (const selector of staticSelectors) {
    const rules = cssRulesFor(css, selector);
    assert.ok(rules.length > 0, `${selector} has a style rule`);
    for (const rule of rules) {
      for (const property of ["animation", "transition", "background-position"]) {
        assert.equal(
          rule.declarations.has(property),
          false,
          `${selector} must stay static (${property})`,
        );
      }
    }
  }
  assert.equal(
    css.some((rule) =>
      /@keyframes\s+(?:thinking-avatar-glow|thinking-bounce|thinking-shimmer)/.test(rule.media ?? ""),
    ),
    false,
    "thinking keyframes removed",
  );
});

function artifactEntry(
  overrides: Partial<NonNullable<ConversationEntry["artifact"]>> = {},
): ConversationEntry {
  const { source, ...artifact } = {
    title: "Inline artifact",
    mimeType: "text/html",
    content: "<main><h1>Hello</h1><script>window.bad = true</script></main>",
    ...overrides,
  };
  return {
    id: "artifact-1",
    kind: "artifact",
    author: "root",
    role: "agent",
    text: `${artifact.title} • ${artifact.mimeType}`,
    timestamp: "09:41",
    attachments: [],
    artifact: {
      ...artifact,
      source: source ?? {
        type: "inline",
        content: artifact.content,
        mimeType: artifact.mimeType,
        language: artifact.language,
        truncated: artifact.truncated,
      },
    },
  };
}

test("approval request panel renders pending command approval actions", () => {
  const markup = renderToStaticMarkup(
    <ApprovalRequestsPanel
      requests={[
        {
          requestId: 7,
          kind: "commandExecution",
          threadId: "thread-1",
          turnId: "turn-1",
          itemId: "cmd-1",
          startedAtMs: 1_725_000_000_000,
          reason: "Needs network access",
          title: "Command approval",
          detail: "rtk pnpm build",
          metadata: [
            { label: "cwd", value: "/tmp/project" },
            { label: "network", value: "enabled" },
          ],
          status: "pending",
          error: null,
          availableDecisions: [
            "accept",
            "acceptForSession",
            "decline",
            "cancel",
          ],
        },
      ]}
      onRespond={() => {}}
    />,
  );

  assert.match(markup, /Pending approvals/);
  assert.match(markup, /Command approval/);
  assert.match(markup, /rtk pnpm build/);
  assert.match(markup, /Needs network access/);
  assert.match(markup, /Approve/);
  assert.match(markup, /Session/);
  assert.match(markup, /Deny/);
  assert.match(markup, /Cancel/);
});

test("approval request panel disables actions while submitting", () => {
  const markup = renderToStaticMarkup(
    <ApprovalRequestsPanel
      requests={[
        {
          requestId: "request-1",
          kind: "permissions",
          threadId: "thread-1",
          turnId: "turn-1",
          itemId: "permissions-1",
          startedAtMs: 1_725_000_000_000,
          reason: null,
          title: "Permissions request",
          detail: "Grant the requested runtime permissions.",
          metadata: [{ label: "write paths", value: "/tmp/project" }],
          permissions: { fileSystem: { write: ["/tmp/project"] } },
          status: "submitting",
          error: null,
          availableDecisions: ["accept", "decline"],
        },
      ]}
      onRespond={() => {}}
    />,
  );

  assert.match(markup, /Submitting/);
  assert.match(markup, /Grant/);
  assert.match(markup, /disabled=""/);
});

test("approval request panel renders URL elicitation with link and two actions", () => {
  const markup = renderToStaticMarkup(
    <ApprovalRequestsPanel
      requests={[
        {
          requestId: "elicitation-1",
          kind: "urlElicitation",
          threadId: "thread-1",
          turnId: "turn-1",
          itemId: "",
          startedAtMs: 1_725_000_000_000,
          reason: null,
          title: "Authorization required",
          detail: "Authorize GitHub access",
          metadata: [{ label: "server", value: "github" }],
          url: "https://example.test/oauth/authorize",
          elicitationId: "github-auth-123",
          status: "pending",
          error: null,
          availableDecisions: ["accept", "decline"],
        },
      ]}
      onRespond={() => {}}
    />,
  );

  assert.match(markup, /Authorization required/);
  assert.match(markup, /Authorize GitHub access/);
  assert.match(markup, /Open authorization link/);
  assert.match(markup, /I&#x27;ve authorized/);
  assert.match(markup, /Cancel/);
  assert.doesNotMatch(markup, /Session/);
});

test("tool row renders a command transaction in the v3 group grammar", () => {
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "cmd-1",
          kind: "tool",
          author: "root",
          role: "system",
          text: "tmp/project • exit 0",
          timestamp: "09:41",
          attachments: [],
          toolName: "npm test",
          toolStatus: "completed",
          toolDurationMs: 10,
          toolDetails:
            "Command\nnpm test\n\nCwd\n/tmp/project\n\nStatus\ncompleted",
          toolCategory: "command",
        },
      ]}
      isOpen
    />,
  );

  assert.match(markup, /class="tool-v3-header"/);
  assert.match(markup, /class="tool-v3-row tool-v3-row-command done/);
  assert.match(markup, /npm test/);
  assert.match(markup, /tmp\/project/);
  assert.match(markup, />completed</);
  assert.match(markup, />10ms</);
  assert.doesNotMatch(markup, /SECRET_STDOUT/);
  assert.doesNotMatch(markup, /tool-output-block/);
});

test("tool row renders an init context section entry", () => {
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "ctx-1",
          kind: "tool",
          author: "root",
          role: "system",
          text: "# AGENTS.md instructions Use Chinese.",
          timestamp: "09:41",
          attachments: [],
          toolName: "Init Context · AGENTS.md",
          toolStatus: "completed",
          toolDetails: "AGENTS.md\n# AGENTS.md instructions\nUse Chinese.",
          toolCategory: "context",
        },
      ]}
      isOpen
    />,
  );

  assert.match(markup, /Init Context · AGENTS\.md/);
  assert.match(markup, /# AGENTS\.md instructions Use Chinese\./);
  assert.match(markup, /AGENTS\.md/);
  assert.doesNotMatch(markup, /tool-detail-sections/);
});

test("conversation renders live active command anchor without active output tail", () => {
  const thread = {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
    path: null,
    cwd: "/tmp/project",
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [],
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "cmd-live",
        command: "cargo test",
        cwd: "/tmp/project",
        status: "running",
        notifyOn: "exit",
        aggregatedOutput: "ACTIVE_STDOUT",
        exitCode: null,
        durationMs: null,
      },
    ],
  } satisfies Thread;
  const entries = buildConversationState(thread).entries;

  assert.deepEqual(
    entries.map((entry) => ({
      id: entry.id,
      kind: entry.kind,
      toolName: entry.toolName,
      toolStatus: entry.toolStatus,
      toolOutput: entry.toolOutput,
      hasActiveOutputInDetails: entry.toolDetails?.includes("ACTIVE_STDOUT"),
    })),
    [
      {
        id: "cmd-live",
        kind: "tool",
        toolName: "cargo test",
        toolStatus: "running",
        toolOutput: undefined,
        hasActiveOutputInDetails: false,
      },
    ],
  );
});

const entries: ConversationEntry[] = [
  {
    id: "tool-1",
    kind: "tool",
    author: "root",
    role: "system",
    text: "first summary",
    timestamp: "09:41",
    attachments: [],
    toolName: "first tool",
    toolStatus: "completed",
    toolDetails: "first details",
    toolCategory: "eventDrivenSubscription",
  },
  {
    id: "tool-2",
    kind: "tool",
    author: "root",
    role: "system",
    text: "second summary",
    timestamp: "09:42",
    attachments: [],
    toolName: "second tool",
    toolStatus: "completed",
    toolDetails: "second details",
    toolCategory: "eventDrivenEvent",
  },
];

test("tool rows render a v3 group and selected transaction without inline audit", () => {
  const listMarkup = renderToStaticMarkup(
    <ToolRow entries={entries} isOpen selectedEntryId={null} />,
  );

  assert.match(listMarkup, /class="tool-v3-header"/);
  assert.match(listMarkup, /2 completed/);
  assert.match(listMarkup, /2 tools/);
  assert.doesNotMatch(listMarkup, /first details/);
  assert.doesNotMatch(listMarkup, /second details/);

  const detailMarkup = renderToStaticMarkup(
    <ToolRow entries={entries} isOpen selectedEntryId="tool-2" />,
  );

  assert.doesNotMatch(detailMarkup, /second details/);
  assert.doesNotMatch(detailMarkup, /first details/);
  assert.match(detailMarkup, /second summary/);
  assert.match(detailMarkup, /tool-v3-row-ordinary done selected/);
  assert.match(detailMarkup, /aria-pressed="true"/);
});

test("tool rows never format deferred audit details inline", () => {
  let formatCalls = 0;
  const entry: ConversationEntry = {
    id: "large-tool",
    kind: "tool",
    author: "root",
    role: "system",
    text: "Large audit payload",
    timestamp: "09:41",
    attachments: [],
    toolName: "large_tool",
    toolStatus: "completed",
    toolDetails:
      "Large audit payload. Expand to format and view the exact content.",
    toolDetailsFactory: () => {
      formatCalls += 1;
      return `Exact audit\n${"x".repeat(3 * 1024 * 1024)}`;
    },
    toolDetailsDeferred: true,
  };

  const collapsedMarkup = renderToStaticMarkup(
    <ToolRow entries={[entry]} isOpen={false} />,
  );
  assert.equal(formatCalls, 0);
  assert.doesNotMatch(collapsedMarkup, /Exact audit/);

  const expandedMarkup = renderToStaticMarkup(
    <ToolRow entries={[entry]} isOpen />,
  );
  assert.equal(formatCalls, 0);
  assert.doesNotMatch(expandedMarkup, /Exact audit/);
});

test("message rows expose role classes for chat alignment", () => {
  const userEntry: ConversationEntry = {
    id: "user-1",
    kind: "message",
    author: "You",
    role: "user",
    text: "please update the layout",
    timestamp: "09:40",
    attachments: [],
  };
  const agentEntry: ConversationEntry = {
    id: "agent-1",
    kind: "message",
    author: "Codex",
    role: "agent",
    text: "layout updated",
    timestamp: "09:41",
    attachments: [],
  };

  const userMarkup = renderToStaticMarkup(<MessageRow entries={[userEntry]} />);
  const agentMarkup = renderToStaticMarkup(
    <MessageRow entries={[agentEntry]} />,
  );

  assert.match(userMarkup, /class="message-row message-row-user"/);
  assert.match(userMarkup, /class="message-avatar user"/);
  assert.match(userMarkup, /<strong>You<\/strong>/);
  assert.ok(
    userMarkup.indexOf("please update the layout") >
      userMarkup.indexOf("<strong>You</strong>"),
  );
  assert.match(userMarkup, /data-conversation-row="message"/);
  assert.match(userMarkup, /data-conversation-role="user"/);
  assert.match(userMarkup, /data-conversation-entry-ids="user-1"/);
  assert.match(agentMarkup, /class="message-row message-row-agent"/);
  assert.match(agentMarkup, /class="message-avatar agent"/);
  assert.match(agentMarkup, /data-conversation-role="agent"/);
  // Only user-message timestamps are reveal-on-hover/focus; agent rows keep
  // their ordinary timestamp class.
  assert.match(userMarkup, /class="message-time message-user-time"/);
  assert.doesNotMatch(agentMarkup, /message-user-time/);
  assert.match(agentMarkup, /class="message-time"/);
});

test("user message rows mirror the assistant column with a visible avatar", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));
  const userEntry: ConversationEntry = {
    id: "user-avatar-1",
    kind: "message",
    author: "You",
    role: "user",
    text: "long user message ".repeat(40),
    timestamp: "09:42",
    attachments: [],
  };
  const agentEntry: ConversationEntry = {
    id: "agent-avatar-1",
    kind: "message",
    author: "Codex",
    role: "agent",
    text: "assistant reply",
    timestamp: "09:43",
    attachments: [],
  };

  const userMarkup = renderToStaticMarkup(<MessageRow entries={[userEntry]} />);
  const agentMarkup = renderToStaticMarkup(
    <MessageRow entries={[agentEntry]} />,
  );

  assert.match(userMarkup, /class="message-avatar user"/);
  assert.match(agentMarkup, /class="message-avatar agent"/);
  assert.ok(
    userMarkup.indexOf('class="message-avatar user"') <
      userMarkup.indexOf('class="message-main"'),
    "user avatar stays before main in DOM; row-reverse places it on the right",
  );
  assert.ok(
    agentMarkup.indexOf('class="message-avatar agent"') <
      agentMarkup.indexOf('class="message-main"'),
    "assistant avatar stays before main in DOM",
  );
  assertCssDeclarations(css, ".message-avatar", {
    width: "42px",
    height: "42px",
    flex: "0 0 auto",
    display: "grid",
  });
  assert.equal(
    cssRulesFor(css, ".message-row-user .message-avatar").some(
      (rule) => rule.declarations.get("display") === "none",
    ),
    false,
    "user message avatars must stay visible",
  );
  assertCssDeclarations(css, ".message-row-user", {
    "flex-direction": "row-reverse",
  });
  assertCssDeclarations(css, ".message-row", {
    display: "flex",
    gap: "14px",
  });
  assertCssDeclarations(css, ".message-main", {
    flex: "1",
    "min-width": "0",
  });
  const userMainRules = cssRulesFor(css, ".message-row-user .message-main");
  assert.ok(userMainRules.length > 0);
  for (const rule of userMainRules) {
    assert.equal(rule.declarations.get("flex"), "1");
    assert.equal(rule.declarations.has("flex-basis"), false);
    assert.equal(rule.declarations.has("max-width"), false);
  }
  assertCssDeclarations(css, ".message-row-user .message-head", {
    "justify-content": "flex-end",
  });
  assertCssDeclarations(css, ".message-row-user .message-stack", {
    "align-items": "flex-end",
  });
  assertCssDeclarations(css, ".message-row-user .message-bubble", {
    "max-width": "100%",
    "overflow-wrap": "anywhere",
  });
  assertCssDeclarations(css, ".mcp-input-row.mcp-input-row-user", {
    "flex-direction": "row-reverse",
  });
  assertCssDeclarations(css, ".mcp-input-row.mcp-input-row-user .mcp-input-main", {
    flex: "0 1 62%",
  });
  assertCssDeclarations(css, ".inter-agent-message-incoming .message-avatar", {
    display: "none",
  });
  assertCssDeclarations(css, ".inter-agent-message-incoming .inter-agent-message-main", {
    flex: "0 1 76%",
  });
});

test("message timestamps stay hidden until hover or focus", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));
  assertCssDeclarations(css, ".message-row .message-time", {
    opacity: "0",
    transition: "opacity 140ms ease",
  });
  assertCssDeclarations(css, ".message-row-user .message-user-time", {
    opacity: "0",
  });
  assertCssDeclarations(css, ".inter-agent-message .inter-agent-time", {
    opacity: "0",
  });
  assertCssDeclarations(css, ".mcp-input-time", {
    opacity: "0",
    transition: "opacity 140ms ease",
  });
  for (const selector of [
    ".message-row:hover .message-time",
    ".message-row:focus-within .message-time",
    ".message-row-user:hover .message-user-time",
    ".message-row-user:focus-within .message-user-time",
    ".inter-agent-message:hover .inter-agent-time",
    ".inter-agent-message:focus-within .inter-agent-time",
    ".mcp-input-row:hover .mcp-input-time",
    ".mcp-input-row:focus-within .mcp-input-time",
  ]) {
    assertCssDeclarations(css, selector, { opacity: "1" });
  }
  for (const selector of [
    ".message-row .message-time",
    ".message-row-user .message-user-time",
    ".inter-agent-message .inter-agent-time",
    ".mcp-input-time",
  ]) {
    assert.equal(
      cssRulesFor(css, selector).some(
        (rule) => rule.declarations.get("display") === "none",
      ),
      false,
      `${selector} must keep its layout space while hidden`,
    );
  }
});

test("accepted annotation renders selection then comment then light source", () => {
  const markup = renderToStaticMarkup(
    <MessageRow
      entries={[
        {
          id: "annotation-1",
          kind: "message",
          author: "You",
          role: "user",
          text: "Make this clearer.",
          timestamp: "09:40",
          attachments: [],
          annotation: {
            type: "conversationAnnotation",
            id: "annotation-1",
            destinationThreadId: "thread-1",
            source: {
              type: "browser_dom",
              browserTabId: "tab-1",
              annotationSessionId: "session-1",
              pageUrl: "https://example.com",
              pageTitle: "Example",
            },
            comment: "Make this clearer.",
            selections: [
              {
                type: "browser_dom",
                id: "selection-1",
                summary: "Save changes",
                selectorHint: "button#save",
                role: "button",
              },
            ],
          },
        },
      ]}
    />,
  );
  const selectionIndex = markup.indexOf("Save changes");
  const commentIndex = markup.indexOf("Make this clearer.");
  const sourceIndex = markup.indexOf(">Browser<");

  assert.ok(selectionIndex >= 0);
  assert.ok(commentIndex > selectionIndex);
  assert.ok(sourceIndex > commentIndex);
  assert.doesNotMatch(markup, /tab-1|session-1|button#save|example\.com/);
});

test("text and accepted annotations render as independent authored timeline rows", () => {
  const annotation = (
    id: string,
    summary: string,
    comment: string,
    source: "browser_dom" | "app_dom",
  ) => ({
    type: "conversationAnnotation" as const,
    id,
    destinationThreadId: "thread-1",
    source:
      source === "browser_dom"
        ? {
            type: "browser_dom" as const,
            browserTabId: `tab-${id}`,
            annotationSessionId: `session-${id}`,
            pageUrl: `https://example.com/${id}`,
            pageTitle: id,
          }
        : {
            type: "app_dom" as const,
            surface: "morpheus_app" as const,
          },
    comment,
    selections: [
      source === "browser_dom"
        ? {
            type: "browser_dom" as const,
            id: `selection-${id}`,
            summary,
            selectorHint: `#${id}`,
            role: "button",
          }
        : {
            type: "app_dom" as const,
            id: `selection-${id}`,
            ordinal: 1,
            summary,
            comment,
            descriptor: {
              surface: "morpheus_app" as const,
              region: "conversation" as const,
              tag: "article",
              role: null,
              label: summary,
              textExcerpt: null,
              ancestryHints: [],
            },
          },
    ],
  });
  const thread = {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "active", activeFlags: [] },
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "userMessage",
            id: "durable-user-message",
            content: [
              { type: "text", text: "ordinary text", text_elements: [] },
              annotation("browser-note", "Browser selection", "Browser note", "browser_dom"),
              annotation("app-note", "App selection", "App note", "app_dom"),
            ],
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 1,
        durationMs: 0,
      },
    ],
  } satisfies Thread;
  const { cells } = buildConversationState(thread);
  const markup = renderToStaticMarkup(
    <>
      {cells.map((cell) => (
        <MessageRow key={cell.id} entries={cell.entries} />
      ))}
    </>,
  );

  assert.equal(cells.length, 3);
  assert.equal(
    [...markup.matchAll(/class="message-row message-row-user"/g)].length,
    3,
  );
  assert.equal([...markup.matchAll(/<strong>You<\/strong>/g)].length, 3);
  assert.ok(markup.indexOf("ordinary text") < markup.indexOf("Browser selection"));
  assert.ok(markup.indexOf("Browser selection") < markup.indexOf("App selection"));
  assert.match(markup, /Browser note[\s\S]*<footer><span>Browser<\/span>/);
  assert.match(markup, /App note[\s\S]*<footer><span>App<\/span>/);
  assert.equal(
    [...markup.matchAll(/aria-label="Inspect annotation input"/g)].length,
    2,
  );
  assert.doesNotMatch(markup, /tab-browser-note|session-browser-note|example\.com|#browser-note/);
});

test("message rows render URL-backed generated image attachments as images", () => {
  const imageUrl = "data:image/png;base64,cG5n";
  const markup = renderToStaticMarkup(
    <MessageRow
      entries={[
        {
          id: "generated-image",
          kind: "message",
          author: "/self",
          role: "agent",
          text: "Generated image.",
          timestamp: "09:41",
          attachments: [
            {
              kind: "image",
              label: "generated.png",
              url: imageUrl,
            },
          ],
        },
      ]}
    />,
  );

  assert.match(markup, /class="message-attachments"/);
  assert.match(markup, /class="attachment-image-card"/);
  assert.match(markup, /<img /);
  assert.match(markup, /class="attachment-image image-zoom-trigger"/);
  assert.match(markup, /alt="generated\.png"/);
  assert.match(markup, /src="data:image\/png;base64,cG5n"/);
  assert.match(markup, /<figcaption>generated\.png<\/figcaption>/);
});

test("message rows keep path-backed image attachments on the local image path", () => {
  const markup = renderToStaticMarkup(
    <MessageRow
      entries={[
        {
          id: "saved-image",
          kind: "message",
          author: "/self",
          role: "agent",
          text: "Generated saved.png.",
          timestamp: "09:41",
          attachments: [
            {
              kind: "image",
              label: "saved.png",
              path: "/tmp/saved.png",
            },
          ],
        },
      ]}
    />,
  );

  assert.match(markup, /class="attachment-image-card"/);
  assert.match(markup, /class="attachment-image attachment-image-loading"/);
  assert.match(markup, /role="img"/);
  assert.match(markup, /aria-label="Loading saved\.png"/);
  assert.match(markup, /<figcaption>saved\.png<\/figcaption>/);
  assert.doesNotMatch(markup, /class="attachment-chip"/);
});

test("tool rows expose semantic attributes for display diagnostics", () => {
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "tool-1",
          kind: "tool",
          author: "Codex",
          role: "system",
          text: "tmp/project • exit 0",
          timestamp: "09:42",
          attachments: [],
          toolName: "npm test",
          toolStatus: "completed",
          toolCategory: "command",
        },
      ]}
    />,
  );

  assert.match(markup, /class="[^"]*\btool-row\b[^"]*"/);
  assert.match(markup, /class="[^"]*\btool-v3-row-command\b[^"]*"/);
  assert.match(markup, /data-conversation-row="tool"/);
  assert.match(markup, /data-tool-category="group"/);
  assert.match(markup, /data-conversation-entry-ids="tool-1"/);
});

test("inter-agent cards render source chips to distinguish client and cloud agents", () => {
  const cloud = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "cloud-spawn",
          kind: "tool",
          author: "root",
          role: "system",
          text: "root -> cloud-thread-1",
          timestamp: "09:42",
          attachments: [],
          toolName: "spawn_instance",
          toolStatus: "completed",
          toolCategory: "multiAgent",
          interAgent: {
            kind: "spawn",
            direction: "outgoing",
            targetPaths: ["cloud-thread-1"],
            primaryPath: "cloud-thread-1",
            title: "@cloud-thread-1",
            body: "do the thing",
            status: "completed",
            chips: ["Cloud agent"],
          },
        },
      ]}
      isOpen={false}
    />,
  );
  assert.match(cloud, /class="inter-agent-chips"/);
  assert.match(cloud, /class="inter-agent-chip">Cloud agent</);
});

test("outgoing inter-agent delivery status is hidden when completed and kept while active or blocked", () => {
  const render = (toolStatus: string) =>
    renderToStaticMarkup(
      <ToolRow
        entries={[
          {
            id: `delivery-${toolStatus}`,
            kind: "tool",
            author: "root",
            role: "system",
            text: "Sent follow-up.",
            timestamp: "09:42",
            attachments: [],
            toolName: "followup task",
            toolStatus,
            toolCategory: "multiAgent",
            interAgent: {
              kind: "followup",
              direction: "outgoing",
              targetPaths: ["/root/worker"],
              primaryPath: "/root/worker",
              title: "@worker",
              body: "please check this",
              status: toolStatus,
              chips: [],
            },
          },
        ]}
        isOpen={false}
      />,
    );

  const completed = render("completed");
  assert.doesNotMatch(completed, /inter-agent-delivery/);
  assert.doesNotMatch(completed, /已投递|Delivered/);

  const delivering = render("running");
  assert.match(delivering, /inter-agent-delivery inter-agent-delivery-doing/);
  assert.match(delivering, /role="status"/);
  assert.match(delivering, /Delivering/);

  const blocked = render("failed");
  assert.match(blocked, /inter-agent-delivery inter-agent-delivery-blocked/);
  assert.match(blocked, /role="status"/);
  assert.match(blocked, /Delivery failed/);
});

test("incoming inter-agent messages externalize typed sender without changing body", () => {
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "incoming-message",
          kind: "tool",
          author: "worker",
          role: "system",
          text: "Received follow-up.",
          timestamp: "09:42",
          attachments: [],
          toolName: "received from /self/owner_dev_2",
          toolStatus: "completed",
          toolDetails: "Operation\nfollowupTask",
          toolCategory: "multiAgent",
          interAgent: {
            kind: "incoming",
            direction: "incoming",
            senderPath: "/self/owner_dev_2",
            agentThreadId: "thread-worker",
            targetPaths: ["/root"],
            primaryPath: "/self/owner_dev_2",
            title: "@owner_dev_2",
            body: "I found the issue",
            status: "received",
            chips: [],
          },
        },
      ]}
      isOpen={false}
      onNavigateToAgent={() => {}}
    />,
  );

  assert.match(markup, /inter-agent-message-incoming/);
  assert.match(
    markup,
    /class="message-row message-row-agent inter-agent-message/,
  );
  assert.match(markup, /class="inter-agent-byline"/);
  assert.match(markup, /class="message-bubble"/);
  assert.match(markup, /data-agent-path="\/self\/owner_dev_2"/);
  assert.match(markup, /title="Open \/self\/owner_dev_2"/);
  assert.doesNotMatch(markup, /class="inter-agent-mention"[^>]*disabled/);
  assert.match(markup, /@owner_dev_2/);
  assert.doesNotMatch(markup, />@\/self\/owner_dev_2</);
  assert.match(markup, /I found the issue/);
  assert.match(markup, /aria-label="From \/self\/owner_dev_2"/);
  assert.match(markup, /data-tool-transaction-id="incoming-message"/);
  // Inspection is triggered by clicking the message bubble; no inspect icon.
  assert.doesNotMatch(markup, /inter-agent-inspect/);
  assert.doesNotMatch(markup, /aria-label="Inspect message"/);
  assert.doesNotMatch(markup, /inter-agent-message-controls/);
  const bylineStart = markup.indexOf('class="inter-agent-byline"');
  const bubbleStart = markup.indexOf('class="message-bubble"');
  assert.ok(bylineStart >= 0 && bubbleStart > bylineStart);
  assert.match(
    markup,
    /class="message-bubble"[^>]*data-tool-transaction-id="incoming-message"/,
  );
  assert.doesNotMatch(markup, /role="button"/);
  assert.doesNotMatch(markup, /You/);
  assert.doesNotMatch(markup, /-&gt;/);
  assert.doesNotMatch(markup, /inter-agent-card/);
  assert.doesNotMatch(markup, /Operation[\s\S]*followupTask/);
});

test("typed lifecycle facts keep waiting and final as distinct incoming rows", () => {
  const entry = (
    id: string,
    status: string,
    body: string | null,
    kind: "status" | "completion",
  ): ConversationEntry => ({
    id,
    kind: "tool",
    author: "/self",
    role: "system",
    text: status,
    timestamp: id === "waiting" ? "09:42" : "09:43",
    attachments: [],
    toolName: "agent lifecycle",
    toolStatus: kind === "completion" ? "completed" : "inProgress",
    toolCategory: "childCompletion",
    interAgent: {
      kind,
      direction: "incoming",
      senderPath: "/self/owner_dev",
      agentThreadId: "thread-owner",
      targetPaths: ["/self"],
      primaryPath: "/self/owner_dev",
      title: "@owner_dev",
      body,
      status,
      chips: [],
    },
  });
  const waiting = renderToStaticMarkup(
    <ToolRow entries={[entry("waiting", "Waiting · child", null, "status")]} />,
  );
  const final = renderToStaticMarkup(
    <ToolRow
      entries={[
        entry("final", "Final completed", "Delivered result", "completion"),
      ]}
    />,
  );

  assert.match(waiting, /Waiting · child/);
  assert.match(final, /Final completed/);
  assert.match(final, /Delivered result/);
  assert.match(waiting, /inter-agent-message-incoming/);
  assert.match(final, /inter-agent-message-incoming/);
});

test("ordered inter-agent parts preserve missing-image position", () => {
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "ordered-message",
          kind: "tool",
          author: "root",
          role: "system",
          text: "Sent follow-up.",
          timestamp: "09:42",
          attachments: [],
          toolName: "followup task",
          toolStatus: "completed",
          toolCategory: "multiAgent",
          interAgent: {
            kind: "followup",
            direction: "outgoing",
            targetPaths: ["/root/worker"],
            primaryPath: "/root/worker",
            title: "@worker",
            contentParts: [
              { type: "text", text: "before" },
              {
                type: "image_ref",
                attachmentId: "missing-image",
                imageUrl: null,
              },
              { type: "text", text: "after" },
            ],
          },
        },
      ]}
      isOpen={false}
    />,
  );

  const before = markup.indexOf("before");
  const placeholder = markup.indexOf("Image unavailable");
  const after = markup.indexOf("after");
  assert.match(markup, /inter-agent-message-outgoing/);
  assert.match(markup, /class="message-avatar agent"/);
  assert.match(markup, /class="message-bubble"/);
  assert.ok(before >= 0);
  assert.ok(placeholder > before);
  assert.ok(after > placeholder);
});

test("long inter-agent content uses a stable transaction container", () => {
  const entry: ConversationEntry = {
    id: "long-message",
    kind: "tool",
    author: "root",
    role: "system",
    text: "Sent follow-up.",
    timestamp: "09:42",
    attachments: [],
    toolName: "followup task",
    toolStatus: "completed",
    toolCategory: "multiAgent",
    interAgent: {
      kind: "followup",
      direction: "outgoing",
      targetPaths: ["/root/worker"],
      primaryPath: "/root/worker",
      title: "@worker",
      body: `${"x".repeat(1_200)}TAIL`,
    },
  };
  const collapsed = renderToStaticMarkup(
    <ToolRow entries={[entry]} isOpen={false} />,
  );
  const expanded = renderToStaticMarkup(<ToolRow entries={[entry]} isOpen />);

  for (const markup of [collapsed, expanded]) {
    assert.match(markup, /data-conversation-entry-ids="long-message"/);
    assert.doesNotMatch(markup, /inter-agent-inspect/);
    assert.doesNotMatch(markup, /aria-label="Inspect message"/);
  }
  assert.match(collapsed, /aria-label="Show full message"/);
  assert.doesNotMatch(collapsed, />Show full message</);
  assert.doesNotMatch(collapsed, /TAIL/);
  assert.match(expanded, /aria-label="Show less"/);
  assert.doesNotMatch(expanded, />Show less</);
  assert.match(expanded, /TAIL/);
});

test("inter-agent collapse thresholds include exactly 1200 characters and 8 lines", () => {
  for (const [id, body] of [
    ["chars", "x".repeat(1_200)],
    [
      "lines",
      Array.from({ length: 8 }, (_, index) => `line ${index}`).join("\n"),
    ],
  ] as const) {
    const markup = renderToStaticMarkup(
      <ToolRow
        entries={[
          {
            id,
            kind: "tool",
            author: "root",
            role: "system",
            text: "Sent follow-up.",
            timestamp: "09:42",
            attachments: [],
            toolName: "followup task",
            toolStatus: "completed",
            toolCategory: "multiAgent",
            interAgent: {
              kind: "followup",
              direction: "outgoing",
              targetPaths: ["/root/worker"],
              primaryPath: "/root/worker",
              title: "@worker",
              body,
            },
          },
        ]}
        isOpen={false}
      />,
    );
    assert.match(markup, /aria-label="Show full message"/);
    assert.match(markup, /data-expanded="false"/);
  }
});

test("inter-agent expand icon sits after the content for incoming and neutral rows", () => {
  for (const direction of ["incoming", "event"] as const) {
    const markup = renderToStaticMarkup(
      <ToolRow
        entries={[
          {
            id: `${direction}-long`,
            kind: "tool",
            author: "worker",
            role: "system",
            text: "Received follow-up.",
            timestamp: "09:42",
            attachments: [],
            toolName: "followup task",
            toolStatus: "completed",
            toolCategory: "multiAgent",
            interAgent: {
              kind: "followup",
              direction,
              senderPath: "/self/owner_dev_2",
              agentThreadId: "thread-worker",
              targetPaths: ["/root"],
              primaryPath: "/self/owner_dev_2",
              title: "@owner_dev_2",
              body: "x".repeat(1_200),
              status: "received",
              chips: [],
            },
          },
        ]}
        isOpen={false}
        onNavigateToAgent={() => {}}
      />,
    );
    const contentStart = markup.indexOf("inter-agent-message-content");
    const controlsStart = markup.indexOf("inter-agent-message-controls");
    assert.ok(contentStart >= 0, `${direction} content present`);
    assert.ok(
      controlsStart > contentStart,
      `${direction} expand icon must follow the message content`,
    );
    assert.ok(
      markup.indexOf("</article>") > controlsStart,
      `${direction} expand icon must stay inside the message row`,
    );
    assert.match(markup, /aria-controls="inter-agent-content-/);
    assert.match(markup, /aria-expanded="false"/);
    if (direction === "incoming") {
      const bylineStart = markup.indexOf('class="inter-agent-byline"');
      const bubbleStart = markup.indexOf('class="message-bubble"');
      assert.ok(bylineStart >= 0 && bubbleStart > bylineStart);
      assert.ok(controlsStart > bubbleStart);
    }
  }
});

test("inter-agent messages keep narrow layouts bounded", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));
  assertCssDeclarations(css, ".inter-agent-message", {
    width: "100%",
    "max-width": "100%",
  });
  assertCssDeclarations(css, ".message-row", {
    display: "flex",
    gap: "14px",
    width: "100%",
  });
  const outgoing = css.filter((rule) => rule.selector.includes(".inter-agent-message-outgoing"));
  for (const rule of outgoing) {
    assert.equal(rule.declarations.has("padding-left"), false, "no outgoing indent");
  }
});

test("inter-agent messages use the bubble for inspection and keep the expand icon", () => {
  const styles = readCss(new URL("../styles.css", import.meta.url));
  const theme = readCss(new URL("../theme.css", import.meta.url));
  const css = [...styles, ...theme];
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "button-message",
          kind: "tool",
          author: "root",
          role: "system",
          text: "Sent follow-up.",
          timestamp: "09:42",
          attachments: [],
          toolName: "followup task",
          toolStatus: "completed",
          toolCategory: "multiAgent",
          interAgent: {
            kind: "followup",
            direction: "outgoing",
            targetPaths: ["/root/worker"],
            primaryPath: "/root/worker",
            title: "@worker",
            body: "x".repeat(1_200),
          },
        },
      ]}
      isOpen={false}
    />,
  );
  const selectedMarkup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "button-message",
          kind: "tool",
          author: "root",
          role: "system",
          text: "Sent follow-up.",
          timestamp: "09:42",
          attachments: [],
          toolName: "followup task",
          toolStatus: "completed",
          toolCategory: "multiAgent",
          interAgent: {
            kind: "followup",
            direction: "outgoing",
            targetPaths: ["/root/worker"],
            primaryPath: "/root/worker",
            title: "@worker",
            body: "x".repeat(1_200),
          },
        },
      ]}
      isOpen={false}
      selectedEntryId="button-message"
    />,
  );
  assert.doesNotMatch(markup, /inter-agent-inspect/);
  assert.doesNotMatch(markup, /aria-label="Inspect message"/);
  assert.match(
    markup,
    /<button[^>]*class="ui-icon-btn inter-agent-expand"[^>]*aria-label="Show full message"[^>]*>/,
  );
  assert.match(markup, /aria-expanded="false"/);
  assert.match(markup, /aria-controls="inter-agent-content-button-message"/);
  assert.match(markup, /title="Show full message"/);
  assert.match(markup, /aria-label="Show full message"/);
  assert.match(
    markup,
    /class="message-bubble"[^>]*data-tool-transaction-id="button-message"/,
  );
  assert.match(
    selectedMarkup,
    /class="message-bubble selected"[^>]*data-tool-transaction-id="button-message"/,
  );
  // Message controls sit after the content, at the end of the bubble.
  const bubbleStart = markup.indexOf('class="message-bubble"');
  const contentStart = markup.indexOf("inter-agent-message-content");
  const controlsStart = markup.indexOf("inter-agent-message-controls");
  assert.ok(bubbleStart >= 0 && contentStart > bubbleStart);
  assert.ok(controlsStart > contentStart);
  assert.ok(
    controlsStart < markup.indexOf("</article>"),
    "controls must stay inside the bubble/row",
  );
  assert.equal(
    styles.some(
      (rule) => rule.selector === ".inter-agent-byline .inter-agent-message-controls",
    ),
    false,
    "byline no longer lays out the message controls",
  );
  assertCssDeclarations(css, ".inter-agent-message-controls", {
    display: "flex",
    "justify-content": "flex-end",
  });
  assertCssDeclarations(css, ".inter-agent-message .message-bubble", {
    cursor: "pointer",
  });
  assertCssDeclarations(css, ".inter-agent-expand", {
    width: "24px",
    height: "24px",
    "border-radius": "6px",
  });
  assertCssDeclarations(css, ".inter-agent-expand.is-open svg", {
    transform: "rotate(180deg)",
  });
  assert.doesNotMatch(markup, /class="ui-disclosure/);
  // Dark theme inherits the shared IconButton tokens; no per-button dark
  // overrides remain for these icon controls.
  assert.equal(
    css.some(
      (rule) =>
        rule.selector.includes('[data-resolved-theme="dark"]') &&
        rule.selector.includes(".inter-agent-expand"),
    ),
    false,
  );
  const source = parseSourceFile(new URL("./Conversation.tsx", import.meta.url));
  const interAgentRow = functionBody(source, "InterAgentMessageRow");
  const bubble = jsxElements(interAgentRow, "div").find(
    (element) =>
      (jsxPropExpression(element, "className")?.getText() ?? "").includes(
        "message-bubble",
      ) &&
      jsxPropExpression(element, "data-tool-transaction-id")?.getText() ===
        "entry.id",
  );
  assert.ok(bubble, "inter-agent bubble element");
  const bubbleClick = jsxPropExpression(bubble!, "onClick");
  assert.ok(bubbleClick, "bubble owns the inspect click handler");
  assert.ok(compactText(bubbleClick!).includes('event.target.closest("a,button")'));
  assert.ok(compactText(bubbleClick!).includes("onInspectEntry?.(entry.id,event.currentTarget)"));
});

test("artifact row renders html preview in a sandboxed iframe", () => {
  const markup = renderToStaticMarkup(
    <ArtifactRow
      entry={artifactEntry({
        mimeType: "text/html; charset=utf-8",
      })}
    />,
  );

  assert.match(markup, /class="artifact-row"/);
  assert.match(markup, /class="artifact-card"/);
  assert.match(markup, /Inline artifact/);
  assert.match(markup, /text\/html/);
  assert.match(markup, /<iframe /);
  assert.match(markup, /sandbox="allow-scripts"/);
  assert.doesNotMatch(markup, /allow-same-origin/);
  assert.match(markup, /script-src &#x27;unsafe-inline&#x27;/);
});

test("artifact row renders svg preview through the same sandbox", () => {
  const markup = renderToStaticMarkup(
    <ArtifactRow
      entry={artifactEntry({
        mimeType: "image/svg+xml",
        content:
          '<svg viewBox="0 0 10 10"><circle cx="5" cy="5" r="4" /></svg>',
      })}
    />,
  );

  assert.match(markup, /image\/svg\+xml/);
  assert.match(markup, /artifact-svg-host/);
  assert.match(markup, /sandbox="allow-scripts"/);
  assert.doesNotMatch(markup, /allow-same-origin/);
  assert.match(markup, /script-src &#x27;none&#x27;/);
});

test("artifact row previews markdown with MarkdownContent", () => {
  const markup = renderToStaticMarkup(
    <ArtifactRow
      entry={artifactEntry({
        mimeType: "text/markdown; charset=utf-8",
        content: "## Heading\n\n- one",
      })}
    />,
  );

  assert.match(markup, /artifact-markdown-preview/);
  assert.match(markup, /class="markdown-content"/);
  assert.match(markup, /<h2>Heading<\/h2>/);
});

test("unsupported artifact row falls back to source", () => {
  const markup = renderToStaticMarkup(
    <ArtifactRow
      entry={artifactEntry({
        mimeType: "text/mermaid",
        content: "graph TD; A-->B;",
      })}
    />,
  );

  assert.match(markup, /Preview unavailable for this artifact type/);
  assert.match(markup, /class="artifact-source"/);
  assert.doesNotMatch(markup, /<iframe /);
});

test("url artifact row exposes explicit browser action", () => {
  const opened: string[] = [];
  const markup = renderToStaticMarkup(
    <ArtifactRow
      entry={artifactEntry({
        title: "Preview server",
        mimeType: "text/uri-list",
        content: "http://localhost:5173/",
        source: {
          type: "url",
          url: "http://localhost:5173/",
          mimeType: "text/html",
          fallbackContent: "Local preview",
        },
      })}
      onOpenUserLink={(url) => opened.push(url)}
    />,
  );

  assert.match(markup, /Preview server/);
  assert.match(markup, /http:\/\/localhost:5173\//);
  assert.match(markup, />Open<\/button>/);
  assert.doesNotMatch(markup, /target="_blank"/);
  assert.doesNotMatch(markup, /<iframe /);
  assert.deepEqual(opened, []);
});

test("virtual list renders url artifacts with browser action", () => {
  const markup = renderToStaticMarkup(
    <ConversationVirtualList
      conversationKey="thread-1"
      cells={[
        {
          id: "artifact-cell",
          kind: "artifact",
          entries: [
            artifactEntry({
              title: "Preview server",
              mimeType: "text/uri-list",
              content: "http://localhost:5173/",
              source: {
                type: "url",
                url: "http://localhost:5173/",
                mimeType: "text/html",
                fallbackContent: "Local preview",
              },
            }),
          ],
        },
      ]}
      containerRef={React.createRef<HTMLDivElement>()}
      focusedItem={null}
      onOpenLocalFile={() => {}}
      onOpenArtifactUrl={() => {}}
      searchCurrentCellId={null}
      searchMatchCellIds={new Set()}
    />,
  );

  assert.match(markup, /Preview server/);
  assert.match(markup, />Open<\/button>/);
  assert.match(markup, /data-conversation-key="thread-1"/);
});

test("composer rerenders preserve the default-shallow virtual list boundary", () => {
  const list = parseSourceFile(new URL("./ConversationVirtualList.tsx", import.meta.url));
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));

  // The list is memoized as a plain function component (no custom comparator).
  const memoized = findNodes(list, ts.isVariableDeclaration).find(
    (declaration) => declaration.name.getText() === "ConversationVirtualList",
  );
  assert.ok(memoized, "ConversationVirtualList declaration");
  const memoCall = namedCalls(memoized!.initializer!, "memo")[0];
  assert.ok(memoCall, "ConversationVirtualList is memo()d");
  assert.equal(memoCall!.arguments.length, 1, "memo without a custom comparator");
  assert.ok(
    ts.isFunctionExpression(memoCall!.arguments[0]!) &&
      memoCall!.arguments[0]!.name?.text === "ConversationVirtualList",
    "memo wraps a named function component",
  );

  // Panels keeps the callbacks stable through refs so the memo boundary holds.
  const panelsText = compactText(panels);
  assert.ok(
    panelsText.includes(
      "useLayoutEffect(()=>{openLocalFileRef.current=onOpenLocalFile;openArtifactUrlRef.current=onOpenArtifactUrl;},[onOpenArtifactUrl,onOpenLocalFile])",
    ),
    "latest callbacks mirrored into refs in a layout effect",
  );
  assertCompactContains(panels, "onOpenLocalFile={openLocalFile}");
  assertCompactContains(panels, "onOpenArtifactUrl={openUserLink}");
  assertCompactContains(panels, "const openLocalFile = useCallback((target: string) => openLocalFileRef.current(target), [],);");
  assertCompactContains(panels, "const openArtifactUrl = useCallback((url: string) => openArtifactUrlRef.current(url), [],);");
  assertCompactContains(panels, "const openUserLink = useCallback<OpenUserLink>(");

  // The cells memo is keyed on the selected thread and locale only.
  const cellsMemo = findNodes(app, ts.isVariableDeclaration).find(
    (declaration) => declaration.name.getText() === "conversationCells",
  );
  assert.ok(cellsMemo, "conversationCells memo");
  assert.ok(compactText(cellsMemo!.initializer!).includes("foldConversationActivity("));
  assert.ok(compactText(cellsMemo!.initializer!).includes("filterConversationCellsForDisplay(nextConversationState.cells)"));
  assert.ok(compactText(cellsMemo!.initializer!).includes("[selectedThread,locale]"));
});

test("virtual list cell instance keys are scoped to their conversation", () => {
  assert.equal(
    conversationCellInstanceKey("thread-1", "item-1"),
    "thread-1:item-1",
  );
  assert.equal(
    conversationCellInstanceKey("thread-2", "item-1"),
    "thread-2:item-1",
  );
  assert.notEqual(
    conversationCellInstanceKey("thread-1", "item-1"),
    conversationCellInstanceKey("thread-2", "item-1"),
  );
  assert.equal(conversationCellInstanceKey(null, "item-1"), "item-1");
});

test("ordinary and inter-agent tool rows default collapsed", () => {
  const ordinaryCell = {
    id: "ordinary-cell",
    kind: "tool",
    entries: [entries[0]],
  } satisfies ConversationCell;
  const interAgentCell = {
    id: "inter-agent-cell",
    kind: "tool",
    entries: [
      {
        ...entries[0],
        id: "inter-agent-entry",
        interAgent: {
          kind: "followup",
          direction: "outgoing",
          senderPath: "/root",
          targetPaths: ["/root/worker"],
          primaryPath: "/root/worker",
          title: "@worker",
          body: "please check this",
          status: "completed",
          chips: [],
        },
      },
    ],
  } satisfies ConversationCell;

  assert.equal(defaultToolCellOpen(), false);
  assert.equal(resolveToolCellOpen(ordinaryCell, new Map()), false);
  assert.equal(resolveToolCellOpen(interAgentCell, new Map()), false);
});

test("tool group open overrides survive entry updates and new groups keep their defaults", () => {
  const runningCell = {
    id: "ordinary-cell",
    kind: "tool",
    entries: [{ ...entries[0], toolStatus: "running" }],
  } satisfies ConversationCell;
  const completedCell = {
    ...runningCell,
    entries: [{ ...entries[0], toolStatus: "completed" }],
  } satisfies ConversationCell;
  const newCell = {
    id: "new-cell",
    kind: "tool",
    entries: [entries[1]],
  } satisfies ConversationCell;

  const expanded = updateToolCellOpenOverrides(new Map(), runningCell.id, true);
  assert.equal(resolveToolCellOpen(completedCell, expanded), true);
  assert.equal(resolveToolCellOpen(newCell, expanded), false);

  const collapsed = updateToolCellOpenOverrides(
    expanded,
    runningCell.id,
    false,
  );
  assert.equal(resolveToolCellOpen(completedCell, collapsed), false);
});

test("tool group open overrides retain live cells without rewriting user choices", () => {
  const current = new Map([
    ["expanded-cell", true],
    ["collapsed-cell", false],
    ["removed-cell", true],
  ]);
  const liveCells = new Map<string, ConversationCell>([
    [
      "expanded-cell",
      { id: "expanded-cell", kind: "tool", entries: [entries[0]] },
    ],
    [
      "collapsed-cell",
      { id: "collapsed-cell", kind: "tool", entries: [entries[1]] },
    ],
    ["new-cell", { id: "new-cell", kind: "tool", entries: [entries[0]] }],
  ]);

  const retained = retainLiveToolCellOpenOverrides(current, liveCells);

  assert.deepEqual(
    [...retained],
    [
      ["expanded-cell", true],
      ["collapsed-cell", false],
    ],
  );
  assert.equal(
    resolveToolCellOpen(liveCells.get("new-cell")!, retained),
    false,
  );
  const before = liveCells.get("expanded-cell")!;
  const replacement = { ...before, entries: [entries[1]] };
  const indexed = new Map(
    [...liveCells.values(), replacement].map((cell, index) => [
      cell.id, { cell, index },
    ] as const),
  );
  assert.equal(indexed.get(before.id)?.cell, replacement);
  assert.equal(retainLiveToolCellOpenOverrides(retained, indexed), retained);
  indexed.delete(before.id);
  assert.deepEqual([...retainLiveToolCellOpenOverrides(retained, indexed)], [
    ["collapsed-cell", false],
  ]);
  // An empty map is returned as-is without allocating a replacement.
  const empty = new Map<string, boolean>();
  assert.equal(retainLiveToolCellOpenOverrides(empty, indexed), empty);
});

test("conversation changes reset only local tool group open overrides", () => {
  const list = parseSourceFile(new URL("./ConversationVirtualList.tsx", import.meta.url));
  const resetEffect = namedCalls(list, "useEffect").find(
    (call) =>
      call.arguments[1]?.getText().replace(/\s+/g, "") === "[conversationKey]",
  );
  assert.ok(resetEffect, "conversationKey reset effect");
  const effectBody = resetEffect!.arguments[0]!;
  assert.ok(compactText(effectBody).includes("setToolCellOpenOverrides(newMap())"));
  // The fold open state is per thread too and must not leak across threads.
  assert.ok(compactText(effectBody).includes("setFoldOpenOverrides(newMap())"));
  assertIdentifiersAbsent(effectBody, ["selectedTool", "isToolInspectorOpen"]);
});

test("activity fold child rows get stable toggle callbacks instead of inline arrows", () => {
  const conversation = parseSourceFile(new URL("./Conversation.tsx", import.meta.url));
  const text = compactText(conversation);
  // A per-cell cached callback (not an inline arrow) keeps ToolRow memo alive.
  assert.ok(text.includes("onToggleOpen={toolToggleCallback(cell.id)}"));
  assert.ok(!text.includes("onToggleOpen={(open)=>handleToolToggleOpen("));
  assert.ok(text.includes("toolToggleCallbacksRef"));
});

test("tool rows no longer carry the removed onSelectEntry prop", () => {
  const conversation = parseSourceFile(new URL("./Conversation.tsx", import.meta.url));
  assertIdentifiersAbsent(conversation, ["onSelectEntry"]);
});

test("thread scroll memory is wired from App into the conversation list", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const list = parseSourceFile(new URL("./ConversationVirtualList.tsx", import.meta.url));
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));

  // App records a per-thread offset on scroll and when a thread is left.
  assert.ok(compactText(app).includes("conversationScrollMemoryRef.current.set("));
  assert.ok(compactText(app).includes("conversationRestoreScroll="));
  // Scroll bookkeeping must be skipped while a hydration placeholder is shown.
  assert.ok(
    compactText(app).includes(
      "isHydrationStale:isSelectedThreadHydrationStale||isLoadingThread",
    ),
  );
  assertCompactContains(panels, "restoreScroll={conversationRestoreScroll");

  // The scroll container owner restores from that memory on thread change.
  assert.ok(namedCalls(list, "planConversationMountScroll").length >= 1);
  assert.ok(
    compactText(list).includes("shouldFollowBottomRef.current=memory.shouldStick"),
  );
});

test("virtual list initially renders ordinary tool groups collapsed", () => {
  const markup = renderToStaticMarkup(
    <ConversationVirtualList
      conversationKey="thread-1"
      cells={[{ id: "tool-cell", kind: "tool", entries }]}
      containerRef={React.createRef<HTMLDivElement>()}
      focusedItem={null}
      onOpenLocalFile={() => {}}
      onOpenArtifactUrl={() => {}}
      searchCurrentCellId={null}
      searchMatchCellIds={new Set()}
      selectedToolTransactionId="tool-1"
      isToolInspectorOpen
    />,
  );

  assert.match(markup, /aria-expanded="false"/);
  assert.match(markup, /class="tool-v3-list"[^>]*hidden=""/);
  assert.match(markup, /tool-v3-row-ordinary done selected active/);
});

test("virtual list keeps compact summary and restored context as separate rows", () => {
  const thread = normalizeThreadSnapshot({
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 2,
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [
      {
        id: "turn-old",
        items: [
          {
            type: "agentMessage",
            id: "old-agent",
            text: "old answer hidden by compact",
            phase: null,
            memoryCitation: null,
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 1,
        durationMs: 0,
      },
      {
        id: "compact-turn",
        items: [
          {
            type: "userMessage",
            id: "same-turn-user-before-compact",
            content: [
              {
                type: "text",
                text: "same-turn user hidden above compact summary",
              },
            ],
          },
          {
            type: "contextCompaction",
            id: "item-1",
            summary: "compact summary body from thread/read",
          },
          {
            type: "injectedContext",
            id: "ctx-1",
            kind: "compactionBoundary",
            injectionReason: "compaction",
            title: "Init Context",
            preview: "Init Context",
            sections: [
              {
                label: "User Preferences",
                text: "# User Preferences\n\nProject body",
              },
            ],
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 2,
        completedAt: 2,
        durationMs: 0,
      },
    ],
  } satisfies Thread);
  const { cells } = buildConversationState(thread);
  const markup = renderToStaticMarkup(
    <ConversationVirtualList
      cells={cells}
      containerRef={React.createRef<HTMLDivElement>()}
      focusedItem={null}
      onOpenLocalFile={() => {}}
      onOpenArtifactUrl={() => {}}
      searchCurrentCellId="item-1:summary"
      searchMatchCellIds={new Set(["item-1:summary"])}
    />,
  );

  assert.match(markup, /Context compacted/);
  assert.match(markup, /compact summary body from thread\/read/);
  assert.equal(
    [...markup.matchAll(/compact summary body from thread\/read/g)].length,
    1,
  );
  assert.match(markup, /data-conversation-row="context"/);
  assert.match(markup, /User Preferences/);
  assert.doesNotMatch(markup, /\bArchived\s+conversation\b/);
  assert.doesNotMatch(markup, /Previous Content/i);
  assert.doesNotMatch(markup, /previous content/i);
  assert.doesNotMatch(markup, /previous-context/i);
  assert.doesNotMatch(markup, /old answer hidden by compact/);
  assert.doesNotMatch(markup, /same-turn user hidden above compact summary/);
  assert.match(markup, /data-conversation-entry-ids="item-1"/);
  assert.match(markup, /data-conversation-entry-ids="item-1:summary"/);
  const searchCurrentRowMarkup =
    markup.match(
      /<div class="conversation-virtual-row search-match search-current"[\s\S]*?(?=<div class="conversation-virtual-row|$)/,
    )?.[0] ?? "";
  assert.match(
    searchCurrentRowMarkup,
    /compact summary body from thread\/read/,
  );
  assert.doesNotMatch(searchCurrentRowMarkup, /old answer hidden by compact/);
  assert.doesNotMatch(markup, /<div class="compact-summary-body">/);
  assert.doesNotMatch(markup, /<details class="compact-summary-details"/);
  assert.doesNotMatch(markup, /View summary/);
});

test("conversation text surfaces keep long urls inside measured cells", () => {
  const longUrl =
    "https://example.com/search?q=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  const longPath =
    "/aio_sandbox/sandboxes/123456789012345678901234567890/sessions/987654321098765432109876543210/bash_server/run_bash_with_a_very_long_route";
  const longMethod =
    "AIOSandbox_runBashCommandWithVeryLongUnderscoreFreeMethodName";
  const messageMarkup = renderToStaticMarkup(
    <MessageRow
      entries={[
        {
          id: "agent-url",
          kind: "message",
          author: "Codex",
          role: "agent",
          text: `[result](${longUrl})`,
          timestamp: "09:41",
          attachments: [
            {
              kind: "file",
              label: `modified ${longPath}`,
            },
          ],
        },
      ]}
    />,
  );
  const toolMarkup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "web-search-url",
          kind: "tool",
          author: "root",
          role: "system",
          text: `session schema: ${longPath}`,
          timestamp: "09:42",
          attachments: [],
          toolName: longMethod,
          toolStatus: "completed_with_extremely_long_status_identifier",
          toolDetails: `Route\n${longPath}\n\nMethod\n${longMethod}\n\nSession ID\n1234567890123456789012345678901234567890`,
          toolOutput: {
            label: `Output ${longPath}`,
            text: longUrl,
            isEmpty: false,
          },
          toolCategory: "external",
        },
      ]}
      isOpen
    />,
  );
  const artifactMarkup = renderToStaticMarkup(
    <ArtifactRow
      entry={artifactEntry({
        title: longMethod,
        mimeType: "text/html",
        content: `<main>${longPath}</main>`,
      })}
    />,
  );
  const approvalMarkup = renderToStaticMarkup(
    <ApprovalRequestsPanel
      requests={[
        {
          requestId: "long-approval",
          kind: "permissions",
          threadId: "thread-1",
          turnId: "turn-1",
          itemId: "permissions-1",
          startedAtMs: 1_725_000_000_000,
          reason: `needs ${longPath}`,
          title: "Permissions request",
          detail: `Grant access for ${longMethod}`,
          metadata: [{ label: "write paths", value: longPath }],
          permissions: { fileSystem: { write: [longPath] } },
          status: "pending",
          error: null,
          availableDecisions: ["accept", "decline"],
        },
      ]}
      onRespond={() => {}}
    />,
  );
  const css = readCss(new URL("../styles.css", import.meta.url));

  assert.match(messageMarkup, /class="message-bubble"/);
  assert.match(messageMarkup, /class="markdown-content"/);
  assert.match(messageMarkup, /class="attachment-chip"/);
  assert.match(toolMarkup, /class="tool-v3-row-main"/);
  assert.match(toolMarkup, new RegExp(longMethod));
  assert.match(toolMarkup, /completed_with_extremely_long_status_identifier/);
  assert.doesNotMatch(toolMarkup, /Session ID/);
  assert.match(artifactMarkup, /class="artifact-card-copy"/);
  assert.match(artifactMarkup, new RegExp(longMethod));
  assert.match(approvalMarkup, /class="approval-request-metadata"/);
  assert.match(approvalMarkup, new RegExp(longMethod));
  // Every text surface keeps long URLs inside its measured cell.
  for (const [selector, expected] of [
    [".conversation-virtual-row", { "max-width": "100%" }],
    [".message-row", { width: "100%", "max-width": "100%" }],
    [".compact-row", { width: "100%", "max-width": "100%" }],
    [".tool-v3-row-main > strong", { "text-overflow": "ellipsis" }],
    [".markdown-content", { "overflow-wrap": "anywhere" }],
    [".markdown-content p", { "overflow-wrap": "anywhere" }],
    [".markdown-content a", { "overflow-wrap": "anywhere" }],
    [".markdown-content code", { "overflow-wrap": "anywhere" }],
    [".artifact-card", { "max-width": "100%" }],
    [".artifact-card-head", { "flex-wrap": "wrap" }],
    [".artifact-card-copy", { flex: "1 1 220px" }],
    [".artifact-card-copy strong", { "overflow-wrap": "anywhere" }],
    [".artifact-preview-frame", { "min-height": "220px" }],
    [".artifact-source pre", { "overflow-wrap": "anywhere" }],
    [".compact-card", { flex: "1 1 auto" }],
    [".approval-request-metadata dd", { "white-space": "normal", "overflow-wrap": "anywhere" }],
    [".attachment-chip", { "max-width": "100%" }],
    [".attachment-chip span", { "overflow-wrap": "anywhere" }],
  ] as const) {
    assertCssDeclarations(css, selector, expected);
  }
});


test("grouped agent message rows render one bubble with multiple segments", () => {
  const firstEntry: ConversationEntry = {
    id: "agent-1",
    kind: "message",
    author: "Codex",
    role: "agent",
    text: "first",
    timestamp: "09:41",
    attachments: [],
  };
  const secondEntry: ConversationEntry = {
    ...firstEntry,
    id: "agent-2",
    text: "second",
    timestamp: "09:42",
  };

  const markup = renderToStaticMarkup(
    <MessageRow entries={[firstEntry, secondEntry]} />,
  );

  assert.equal(markup.match(/class="message-bubble/g)?.length ?? 0, 1);
  assert.match(markup, /class="message-bubble message-bubble-combined"/);
  assert.equal(markup.match(/class="message-segment"/g)?.length ?? 0, 2);
  assert.match(markup, /first[\s\S]*second/);
});

test("message rows only combine bubbles when every entry is an agent message", () => {
  const agentEntry: ConversationEntry = {
    id: "agent-1",
    kind: "message",
    author: "Codex",
    role: "agent",
    text: "agent",
    timestamp: "09:41",
    attachments: [],
  };
  const userEntry: ConversationEntry = {
    id: "user-1",
    kind: "message",
    author: "You",
    role: "user",
    text: "user",
    timestamp: "09:42",
    attachments: [],
  };

  const markup = renderToStaticMarkup(
    <MessageRow entries={[agentEntry, userEntry]} />,
  );

  assert.equal(markup.match(/class="message-bubble"/g)?.length ?? 0, 2);
  assert.doesNotMatch(markup, /message-bubble-combined/);
});

test("single tool rows still use a real v3 group and never inline details", () => {
  const [singleEntry] = entries;
  assert.ok(singleEntry);

  const collapsedMarkup = renderToStaticMarkup(
    <ToolRow entries={[singleEntry]} selectedEntryId={null} />,
  );

  assert.match(collapsedMarkup, /aria-expanded="false"/);
  assert.match(collapsedMarkup, /hidden=""/);
  assert.doesNotMatch(collapsedMarkup, /first details/);
  const controlsId = collapsedMarkup.match(/aria-controls="([^"]+)"/)?.[1];
  assert.ok(controlsId);
  assert.match(collapsedMarkup, new RegExp(`id="${controlsId}"`));

  const expandedMarkup = renderToStaticMarkup(
    <ToolRow entries={[singleEntry]} isOpen />,
  );

  assert.match(expandedMarkup, /first summary/);
  assert.doesNotMatch(expandedMarkup, /first details/);
  assert.match(expandedMarkup, /tool-v3-row-ordinary/);
  assert.equal(expandedMarkup.match(/first summary/g)?.length ?? 0, 1);
});

test("ordinary tool groups share the agent message content column contract", () => {
  const toolMarkup = renderToStaticMarkup(
    <ToolRow entries={entries} selectedEntryId={null} />,
  );
  const css = readCss(new URL("../styles.css", import.meta.url));

  assert.match(
    toolMarkup,
    /class="conversation-leading-column"[^>]*><\/div><div class="message-main tool-v3-cluster">/,
  );
  assertCssDeclarations(css, ".message-avatar", { width: "42px", flex: "0 0 auto" });
  assertCssDeclarations(css, ".event-icon", { width: "42px", flex: "0 0 auto" });
  assertCssDeclarations(css, ".conversation-leading-column", { width: "42px", flex: "0 0 auto" });
  for (const selector of [".message-row", ".tool-row"]) {
    assertCssDeclarations(css, selector, { display: "flex", gap: "14px" });
  }
  // Tool groups are flex clusters, never block-indented.
  assert.equal(
    css.some(
      (rule) =>
        rule.selector === ".tool-v3-group" && rule.declarations.get("display") === "block",
    ),
    false,
    "tool-v3-group is not a block container",
  );
  for (const rule of css) {
    if (!/\.tool-v3-(?:group|cluster)/.test(rule.selector)) continue;
    assert.equal(
      rule.declarations.has("margin-left"),
      false,
      `tool group must not indent: ${rule.selector}`,
    );
  }
});

test("command notification tool rows keep output out of the v3 conversation group", () => {
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "cmd-1:notification:exit",
          kind: "tool",
          author: "root",
          role: "system",
          text: "Command notification • exit 1 • npm test",
          timestamp: "09:41",
          attachments: [],
          toolName: "Command notification",
          toolStatus: "failed",
          toolDetails:
            "Kind\nexit\n\nCommand\nnpm test\n\nCommand ID\ncmd-1\n\nExit Code\n1",
          toolOutput: {
            label: "Output",
            text: "line one\nline two",
            isEmpty: false,
          },
          toolCategory: "commandNotification",
        },
      ]}
      isOpen
    />,
  );

  assert.match(markup, /tool-v3-row-command blocked/);
  assert.match(markup, /Command notification/);
  assert.doesNotMatch(markup, /Exit Code/);
  assert.doesNotMatch(markup, /tool-output-block|line one|line two/);
});

test("terminal-emulated output remains owned by the independent inspector", () => {
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "cmd-1:notification:output",
          kind: "tool",
          author: "root",
          role: "system",
          text: "Command notification • output • fly deploy",
          timestamp: "09:41",
          attachments: [],
          toolName: "fly deploy",
          toolStatus: "completed",
          toolDetails: "Kind\noutput\n\nCommand\nfly deploy",
          toolOutput: {
            label: "Command output",
            text: "Layer already exists\r\u001b[2KPushed\n",
            isEmpty: false,
            terminalEmulated: true,
          },
          toolCategory: "command",
        },
      ]}
      isOpen
    />,
  );

  assert.match(markup, /tool-v3-row-command done/);
  assert.doesNotMatch(markup, /tool-terminal-output-preview/);
  assert.doesNotMatch(markup, /Terminal-rendered command output/);
  assert.doesNotMatch(markup, /<pre>Layer already exists/);
});

test("terminal output preview appends streaming growth without replaying full output", () => {
  assert.deepEqual(
    planTerminalOutputPreviewWrite("line one\n", "line one\nline two\n"),
    {
      kind: "append",
      text: "line two\n",
    },
  );
  assert.deepEqual(planTerminalOutputPreviewWrite("line one\n", "line one\n"), {
    kind: "noop",
  });
  assert.deepEqual(
    planTerminalOutputPreviewWrite("old output\n", "new output\n"),
    {
      kind: "reset",
      text: "new output\n",
    },
  );
  assert.equal(
    `${TERMINAL_OUTPUT_PREVIEW_RESET_SEQUENCE}new output\n`,
    "\x1b[3J\x1b[H\x1b[2Jnew output\n",
  );
});

test("terminal output preview resets through the xterm write queue", () => {
  const preview = parseSourceFile(new URL("./TerminalOutputView.tsx", import.meta.url));
  const component = functionBody(preview, "TerminalOutputView");
  // The reset sequence is written through the terminal queue, never terminal.clear().
  assert.ok(
    compactText(component).includes("terminal.write(`${TERMINAL_OUTPUT_PREVIEW_RESET_SEQUENCE}"),
    "reset is written through terminal.write",
  );
  assert.equal(namedCalls(component, "clear").length, 0, "no terminal.clear()");
});

test("command activity stays left while failed command notifications stay hidden", () => {
  const state = buildConversationState({
    id: "thread-1",
    updatedAt: 1,
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "commandExecution",
            id: "cmd-1",
            command: "npm test",
            cwd: "/tmp/project",
            status: "running",
            aggregatedOutput: null,
            exitCode: null,
            durationMs: null,
          },
          {
            type: "commandExecutionNotification",
            id: "cmd-1:notification:output",
            commandItemId: "cmd-1",
            kind: "output",
            message: "Command output notification received.",
            output: "stdout line",
            exitCode: null,
            createdAtMs: 2_000,
          },
          {
            type: "commandExecutionNotification",
            id: "cmd-1:notification:exit",
            commandItemId: "cmd-1",
            kind: "exit",
            message: "Command exit notification received.",
            output: "stderr line",
            exitCode: 1,
            createdAtMs: 3_000,
          },
        ],
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 3,
        durationMs: 2,
      },
    ],
  } as Thread);

  const displayCells = filterConversationCellsForDisplay(state.cells);
  assert.deepEqual(
    displayCells.map((cell) => [
      cell.kind,
      cell.entries.map((entry) => entry.id),
    ]),
    [["tool", ["cmd-1"]]],
  );

  const listMarkup = renderToStaticMarkup(
    <ToolRow entries={displayCells[0]?.entries ?? []} isOpen />,
  );
  assert.match(listMarkup, /npm test/);
  assert.doesNotMatch(listMarkup, /stdout line/);
  assert.doesNotMatch(listMarkup, /stderr line/);
});

test("subscription input facts never fabricate an inspector target", () => {
  const entry: ConversationEntry = {
    id: "subscription-event",
    kind: "event",
    author: "root",
    role: "system",
    text: "Subscription event",
    timestamp: "09:41",
    attachments: [],
    inputFact: {
      kind: "subscription",
      title: "Subscription event",
      detail: "Child notification",
      status: "received",
    },
  };

  const markup = renderToStaticMarkup(
    <EventRow
      entry={entry}
      inspectableEntryIds={new Set(["unrelated-tool"])}
      onInspectEntry={() => {}}
    />,
  );

  assert.match(markup, /data-input-fact-kind="subscription"/);
  assert.match(markup, /Child notification/);
  assert.doesNotMatch(markup, /<button|Inspect|data-tool-transaction-id/);
});

test("command input facts do not inline output; the row stays a status line with an inspect button", () => {
  const entry: ConversationEntry = {
    id: "cell:1",
    kind: "event",
    author: "root",
    role: "system",
    text: "Command output available",
    timestamp: "09:41",
    attachments: [],
    inputFact: {
      kind: "command",
      title: "Command output available",
      detail: null,
      status: "received",
      inspectItemId: "call-1",
    },
  };

  const markup = renderToStaticMarkup(
    <EventRow
      entry={entry}
      inspectableEntryIds={new Set(["call-1"])}
      onInspectEntry={() => {}}
    />,
  );

  assert.match(markup, /data-conversation-row="input-fact"/);
  assert.match(markup, /data-input-fact-kind="command"/);
  assert.match(markup, /Command output available/);
  // The status line keeps its inspect affordance.
  assert.match(markup, /Inspect/);
  assert.match(markup, /<button\b/);
  // Output is no longer rendered inline: no links, images, or output container.
  assert.doesNotMatch(markup, /<a\b/);
  assert.doesNotMatch(markup, /<img\b/);
  assert.doesNotMatch(markup, /input-fact-output/);
});

test("command input fact output is delegated to the inspector, not rendered inline", () => {
  const entry: ConversationEntry = {
    id: "cell:link",
    kind: "event",
    author: "root",
    role: "system",
    text: "Command output available",
    timestamp: "09:41",
    attachments: [],
    inputFact: {
      kind: "command",
      title: "Command output available",
      detail: null,
      status: "received",
      inspectItemId: "call-1",
    },
  };

  const markup = renderToStaticMarkup(
    <EventRow
      entry={entry}
      inspectableEntryIds={new Set(["call-1"])}
      onInspectEntry={() => {}}
    />,
  );

  // The inspector entry point remains (button carrying the inspect affordance),
  // while the output body is not inlined into the conversation row.
  assert.match(markup, /<button\b/);
  assert.match(markup, /Inspect/);
  assert.doesNotMatch(markup, /<a\b/);
  assert.doesNotMatch(markup, /input-fact-output/);
});

test("input facts keep a narrow-screen right edge with only a 12px indent", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));
  const narrow = css.filter(
    (rule) =>
      rule.media?.includes("max-width: 640px") && rule.selector === ".input-fact-body",
  );
  assert.ok(narrow.length > 0, "narrow-screen input-fact-body rule");
  assert.ok(
    narrow.some(
      (rule) =>
        rule.declarations.get("flex-basis") === "calc(100% - 12px)" &&
        rule.declarations.get("max-width") === "calc(100% - 12px)",
    ),
    "input facts keep a 12px indent at narrow widths",
  );
});

test("running poll_event rows render typed elapsed time in v3 metadata", () => {
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "poll-event",
          kind: "tool",
          author: "root",
          role: "system",
          text: "poll_event • waiting up to 10s",
          timestamp: "09:41",
          attachments: [],
          toolName: "poll_event",
          toolStatus: "inProgress",
          toolDetails: "Output\ncurrentTimeoutMs: 10000",
          toolCategory: "multiAgent",
          pollEventProgress: {
            startedAtMs: Date.now() - 2_000,
            currentTimeoutMs: 10_000,
          },
        },
      ]}
      isOpen
    />,
  );

  assert.match(markup, /Elapsed/);
  assert.match(markup, /tool-v3-row-ordinary doing/);
  assert.doesNotMatch(markup, /Remaining|role="progressbar"/);
});

test("tool rows treat partially completed lists as in progress", () => {
  const mixedEntries: ConversationEntry[] = [
    entries[0]!,
    {
      ...entries[1]!,
      id: "tool-3",
      toolStatus: "running",
    },
  ];

  const markup = renderToStaticMarkup(
    <ToolRow entries={mixedEntries} isOpen selectedEntryId={null} />,
  );

  assert.match(markup, /1 running/);
  assert.match(markup, /1 completed/);
  assert.match(markup, /tool-v3-row-ordinary done/);
  assert.match(markup, /tool-v3-row-ordinary doing/);
});

test("v3 tool rows distinguish active, retained, and unavailable transactions", () => {
  const inspectableIds = new Set(["tool-1"]);
  const activeMarkup = renderToStaticMarkup(
    <ToolRow
      entries={entries}
      isOpen
      selectedEntryId="tool-1"
      inspectableEntryIds={inspectableIds}
      isInspectorOpen
    />,
  );
  const retainedMarkup = renderToStaticMarkup(
    <ToolRow
      entries={entries}
      isOpen
      selectedEntryId="tool-1"
      inspectableEntryIds={inspectableIds}
      isInspectorOpen={false}
    />,
  );

  assert.match(activeMarkup, /tool-v3-row-ordinary done selected active/);
  assert.match(retainedMarkup, /tool-v3-row-ordinary done selected"/);
  assert.doesNotMatch(retainedMarkup, /selected active/);
  assert.match(activeMarkup, /data-tool-inspectable="false"/);
  assert.equal(
    [...activeMarkup.matchAll(/<button[^>]*data-tool-transaction-id/g)].length,
    1,
  );
});

test("conversation virtual rows expose search match and current highlight classes", () => {
  assert.equal(
    buildConversationRowClassName({
      highlighted: false,
      searchCurrent: false,
      searchMatch: true,
    }),
    "conversation-virtual-row search-match",
  );
  assert.equal(
    buildConversationRowClassName({
      highlighted: true,
      searchCurrent: true,
      searchMatch: true,
    }),
    "conversation-virtual-row highlighted search-match search-current",
  );
});

test("focused conversation jumps only consume each focus token once", () => {
  assert.equal(
    shouldHandleFocusedItemRequest({
      focusedItem: { itemId: "cmd-1", token: 1 },
      lastHandledRequest: null,
    }),
    true,
  );
  assert.equal(
    shouldHandleFocusedItemRequest({
      focusedItem: { itemId: "cmd-1", token: 1 },
      lastHandledRequest: { itemId: "cmd-1", token: 1 },
    }),
    false,
  );
  assert.equal(
    shouldHandleFocusedItemRequest({
      focusedItem: { itemId: "cmd-1", token: 2 },
      lastHandledRequest: { itemId: "cmd-1", token: 1 },
    }),
    true,
  );
  assert.equal(
    shouldHandleFocusedItemRequest({
      focusedItem: { itemId: "search-hit-1", token: 1 },
      lastHandledRequest: { itemId: "cmd-1", token: 1 },
    }),
    true,
  );
});

test("completed focused conversation jumps do not keep suppressing bottom follow", () => {
  assert.equal(
    hasPendingPriorityScrollRequest({
      hasActiveSearchResult: false,
      focusedItem: { itemId: "cmd-1", token: 1 },
      lastHandledRequest: { itemId: "cmd-1", token: 1 },
      pendingRequest: null,
    }),
    false,
  );
  assert.equal(
    hasPendingPriorityScrollRequest({
      hasActiveSearchResult: false,
      focusedItem: { itemId: "cmd-1", token: 2 },
      lastHandledRequest: { itemId: "cmd-1", token: 1 },
      pendingRequest: null,
    }),
    true,
  );
  assert.equal(
    hasPendingPriorityScrollRequest({
      hasActiveSearchResult: false,
      focusedItem: { itemId: "cmd-1", token: 1 },
      lastHandledRequest: { itemId: "cmd-1", token: 1 },
      pendingRequest: { itemId: "cmd-1", token: 1, attempts: 1 },
    }),
    true,
  );
});

test("compact-first snapshots follow the bottom without an explicit navigation target", () => {
  const cells: ConversationCell[] = [
    {
      id: "compact-1",
      kind: "compact",
      entries: [
        {
          id: "compact-1",
          kind: "compact",
          author: "Root",
          role: "system",
          text: "Conversation summarized",
          timestamp: "09:43",
          attachments: [],
        },
      ],
    },
    {
      id: "compact-1:summary",
      kind: "message",
      entries: [
        {
          id: "compact-1:summary",
          kind: "message",
          author: "Morpheus",
          role: "agent",
          text: "Compact summary",
          timestamp: "09:43",
          attachments: [],
        },
      ],
    },
    {
      id: "latest-message",
      kind: "message",
      entries: [
        {
          id: "latest-message",
          kind: "message",
          author: "Morpheus",
          role: "agent",
          text: "Latest visible response",
          timestamp: "09:45",
          attachments: [],
        },
      ],
    },
  ];
  const markup = renderToStaticMarkup(
    <ConversationVirtualList
      conversationKey="thread-1"
      cells={cells}
      containerRef={React.createRef<HTMLDivElement>()}
      focusedItem={null}
      onOpenLocalFile={() => {}}
      onOpenArtifactUrl={() => {}}
      searchCurrentCellId={null}
      searchMatchCellIds={new Set()}
    />,
  );
  const hasPriorityScrollRequest = hasPendingPriorityScrollRequest({
    hasActiveSearchResult: false,
    focusedItem: null,
    lastHandledRequest: null,
    pendingRequest: null,
  });

  assert.match(markup, /Context compacted/);
  assert.match(markup, /Compact summary/);
  assert.equal([...markup.matchAll(/Compact summary/g)].length, 1);
  assert.match(markup, /Latest visible response/);
  assert.equal(hasPriorityScrollRequest, false);
  assert.deepEqual(
    planConversationContentChangeScroll({
      hasPriorityScrollRequest,
      shouldFollowBottom: true,
    }),
    { shouldStickToBottom: true },
  );
});

test("active conversation search keeps priority after its focus token is consumed", () => {
  assert.equal(
    hasPendingPriorityScrollRequest({
      hasActiveSearchResult: true,
      focusedItem: { itemId: "search-hit-1", token: 1 },
      lastHandledRequest: { itemId: "search-hit-1", token: 1 },
      pendingRequest: null,
    }),
    true,
  );
});

test("focused conversation jumps retry until the target row is measured", () => {
  assert.deepEqual(
    planFocusedItemScrollAttempt({
      attempts: 0,
      targetMeasured: false,
    }),
    {
      behavior: "smooth",
      nextAttempts: 1,
      shouldComplete: false,
    },
  );
  assert.deepEqual(
    planFocusedItemScrollAttempt({
      attempts: 1,
      targetMeasured: true,
    }),
    {
      behavior: "auto",
      nextAttempts: 2,
      shouldComplete: true,
    },
  );
});

test("focused conversation jumps complete immediately for measured target rows", () => {
  assert.deepEqual(
    planFocusedItemScrollAttempt({
      attempts: 0,
      targetMeasured: true,
    }),
    {
      behavior: "smooth",
      nextAttempts: 1,
      shouldComplete: true,
    },
  );
});

test("focused conversation jumps stop retrying after a bounded number of attempts", () => {
  assert.deepEqual(
    planFocusedItemScrollAttempt({
      attempts: 2,
      targetMeasured: false,
    }),
    {
      behavior: "auto",
      nextAttempts: 3,
      shouldComplete: true,
    },
  );
});

test("conversation measurements mark rows measured even when height matches the estimate", () => {
  assert.deepEqual(
    planConversationCellMeasurement({
      measuredHeight: 112,
      previousHeight: 112,
      wasMeasured: false,
    }),
    {
      roundedHeight: 112,
      heightChanged: false,
      shouldBumpHeightVersion: true,
    },
  );
  assert.deepEqual(
    planConversationCellMeasurement({
      measuredHeight: 112,
      previousHeight: 112,
      wasMeasured: true,
    }),
    {
      roundedHeight: 112,
      heightChanged: false,
      shouldBumpHeightVersion: false,
    },
  );
});

test("conversation cell measurements coalesce visible cells and deduplicate within one frame", () => {
  const frames: Array<() => void> = [];
  const measuredElements: HTMLElement[] = [];
  const publications: Array<Array<{ cellId: string; height: number }>> = [];
  const firstElement = { height: 101 } as unknown as HTMLElement;
  const replacedElement = { height: 111 } as unknown as HTMLElement;
  const secondElement = { height: 202 } as unknown as HTMLElement;
  const batcher = createConversationCellMeasurementBatcher({
    cancelFrame: () => {},
    measure: (element) => {
      measuredElements.push(element);
      return (element as unknown as { height: number }).height;
    },
    onMeasurements: (measurements) => {
      publications.push(
        measurements.map(({ cellId, height }) => ({ cellId, height })),
      );
    },
    requestFrame: (callback) => {
      frames.push(callback);
      return frames.length;
    },
  });

  batcher.request({ cellId: "first", element: firstElement });
  batcher.request({ cellId: "second", element: secondElement });
  batcher.request({ cellId: "first", element: replacedElement });

  assert.equal(frames.length, 1);
  assert.equal(measuredElements.length, 0);
  frames.shift()?.();
  assert.deepEqual(measuredElements, [replacedElement, secondElement]);
  assert.deepEqual(publications, [
    [
      { cellId: "first", height: 111 },
      { cellId: "second", height: 202 },
    ],
  ]);
});

test("conversation cell measurements publish single and async resizes in separate frames", () => {
  const frames: Array<() => void> = [];
  const publications: number[][] = [];
  const element = { height: 120 } as unknown as HTMLElement;
  const batcher = createConversationCellMeasurementBatcher({
    cancelFrame: () => {},
    measure: (target) => (target as unknown as { height: number }).height,
    onMeasurements: (measurements) => {
      publications.push(measurements.map(({ height }) => height));
    },
    requestFrame: (callback) => {
      frames.push(callback);
      return frames.length;
    },
  });

  batcher.request({ cellId: "streaming", element });
  frames.shift()?.();
  (element as unknown as { height: number }).height = 180;
  batcher.request({ cellId: "streaming", element });
  frames.shift()?.();

  assert.deepEqual(publications, [[120], [180]]);
});

test("conversation cell measurement cancellation prevents unmounted publication", () => {
  const frames = new Map<number, () => void>();
  const cancelledFrames: number[] = [];
  const publications: number[] = [];
  let nextFrameId = 1;
  const element = {} as HTMLElement;
  const batcher = createConversationCellMeasurementBatcher({
    cancelFrame: (frameId) => {
      cancelledFrames.push(frameId);
      frames.delete(frameId);
    },
    measure: () => 100,
    onMeasurements: (measurements) => {
      publications.push(measurements.length);
    },
    requestFrame: (callback) => {
      const frameId = nextFrameId++;
      frames.set(frameId, callback);
      return frameId;
    },
  });

  batcher.request({ cellId: "removed", element });
  batcher.cancel({ cellId: "removed", element });
  const firstFrame = frames.get(1);
  frames.delete(1);
  firstFrame?.();
  batcher.request({ cellId: "unmounted-list", element });
  batcher.cancelAll();

  assert.deepEqual(publications, []);
  assert.deepEqual(cancelledFrames, [2]);
  assert.equal(frames.size, 0);
});

test("restored conversation measurements flush before the queued frame only once", () => {
  const frames = new Map<number, () => void>();
  const publications: number[][] = [];
  let nextFrameId = 1;
  const element = { height: 36 } as unknown as HTMLElement;
  const batcher = createConversationCellMeasurementBatcher({
    cancelFrame: (id) => { frames.delete(id); },
    measure: (target) => (target as unknown as { height: number }).height,
    onMeasurements: (measurements) => {
      publications.push(measurements.map(({ height }) => height));
    },
    requestFrame: (callback) => {
      const id = nextFrameId++;
      frames.set(id, callback);
      return id;
    },
  });
  batcher.request({ cellId: "restored", element });
  batcher.flush();
  batcher.flush();
  assert.equal(frames.size, 0);
  assert.deepEqual(publications, [[36]]);
  (element as unknown as { height: number }).height = 1200;
  batcher.request({ cellId: "restored", element });
  assert.equal(frames.size, 1, "normal subsequent resizes remain frame-batched");
  frames.get(2)?.();
  assert.deepEqual(publications, [[36], [1200]]);
});

test("measureNow publishes immediately without waiting for the batcher frame", () => {
  const frames = new Map<number, () => void>();
  const publications: string[][] = [];
  const elementA = { height: 36 } as unknown as HTMLElement;
  const elementB = { height: 120 } as unknown as HTMLElement;
  const batcher = createConversationCellMeasurementBatcher({
    cancelFrame: (id) => { frames.delete(id); },
    measure: (target) => (target as unknown as { height: number }).height,
    onMeasurements: (measurements) => {
      publications.push(measurements.map(({ cellId }) => cellId));
    },
    requestFrame: (callback) => {
      frames.set(1, callback);
      return 1;
    },
  });
  batcher.request({ cellId: "a", element: elementA });
  assert.equal(frames.size, 1);
  batcher.measureNow([{ cellId: "b", element: elementB }]);
  assert.deepEqual(publications, [["b"]]);
  assert.equal(frames.size, 1, "an unrelated pending cell keeps its queued frame");
  batcher.measureNow([{ cellId: "a", element: elementA }]);
  assert.deepEqual(publications, [["b"], ["a"]]);
  assert.equal(frames.size, 0, "draining the pending cell cancels its stale frame");
});

test("container resize classification only opens settle on a real visible width change", () => {
  assert.deepEqual(
    classifyConversationContainerResize({
      wasHidden: false,
      hidden: false,
      previousWidth: 600,
      nextWidth: 500,
    }),
    {
      restoredFromHidden: false,
      widthChanged: true,
      beginResizeSettle: true,
      skipWhenHeightUnchanged: true,
    },
  );
  // Height-only change (e.g. composer growing): no settle, no viewport skip.
  assert.deepEqual(
    classifyConversationContainerResize({
      wasHidden: false,
      hidden: false,
      previousWidth: 600,
      nextWidth: 600,
    }),
    {
      restoredFromHidden: false,
      widthChanged: false,
      beginResizeSettle: false,
      skipWhenHeightUnchanged: false,
    },
  );
  // Hidden tab becoming visible is a restore: width changed, but no settle
  // window and the viewport must be synced.
  assert.deepEqual(
    classifyConversationContainerResize({
      wasHidden: true,
      hidden: false,
      previousWidth: 0,
      nextWidth: 600,
    }),
    {
      restoredFromHidden: true,
      widthChanged: true,
      beginResizeSettle: false,
      skipWhenHeightUnchanged: false,
    },
  );
  // Still hidden: width change must not open a settle window.
  assert.deepEqual(
    classifyConversationContainerResize({
      wasHidden: true,
      hidden: true,
      previousWidth: 600,
      nextWidth: 0,
    }),
    {
      restoredFromHidden: false,
      widthChanged: true,
      beginResizeSettle: false,
      skipWhenHeightUnchanged: true,
    },
  );
});

test("per-cell resize decision defers during resize and flushes restore before paint", () => {
  assert.equal(
    decideConversationCellMeasurement({ wasHidden: false, hidden: false, resizeInFlight: true }),
    "defer",
  );
  assert.equal(
    decideConversationCellMeasurement({ wasHidden: true, hidden: false, resizeInFlight: true }),
    "defer",
    "restore inside an active window resize still waits for settle",
  );
  assert.equal(
    decideConversationCellMeasurement({ wasHidden: true, hidden: false, resizeInFlight: false }),
    "flushSync",
  );
  assert.equal(
    decideConversationCellMeasurement({ wasHidden: false, hidden: false, resizeInFlight: false }),
    "request",
  );
});

test("conversation resize settle defers per-cell measurements into one post-resize batch", () => {
  const frames = new Map<number, () => void>();
  const cancelled: number[] = [];
  let nextFrameId = 1;
  const flushes: string[][] = [];
  const settle = createConversationResizeSettle({
    settleFrames: 2,
    flush: (targets) => {
      flushes.push(targets.map((target) => target.cellId));
    },
    requestFrame: (callback) => {
      const id = nextFrameId++;
      frames.set(id, callback);
      return id;
    },
    cancelFrame: (id) => {
      cancelled.push(id);
      frames.delete(id);
    },
  });

  const elementA = {} as HTMLElement;
  const elementB = {} as HTMLElement;
  assert.equal(settle.isResizeInFlight(), false);

  // A width change opens the settle window; every intermediate cell observer
  // callback is deferred instead of measuring per frame.
  settle.begin();
  assert.equal(settle.isResizeInFlight(), true);
  settle.requestDeferredMeasurement({ cellId: "a", element: elementA });
  settle.requestDeferredMeasurement({ cellId: "b", element: elementB });
  // Another width tick restarts the window and drops the previous frame.
  settle.begin();
  assert.equal(cancelled.length, 1, "the stale settle frame is cancelled");
  settle.requestDeferredMeasurement({ cellId: "a", element: elementA });
  assert.equal(flushes.length, 0, "nothing is measured while the resize is in flight");

  // Two quiet frames complete the settle window.
  for (let frame = 0; frame < 2; frame += 1) {
    const [frameId, run] = frames.entries().next().value!;
    frames.delete(frameId);
    run();
  }
  assert.equal(settle.isResizeInFlight(), false);
  assert.deepEqual(flushes, [["a", "b"]], "the settled resize flushes one deduped batch");

  // A cancelled cell (unmounted during resize) is not flushed.
  settle.begin();
  settle.requestDeferredMeasurement({ cellId: "a", element: elementA });
  settle.cancelDeferredMeasurement({ cellId: "a", element: elementA });
  for (let frame = 0; frame < 2; frame += 1) {
    const [frameId, run] = frames.entries().next().value!;
    frames.delete(frameId);
    run();
  }
  assert.deepEqual(flushes, [["a", "b"]], "a cancelled target is never flushed");
});

test("conversation resize settle dispose drops pending measurements and frames", () => {
  const frames = new Map<number, () => void>();
  const flushes: number[] = [];
  let nextFrameId = 1;
  const settle = createConversationResizeSettle({
    settleFrames: 2,
    flush: (targets) => flushes.push(targets.length),
    requestFrame: (callback) => {
      const id = nextFrameId++;
      frames.set(id, callback);
      return id;
    },
    cancelFrame: (id) => frames.delete(id),
  });

  settle.begin();
  settle.requestDeferredMeasurement({ cellId: "a", element: {} as HTMLElement });
  settle.dispose();

  assert.equal(settle.isResizeInFlight(), false);
  assert.equal(frames.size, 0, "dispose clears the pending settle frame");
  assert.deepEqual(flushes, [], "dispose never flushes deferred measurements");
});

test("compact rows keep the structural marker without rendering summary text", () => {
  const markup = renderToStaticMarkup(
    <CompactRow
      entry={{
        id: "compact-1",
        kind: "compact",
        author: "Root",
        role: "system",
        text: "Conversation summarized",
        timestamp: "09:43",
        attachments: [],
      }}
    />,
  );

  assert.match(markup, /Context compacted/);
  assert.match(markup, /09:43/);
  assert.doesNotMatch(markup, /<div class="compact-summary-body">/);
  assert.doesNotMatch(markup, /<details class="compact-summary-details"/);
  assert.doesNotMatch(markup, /View summary/);
  assert.doesNotMatch(markup, /button/);
  assert.doesNotMatch(markup, /details/);
  assert.doesNotMatch(markup, /\bArchived\s+conversation\b/);
  assert.doesNotMatch(markup, /recent request/);
  assert.doesNotMatch(markup, /functions\/exec_command/);
});

test("UserInputRequestsPanel renders options, other choice, and secret input", () => {
  const request = {
    requestId: "req-1",
    threadId: "thread-1",
    status: "pending" as const,
    error: null,
    questions: [
      {
        id: "mode",
        header: "Mode",
        question: "Pick one",
        options: [
          { label: "Fast", description: "Quick" },
          { label: "Careful", description: "Slow" },
        ],
        isOther: true,
        isSecret: false,
      },
      {
        id: "token",
        header: "Token",
        question: "Paste a token",
        options: [],
        isOther: false,
        isSecret: true,
      },
    ],
  };
  const markup = renderToStaticMarkup(
    <UserInputRequestsPanel requests={[request]} onRespond={() => {}} onCancel={() => {}} />,
  );
  assert.match(markup, /Waiting for your input/);
  assert.match(markup, /Pick one/);
  assert.match(markup, /Fast/);
  assert.match(markup, /Careful/);
  assert.match(markup, /None of the above/);
  assert.match(markup, /type="password"/);
  assert.match(markup, /Submit answers/);
  assert.match(markup, /Cancel/);
});

test("UserInputRequestsPanel renders nothing without pending prompts", () => {
  const markup = renderToStaticMarkup(
    <UserInputRequestsPanel requests={[]} onRespond={() => {}} onCancel={() => {}} />,
  );
  assert.equal(markup, "");
});
