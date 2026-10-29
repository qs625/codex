import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  ApprovalRequestsPanel,
  ArtifactRow,
  CompactRow,
  ContextRow,
  InitializationToolsJson,
  MessageRow,
  ThinkingIndicator,
  ToolRow,
  TERMINAL_OUTPUT_PREVIEW_RESET_SEQUENCE,
  planTerminalOutputPreviewWrite,
  scanTopLevelJsonArrayElements,
} from "./Conversation";
import {
  ConversationVirtualList,
  buildConversationRowClassName,
  conversationCellInstanceKey,
  createConversationCellMeasurementBatcher,
  defaultToolCellOpen,
  hasPendingPriorityScrollRequest,
  planConversationCellMeasurement,
  planFocusedItemScrollAttempt,
  resolveToolCellOpen,
  retainLiveToolCellOpenOverrides,
  retainLiveSelectedToolEntryIds,
  shouldHandleFocusedItemRequest,
  updateToolCellOpenOverrides,
} from "./ConversationVirtualList";
import {
  buildConversationEntries,
  buildConversationState,
} from "../lib/conversation";
import { planConversationContentChangeScroll } from "../lib/conversationScroll";
import { normalizeThreadSnapshot } from "../lib/thread";
import type { ConversationCell, ConversationEntry, Thread } from "../types";
import { MarkdownImageBasePathProvider } from "../lib/markdown";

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

  const markup = renderToStaticMarkup(
    <ToolRow entries={[entry]} isOpen />,
  );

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
    <ToolRow entries={[initializationToolsEntry(JSON.stringify(tools))]} isOpen />,
  );

  assert.match(markup, /57 tool specifications/);
  assert.match(markup, /tool-v3-row-ordinary/);
  assert.doesNotMatch(markup, /function_0|custom_1|namespace_2/);
  assert.doesNotMatch(markup, /class="initialization-tool-json"/);
});

test("initialization tool expansion renders complete nested JSON with token highlighting", () => {
  const json = JSON.stringify([
    {
      type: "function",
      function: {
        name: "weather",
        description: "Get weather.",
        parameters: {
          type: "object",
          required: ["city"],
          properties: {
            city: { type: "string" },
            days: 3,
            enabled: true,
            fallback: null,
          },
        },
      },
    },
  ]);
  const markup = renderToStaticMarkup(
    <InitializationToolsJson
      json={json}
      fallbackText={json}
      defaultExpandedTools={[0]}
      defaultCollapsedNodes={[
        "tool-0.function.parameters.properties.city",
      ]}
    />,
  );

  assert.match(
    markup,
    /class="initialization-tool-summary" aria-expanded="true"/,
  );
  assert.match(markup, /class="initialization-tool-json"/);
  assert.match(markup, /class="json-token json-key">&quot;type&quot;/);
  assert.match(markup, /class="json-token json-string">&quot;function&quot;/);
  assert.match(markup, /class="json-token json-number">3/);
  assert.match(markup, /class="json-token json-boolean">true/);
  assert.match(markup, /class="json-token json-null">null/);
  assert.match(
    markup,
    /class="json-disclosure" aria-expanded="false"[^>]*>[\s\S]*1 item/,
  );
  assert.match(
    markup,
    /class="json-disclosure" aria-expanded="true"/,
  );
  assert.match(markup, /<details class="initialization-tool-raw">/);
  assert.match(markup, /<summary>Exact raw JSON<\/summary>/);
});

test("initialization tool raw view preserves exact element lexemes", () => {
  const json =
    '[  {"type":"function","name":"precise","parameters":{"const":9007199254740993,"text":"escaped \\" bracket ] comma ,"}} ,\n {"type":"custom","name":"raw"} ]';
  const rawElements = scanTopLevelJsonArrayElements(json);
  assert.deepEqual(rawElements, [
    '{"type":"function","name":"precise","parameters":{"const":9007199254740993,"text":"escaped \\" bracket ] comma ,"}}',
    '{"type":"custom","name":"raw"}',
  ]);
  const markup = renderToStaticMarkup(
    <InitializationToolsJson
      json={json}
      fallbackText={json}
      defaultExpandedTools={[0]}
    />,
  );
  assert.match(markup, /9007199254740993/);
  assert.doesNotMatch(
    markup,
    /<details class="initialization-tool-raw" open/,
  );
});

test("malformed and non-array initialization tool JSON use the existing text fallback", () => {
  for (const json of ["{bad", '{"type":"function"}']) {
    const fallbackText = `Tools\n${json}`;
    const markup = renderToStaticMarkup(
      <InitializationToolsJson json={json} fallbackText={fallbackText} />,
    );
    assert.match(markup, /<pre>Tools\n/);
    assert.match(markup, json === "{bad" ? /\{bad/ : /&quot;type&quot;/);
    assert.doesNotMatch(markup, /class="initialization-tools"/);
  }
});

test("ordinary context tool details do not expand inline", () => {
  const entry = initializationToolsEntry('[{"type":"function"}]');
  delete entry.initializationToolsJson;
  entry.toolDetails = "User Preferences\nKeep replies concise.";
  const markup = renderToStaticMarkup(<ToolRow entries={[entry]} isOpen />);

  assert.doesNotMatch(markup, /User Preferences|Keep replies concise/);
  assert.doesNotMatch(markup, /class="initialization-tools"/);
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

test("thinking status remains accessible and uses static visual feedback", () => {
  const markup = renderToStaticMarkup(<ThinkingIndicator />);
  const styles = readFileSync(
    new URL("../styles.css", import.meta.url),
    "utf8",
  );
  const staticSelectors = [
    ".thinking-avatar",
    ".thinking-dot",
    ".thinking-label",
    ".inline-note.is-loading",
  ];

  assert.match(markup, /class="thinking-row" role="status" aria-live="polite"/);
  assert.equal(markup.match(/class="thinking-dot"/g)?.length, 3);
  assert.match(markup, />Thinking<\/span>/);

  for (const selector of staticSelectors) {
    const escapedSelector = selector.replaceAll(".", "\\.");
    assert.match(styles, new RegExp(`${escapedSelector} \\{[^}]+\\}`));
    assert.doesNotMatch(
      styles,
      new RegExp(
        `${escapedSelector} \\{[^}]*(?:animation|transition|background-position):`,
      ),
    );
  }

  assertSelectorsHaveNoAnimation(styles, staticSelectors);
  assert.doesNotMatch(
    styles,
    /@keyframes (?:thinking-avatar-glow|thinking-bounce|thinking-shimmer)/,
  );
});

function artifactEntry(
  overrides: Partial<NonNullable<ConversationEntry["artifact"]>> = {},
): ConversationEntry {
  const artifact = {
    title: "Inline artifact",
    mimeType: "text/html",
    content: "<main><h1>Hello</h1><script>window.bad = true</script></main>",
    ...overrides,
  };
  artifact.source ??= {
    type: "inline",
    content: artifact.content,
    mimeType: artifact.mimeType,
    language: artifact.language,
    truncated: artifact.truncated,
  };
  return {
    id: "artifact-1",
    kind: "artifact",
    author: "root",
    role: "agent",
    text: `${artifact.title} • ${artifact.mimeType}`,
    timestamp: "09:41",
    attachments: [],
    artifact,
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
    updatedAt: 1,
    turns: [],
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "cmd-live",
        command: "cargo test",
        cwd: "/tmp/project",
        status: "running",
        initialWaitMs: 1000,
        notifyOn: "exit",
        aggregatedOutput: "ACTIVE_STDOUT",
        exitCode: null,
        durationMs: null,
      },
    ],
  } as Thread;
  const entries = buildConversationEntries(thread);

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
  assert.match(userMarkup, /data-conversation-row="message"/);
  assert.match(userMarkup, /data-conversation-role="user"/);
  assert.match(userMarkup, /data-conversation-entry-ids="user-1"/);
  assert.match(agentMarkup, /class="message-row message-row-agent"/);
  assert.match(agentMarkup, /class="message-avatar agent"/);
  assert.match(agentMarkup, /data-conversation-role="agent"/);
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

test("inter-agent tool rows render chat-native sender and target presentation", () => {
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "send-1",
          kind: "tool",
          author: "root",
          role: "system",
          text: "/root -> /root/worker",
          timestamp: "09:42",
          attachments: [],
          toolName: "followup task",
          toolStatus: "completed",
          toolDetails:
            "Tool\nfollowup_task\n\nSender\n/root\n\nReceivers\n/root/worker\n\nPrompt\nplease check this",
          toolCategory: "multiAgent",
          interAgent: {
            kind: "followup",
            direction: "outgoing",
            senderPath: "/root",
            targetPaths: ["/root/worker"],
            primaryPath: "/root/worker",
            title: "You -> @/root/worker",
            body: "please check this",
            status: "completed",
            chips: [],
          },
        },
      ]}
      isOpen
    />,
  );

  assert.match(markup, /inter-agent-row/);
  assert.match(markup, /inter-agent-card/);
  assert.match(markup, /You/);
  assert.match(markup, /@\/root\/worker/);
  assert.match(markup, /please check this/);
  assert.match(markup, /Tool[\s\S]*followup_task/);
});

test("inter-agent typed ordered content stays inside one card while audit details are collapsed", () => {
  const markup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          id: "send-image",
          kind: "tool",
          author: "root",
          role: "system",
          text: "Sent follow-up.",
          timestamp: "09:42",
          attachments: [],
          toolName: "followup task",
          toolStatus: "completed",
          toolDetails: "content\nImage 1\nimage-1",
          toolCategory: "multiAgent",
          interAgent: {
            kind: "followup",
            direction: "outgoing",
            senderPath: "/root",
            targetPaths: ["/root/worker"],
            primaryPath: "/root/worker",
            title: "You -> @/root/worker",
            body: null,
            contentParts: [
              { type: "text", text: "before" },
              {
                type: "image_ref",
                attachmentId: "image-1",
                imageUrl: "data:image/png;base64,cG5n",
              },
              { type: "text", text: "after" },
            ],
            status: "completed",
            chips: [],
          },
        },
      ]}
      isOpen={false}
    />,
  );

  assert.match(markup, /inter-agent-content/);
  assert.doesNotMatch(markup, /inter-agent-card-stack/);
  const cardStart = markup.indexOf("inter-agent-card");
  const contentStart = markup.indexOf("inter-agent-content");
  const disclosureEnd = markup.indexOf("</button>");
  const cardEnd = markup.indexOf("</article>");
  assert.ok(cardStart >= 0);
  assert.ok(contentStart > cardStart);
  assert.ok(contentStart > disclosureEnd);
  assert.ok(cardEnd > contentStart);
  const beforeIndex = markup.indexOf("before");
  const imageIndex = markup.indexOf("Image attachment · expand to view");
  const afterIndex = markup.indexOf("after");
  assert.ok(beforeIndex > contentStart);
  assert.ok(imageIndex > beforeIndex);
  assert.ok(afterIndex > imageIndex);
  assert.match(markup, /Image attachment · expand to view/);
  assert.doesNotMatch(markup, /content\nImage 1/);
});

test("inter-agent preview interactions leave the tab order until expanded", () => {
  const entry: ConversationEntry = {
    id: "preview-focus",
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
      senderPath: "/root",
      targetPaths: ["/root/worker"],
      primaryPath: "/root/worker",
      title: "You -> @/root/worker",
      body: null,
      contentParts: [
        { type: "text", text: "[reference](https://example.com)" },
        {
          type: "image_ref",
          attachmentId: "image-1",
          imageUrl: "data:image/png;base64,cG5n",
        },
      ],
      status: "completed",
      chips: [],
    },
  };
  const collapsedMarkup = renderToStaticMarkup(
    <ToolRow entries={[entry]} isOpen={false} />,
  );
  const expandedMarkup = renderToStaticMarkup(
    <ToolRow entries={[entry]} isOpen />,
  );

  assert.match(collapsedMarkup, /href="https:\/\/example.com" tabindex="-1"/);
  assert.match(collapsedMarkup, /Image attachment · expand to view/);
  assert.match(expandedMarkup, /href="https:\/\/example.com" tabindex="0"/);
  assert.match(expandedMarkup, /alt="Follow-up image"[^>]*tabindex="0"/);
});

test("collapsed inter-agent cards share one bounded content budget", () => {
  const entry: ConversationEntry = {
    id: "bounded-followup",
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
      title: "You -> @/root/worker",
      contentParts: Array.from({ length: 40 }, (_, index) => ({
        type: "text" as const,
        text:
          index === 39
            ? `FAR_INTER_AGENT_SENTINEL${"z".repeat(500)}`
            : `${index}:${"x".repeat(500)}`,
      })),
    },
  };

  const collapsedMarkup = renderToStaticMarkup(
    <ToolRow entries={[entry]} isOpen={false} />,
  );
  const expandedMarkup = renderToStaticMarkup(
    <ToolRow entries={[entry]} isOpen />,
  );

  assert.ok(collapsedMarkup.length < 20_000);
  assert.doesNotMatch(collapsedMarkup, /FAR_INTER_AGENT_SENTINEL/);
  assert.match(expandedMarkup, /FAR_INTER_AGENT_SENTINEL/);
});

test("collapsed legacy inter-agent bodies are bounded until expanded", () => {
  const entry: ConversationEntry = {
    id: "legacy-bounded-followup",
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
      title: "You -> @/root/worker",
      body: `${"x".repeat(8_000)}FAR_LEGACY_BODY_SENTINEL`,
    },
  };

  const collapsedMarkup = renderToStaticMarkup(
    <ToolRow entries={[entry]} isOpen={false} />,
  );
  const expandedMarkup = renderToStaticMarkup(
    <ToolRow entries={[entry]} isOpen />,
  );

  assert.ok(collapsedMarkup.length < 20_000);
  assert.doesNotMatch(collapsedMarkup, /FAR_LEGACY_BODY_SENTINEL/);
  assert.match(expandedMarkup, /FAR_LEGACY_BODY_SENTINEL/);
});

test("collapsed inter-agent metadata stays bounded for large grouped cards", () => {
  const hugeTitle = `Visible title ${"t".repeat(8_000)}TITLE_TAIL_SENTINEL`;
  const groupedEntries = Array.from({ length: 2_000 }, (_, index) => ({
    id: `entry-${index}-${"i".repeat(500)}`,
    kind: "tool" as const,
    author: "root",
    role: "system" as const,
    text: `update ${index}`,
    timestamp: "09:42",
    attachments: [],
    toolName: "followup task",
    toolStatus: "completed",
    toolCategory: "multiAgent" as const,
    interAgent: {
      kind: "followup" as const,
      direction: "outgoing" as const,
      targetPaths: ["/root/worker"],
      primaryPath: "/root/worker",
      title: index === 0 ? hugeTitle : `Update ${index}`,
    },
  }));

  const markup = renderToStaticMarkup(
    <ToolRow entries={groupedEntries} isOpen={false} />,
  );

  assert.ok(markup.length < 50_000);
  assert.doesNotMatch(markup, /TITLE_TAIL_SENTINEL/);
  assert.doesNotMatch(markup, /entry-1999/);
  assert.match(markup, /data-conversation-entry-count="2000"/);
});

test("inter-agent cards bound closed previews and release full content when open", () => {
  const styles = readFileSync(
    new URL("../styles.css", import.meta.url),
    "utf8",
  );

  assert.match(
    styles,
    /\.inter-agent-card:not\(\[open\]\):not\(\[data-open="true"\]\) \.inter-agent-content,[\s\S]*\.inter-agent-card\[data-open="false"\] \.inter-agent-content \{[\s\S]*max-height: 112px;[\s\S]*overflow: hidden;/,
  );
  assert.match(
    styles,
    /\.inter-agent-card\[open\] \.inter-agent-content,[\s\S]*\.inter-agent-card\[data-open="true"\] \.inter-agent-content \{[\s\S]*max-height: none;[\s\S]*overflow: visible;/,
  );
  assert.match(
    styles,
    /\.inter-agent-card\[open\] \.inter-agent-main \.inter-agent-body,[\s\S]*\.inter-agent-card\[data-open="true"\] \.inter-agent-main \.inter-agent-body \{[\s\S]*display: block;[\s\S]*-webkit-line-clamp: unset;/,
  );
  assert.match(
    styles,
    /\.inter-agent-card\[data-open="false"\] \.inter-agent-list \{[\s\S]*display: flex;[\s\S]*max-height: 112px;[\s\S]*overflow: hidden;/,
  );
  assert.doesNotMatch(
    styles,
    /\.inter-agent-content \{[^}]*\n\s*height:\s*112px;/,
  );
});

test("legacy and typed text-only inter-agent events converge on one card", () => {
  const baseEntry: ConversationEntry = {
    id: "send-text",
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
      senderPath: "/root",
      targetPaths: ["/root/worker"],
      primaryPath: "/root/worker",
      title: "You -> @/root/worker",
      body: null,
      status: "completed",
      chips: [],
    },
  };
  const legacyMarkup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          ...baseEntry,
          interAgent: {
            ...baseEntry.interAgent!,
            body: "continue here",
          },
        },
      ]}
      isOpen={false}
    />,
  );
  const typedMarkup = renderToStaticMarkup(
    <ToolRow
      entries={[
        {
          ...baseEntry,
          interAgent: {
            ...baseEntry.interAgent!,
            contentParts: [{ type: "text", text: "continue here" }],
          },
        },
      ]}
      isOpen={false}
    />,
  );

  for (const markup of [legacyMarkup, typedMarkup]) {
    assert.match(markup, /inter-agent-card/);
    assert.match(markup, /continue here/);
    assert.doesNotMatch(markup, /inter-agent-card-stack/);
  }
  assert.equal((typedMarkup.match(/continue here/g) ?? []).length, 1);
  assert.match(typedMarkup, /aria-label="Follow-up content"/);
});

test("incoming and child completion typed content remain inside their event card", () => {
  const entries: ConversationEntry[] = [
    {
      id: "incoming-1",
      kind: "tool",
      author: "worker",
      role: "system",
      text: "Received follow-up.",
      timestamp: "09:43",
      attachments: [],
      toolName: "followup task",
      toolStatus: "completed",
      toolCategory: "multiAgent",
      interAgent: {
        kind: "followup",
        direction: "incoming",
        senderPath: "/root/worker",
        targetPaths: ["/root"],
        primaryPath: "/root/worker",
        title: "@/root/worker -> You",
        body: null,
        contentParts: [{ type: "text", text: "incoming body" }],
        status: "completed",
        chips: [],
      },
    },
    {
      id: "completion-1",
      kind: "tool",
      author: "worker",
      role: "system",
      text: "Child completed.",
      timestamp: "09:44",
      attachments: [],
      toolName: "child completion",
      toolStatus: "completed",
      toolCategory: "childCompletion",
      interAgent: {
        kind: "completion",
        direction: "incoming",
        senderPath: "/root/worker",
        targetPaths: ["/root"],
        primaryPath: "/root/worker",
        title: "@/root/worker completed",
        body: null,
        contentParts: [{ type: "text", text: "completion body" }],
        status: "completed",
        chips: [],
      },
    },
  ];

  for (const entry of entries) {
    const markup = renderToStaticMarkup(
      <ToolRow entries={[entry]} isOpen={false} />,
    );
    const contentStart = markup.indexOf("inter-agent-content");
    assert.ok(contentStart > markup.indexOf("</button>"));
    assert.ok(markup.indexOf("</article>") > contentStart);
    assert.doesNotMatch(markup, /inter-agent-card-stack/);
  }
});

test("grouped inter-agent typed content stays within the group card", () => {
  const entries: ConversationEntry[] = [
    {
      id: "group-text",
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
        senderPath: "/root",
        targetPaths: ["/root/worker"],
        primaryPath: "/root/worker",
        title: "You -> @/root/worker",
        body: null,
        contentParts: [{ type: "text", text: "grouped text" }],
        status: "completed",
        chips: [],
      },
    },
    {
      id: "group-image",
      kind: "tool",
      author: "worker",
      role: "system",
      text: "Received follow-up.",
      timestamp: "09:43",
      attachments: [],
      toolName: "followup task",
      toolStatus: "completed",
      toolDetails: "Tool\nfollowup_task\n\nAudit\nimage audit",
      toolCategory: "multiAgent",
      interAgent: {
        kind: "followup",
        direction: "incoming",
        senderPath: "/root/worker",
        targetPaths: ["/root"],
        primaryPath: "/root/worker",
        title: "@/root/worker -> You",
        body: null,
        contentParts: [
          {
            type: "image_ref",
            attachmentId: "image-1",
            imageUrl: null,
          },
        ],
        status: "completed",
        chips: [],
      },
    },
  ];
  const markup = renderToStaticMarkup(
    <ToolRow entries={entries} isOpen selectedEntryId="group-image" />,
  );

  assert.doesNotMatch(markup, /inter-agent-card-stack/);
  assert.match(markup, /grouped text/);
  assert.match(markup, /Image unavailable/);
  assert.match(markup, /image audit/);
  const firstButton = markup.indexOf(
    'class="tool-card-item-head inter-agent-list-item ',
  );
  const firstButtonEnd = markup.indexOf("</button>", firstButton);
  const groupedText = markup.indexOf("grouped text");
  const secondButton = markup.indexOf(
    'class="tool-card-item-head inter-agent-list-item ',
    firstButton + 1,
  );
  const secondButtonEnd = markup.indexOf("</button>", secondButton);
  const unavailableImage = markup.indexOf("Image unavailable");
  const audit = markup.indexOf("image audit");
  const articleEnd = markup.indexOf("</article>");
  assert.ok(firstButton >= 0);
  assert.ok(firstButtonEnd >= 0);
  assert.ok(groupedText > firstButtonEnd);
  assert.ok(secondButton > groupedText);
  assert.ok(secondButtonEnd > groupedText);
  assert.ok(unavailableImage > secondButtonEnd);
  assert.ok(audit > unavailableImage);
  assert.ok(articleEnd > audit);

  const collapsedMarkup = renderToStaticMarkup(
    <ToolRow entries={entries} isOpen={false} selectedEntryId="group-image" />,
  );
  assert.match(collapsedMarkup, /grouped text/);
  assert.match(collapsedMarkup, /Image attachment · expand to view/);
  assert.match(
    collapsedMarkup,
    /class="tool-card-item-head inter-agent-list-item "[^>]*tabindex="-1"/,
  );
  assert.doesNotMatch(collapsedMarkup, /image audit/);
});

test("grouped inter-agent rows keep each chat item selectable with audit details", () => {
  const entries: ConversationEntry[] = [
    {
      id: "spawn-1",
      kind: "tool",
      author: "root",
      role: "system",
      text: "/root -> /root/worker",
      timestamp: "09:41",
      attachments: [],
      toolName: "spawn agent",
      toolStatus: "completed",
      toolDetails: "Tool\nspawn_agent",
      toolCategory: "multiAgent",
      interAgent: {
        kind: "spawn",
        direction: "outgoing",
        senderPath: "/root",
        targetPaths: ["/root/worker"],
        primaryPath: "/root/worker",
        title: "Created @/root/worker",
        body: "start here",
        status: "completed",
        chips: ["gpt-5.6"],
      },
    },
    {
      id: "send-1",
      kind: "tool",
      author: "root",
      role: "system",
      text: "/root -> /root/worker",
      timestamp: "09:42",
      attachments: [],
      toolName: "followup task",
      toolStatus: "completed",
      toolDetails: "Tool\nfollowup_task",
      toolCategory: "multiAgent",
      interAgent: {
        kind: "followup",
        direction: "outgoing",
        senderPath: "/root",
        targetPaths: ["/root/worker"],
        primaryPath: "/root/worker",
        title: "You -> @/root/worker",
        body: "continue here",
        status: "completed",
        chips: [],
      },
    },
  ];

  const collapsedMarkup = renderToStaticMarkup(
    <ToolRow entries={entries} isOpen selectedEntryId={null} />,
  );
  assert.match(collapsedMarkup, /2 inter-agent updates/);
  assert.match(collapsedMarkup, /Created @\/root\/worker/);
  assert.match(collapsedMarkup, /You -&gt; @\/root\/worker/);
  assert.doesNotMatch(collapsedMarkup, /Tool[\s\S]*followup_task/);

  const selectedMarkup = renderToStaticMarkup(
    <ToolRow entries={entries} isOpen selectedEntryId="send-1" />,
  );
  assert.match(selectedMarkup, /Tool[\s\S]*followup_task/);
  assert.doesNotMatch(selectedMarkup, /Tool[\s\S]*spawn_agent/);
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
  const virtualListSource = readFileSync(
    new URL("./ConversationVirtualList.tsx", import.meta.url),
    "utf8",
  );
  const panelsSource = readFileSync(
    new URL("./Panels.tsx", import.meta.url),
    "utf8",
  );
  const appSource = readFileSync(
    new URL("../App.tsx", import.meta.url),
    "utf8",
  );
  const virtualListStart = virtualListSource.indexOf(
    "export const ConversationVirtualList = memo(",
  );
  const virtualListEnd = virtualListSource.indexOf(
    "export function conversationCellInstanceKey",
    virtualListStart,
  );
  const memoizedVirtualListSource = virtualListSource.slice(
    virtualListStart,
    virtualListEnd,
  );

  assert.notEqual(virtualListStart, -1);
  assert.notEqual(virtualListEnd, -1);
  assert.match(
    memoizedVirtualListSource,
    /^export const ConversationVirtualList = memo\(function ConversationVirtualList\([\s\S]*\n\}\);\s*$/,
  );
  assert.match(
    panelsSource,
    /useLayoutEffect\(\(\) => \{\s*openLocalFileRef\.current = onOpenLocalFile;\s*openArtifactUrlRef\.current = onOpenArtifactUrl;\s*\}, \[onOpenArtifactUrl, onOpenLocalFile\]\);/,
  );
  assert.match(
    panelsSource,
    /<ConversationVirtualList[\s\S]*onOpenLocalFile=\{openLocalFile\}[\s\S]*onOpenArtifactUrl=\{openUserLink\}/,
  );
  assert.match(
    panelsSource,
    /const openLocalFile = useCallback\(\s*\(target: string\) => openLocalFileRef\.current\(target\),\s*\[\],\s*\);/,
  );
  assert.match(
    panelsSource,
    /const openArtifactUrl = useCallback\(\s*\(url: string\) => openArtifactUrlRef\.current\(url\),\s*\[\],\s*\);/,
  );
  assert.match(
    panelsSource,
    /const openUserLink = useCallback<OpenUserLink>\([\s\S]*\[openArtifactUrl\],\s*\);/,
  );
  assert.match(
    appSource,
    /const conversationCells = useMemo\(\(\) => \{[\s\S]*filterConversationCellsForDisplay\(nextConversationState\.cells\);[\s\S]*\}, \[selectedThread\]\);/,
  );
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

test("ordinary tool groups default collapsed while inter-agent groups keep their existing default", () => {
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
          title: "You -> @/root/worker",
          body: "please check this",
          status: "completed",
          chips: [],
        },
      },
    ],
  } satisfies ConversationCell;

  assert.equal(defaultToolCellOpen(ordinaryCell), false);
  assert.equal(defaultToolCellOpen(interAgentCell), true);
  assert.equal(resolveToolCellOpen(ordinaryCell, new Map()), false);
  assert.equal(resolveToolCellOpen(interAgentCell, new Map()), true);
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

  const expanded = updateToolCellOpenOverrides(
    new Map(),
    runningCell.id,
    true,
  );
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

  assert.deepEqual([...retained], [
    ["expanded-cell", true],
    ["collapsed-cell", false],
  ]);
  assert.equal(resolveToolCellOpen(liveCells.get("new-cell")!, retained), false);
});

test("conversation changes reset only local tool group open overrides", () => {
  const source = readFileSync(
    new URL("./ConversationVirtualList.tsx", import.meta.url),
    "utf8",
  );
  const resetEffectStart = source.indexOf(
    "useEffect(() => {",
    source.indexOf("function markPendingInternalScrollTop"),
  );
  const resetEffectEnd =
    source.indexOf("}, [conversationKey]);", resetEffectStart) +
    "}, [conversationKey]);".length;
  const resetEffect = source.slice(resetEffectStart, resetEffectEnd);

  assert.notEqual(resetEffectStart, -1);
  assert.match(resetEffect, /setToolCellOpenOverrides\(new Map\(\)\);/);
  assert.doesNotMatch(resetEffect, /selectedTool|isToolInspectorOpen/);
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

test("tool selection cleanup does not inspect entries without a selection", () => {
  let entryReads = 0;
  const cell = {
    id: "tool-cell",
    kind: "tool",
    get entries() {
      entryReads += 1;
      return [{ id: "tool-entry" }];
    },
  } as ConversationCell;
  const current = new Map<string, string>();

  const next = retainLiveSelectedToolEntryIds(
    current,
    new Map([[cell.id, cell]]),
  );

  assert.equal(next, current);
  assert.equal(entryReads, 0);
});

test("tool selection cleanup retains valid selections without replacing state", () => {
  const cells = [
    {
      id: "tool-cell-1",
      kind: "tool",
      entries: [{ id: "tool-entry-1" }],
    },
    {
      id: "tool-cell-2",
      kind: "tool",
      entries: [{ id: "tool-entry-2" }],
    },
  ] as ConversationCell[];
  const current = new Map([
    ["tool-cell-1", "tool-entry-1"],
    ["tool-cell-2", "tool-entry-2"],
  ]);

  const next = retainLiveSelectedToolEntryIds(
    current,
    new Map(cells.map((cell) => [cell.id, cell])),
  );

  assert.equal(next, current);
});

test("tool selection cleanup removes deleted entries and cells across selections", () => {
  const cells = [
    {
      id: "tool-cell-1",
      kind: "tool",
      entries: [{ id: "replacement-entry" }],
    },
    {
      id: "tool-cell-2",
      kind: "tool",
      entries: [{ id: "tool-entry-2" }],
    },
  ] as ConversationCell[];
  const current = new Map([
    ["tool-cell-1", "removed-entry"],
    ["tool-cell-2", "tool-entry-2"],
    ["deleted-cell", "deleted-entry"],
  ]);

  const next = retainLiveSelectedToolEntryIds(
    current,
    new Map(cells.map((cell) => [cell.id, cell])),
  );

  assert.notEqual(next, current);
  assert.deepEqual(next, new Map([["tool-cell-2", "tool-entry-2"]]));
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
  const styles = readFileSync(
    new URL("../styles.css", import.meta.url),
    "utf8",
  );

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
  assert.match(styles, /\.conversation-virtual-row[\s\S]*max-width: 100%;/);
  assert.match(
    styles,
    /\.message-row,[\s\S]*\.compact-row \{[\s\S]*width: 100%;[\s\S]*max-width: 100%;/,
  );
  assert.match(styles, /\.tool-card \{[\s\S]*flex: 1 1 auto;/);
  assert.match(styles, /\.tool-card \{[\s\S]*max-width: 100%;/);
  assert.match(
    styles,
    /\.tool-v3-row-main > strong,[\s\S]*text-overflow: ellipsis;/,
  );
  assert.match(styles, /\.markdown-content p[\s\S]*overflow-wrap: anywhere;/);
  assert.match(styles, /\.markdown-content a[\s\S]*overflow-wrap: anywhere;/);
  assert.match(
    styles,
    /\.markdown-content code[\s\S]*overflow-wrap: anywhere;/,
  );
  assert.match(styles, /\.tool-card-copy span[\s\S]*overflow-wrap: anywhere;/);
  assert.match(
    styles,
    /\.tool-card-copy strong[\s\S]*overflow-wrap: anywhere;/,
  );
  assert.match(styles, /\.artifact-card \{[\s\S]*max-width: 100%;/);
  assert.match(styles, /\.artifact-card-head \{[^}]*flex-wrap: wrap;/);
  assert.match(styles, /\.artifact-card-copy \{[^}]*flex: 1 1 220px;/);
  assert.match(
    styles,
    /\.artifact-card-copy strong[\s\S]*overflow-wrap: anywhere;/,
  );
  assert.match(styles, /\.artifact-preview-frame \{[\s\S]*min-height: 220px;/);
  assert.match(styles, /\.artifact-source pre[\s\S]*overflow-wrap: anywhere;/);
  assert.match(styles, /\.tool-card-summary \{[^}]*flex-wrap: wrap;/);
  assert.match(styles, /\.tool-card-item-head \{[^}]*flex-wrap: wrap;/);
  assert.match(styles, /\.tool-card-copy \{[^}]*flex: 1 1 240px;/);
  assert.match(styles, /\.tool-card-meta \{[^}]*flex: 0 0 auto;/);
  assert.match(styles, /\.tool-status-badge \{[^}]*white-space: nowrap;/);
  assert.match(styles, /\.tool-status-badge \{[^}]*text-overflow: ellipsis;/);
  assert.match(
    styles,
    /\.tool-status-badge \{[^}]*max-width: min\(100%, 22ch\);/,
  );
  assert.doesNotMatch(
    styles,
    /\.tool-status-badge \{[^}]*overflow-wrap: anywhere;/,
  );
  assert.match(styles, /\.tool-card-body pre[\s\S]*overflow-wrap: anywhere;/);
  assert.match(
    styles,
    /\.tool-output-block summary[\s\S]*overflow-wrap: anywhere;/,
  );
  assert.match(styles, /\.compact-card \{[\s\S]*flex: 1 1 auto;/);
  assert.match(
    styles,
    /\.approval-request-metadata dd[\s\S]*white-space: normal;/,
  );
  assert.match(
    styles,
    /\.approval-request-metadata dd[\s\S]*overflow-wrap: anywhere;/,
  );
  assert.match(styles, /\.attachment-chip \{[\s\S]*max-width: 100%;/);
  assert.match(styles, /\.attachment-chip span[\s\S]*overflow-wrap: anywhere;/);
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
  const styles = readFileSync(new URL("../styles.css", import.meta.url), "utf8");

  assert.match(
    toolMarkup,
    /class="conversation-leading-column"[^>]*><\/div><div class="message-main tool-v3-cluster">/,
  );
  assert.match(
    styles,
    /\.message-avatar,\s*\.event-icon,\s*\.conversation-leading-column \{\s*width: 42px;\s*flex: 0 0 auto;/,
  );
  assert.match(
    styles,
    /\.message-row,[\s\S]*\.tool-row,[\s\S]*display: flex;[\s\S]*gap: 14px;/,
  );
  assert.doesNotMatch(styles, /\.tool-v3-group \{\s*display: block;/);
  assert.doesNotMatch(styles, /\.tool-v3-(?:group|cluster)[^{]*\{[^}]*margin-left:/);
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
  const source = readFileSync(
    new URL("./TerminalOutputView.tsx", import.meta.url),
    "utf8",
  );
  const previewStart = source.indexOf("export function TerminalOutputView");
  const previewEnd = source.length;
  const previewSource = source.slice(previewStart, previewEnd);

  assert.notEqual(previewStart, -1);
  assert.notEqual(previewEnd, -1);
  assert.match(
    previewSource,
    /terminal\.write\(`\$\{TERMINAL_OUTPUT_PREVIEW_RESET_SEQUENCE\}/,
  );
  assert.doesNotMatch(previewSource, /terminal\.clear\(\)/);
});

test("command start, output, and exit notifications render in one command cell with selectable output", () => {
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

  assert.equal(state.cells.length, 1);
  assert.deepEqual(
    state.cells[0]?.entries.map((entry) => entry.id),
    ["cmd-1", "cmd-1:notification:output", "cmd-1:notification:exit"],
  );

  const listMarkup = renderToStaticMarkup(
    <ToolRow entries={state.cells[0]?.entries ?? []} isOpen />,
  );
  assert.match(listMarkup, /npm test/);
  assert.match(listMarkup, /Command notification • output • npm test/);
  assert.match(listMarkup, /Command notification • exit 1 • npm test/);
  assert.doesNotMatch(listMarkup, /stdout line/);
  assert.doesNotMatch(listMarkup, /stderr line/);

  const outputMarkup = renderToStaticMarkup(
    <ToolRow
      entries={state.cells[0]?.entries ?? []}
      isOpen
      selectedEntryId="cmd-1:notification:output"
    />,
  );
  assert.match(outputMarkup, /tool-v3-row-command/);
  assert.doesNotMatch(outputMarkup, /tool-terminal-output-preview|stdout line/);

  const exitMarkup = renderToStaticMarkup(
    <ToolRow
      entries={state.cells[0]?.entries ?? []}
      isOpen
      selectedEntryId="cmd-1:notification:exit"
    />,
  );
  assert.match(exitMarkup, /tool-v3-row-command/);
  assert.doesNotMatch(exitMarkup, /tool-terminal-output-preview|stderr line/);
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
          compactSummary: null,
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

test("compact rows render only the structural marker", () => {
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
        compactSummary: "Compacted summary remains visible in the chat.",
      }}
    />,
  );

  assert.match(markup, /Context compacted/);
  assert.doesNotMatch(markup, /Compacted summary remains visible in the chat/);
  assert.doesNotMatch(markup, /<div class="compact-summary-body">/);
  assert.doesNotMatch(markup, /<details class="compact-summary-details"/);
  assert.doesNotMatch(markup, /View summary/);
  assert.match(markup, /09:43/);
  assert.doesNotMatch(markup, /button/);
  assert.doesNotMatch(markup, /details/);
  assert.doesNotMatch(markup, /\bArchived\s+conversation\b/);
  assert.doesNotMatch(markup, /recent request/);
  assert.doesNotMatch(markup, /functions\/exec_command/);
});

test("compact rows never render legacy embedded summary text", () => {
  const markup = renderToStaticMarkup(
    <CompactRow
      entry={{
        id: "compact-1",
        kind: "compact",
        author: "Root",
        role: "system",
        text: "## Current Goal\n\n- Preserve compact summary",
        timestamp: "09:43",
        attachments: [],
        compactSummary: "## Current Goal\n\n- Preserve compact summary",
      }}
    />,
  );

  assert.match(markup, /Context compacted/);
  assert.doesNotMatch(markup, /<div class="compact-summary-body">/);
  assert.doesNotMatch(markup, /Preserve compact summary/);
  assert.doesNotMatch(markup, /Summary available/);
  assert.doesNotMatch(markup, /<details class="compact-summary-details"/);
  assert.doesNotMatch(markup, /View summary/);
});

test("compact rows omit fallback text when summary is missing", () => {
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
        compactSummary: null,
      }}
    />,
  );

  assert.match(markup, /Context compacted/);
  assert.doesNotMatch(markup, /Summary unavailable/);
  assert.doesNotMatch(markup, /<details class="compact-summary-details">/);
  assert.doesNotMatch(markup, /View summary/);
});

test("compact row does not render large legacy embedded summaries", () => {
  const longSummary = `${"summary line\n".repeat(400)}UNBOUNDED_COMPACT_SENTINEL`;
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
        compactSummary: longSummary,
      }}
    />,
  );

  assert.match(markup, /Context compacted/);
  assert.doesNotMatch(markup, /View summary/);
  assert.doesNotMatch(markup, /summary line/);
  assert.doesNotMatch(markup, /\[truncated: [\d,]+ characters omitted\]/);
  assert.doesNotMatch(markup, /UNBOUNDED_COMPACT_SENTINEL/);
  assert.doesNotMatch(markup, /<details class="compact-summary-details"/);
});
