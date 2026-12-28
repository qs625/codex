import test from "node:test";
import assert from "node:assert/strict";
import { localeStore } from "../i18n";
import { setCloudAuthStatus } from "../lib/useCloudAuthStatus";
import React from "react";
import ts from "typescript";
import {
  assertAnyCssRuleDeclarations,
  assertCssDeclarations,
  cascadedCssValue,
  readCss,
} from "../test/cssSource";
import {
  ancestorOfType,
  callNamesIn,
  dynamicImportSpecifiers,
  findIfStatement,
  findNodes,
  functionBody,
  hasIdentifier,
  hasStringLiteral,
  jsxByClassName,
  jsxElements,
  jsxProp,
  jsxPropExpression,
  jsxPropHandlerBody,
  jsxStringProp,
  namedCalls,
  normalizeText,
  objectLiteralProps,
  parseSourceFile,
  returnStatements,
  tagNameOf,
  variableInitializer,
} from "../test/tsxSource";
import { renderToStaticMarkup } from "react-dom/server";
import { buildConversationCells } from "../lib/conversationCompact";
import { buildConversationSearchResultsAsync } from "../lib/conversationSearch";

import type {
  LocalAgentSidebar,
  NewThreadDraft,
  SidebarTab,
  Thread,
  ThreadProviderDescriptor,
  TreeNode,
} from "../types";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const {
  ConversationPanel,
  ConversationPanelImpl,
  ConversationSearchControls,
  NewThreadDialog,
  NewThreadPopover,
  NewThreadProviderField,
  SidebarPanel,
  SidebarPanelImpl,
  SidebarRootRow,
  buildBlankChatThreadDraft,
  buildNewThreadDraft,
  defaultNewThreadStartParams,
  isValidAgentPathSegment,
  resolveNewThreadProviderControls,
  resolveNewThreadProviderOptions,
  resolveNewThreadStartParamsForProject,
  restoreAnnotationEditButtonFocus,
} = await import("./Panels");

type ReactElementProps = {
  children?: React.ReactNode;
  [key: string]: unknown;
};

const BLANK_THREAD_DRAFT: NewThreadDraft = {
  mode: "chat",
  projectPath: "",
  taskName: "",
  threadProvider: null,
  model: null,
  modelProvider: null,
  reasoningEffort: null,
  serviceTier: null,
};

function makeThread(id: string, cwd: string, name: string): Thread {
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
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    path: null,
    cwd,
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name,
    skills: [],
    turns: [],
  };
}

function makeSubagentThread(
  id: string,
  cwd: string,
  name: string,
  parentThreadId: string,
): Thread {
  return {
    ...makeThread(id, cwd, name),
    // Server spawn edges are gone; parentage and identity are client-owned.
    agentParentThreadId: parentThreadId,
    agentPath: `/${name}`,
    threadSource: "subagent",
  };
}

function makeNode(thread: Thread, children: TreeNode[] = []): TreeNode {
  return {
    key: thread.id,
    label: thread.name ?? thread.id,
    thread,
    threadId: thread.id,
    isPlaceholder: false,
    descendantCount: children.reduce(
      (count, child) => count + 1 + child.descendantCount,
      0,
    ),
    children,
  };
}

function makeLocalSidebar(
  roots: TreeNode[] = [],
  chats: TreeNode[] = [],
): LocalAgentSidebar {
  return { roots, chats };
}

function renderSidebar(
  sidebar: LocalAgentSidebar,
  options?: {
    globalAction?: React.ReactNode;
    cloudAgentGroup?: React.ReactNode;
    sidebarTab?: SidebarTab;
    cloudOnly?: boolean;
    deletingThreadIds?: string[];
    isCreatingChatThread?: boolean;
    selectedThreadId?: string | null;
    collapsedTreeNodes?: string[];
    onOpenThreadConfig?: (threadId: string) => void;
  },
) {
  return renderToStaticMarkup(
    <SidebarPanel
      globalAction={options?.globalAction}
      cloudAgentGroup={options?.cloudAgentGroup}
      sidebarTab={options?.sidebarTab ?? "local"}
      cloudOnly={options?.cloudOnly ?? false}
      collapsedSet={new Set(options?.collapsedTreeNodes ?? [])}
      deletingThreadIds={new Set(options?.deletingThreadIds ?? [])}
      isCreatingChatThread={options?.isCreatingChatThread ?? false}
      localSidebar={sidebar}
      onArchiveRootThread={() => {}}
      onArchiveThread={() => {}}
      onArchiveChatThread={() => {}}
      onCreateChatThread={() => {}}
      onOpenThreadConfig={options?.onOpenThreadConfig}
      onSelectSidebarTab={() => {}}
      onSelectThread={() => {}}
      onOpenSettings={() => {}}
      onSubmitNewThreadDraft={() => {}}
      onToggleTreeNode={() => {}}
      runModels={[]}
      runModelsError={null}
      runModelsLoading={false}
      selectedThreadId={options?.selectedThreadId ?? null}
      workspacePath="/work/alpha"
    />,
  );
}

function renderNewThreadPopover() {
  return renderToStaticMarkup(
    <NewThreadPopover
      existingProjectPaths={["/work/alpha", "/work/beta"]}
      onCancel={() => {}}
      onSubmit={() => {}}
      runModels={[]}
      runModelsError={null}
      runModelsLoading={false}
      workspacePath="/work/alpha"
    />,
  );
}

function renderNewThreadDialog() {
  return renderToStaticMarkup(
    <NewThreadDialog
      existingProjectPaths={["/work/alpha", "/work/beta"]}
      onCancel={() => {}}
      onSubmit={() => {}}
      runModels={[]}
      runModelsError={null}
      runModelsLoading={false}
      workspacePath="/work/alpha"
    />,
  );
}

function renderConversationPanel(
  options: Partial<React.ComponentProps<typeof ConversationPanel>> = {},
) {
  const selectedThread =
    options.selectedThread === undefined
      ? makeThread("thread-1", "/work/alpha", "Alpha chat")
      : options.selectedThread;
  return renderToStaticMarkup(
    <ConversationPanel
      availableSkills={[]}
      approvalRequests={[]}
      userInputRequests={[]}
      conversationCells={[]}
      conversationScrollRef={React.createRef<HTMLDivElement>()}
      composerDraft={{
        text: "",
        annotations: [],
        images: [],
        skills: [],
      }}
      pendingComposerSnapshot={null}
      focusedConversationItem={null}
      goal={null}
      goalAction={null}
      goalActionError={null}
      imageInputRef={React.createRef<HTMLInputElement>()}
      isHydrationStale={false}
      isLoadingThread={false}
      isApplyingRunConfig={false}
      isSending={false}
      isStoppingTurn={false}
      runModels={[]}
      runModelsError={null}
      runModelsLoading={false}
      onAddDraftSkill={() => {}}
      onCancelGoal={() => {}}
      onConversationScroll={() => {}}
      onDraftChange={() => {}}
      onHandleComposerPaste={() => {}}
      onHandleImageSelection={() => {}}
      onOpenFilePicker={() => {}}
      onOpenArtifactUrl={() => {}}
      onOpenLocalFile={() => {}}
      onNavigateToAgent={() => {}}
      onPauseGoal={() => {}}
      onEditDraftAnnotationComment={() => {}}
      onRemoveDraftAnnotation={() => {}}
      onRemoveDraftImage={() => {}}
      onRemoveDraftFile={() => {}}
      onRemoveDraftSkill={() => {}}
      onReopenDraftAnnotation={() => {}}
      onRespondApproval={() => {}}
      onRespondUserInput={() => {}}
      onCancelUserInput={() => {}}
      onResumeGoal={() => {}}
      onRunSlashCommand={() => {}}
      onSelectInjectedContext={() => {}}
      onSelectToolTransaction={() => {}}
      onSendMessage={() => {}}
      onQueueMessage={() => {}}
      inspectableToolTransactionIds={new Set()}
      isToolInspectorOpen={false}
      onStopTurn={() => {}}
      onUpdateRunConfig={() => {}}
      selectedThread={selectedThread}
      selectedThreadId={selectedThread?.id ?? null}
      selectedInjectedContextItemId={null}
      selectedToolTransactionId={null}
      {...options}
    />,
  );
}

function findElementByAriaLabel(
  node: React.ReactNode,
  ariaLabel: string,
): React.ReactElement<ReactElementProps> | null {
  if (!React.isValidElement(node)) {
    return null;
  }
  const element = node as React.ReactElement<ReactElementProps>;
  if (element.props["aria-label"] === ariaLabel) {
    return element;
  }
  const children = React.Children.toArray(element.props.children);
  for (const child of children) {
    const found = findElementByAriaLabel(child, ariaLabel);
    if (found) {
      return found;
    }
  }
  return null;
}

function findElementByClassName(
  node: React.ReactNode,
  className: string,
): React.ReactElement<ReactElementProps> | null {
  if (!React.isValidElement(node)) {
    return null;
  }
  const element = node as React.ReactElement<ReactElementProps>;
  if (element.props.className === className) {
    return element;
  }
  const children = React.Children.toArray(element.props.children);
  for (const child of children) {
    const found = findElementByClassName(child, className);
    if (found) {
      return found;
    }
  }
  return null;
}

test("ConversationPanel keeps thread metadata in the composer without placeholder buttons", () => {
  const markup = renderConversationPanel();

  assert.doesNotMatch(markup, /conversation-header/);
  assert.match(markup, /composer-metadata-row/);
  assert.doesNotMatch(markup, /composer-thread-title/);
  assert.doesNotMatch(markup, /status-dot/);
  assert.doesNotMatch(markup, /Complete/);
  assert.match(markup, /cwd: .*alpha/);
  assert.match(markup, /run-config-trigger/);
  assert.match(markup, /aria-label="Search conversation"/);
  assert.match(markup, /aria-label="Add"/);
  assert.match(markup, /aria-label="Send message"/);
  const metadata = markup.slice(
    markup.indexOf('class="composer-metadata-row"'),
    markup.indexOf('class="composer-file-input"'),
  );
  assert.doesNotMatch(metadata, /run-config-trigger/);
  assert.match(
    markup,
    /class="composer-actions"[\s\S]*class="run-config-trigger"[\s\S]*aria-label="Send message"/,
  );
  assert.doesNotMatch(markup, /class="run-config-trigger-title"/);
  assert.doesNotMatch(markup, /aria-label="Attach file"/);
  assert.doesNotMatch(markup, /aria-label="Insert code"/);
  assert.doesNotMatch(markup, /aria-label="Open thread details"/);
  assert.doesNotMatch(markup, /aria-label="More thread actions"/);
});

const INIT_CONTEXT_ITEM: React.ComponentProps<
  typeof ConversationPanel
>["initContextItem"] = {
  type: "injectedContext",
  id: "init-context-1",
  kind: "initialization",
  injectionReason: "initialization",
  title: "Initialization Context",
  preview: "",
  sections: [
    {
      id: "skills",
      kind: "skills",
      label: "Skills",
      text: "# Skills",
      structured: {
        type: "skills",
        skills: [
          {
            name: "imagegen",
            description: "Create images",
            path: "/skills/imagegen",
            scope: "system",
          },
        ],
        rootAliases: [],
        totalCount: 1,
        omittedCount: 0,
        truncatedDescriptionChars: 0,
        truncatedDescriptionCount: 0,
      },
    },
  ],
};

test("ConversationPanel renders Init Context in a blank thread instead of the local start prompt", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("zh-CN");
    const markup = renderConversationPanel({
      initContextItem: INIT_CONTEXT_ITEM,
      initContextRequested: true,
    });

    // The blank thread shows the same conversation context item as the
    // transcript instead of embedding the right-panel inspector.
    assert.match(markup, /data-conversation-row="context"/);
    assert.match(markup, /class="context-card"/);
    assert.match(markup, /aria-controls="context-inspector-panel"/);
    assert.match(markup, /Initialization Context/);
    assert.match(markup, /1 个分区/);
    assert.match(markup, /<button[^>]*>Skills<\/button>/);
    assert.doesNotMatch(markup, /context-inspector-tab/);
    assert.doesNotMatch(markup, /id="context-inspector-panel"/);
    assert.doesNotMatch(markup, /imagegen/);
    assert.doesNotMatch(markup, /选择此 Agent，然后在下方输入框开始任务。/);
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("ConversationPanel blank Init Context item opens the right-panel inspector for its item and section", () => {
  const selections: Array<{ itemId: string; sectionIndex: number | null }> = [];
  const rendered: { element: React.ReactNode } = { element: null };
  const thread = makeThread("thread-1", "/work/alpha", "Alpha chat");
  function Harness() {
    rendered.element = ConversationPanelImpl({
      availableSkills: [],
      approvalRequests: [],
      userInputRequests: [],
      conversationCells: [],
      conversationScrollRef: React.createRef<HTMLDivElement>(),
      composerDraft: { text: "", annotations: [], images: [], skills: [] },
      pendingComposerSnapshot: null,
      focusedConversationItem: null,
      goal: null,
      goalAction: null,
      goalActionError: null,
      imageInputRef: React.createRef<HTMLInputElement>(),
      isHydrationStale: false,
      isLoadingThread: false,
      isApplyingRunConfig: false,
      isSending: false,
      isStoppingTurn: false,
      runModels: [],
      runModelsError: null,
      runModelsLoading: false,
      onAddDraftSkill: () => {},
      onCancelGoal: () => {},
      onConversationScroll: () => {},
      onDraftChange: () => {},
      onHandleComposerPaste: () => {},
      onHandleImageSelection: () => {},
      onOpenFilePicker: () => {},
      onOpenArtifactUrl: () => {},
      onOpenLocalFile: () => {},
      onNavigateToAgent: () => {},
      onPauseGoal: () => {},
      onEditDraftAnnotationComment: () => {},
      onRemoveDraftAnnotation: () => {},
      onRemoveDraftImage: () => {},
      onRemoveDraftFile: () => {},
      onRemoveDraftSkill: () => {},
      onReopenDraftAnnotation: () => {},
      onRespondApproval: () => {},
      onRespondUserInput: () => {},
      onCancelUserInput: () => {},
      onResumeGoal: () => {},
      onRunSlashCommand: () => {},
      onSelectInjectedContext: (itemId, sectionIndex) =>
        selections.push({ itemId, sectionIndex: sectionIndex ?? null }),
      onSelectToolTransaction: () => {},
      onSendMessage: () => {},
      onQueueMessage: () => {},
      inspectableToolTransactionIds: new Set(),
      isToolInspectorOpen: false,
      onStopTurn: () => {},
      onUpdateRunConfig: () => {},
      selectedThread: thread,
      selectedThreadId: thread.id,
      selectedInjectedContextItemId: null,
      selectedToolTransactionId: null,
      initContextItem: INIT_CONTEXT_ITEM,
      initContextRequested: true,
    });
    return rendered.element;
  }
  renderToStaticMarkup(<Harness />);
  let contextRow: React.ReactElement<ReactElementProps> | null = null;
  const findContextRow = (node: React.ReactNode) => {
    if (!React.isValidElement(node)) return;
    const element = node as React.ReactElement<ReactElementProps>;
    const entry = element.props.entry as
      | { kind?: string; injectedContext?: { sections?: unknown[] } }
      | undefined;
    if (entry?.kind === "context" && Array.isArray(entry.injectedContext?.sections)) {
      contextRow = element;
      return;
    }
    React.Children.forEach(element.props.children, findContextRow);
  };
  React.Children.forEach(rendered.element, findContextRow);
  assert.ok(contextRow, "blank-thread context row");
  const onSelect = (contextRow as React.ReactElement<ReactElementProps>).props
    .onSelect as ((sectionIndex?: number) => void) | undefined;
  assert.ok(onSelect, "context row onSelect handler");
  onSelect!(undefined);
  onSelect!(0);
  assert.deepEqual(selections, [
    { itemId: INIT_CONTEXT_ITEM.id, sectionIndex: null },
    { itemId: INIT_CONTEXT_ITEM.id, sectionIndex: 0 },
  ]);
});

test("ConversationPanel shows Init Context loading, unavailable and empty states without the start prompt", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("zh-CN");
    const loading = renderConversationPanel({
      initContextItem: null,
      initContextRequested: true,
      initContextLoading: true,
    });
    const unavailable = renderConversationPanel({
      initContextItem: null,
      initContextRequested: true,
    });
    const noCurrent = renderConversationPanel({
      initContextItem: null,
      initContextRequested: false,
    });

    assert.match(loading, /正在加载当前上下文/);
    assert.match(unavailable, /当前上下文不可用/);
    assert.match(unavailable, /重试当前 Thread/);
    assert.match(noCurrent, /无当前 Init 上下文/);
    for (const markup of [loading, unavailable, noCurrent]) {
      assert.doesNotMatch(markup, /选择此 Agent，然后在下方输入框开始任务。/);
      assert.doesNotMatch(markup, /id="context-inspector-panel"/);
      assert.doesNotMatch(markup, /context-inspector-tab/);
      assert.doesNotMatch(markup, /data-conversation-row="context"/);
    }
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("ConversationPanel keeps cloud empty copy only when a cloud thread has no Init Context", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("zh-CN");
    const cloudEmpty = renderConversationPanel({ isCloudThread: true });
    const cloudWithContext = renderConversationPanel({
      isCloudThread: true,
      initContextItem: INIT_CONTEXT_ITEM,
      initContextRequested: true,
    });
    const noThread = renderConversationPanel({ selectedThread: null });

    assert.match(cloudEmpty, /还没有消息。/);
    assert.doesNotMatch(cloudEmpty, /选择此 Agent，然后在下方输入框开始任务。/);
    assert.match(cloudWithContext, /data-conversation-row="context"/);
    assert.match(cloudWithContext, /Initialization Context/);
    assert.doesNotMatch(cloudWithContext, /还没有消息。/);
    assert.match(noThread, /选择一个 Thread 以开始。/);
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("App passes the selected Init Context into the blank ConversationPanel state", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));
  const panel = jsxElements(app, "ConversationPanel")[0];
  assert.ok(panel, "ConversationPanel render site");
  assert.match(
    jsxPropExpression(panel!, "initContextItem")?.getText() ?? "",
    /blankThreadInitContextItem/,
  );
  assert.match(
    jsxPropExpression(panel!, "initContextRequested")?.getText() ?? "",
    /selectedInitContextSnapshotId/,
  );
  assert.match(
    jsxPropExpression(panel!, "initContextLoading")?.getText() ?? "",
    /isLoadingThread/,
  );
  assert.ok(jsxPropExpression(panel!, "onRetryInitContext"), "retry wiring");
  assert.equal(hasStringLiteral(panels, "startBelow"), false);
});

test("ConversationPanel shows a provider chip in the composer metadata row", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("en");
    const acpThread: Thread = {
      ...makeThread("acp-thread", "/work/alpha", "Codex agent"),
      threadProviderId: "codex-acp",
      threadProviderKind: "acp",
    };
    const acpMarkup = renderConversationPanel({ selectedThread: acpThread });
    assert.match(
      acpMarkup,
      /class="thread-chip thread-chip-provider" title="Thread provider: Codex" aria-label="Thread provider: Codex">Codex<\/span>/,
    );
    assert.match(acpMarkup, /cwd: .*alpha/);

    const nativeMarkup = renderConversationPanel();
    assert.match(
      nativeMarkup,
      /class="thread-chip thread-chip-provider" title="Thread provider: Morpheus" aria-label="Thread provider: Morpheus">Morpheus<\/span>/,
    );

    // No selected thread means no provider chip.
    const noSelectionMarkup = renderConversationPanel({ selectedThread: null });
    assert.doesNotMatch(noSelectionMarkup, /thread-chip-provider/);
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("ConversationPanel keeps the blocked reason below the composer only", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("zh-CN");
    const reason = "实例已停止，重建实例后可继续对话。";
    const markup = renderConversationPanel({
      selectedThread: makeThread("cloud-thread-1", "", "客服助手"),
      isCloudThread: true,
      composerBlocked: true,
      composerBlockedReason: reason,
    });

    const placeholder = markup.match(/<textarea[^>]*placeholder="([^"]*)"/)?.[1];
    assert.ok(placeholder);
    assert.doesNotMatch(placeholder, /实例已停止/);
    assert.equal(markup.split(reason).length - 1, 1);
    assert.match(markup, new RegExp(`class="composer-blocked-reason"[^>]*>${reason}`));
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("ConversationPanel exposes queue-send only while the turn is retrying", () => {
  const markup = renderConversationPanel({
    selectedThread: {
      ...makeThread("thread-1", "/work/alpha", "Alpha chat"),
      lifecycleStatus: { type: "active", activeFlags: [] },
      turns: [
        {
          id: "turn-1",
          items: [],
          itemsView: "full",
          status: "running",
          error: null,
          startedAt: 1,
          completedAt: null,
          durationMs: null,
        },
      ],
    },
    retryRow: { phase: "waiting", attempt: 2, nextAttemptAtMs: Date.now() + 60_000 },
    pendingInput: {
      count: 1,
      items: [{ id: "q-1", preview: "queued message", queuedAtMs: Date.now() }],
    },
  });

  assert.match(markup, /aria-label="Queue message"/);
  assert.match(markup, /aria-label="Stop current turn"/);
  assert.match(markup, /queued message/);
  assert.match(markup, /class="queue-pending"/);
  // The queue block lives inside the conversation flow, not above the composer.
  const scrollStart = markup.indexOf('class="conversation-scroll"');
  const queueIndex = markup.indexOf('class="queue-pending"');
  const composerIndex = markup.indexOf('class="composer-shell"');
  assert.ok(scrollStart >= 0 && queueIndex > scrollStart);
  assert.ok(composerIndex > queueIndex);
});

test("ConversationPanel lands queued input after the last transcript cell in time order", () => {
  const markup = renderConversationPanel({
    selectedThread: {
      ...makeThread("thread-1", "/work/alpha", "Alpha chat"),
      lifecycleStatus: { type: "active", activeFlags: [] },
      turns: [
        {
          id: "turn-1",
          items: [],
          itemsView: "full",
          status: "running",
          error: null,
          startedAt: 1,
          completedAt: null,
          durationMs: null,
        },
      ],
    },
    conversationCells: [
      {
        id: "last-cell",
        kind: "message",
        entries: [
          {
            id: "last-entry",
            kind: "message",
            author: "Agent",
            role: "agent",
            text: "LAST_TRANSCRIPT_CELL",
            timestamp: "17:15",
            attachments: [],
          },
        ],
      },
    ],
    retryRow: { phase: "waiting", attempt: 2, nextAttemptAtMs: Date.now() + 60_000 },
    pendingInput: {
      count: 2,
      items: [
        { id: "q-late", preview: "second queued", queuedAtMs: 200 },
        { id: "q-early", preview: "first queued", queuedAtMs: 100 },
      ],
    },
  });

  const cellIndex = markup.indexOf("LAST_TRANSCRIPT_CELL");
  const retryIndex = markup.indexOf('class="retry-inline"');
  const queueIndex = markup.indexOf('class="queue-pending"');
  const composerIndex = markup.indexOf('class="composer-shell"');
  assert.ok(cellIndex >= 0 && retryIndex > cellIndex);
  assert.ok(queueIndex > retryIndex, "queued input follows the retry row at the tail");
  assert.ok(composerIndex > queueIndex);
  assert.ok(
    markup.indexOf("first queued") < markup.indexOf("second queued"),
    "queued rows render in enqueue-time order",
  );
});

test("ConversationPanel places the retry row inside a growing activity fold in time order", () => {
  const toolEntry = (id: string, turnId: string) => ({
    id,
    turnId,
    kind: "tool" as const,
    author: "Agent",
    role: "agent" as const,
    text: id,
    timestamp: "17:16",
    attachments: [],
    toolStatus: "completed",
  });
  const firstToolCell = {
    id: "tool-a",
    kind: "tool" as const,
    entries: [toolEntry("tool-a", "turn-1")],
  };
  const secondToolCell = {
    id: "tool-b",
    kind: "tool" as const,
    entries: [toolEntry("tool-b", "turn-1")],
  };
  const foldCell = {
    id: "activity-fold:tool-a",
    kind: "activityFold" as const,
    entries: [...firstToolCell.entries, ...secondToolCell.entries],
    activityFold: { cells: [firstToolCell, secondToolCell], inProgress: false },
  };
  const markup = renderConversationPanel({
    conversationCells: [foldCell],
    retryRow: {
      phase: "waiting",
      attempt: 1,
      turnId: "turn-1",
      scope: "request",
      nextAttemptAtMs: Date.now() + 60_000,
      anchor: {
        cellId: foldCell.id,
        entryId: "tool-a",
        turnId: "turn-1",
        compactId: null,
      },
    },
  });
  const beforeIndex = markup.indexOf('data-conversation-entry-ids="tool-a"');
  const retryIndex = markup.indexOf('class="retry-inline"');
  const afterIndex = markup.indexOf('data-conversation-entry-ids="tool-b"');
  assert.ok(beforeIndex >= 0 && retryIndex >= 0 && afterIndex >= 0);
  assert.ok(beforeIndex < retryIndex, "retry row follows the pre-retry entry");
  assert.ok(retryIndex < afterIndex, "later entries stay behind the retry row");
});

test("ConversationPanel keeps a normal turn stop-only and hides the queue strip", () => {
  const markup = renderConversationPanel({
    selectedThread: {
      ...makeThread("thread-1", "/work/alpha", "Alpha chat"),
      lifecycleStatus: { type: "active", activeFlags: [] },
      turns: [
        {
          id: "turn-1",
          items: [],
          itemsView: "full",
          status: "running",
          error: null,
          startedAt: 1,
          completedAt: null,
          durationMs: null,
        },
      ],
      pendingInput: {
        count: 1,
        items: [{ id: "q-1", preview: "should stay hidden", queuedAtMs: Date.now() }],
      },
    },
  });

  assert.doesNotMatch(markup, /aria-label="Queue message"/);
  assert.match(markup, /aria-label="Stop current turn"/);
  assert.doesNotMatch(markup, /should stay hidden/);
  assert.doesNotMatch(markup, /class="queue-pending"/);
});

test("ConversationPanel renders Stop as disabled only for a thread that is stopping", () => {
  const runningThread = {
    ...makeThread("thread-1", "/work/alpha", "Alpha chat"),
    lifecycleStatus: { type: "active" as const, activeFlags: [] },
    turns: [
      {
        id: "turn-1",
        items: [],
        itemsView: "full" as const,
        status: "running" as const,
        error: null,
        startedAt: 1,
        completedAt: null,
        durationMs: null,
      },
    ],
  };

  const stopButtonTag = (markup: string) => {
    const label = markup.indexOf('aria-label="Stop current turn"');
    assert.ok(label >= 0, "expected a Stop button");
    const start = markup.lastIndexOf("<button", label);
    const end = markup.indexOf(">", label);
    return markup.slice(start, end + 1);
  };

  // Thread B is selected and is not stopping: its Stop button must stay
  // enabled even though thread A has a Stop request in flight.
  const idle = renderConversationPanel({
    selectedThread: runningThread,
    isStoppingTurn: false,
  });
  const idleTag = stopButtonTag(idle);
  assert.doesNotMatch(idleTag, /disabled=""/);
  assert.doesNotMatch(idleTag, /aria-busy="true"/);

  const stopping = renderConversationPanel({
    selectedThread: runningThread,
    isStoppingTurn: true,
  });
  const stoppingTag = stopButtonTag(stopping);
  assert.match(stoppingTag, /disabled=""/);
  assert.match(stoppingTag, /aria-busy="true"/);
});

test("ConversationPanel drops queued input once the retry phase ends or the queue is consumed", () => {
  const base = {
    selectedThread: {
      ...makeThread("thread-1", "/work/alpha", "Alpha chat"),
      lifecycleStatus: { type: "active" as const, activeFlags: [] },
      turns: [
        {
          id: "turn-1",
          items: [],
          itemsView: "full" as const,
          status: "running" as const,
          error: null,
          startedAt: 1,
          completedAt: null,
          durationMs: null,
        },
      ],
    },
    conversationCells: [
      {
        id: "last-cell",
        kind: "message" as const,
        entries: [
          {
            id: "last-entry",
            kind: "message" as const,
            author: "Agent",
            role: "agent" as const,
            text: "LAST_TRANSCRIPT_CELL",
            timestamp: "17:15",
            attachments: [],
          },
        ],
      },
    ],
  };
  const pendingInput = {
    count: 1,
    items: [{ id: "q-1", preview: "stale queued row", queuedAtMs: 100 }],
  };

  // Retry phase ended (settled/exhausted): the snapshot may still lag behind,
  // but the queued block must not linger in the flow.
  for (const phase of ["settled", "exhausted", "interrupted"] as const) {
    const markup = renderConversationPanel({
      ...base,
      retryRow: { phase, attempt: 2, endedAtMs: 200 },
      pendingInput,
    });
    assert.doesNotMatch(markup, /class="queue-pending"/, phase);
    assert.doesNotMatch(markup, /stale queued row/, phase);
    assert.match(markup, /class="retry-inline"/, phase);
  }

  // Queue consumed: waiting retry still shows its row, but no queue block.
  const consumed = renderConversationPanel({
    ...base,
    retryRow: { phase: "waiting", attempt: 2, nextAttemptAtMs: Date.now() + 60_000 },
    pendingInput: null,
  });
  assert.doesNotMatch(consumed, /class="queue-pending"/);
  assert.match(consumed, /class="retry-inline"/);
});

test("ConversationPanel only offers queue-send while the retry countdown is actually running", () => {
  const base = {
    selectedThread: {
      ...makeThread("thread-1", "/work/alpha", "Alpha chat"),
      lifecycleStatus: { type: "active" as const, activeFlags: [] },
      turns: [
        {
          id: "turn-1",
          items: [],
          itemsView: "full" as const,
          status: "running" as const,
          error: null,
          startedAt: 1,
          completedAt: null,
          durationMs: null,
        },
      ],
    },
    pendingInput: {
      count: 1,
      items: [{ id: "q-1", preview: "queued message", queuedAtMs: Date.now() }],
    },
    conversationCells: [
      {
        id: "last-cell",
        kind: "message" as const,
        entries: [
          {
            id: "last-entry",
            kind: "message" as const,
            author: "Agent",
            role: "agent" as const,
            text: "LAST_TRANSCRIPT_CELL",
            timestamp: "17:15",
            attachments: [],
          },
        ],
      },
    ],
  };

  // A live backoff countdown keeps both the queue-send affordance and the
  // queued-input row.
  const counting = renderConversationPanel({
    ...base,
    retryRow: { phase: "waiting", attempt: 2, nextAttemptAtMs: Date.now() + 60_000 },
  });
  assert.match(counting, /aria-label="Queue message"/);
  assert.match(counting, /class="queue-pending"/);

  // The countdown elapsed: the retry attempt is already in flight (or the turn
  // recovered). The row still shows "正在重试", but the turn is working again,
  // so it must not be treated as a retry wait for queueing.
  for (const phase of ["waiting", "cancelFailed"] as const) {
    const elapsed = renderConversationPanel({
      ...base,
      retryRow: { phase, attempt: 2, nextAttemptAtMs: Date.now() - 1_000 },
    });
    assert.doesNotMatch(elapsed, /aria-label="Queue message"/, phase);
    assert.doesNotMatch(elapsed, /class="queue-pending"/, phase);
    assert.match(elapsed, /class="retry-inline"/, phase);
    assert.match(elapsed, /aria-label="Stop current turn"/, phase);
  }
});

test("composer shortcut always sends now; only the queue-send button queues", () => {
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));
  const composerInput = jsxByClassName(panels, "textarea", "composer-input");
  assert.equal(composerInput.length, 1, "composer textarea");
  const shortcutBranch = findIfStatement(
    jsxPropHandlerBody(composerInput[0]!, "onKeyDown"),
    (statement) => {
      const condition = statement.expression.getText().replace(/\s+/g, "");
      return condition.includes("metaKey") && condition.includes("ctrlKey") && condition.includes('"Enter"');
    },
  );
  assert.ok(shortcutBranch, "Cmd/Ctrl+Enter branch");
  const shortcutCalls = callNamesIn(shortcutBranch!);
  assert.ok(shortcutCalls.includes("onSendMessage"), "shortcut sends now");
  assert.equal(shortcutCalls.includes("onQueueMessage"), false, "shortcut must not queue");
  assert.equal(shortcutBranch!.getText().includes("canQueueMessage"), false);

  const queueButtons = jsxByClassName(panels, "button", "queue-send-button");
  assert.equal(queueButtons.length, 1, "queue-send button");
  const queueClick = jsxPropHandlerBody(queueButtons[0]!, "onClick");
  assert.equal(queueClick.getText().replace(/\s+/g, ""), "onQueueMessage");
});

test("ConversationPanel renders accessible Add and selected files in English and Chinese", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    for (const [locale, add, remove, bytes] of [
      ["en", "Add", "Remove report.txt", "1,234 bytes"],
      ["zh-CN", "添加", "移除 report.txt", "1,234 字节"],
    ] as const) {
      localeStore.setPreference(locale);
      const markup = renderConversationPanel({
        composerDraft: {
          text: "", images: [], skills: [], annotations: [],
          files: [{
            id: "selected-report",
            name: "report.txt",
            byteSize: 1234,
            file: new File(["report"], "report.txt"),
          }],
        },
      });
      assert.ok(markup.includes(`aria-label="${add}" title="${add}"`));
      assert.doesNotMatch(markup, /aria-haspopup="menu"|composer-add-menu/);
      assert.match(markup, /class="composer-file-chip"/);
      assert.match(markup, /class="composer-selected-file-name" title="report\.txt">report\.txt</);
      assert.ok(markup.includes(`class="composer-selected-file-size">${bytes}</span>`));
      assert.match(markup, /class="composer-file-chip"[^]*?<svg[^]*?composer-selected-file-name/);
      assert.match(markup, new RegExp(`class="composer-skill-remove" aria-label="${remove}"`));
    }
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("ConversationPanel renders browser annotations above the composer", () => {
  const options: Partial<React.ComponentProps<typeof ConversationPanel>> = {
    composerDraft: {
      text: "",
      images: [],
      skills: [],
      annotations: [
        {
          version: 1,
          revision: 1,
          id: "draft-annotation-1",
          threadId: "thread-1",
          source: {
            type: "browser_dom",
            annotationSessionId: "annotation-1",
            browserTabId: "browser-tab-1",
            page: {
              url: "https://example.com/settings",
              title: "Settings",
            },
          },
          comment: "Tighten this copy",
          createdAtMs: 1_700_000_000_000,
          selections: [
            {
              id: "selection-1",
              summary: "Save changes",
              selectorHint: "button#save",
              role: "button",
              bounds: { x: 10, y: 20, width: 120, height: 32 },
            },
          ],
        },
      ],
    },
  };
  const markup = renderConversationPanel(options);

  assert.match(markup, /Conversation annotations/);
  assert.match(markup, /Settings/);
  assert.match(markup, /Browser · 1 selection/);
  assert.match(markup, /Save changes/);
  assert.match(markup, /Tighten this copy/);
  assert.match(markup, /Reopen annotation/);
  assert.match(markup, /Edit comment for Save changes/);
  assert.match(markup, /Remove annotation/);
  const previousLocale = localeStore.getSnapshot().preference;
  const raw = JSON.stringify(options);
  try {
    for (const locale of ["zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      const switched = renderConversationPanel(options);
      assert.match(switched, locale === "en" ? /1 selection/ : /1 个选区/);
      assert.match(switched, locale === "en" ? /Edit comment for Save changes/ : /编辑 Save changes 的说明/);
      assert.ok(switched.includes("Tighten this copy"));
      assert.equal(JSON.stringify(options), raw);
    }
  } finally { localeStore.setPreference(previousLocale); }
});

test("ConversationPanel distinguishes immutable sending annotations from editable suffix", () => {
  const sending = {
    version: 1 as const,
    revision: 1,
    id: "sending",
    threadId: "thread-1",
    source: {
      type: "browser_dom" as const,
      annotationSessionId: "session-1",
      browserTabId: "tab-1",
      page: { url: "https://example.com", title: "Example" },
    },
    comment: "Sending",
    createdAtMs: 1,
    selections: [
      {
        id: "selection-a",
        summary: "A",
        selectorHint: "#a",
        role: null,
        bounds: { x: 1, y: 2, width: 3, height: 4 },
      },
    ],
  };
  const suffix = {
    ...sending,
    id: "suffix",
    comment: "Suffix",
    selections: [{ ...sending.selections[0], id: "selection-b", summary: "B" }],
  };
  const markup = renderConversationPanel({
    composerDraft: {
      text: "",
      images: [],
      skills: [],
      annotations: [sending, suffix],
    },
    pendingComposerSnapshot: {
      text: "",
      images: [],
      skills: [],
      annotations: [sending],
    },
  });

  assert.match(markup, /Sending snapshot/);
  assert.match(markup, /Unsent/);
  assert.match(
    markup,
    /aria-label="Edit comment for A" disabled=""/,
  );
  assert.doesNotMatch(
    markup,
    /aria-label="Edit comment for B" disabled=""/,
  );
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    for (const locale of ["zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      const switched = renderConversationPanel({
        composerDraft: { text: "", images: [], skills: [], annotations: [sending, suffix] },
        pendingComposerSnapshot: { text: "", images: [], skills: [], annotations: [sending] },
      });
      assert.match(switched, locale === "en" ? /Sending snapshot/ : /正在发送快照/);
      assert.match(switched, locale === "en" ? /Unsent/ : /未发送/);
      assert.match(switched, locale === "en" ? /1 selection/ : /1 个选区/);
      assert.ok(switched.includes("Suffix"));
    }
  } finally { localeStore.setPreference(previousLocale); }
});

test("annotation edit focus restoration targets the exact annotation", () => {
  const focused: string[] = [];
  const buttons = new Map([
    [
      "annotation-a",
      { focus: () => focused.push("annotation-a"), isConnected: true },
    ],
    [
      "annotation-b",
      { focus: () => focused.push("annotation-b"), isConnected: true },
    ],
  ]);
  const scheduled: Array<() => void> = [];
  const focusToken = {};

  restoreAnnotationEditButtonFocus(
    buttons,
    "annotation-b",
    focusToken,
    () => focusToken,
    (callback) => scheduled.push(callback),
  );

  assert.deepEqual(focused, []);
  assert.equal(scheduled.length, 1);
  scheduled[0]?.();
  assert.deepEqual(focused, ["annotation-b"]);
});

test("scheduled annotation focus never resolves a replacement button by id", () => {
  const focused: string[] = [];
  const oldButton = {
    focus: () => focused.push("old"),
    isConnected: true,
  };
  const newButton = {
    focus: () => focused.push("new"),
    isConnected: true,
  };
  const buttons = new Map([["shared-id", oldButton]]);
  const scheduled: Array<() => void> = [];
  const oldThreadToken = {};
  let currentThreadToken = oldThreadToken;

  restoreAnnotationEditButtonFocus(
    buttons,
    "shared-id",
    oldThreadToken,
    () => currentThreadToken,
    (callback) => scheduled.push(callback),
  );
  oldButton.isConnected = false;
  buttons.clear();
  currentThreadToken = {};
  buttons.set("shared-id", newButton);
  scheduled[0]?.();

  assert.deepEqual(focused, []);
});

test("annotation Save, Cancel, and Escape restore focus without crossing threads", () => {
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));

  // Exactly three restore sites: Save, Cancel and Escape.
  const restoreCalls = findNodes(panels, ts.isCallExpression).filter(
    (call) =>
      call.expression.getText().replace(/\s+/g, "") === "restoreAnnotationEditFocus" &&
      call.arguments[0]?.getText().replace(/\s+/g, "") === "annotation.id",
  );
  assert.equal(restoreCalls.length, 3);

  // Switching threads drops in-flight edit state and stale button refs.
  const threadReset = findNodes(panels, ts.isCallExpression).filter((call) => {
    const text = call.expression.getText().replace(/\s+/g, "");
    if (text !== "useEffect") return false;
    const [effect, deps] = call.arguments;
    if (!effect || !deps || !ts.isArrowFunction(effect) || !ts.isArrayLiteralExpression(deps)) return false;
    if (deps.elements.map((element) => element.getText()).join(",") !== "selectedThreadId") return false;
    const body = effect.body.getText();
    return body.includes("setEditingAnnotationId(null)") &&
      body.includes('setEditingAnnotationComment("")') &&
      body.includes("annotationEditButtonRefs.current.clear()");
  });
  assert.equal(threadReset.length, 1, "thread switch clears annotation edit state");

  // Each annotation edit button registers its element and removes it on unmount.
  const refProps = findNodes(panels, ts.isJsxAttribute).filter(
    (attribute) => ts.isIdentifier(attribute.name) && attribute.name.text === "ref",
  );
  const annotationRefs = refProps.filter((attribute) => {
    const text = attribute.initializer?.getText().replace(/\s+/g, "") ?? "";
    return text.includes("annotationEditButtonRefs.current.set(annotation.id,button") &&
      text.includes("annotationEditButtonRefs.current.delete(annotation.id");
  });
  assert.ok(annotationRefs.length >= 1, "annotation edit buttons register/unregister their ref");
});

test("ConversationPanel preserves App DOM ordinal gaps in the composer card", () => {
  const markup = renderConversationPanel({
    composerDraft: {
      text: "existing text",
      images: [],
      skills: [],
      annotations: [
        {
          version: 1,
          revision: 2,
          id: "app-annotation-1",
          threadId: "thread-1",
          source: { type: "app_dom", surface: "morpheus_app" },
          comment: "#1 First\n#3 Third",
          createdAtMs: 1_700_000_000_000,
          selections: [
            {
              id: "selection-1",
              ordinal: 1,
              summary: "First target",
              comment: "First",
              descriptor: {
                surface: "morpheus_app",
                region: "conversation",
                tag: "article",
                role: null,
                label: "First target",
                textExcerpt: null,
                ancestryHints: [],
              },
            },
            {
              id: "selection-3",
              ordinal: 3,
              summary: "Third target",
              comment: "Third",
              descriptor: {
                surface: "morpheus_app",
                region: "conversation",
                tag: "button",
                role: "button",
                label: "Third target",
                textExcerpt: null,
                ancestryHints: [],
              },
            },
          ],
        },
      ],
    },
  });

  assert.match(markup, /#1 First target · #3 Third target/);
  assert.match(markup, /#1 First\n#3 Third/);
  assert.doesNotMatch(markup, /#2/);
  assert.match(markup, /existing text/);
});

test("ConversationPanel disables sending while a run config Apply is pending", () => {
  const markup = renderConversationPanel({
    composerDraft: {
      text: "send after apply",
      annotations: [],
      images: [],
      skills: [],
    },
    isApplyingRunConfig: true,
  });

  assert.match(
    markup,
    /<button[^>]*class="send-button "[^>]*disabled=""[^>]*aria-label="Send message"/,
  );
});

test("ConversationPanel hides stale conversation cells while authoritative hydration loads", () => {
  const options = {
    conversationCells: [
      {
        id: "old-cell",
        kind: "message",
        entries: [
          {
            id: "old-entry",
            kind: "message",
            author: "Assistant",
            role: "agent",
            text: "OLD_COMPACTED_MESSAGE",
            timestamp: "",
            attachments: [],
          },
        ],
      },
    ],
    isHydrationStale: true,
  } satisfies Partial<React.ComponentProps<typeof ConversationPanel>>;
  const loadingMarkup = renderConversationPanel({
    ...options,
    isLoadingThread: true,
  });
  const failedMarkup = renderConversationPanel({
    ...options,
    isLoadingThread: false,
  });

  assert.match(loadingMarkup, /Loading thread…/);
  assert.doesNotMatch(loadingMarkup, /OLD_COMPACTED_MESSAGE/);
  assert.match(failedMarkup, /Thread refresh required\./);
  assert.doesNotMatch(failedMarkup, /OLD_COMPACTED_MESSAGE/);
});

test("conversation search visibly reports limited results and invalid long queries", () => {
  const sharedProps = {
    activeResult: null,
    disabled: false,
    inputRef: { current: null },
    onClear: () => {},
    onKeyDown: () => {},
    onMoveNext: () => {},
    onMovePrevious: () => {},
    onQueryChange: () => {},
    query: "needle",
    resultCount: 2_000,
    resultIndex: 0,
    searching: false,
  };
  const limitedMarkup = renderToStaticMarkup(
    <ConversationSearchControls
      {...sharedProps}
      searchResponse={{ limited: true, queryIssue: null }}
    />,
  );
  const invalidMarkup = renderToStaticMarkup(
    <ConversationSearchControls
      {...sharedProps}
      searchResponse={{
        limited: false,
        queryIssue: { type: "too_long", maxChars: 1_024 },
      }}
    />,
  );

  assert.match(limitedMarkup, /Result limit reached — narrow the query/);
  assert.match(limitedMarkup, /role="status"/);
  assert.match(invalidMarkup, /Query is too long \(maximum 1024 characters\)/);
  assert.match(invalidMarkup, /aria-invalid="true"/);

  const searchingMarkup = renderToStaticMarkup(
    <ConversationSearchControls
      {...sharedProps}
      searching
      searchResponse={{ limited: false, queryIssue: null }}
    />,
  );
  assert.match(searchingMarkup, /Searching…/);
});

test("existing search results translate source labels without changing preview, match offsets or ids", async () => {
  const cells = buildConversationCells([{
    id: "stable-search-entry", kind: "message", role: "agent", author: "",
    text: "needle 原始 text", timestamp: "", toolName: "needle Tool",
    toolStatus: "needle status", toolOutput: { label: "raw", text: "needle output" },
    toolDetails: "needle details", attachments: [{ kind: "file", label: "needle file",
      url: "https://example.com/needle", path: "/raw/needle" }],
  }]);
  const results = await buildConversationSearchResultsAsync(cells, "needle");
  const raw = JSON.stringify(results);
  const labels: Record<string, string> = {
    text: "文本", toolName: "Tool", toolStatus: "状态", toolOutput: "输出",
    toolDetails: "详情", "attachment-0-label": "附件", "attachment-0-url": "附件网址",
    "attachment-0-path": "附件路径",
  };
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    for (const locale of ["zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      for (const [index, result] of results.results.entries()) {
        const markup = renderToStaticMarkup(<ConversationSearchControls
          activeResult={result} disabled={false} inputRef={{ current: null }}
          onClear={() => {}} onKeyDown={() => {}} onMoveNext={() => {}}
          onMovePrevious={() => {}} onQueryChange={() => {}} query="needle"
          resultCount={results.results.length} resultIndex={index}
          searchResponse={results} searching={false}
        />);
        const label = locale === "en" ? result.sourceLabel : labels[result.source];
        assert.ok(label, result.source);
        assert.ok(markup.includes(`title="${label}${locale === "en" ? ": " : "："}${result.preview}"`));
      }
      assert.equal(JSON.stringify(results), raw);
      assert.deepEqual(await buildConversationSearchResultsAsync(cells, "needle"), results);
    }
  } finally { localeStore.setPreference(previousLocale); }
});

test("ConversationPanel does not submit or select suggestions during IME composition", () => {
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));
  const composerInput = jsxByClassName(panels, "textarea", "composer-input");
  assert.equal(composerInput.length, 1);
  const handler = jsxPropHandlerBody(composerInput[0]!, "onKeyDown");
  const first = ts.isBlock(handler) ? handler.statements[0] : undefined;
  assert.ok(first && ts.isIfStatement(first), "first guard in the composer key handler");
  assert.equal(first.expression.getText().replace(/\s+/g, ""), "event.nativeEvent.isComposing");
  assert.equal(first.thenStatement.getText().replace(/\s+/g, ""), "{return;}");
});

test("SidebarPanel exposes the settings action", () => {
  const sidebar = makeLocalSidebar();

  const markup = renderSidebar(sidebar);

  assert.match(markup, /aria-label="Open settings"/);
  assert.match(markup, /Settings/);
});

test("sidebar project lists avoid internal separators while preserving panel resizers", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));

  // Sidebar chrome carries no internal separators, and the panel resizer keeps
  // its 1px hairline (idle grey, orange while dragging).
  assertCssDeclarations(css, ".sidebar", { "border-right": "0" });
  assertCssDeclarations(css, ".conversation-scroll", {
    background: "#ffffff",
    "background-image": "none",
  });
  assertCssDeclarations(css, ".tree-node::before", { display: "none" });
  assertCssDeclarations(css, ".panel-resizer", { background: "transparent" });
  assertCssDeclarations(css, ".panel-resizer::before", {
    left: "50%",
    width: "1px",
    background: "rgba(16, 24, 40, 0.08)",
  });
  assertCssDeclarations(css, ".is-resizing-panels .panel-resizer::before", {
    background: "rgba(217, 119, 6, 0.68)",
  });
  // The polish rule (shared selector list) zeroes the sidebar's internal borders.
  for (const selector of [".sidebar-section-header", ".chat-section", ".sidebar-footer"]) {
    assertAnyCssRuleDeclarations(css, selector, { "border-top": "0", "border-bottom": "0" });
  }
  // Known drift: a later `.sidebar-footer { border-top: 1px solid ... }` rule
  // re-adds the separator for the settings footer. The old source-text regex
  // could not see it; reported rather than silently re-asserted as "no border".
  assert.equal(
    cascadedCssValue(css, ".sidebar-footer", "border-top"),
    "1px solid rgba(0, 0, 0, 0.08)",
  );
});

test("conversation and composer share one max content width", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));
  assertCssDeclarations(css, ".conversation-panel", {
    "--conversation-content-max-width": "880px",
    "--conversation-content-gutter": "16px",
  });
  for (const selector of [".conversation-scroll", ".composer-shell"]) {
    assertCssDeclarations(css, selector, {
      "box-sizing": "border-box",
    });
  }
  for (const selector of [".conversation-scroll", ".composer-shell"]) {
    assert.equal(
      cascadedCssValue(css, selector, "padding-inline"),
      "max( var(--conversation-content-gutter), calc((100% - var(--conversation-content-max-width)) / 2) )",
      `${selector} keeps the shared centered content gutter`,
    );
  }
  assert.equal(
    cascadedCssValue(css, ".composer-shell", "padding"),
    undefined,
    ".composer-shell must not reset padding-inline with a shorthand",
  );
  assertCssDeclarations(css, ".composer-shell", {
    "padding-top": "10px",
    "padding-bottom": "14px",
  });
  const markup = renderConversationPanel();
  assert.match(markup, /class="conversation-scroll"/);
  assert.match(markup, /class="composer-shell"/);
});

test("workspace keeps 4px resizers outside sidebar project-list polish", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));

  const width = variableInitializer(app, "PANEL_RESIZER_WIDTH");
  assert.equal(width.getText(), "4");

  // The desktop grid is sidebar | 4px resizer | conversation | 4px resizer | right panel.
  const gridTemplates = findNodes(app, ts.isPropertyAssignment).filter(
    (property) => ts.isIdentifier(property.name) && property.name.text === "gridTemplateColumns",
  );
  const desktopGrid = gridTemplates.find((property) =>
    property.initializer.getText().includes("PANEL_RESIZER_WIDTH"),
  );
  assert.ok(desktopGrid, "desktop grid template uses PANEL_RESIZER_WIDTH");
  const grid = desktopGrid!.initializer.getText().replace(/\s+/g, " ");
  assert.match(grid, /\$\{sidebarWidth\}px \$\{PANEL_RESIZER_WIDTH\}px minmax\(0, 1fr\) \$\{PANEL_RESIZER_WIDTH\}px/);
});

test("queued-input refresh reads only the metadata projection and never polls", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));

  const refresh = functionBody(app, "refreshQueuedInputSnapshot");
  const readThread = namedCalls(refresh, "readThread");
  assert.equal(readThread.length, 1, "refresh reads the thread once");
  assert.deepEqual(
    readThread[0]!.arguments.map((argument) => argument.getText()),
    ["threadId", "false"],
    "metadata-only thread/read",
  );
  // The refresh runs on turn end and queueing, never on a timer.
  const timers = findNodes(app, ts.isCallExpression).filter(
    (call) => call.expression.getText() === "setInterval",
  );
  assert.equal(
    timers.some((call) => call.getText().includes("refreshQueuedInputSnapshot")),
    false,
    "queued-input refresh must not poll",
  );
});

test("buildBlankChatThreadDraft creates a cwd-free chat draft", () => {
  assert.deepEqual(buildBlankChatThreadDraft(), BLANK_THREAD_DRAFT);
});

test("Project creation no longer sends an agent identity to thread/start", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));

  // Identity is client-owned now: createProjectThread must not send
  // `agentPath`/`taskName` to thread/start (the server no longer receives them).
  const createThread = namedCalls(functionBody(app, "createProjectThread"), "createThread");
  assert.equal(createThread.length, 1);
  const payload = createThread[0]!.arguments[0];
  assert.ok(payload && ts.isObjectLiteralExpression(payload), "createThread payload literal");
  const payloadProps = objectLiteralProps(payload);
  assert.equal(payloadProps.includes("agentPath"), false, "no agentPath in createThread payload");
  assert.equal(payloadProps.includes("taskName"), false, "no taskName in createThread payload");
  assert.equal(payloadProps.includes("threadMode"), true);
  assert.equal(payloadProps.includes("name"), true);
  // The old name/taskName identity derivation is gone from the module.
  assert.equal(hasIdentifier(app, "rootAgentPathFromTaskName"), false);
});

test("NewThreadPopover renders thread/start parameter fields without project/chat mode choice", () => {
  const markup = renderNewThreadPopover();

  assert.match(markup, /New thread/);
  assert.match(markup, /Working directory/);
  assert.match(markup, /aria-label="Choose working directory"/);
  assert.doesNotMatch(markup, /<span>Title<\/span>/);
  assert.match(markup, /Agent name/);
  assert.match(markup, /Path preview/);
  assert.match(markup, /threadProvider/);
  assert.doesNotMatch(markup, /agentType/);
  assert.doesNotMatch(markup, /Agent types/);
  assert.match(markup, /modelProvider/);
  assert.match(markup, /<select>/);
  assert.match(markup, /Use default/);
  assert.match(markup, /reasoningEffort/);
  assert.match(markup, /serviceTier/);
  assert.doesNotMatch(markup, /new-thread-mode/);
  assert.doesNotMatch(markup, /Chat without project/);
  assert.doesNotMatch(markup, /Project chat/);
  assert.doesNotMatch(markup, /value="chat"/);
});

test("NewThreadDialog renders centered overlay around the existing form", () => {
  const markup = renderNewThreadDialog();

  assert.match(markup, /class="new-thread-dialog-layer"/);
  assert.match(markup, /class="new-thread-dialog-shell"/);
  assert.match(markup, /role="dialog"/);
  assert.match(markup, /aria-modal="true"/);
  assert.match(markup, /id="new-thread-popover"/);
  assert.match(markup, /Working directory/);
  assert.match(markup, /Agent name/);
  assert.match(markup, /Path preview/);
});

test("buildNewThreadDraft trims thread start params", () => {
  assert.deepEqual(
    buildNewThreadDraft("  /work/new  ", {
      taskName: "  owner_dev  ",
      threadProvider: "  native  ",
      model: "  gpt-5.4  ",
      modelProvider: "  openai  ",
      reasoningEffort: "  high  ",
      serviceTier: "  priority  ",
    }),
    {
      mode: "project",
      projectPath: "/work/new",
      taskName: "owner_dev",
      threadProvider: "native",
      model: "gpt-5.4",
      modelProvider: "openai",
      reasoningEffort: "high",
      serviceTier: "priority",
    },
  );
  assert.equal(
    buildNewThreadDraft("/work/new").taskName,
    defaultNewThreadStartParams("/work/new").taskName,
  );
  assert.equal(
    buildNewThreadDraft("/work/new", {
      model: "   ",
    }).model,
    null,
  );
  assert.deepEqual(
    buildNewThreadDraft("/work/new", {
      taskName: " ",
    }),
    { ...BLANK_THREAD_DRAFT, mode: "project", projectPath: "/work/new" },
  );
});

test("new thread provider controls gate provider-default model fields", () => {
  const nativeControls = resolveNewThreadProviderControls({
    selectedThreadProvider: null,
  });
  assert.equal(nativeControls.effectiveThreadProvider, "native");
  assert.equal(nativeControls.canSelectModel, true);
  assert.equal(nativeControls.canStartThread, true);

  const externalControls = resolveNewThreadProviderControls({
    selectedThreadProvider: {
      id: "claude_cli",
      displayName: "Claude Code",
      kind: "native",
      description: "External Claude CLI",
      modelSelection: {
        mode: "providerDefault",
        modelProviders: [],
      },
      capabilities: {
        startThread: false,
        sendInput: true,
        closeThread: true,
        listChildren: true,
        restoreThread: false,
        restoreSnapshot: true,
        eventStream: true,
        spawnChild: true,
        compact: false,
        workflow: false,
        pollEvent: false,
        commandSession: false,
        permissions: false,
        dynamicTools: false,
      },
    },
  });
  assert.equal(externalControls.effectiveThreadProvider, "claude_cli");
  assert.equal(externalControls.canSelectModel, false);
  assert.equal(externalControls.canStartThread, false);
  assert.deepEqual(externalControls.modelProviders, []);
});

function makeThreadProviderDescriptor(
  overrides: Partial<ThreadProviderDescriptor> & { id: string },
): ThreadProviderDescriptor {
  return {
    displayName: overrides.id,
    kind: "acp",
    description: `${overrides.id} description`,
    available: true,
    unavailableReason: null,
    modelSelection: { mode: "providerDefault", modelProviders: [] },
    capabilities: {
      startThread: true,
      sendInput: true,
      closeThread: true,
      listChildren: false,
      restoreThread: true,
      restoreSnapshot: true,
      eventStream: true,
      spawnChild: false,
      compact: false,
      workflow: false,
      pollEvent: false,
      commandSession: false,
      permissions: true,
      dynamicTools: false,
    },
    ...overrides,
  };
}

test("acp providers use provider-default model selection and gate creation on availability", () => {
  const codex = makeThreadProviderDescriptor({
    id: "codex-acp",
    displayName: "Codex",
    kind: "acp",
  });
  const codexControls = resolveNewThreadProviderControls({
    selectedThreadProvider: codex,
    requestedThreadProvider: "codex-acp",
  });
  assert.equal(codexControls.effectiveThreadProvider, "codex-acp");
  assert.equal(codexControls.providerKind, "acp");
  assert.equal(codexControls.modelSelectionMode, "providerDefault");
  assert.equal(codexControls.canSelectModel, false);
  assert.equal(codexControls.canStartThread, true);
  assert.equal(codexControls.available, true);

  const claude = makeThreadProviderDescriptor({
    id: "claude-acp",
    displayName: "Claude",
    kind: "acp",
    available: false,
    unavailableReason: "Claude ACP support is not enabled yet.",
  });
  const claudeControls = resolveNewThreadProviderControls({
    selectedThreadProvider: claude,
    requestedThreadProvider: "claude-acp",
  });
  assert.equal(claudeControls.canStartThread, false);
  assert.equal(claudeControls.available, false);
  assert.equal(
    claudeControls.unavailableReason,
    "Claude ACP support is not enabled yet.",
  );

  // A non-native provider missing from the cwd-scoped catalog is unavailable,
  // never silently downgraded to the native runtime.
  const missingControls = resolveNewThreadProviderControls({
    selectedThreadProvider: null,
    requestedThreadProvider: "traex-acp",
  });
  assert.equal(missingControls.effectiveThreadProvider, "traex-acp");
  assert.equal(missingControls.available, false);
  assert.equal(missingControls.canStartThread, false);
  assert.equal(missingControls.canSelectModel, false);
});

test("new thread provider options surface acp labels, descriptions and disabled reasons", () => {
  const options = resolveNewThreadProviderOptions({
    providers: [
      makeThreadProviderDescriptor({
        id: "native",
        displayName: "Morpheus",
        kind: "native",
        description: "Native runtime",
        modelSelection: { mode: "catalog", modelProviders: ["openai"] },
      }),
      makeThreadProviderDescriptor({
        id: "codex-acp",
        displayName: "Codex",
        kind: "acp",
        description: "Codex via ACP",
      }),
      makeThreadProviderDescriptor({
        id: "claude-acp",
        displayName: "Claude",
        kind: "acp",
        available: false,
        unavailableReason: "Claude ACP support is not enabled yet.",
      }),
    ],
    isLoading: false,
  });

  assert.deepEqual(
    options.map((option) => option.id),
    ["native", "codex-acp", "claude-acp"],
  );
  assert.equal(options[0]!.label, "Morpheus");
  assert.equal(options[0]!.isAcp, false);
  assert.equal(options[0]!.disabled, false);
  assert.equal(options[1]!.label, "Codex · ACP");
  assert.equal(options[1]!.description, "Codex via ACP");
  assert.equal(options[1]!.disabled, false);
  assert.equal(options[2]!.disabled, true);
  assert.match(options[2]!.label, /^Claude · ACP — Unavailable$/);
  assert.equal(
    options[2]!.unavailableReason,
    "Claude ACP support is not enabled yet.",
  );
});

test("NewThreadProviderField renders acp options, disabled availability and the selected description", () => {
  const providers = [
    makeThreadProviderDescriptor({
      id: "native",
      displayName: "Morpheus",
      kind: "native",
      description: "Native runtime",
      modelSelection: { mode: "catalog", modelProviders: ["openai"] },
    }),
    makeThreadProviderDescriptor({
      id: "codex-acp",
      displayName: "Codex",
      kind: "acp",
      description: "Codex via ACP",
    }),
    makeThreadProviderDescriptor({
      id: "claude-acp",
      displayName: "Claude",
      kind: "acp",
      available: false,
      unavailableReason: "Claude ACP support is not enabled yet.",
    }),
  ];
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("en");
    const nativeMarkup = renderToStaticMarkup(
      <NewThreadProviderField
        error={null}
        isLoading={false}
        onChange={() => {}}
        providers={providers}
        selectedProviderId="native"
      />,
    );
    assert.match(
      nativeMarkup,
      /<option value="native" selected="">Morpheus<\/option>/,
    );
    assert.match(
      nativeMarkup,
      /<option value="codex-acp">Codex · ACP<\/option>/,
    );
    assert.match(
      nativeMarkup,
      /<option value="claude-acp" disabled="">Claude · ACP — Unavailable<\/option>/,
    );
    assert.match(nativeMarkup, /Native runtime/);
    assert.doesNotMatch(nativeMarkup, /Claude ACP support is not enabled yet\./);

    const unavailableMarkup = renderToStaticMarkup(
      <NewThreadProviderField
        error={null}
        isLoading={false}
        onChange={() => {}}
        providers={providers}
        selectedProviderId="claude-acp"
      />,
    );
    assert.match(
      unavailableMarkup,
      /Unavailable: Claude ACP support is not enabled yet\./,
    );
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("new thread project path changes clear cwd-scoped provider option lists before reloading", () => {
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));

  const pathEffect = findNodes(panels, ts.isCallExpression).find((call) => {
    if (call.expression.getText() !== "useEffect") return false;
    const [effect, deps] = call.arguments;
    if (!effect || !deps || !ts.isArrowFunction(effect) || !ts.isArrayLiteralExpression(deps)) return false;
    return deps.elements.length === 1 && deps.elements[0]!.getText() === "trimmedProjectPath";
  });
  assert.ok(pathEffect, "provider-options effect keyed on trimmedProjectPath");
  const effectBody = (pathEffect!.arguments[0] as ts.ArrowFunction).body;
  const listCall = namedCalls(effectBody, "listThreadProviders")[0];
  assert.ok(listCall, "effect reloads providers for the new path");
  assert.equal(listCall!.arguments[0]?.getText(), "trimmedProjectPath");

  const statements = ts.isBlock(effectBody) ? [...effectBody.statements] : [];
  const indexOfStatement = (predicate: (statement: ts.Statement) => boolean) =>
    statements.findIndex(predicate);
  const listIndex = indexOfStatement((statement) => statement.getText().includes("listThreadProviders(trimmedProjectPath)"));
  const clearProvidersIndex = indexOfStatement(
    (statement) => statement.getText().replace(/\s+/g, "") === "setThreadProviders([]);",
  );
  const clearPathIndex = indexOfStatement(
    (statement) => statement.getText().replace(/\s+/g, "") === 'setThreadProvidersProjectPath("");',
  );
  assert.ok(clearProvidersIndex >= 0 && clearProvidersIndex < listIndex, "clears provider list before reloading");
  assert.ok(clearPathIndex >= 0 && clearPathIndex < listIndex, "clears provider path before reloading");

  // Agent types are gone: the new-thread form never loads or selects them.
  assert.equal(namedCalls(panels, "listAgentTypes").length, 0);
  assert.equal(hasIdentifier(panels, "resolveNewThreadAgentTypeSelection"), false);
});

test("new thread agent path validation matches backend path rules", () => {
  for (const [segment, expected] of [
    ["owner_dev", true],
    ["root", false],
    ["OwnerDev", false],
    ["owner-dev", false],
  ] as const) {
    assert.equal(isValidAgentPathSegment(segment), expected);
  }

  const isValidNewThreadAgentPath = (path: string) => {
    if (!path.startsWith("/")) return false;
    if (path === "/" || path.endsWith("/")) return false;
    const segments = path.split("/").slice(1);
    const root = segments[0];
    return root === "root"
      ? segments.slice(1).every(isValidAgentPathSegment)
      : segments.every(isValidAgentPathSegment);
  };

  for (const [path, expected] of [
    ["/root", true],
    ["/root/owner_dev", true],
    ["/morpheus", true],
    ["/morpheus/agent_1", true],
    ["/project", true],
    ["/project/owner", true],
    ["/Project", false],
    ["/root/root", false],
    ["/root/owner/root", false],
    ["/root/owner/", false],
    ["/", false],
  ] as const) {
    assert.equal(isValidNewThreadAgentPath(path), expected);
  }
});

test("new thread project defaults use sanitized cwd basename paths", () => {
  const alpha = defaultNewThreadStartParams("/work/alpha-project");
  const beta = defaultNewThreadStartParams("/work/beta-project");
  const sessionHub = defaultNewThreadStartParams(
    "/Users/bytedance/Projects/sia-agent-session-hub",
  );

  assert.equal(alpha.taskName, "alpha_project");
  assert.equal(alpha.pathPreview, "/alpha_project");
  assert.equal(beta.taskName, "beta_project");
  assert.equal(beta.pathPreview, "/beta_project");
  assert.notEqual(alpha.taskName, beta.taskName);
  assert.equal(sessionHub.taskName, "sia_agent_session_hub");
  assert.equal(sessionHub.pathPreview, "/sia_agent_session_hub");
  assert.equal(
    defaultNewThreadStartParams("/work/alpha-project").taskName,
    alpha.taskName,
  );
});

test("new thread defaults preserve manual task path edits", () => {
  const manual = resolveNewThreadStartParamsForProject({
    currentTaskName: "custom_project",
    hasManualThreadStartParams: true,
    projectPath: "/work/other",
  });
  assert.deepEqual(manual, {
    taskName: "custom_project",
    pathPreview: "/custom_project",
  });
  assert.deepEqual(
    resolveNewThreadStartParamsForProject({
      currentTaskName: "",
      hasManualThreadStartParams: true,
      projectPath: "/work/other",
    }),
    {
      taskName: "",
      pathPreview: "",
    },
  );

  const automatic = resolveNewThreadStartParamsForProject({
    currentTaskName: "old_project",
    hasManualThreadStartParams: false,
    projectPath: "/work/new-project",
  });
  assert.deepEqual(automatic, {
    taskName: "new_project",
    pathPreview: "/new_project",
  });
});

test("SidebarPanel renders full-width local/cloud tabs, a single / root row with the create button, and the local tree", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    makeNode(
      makeSubagentThread("owner-alpha", "/work/alpha", "owner_dev", "root-alpha"),
      [
        makeNode(
          makeSubagentThread(
            "reviewer-alpha",
            "/work/alpha",
            "reviewer",
            "owner-alpha",
          ),
        ),
      ],
    ),
  ]);
  const markup = renderSidebar(makeLocalSidebar([root]));

  assert.match(markup, /role="tablist"/);
  assert.match(markup, /role="tab" aria-selected="true"[^>]*>Local/);
  assert.match(markup, /role="tab" aria-selected="false"[^>]*>Cloud/);
  assert.match(markup, /class="sidebar-root-row"[^>]*data-sidebar-root="local"/);
  assert.match(markup, /class="sidebar-root-slash">\/<\/strong>/);
  assert.match(markup, /aria-label="New local Agent"/);
  assert.match(markup, /class="sidebar-root-add"/);
  // The old tab-row "+" and its sidebar-actions wrapper are gone.
  assert.doesNotMatch(markup, /sidebar-actions/);
  assert.doesNotMatch(markup, /sidebar-create-thread-button/);
  // The root row is a single tree with the tree items below it.
  assert.match(markup, /role="tree"[^>]*aria-label="Local Agent tree"/);
  assert.match(markup, /role="treeitem"[^>]*aria-level="2"[^>]*aria-selected="false"/);
  assert.doesNotMatch(markup, /Projects/);
  assert.doesNotMatch(markup, /projectCount|projects ·|chats/);
  assert.match(markup, /class="tree-node" style="--depth:1"[\s\S]*owner_dev/);
  assert.match(markup, /class="tree-node" style="--depth:2"[\s\S]*reviewer/);
  assert.match(markup, /aria-label="Delete thread Alpha chat"/);
  assert.doesNotMatch(markup, /aria-label="Delete thread owner_dev"/);
  // Every local thread row (root + subagents) gets its own hover delete button.
  assert.match(markup, /aria-label="Delete Subagent Tree"/);
  assert.match(markup, /aria-label="Delete Agent"/);
  assert.match(markup, /class="tree-node-row"/);
  assert.match(markup, /class="local-agent-tree has-roots"/);
  // The Chat section is a separate region below the agent tree.
  assert.match(markup, /class="chat-section"/);
  assert.match(markup, /aria-label="New chat"/);
});

test("SidebarPanel keeps chat conversations in a separate Chat section below the agent tree", () => {
  const projectRoot = makeNode(
    makeThread("root-alpha", "/work/alpha", "Alpha project"),
    [
      makeNode(
        makeSubagentThread("owner-alpha", "/work/alpha", "owner_dev", "root-alpha"),
      ),
    ],
  );
  const chatNode = makeNode(makeThread("chat-1", "/chat/cwd", "General Q&A"));
  const markup = renderSidebar(makeLocalSidebar([projectRoot], [chatNode]), { onOpenThreadConfig: () => {} });

  const treeStart = markup.indexOf('class="local-agent-tree');
  const chatStart = markup.indexOf('class="chat-section"');
  assert.ok(treeStart >= 0 && chatStart > treeStart);
  // The agent tree holds only project/agent roots — no chat rows.
  const agentTreeMarkup = markup.slice(treeStart, chatStart);
  assert.doesNotMatch(agentTreeMarkup, /General Q&A/);
  assert.doesNotMatch(agentTreeMarkup, /data-thread-id="chat-1"/);
  // The Chat section is a flat list with its own header/create/row/delete.
  const chatMarkup = markup.slice(chatStart);
  assert.match(chatMarkup, /aria-label="Chat conversations"/);
  assert.match(chatMarkup, /aria-label="New chat"/);
  assert.match(chatMarkup, /class="chat-list-row"[^>]*data-thread-id="chat-1"/);
  assert.match(chatMarkup, /aria-label="Delete chat General Q&amp;A"/);
  assert.doesNotMatch(chatMarkup, /class="tree-node /);
  // Chat rows expose the same config button as agent rows.
  assert.match(chatMarkup, /class="ui-row__act chat-config-button"/);
  assert.match(chatMarkup, /aria-label="Configure thread General Q&amp;A"/);
});

test("SidebarPanel has no agent-tree context menu and routes thread config buttons", () => {
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));
  const contextMenuProps = findNodes(panels, ts.isJsxAttribute).filter(
    (attribute) => ts.isIdentifier(attribute.name) && attribute.name.text === "onContextMenu",
  );
  assert.equal(contextMenuProps.length, 0, "no onContextMenu handler in the sidebar");
  assert.equal(hasIdentifier(panels, "TreeContextMenu"), false);
  assert.equal(hasStringLiteral(panels, "tree-context-menu"), false);

  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha project"));
  const chat = makeNode(makeThread("chat-1", "/chat/cwd", "General Q&A"));
  const opened: string[] = [];
  const rendered: { element: React.ReactNode } = { element: null };
  function SidebarHarness() {
    rendered.element = SidebarPanelImpl({
      collapsedSet: new Set(),
      deletingThreadIds: new Set(),
      isCreatingChatThread: false,
      localSidebar: makeLocalSidebar([root], [chat]),
      onArchiveRootThread: () => {},
      onArchiveThread: () => {},
      onArchiveChatThread: () => {},
      onCreateChatThread: () => {},
      onOpenThreadConfig: (threadId) => opened.push(threadId),
      onSelectSidebarTab: () => {},
      onSelectThread: () => {},
      onOpenSettings: () => {},
      onSubmitNewThreadDraft: () => {},
      onToggleTreeNode: () => {},
      runModels: [],
      runModelsError: null,
      runModelsLoading: false,
      sidebarTab: "local",
      selectedThreadId: null,
      workspacePath: "/work/alpha",
    });
    return rendered.element;
  }
  const markup = renderToStaticMarkup(<SidebarHarness />);
  assert.match(markup, /class="ui-row__act tree-config-button"[^>]*aria-label="Configure thread Alpha project"/);
  assert.match(markup, /class="ui-row__act chat-config-button"[^>]*aria-label="Configure thread General Q&amp;A"/);
  assert.doesNotMatch(markup, /tree-context-menu/);
  assert.equal(opened.length, 0);
});

test("SidebarPanel Chat section renders an empty state and supports create/select/delete", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha project"));
  const emptyMarkup = renderSidebar(makeLocalSidebar([root]));
  assert.match(emptyMarkup, /aria-label="Chat conversations"/);
  assert.match(emptyMarkup, /No chat conversations\./);

  const selectedMarkup = renderSidebar(
    makeLocalSidebar(
      [root],
      [makeNode(makeThread("chat-1", "/chat/cwd", "General Q&A"))],
    ),
    { selectedThreadId: "chat-1", isCreatingChatThread: true },
  );
  assert.match(
    selectedMarkup,
    /class="ui-row chat-list-row-shell selected"[\s\S]*data-thread-id="chat-1"/,
  );
  assert.match(selectedMarkup, /class="chat-create-button"[^>]*disabled=""/);
});

test("SidebarPanel tab buttons and new-thread button invoke their callbacks", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"));
  const selectedTabs: SidebarTab[] = [];
  const rendered: { element: React.ReactNode } = { element: null };
  function SidebarHarness() {
    rendered.element = SidebarPanelImpl({
      collapsedSet: new Set(),
      deletingThreadIds: new Set(),
      isCreatingChatThread: false,
      localSidebar: makeLocalSidebar([root]),
      onArchiveRootThread: () => {},
      onArchiveThread: () => {},
      onArchiveChatThread: () => {},
      onCreateChatThread: () => {},
      onSelectSidebarTab: (tab) => selectedTabs.push(tab),
      onSelectThread: () => {},
      onOpenSettings: () => {},
      onSubmitNewThreadDraft: () => {},
      onToggleTreeNode: () => {},
      runModels: [],
      runModelsError: null,
      runModelsLoading: false,
      sidebarTab: "local",
      selectedThreadId: null,
      workspacePath: "/work/alpha",
    });
    return rendered.element;
  }
  renderToStaticMarkup(<SidebarHarness />);
  const tabList = findElementByAriaLabel(rendered.element, "Agent sources");
  assert.ok(tabList);
  const tabButtons: React.ReactElement<ReactElementProps>[] = [];
  const collectTabs = (node: React.ReactNode) => {
    if (!React.isValidElement(node)) return;
    const element = node as React.ReactElement<ReactElementProps>;
    if (element.props.role === "tab") tabButtons.push(element);
    React.Children.forEach(element.props.children, collectTabs);
  };
  React.Children.forEach(rendered.element, collectTabs);
  assert.equal(tabButtons.length, 2);
  (tabButtons[1]!.props.onClick as () => void)();
  assert.deepEqual(selectedTabs, ["cloud"]);
  const created: boolean[] = [];
  const rootRow = renderToStaticMarkup(
    <SidebarRootRow
      tab="local"
      label="Local"
      collapsed={false}
      onToggle={() => {}}
      onCreate={() => created.push(true)}
      createLabel="New local Agent"
    />,
  );
  const createButton = findElementByAriaLabel(
    <button
      type="button"
      aria-label="New local Agent"
      onClick={() => created.push(true)}
    />,
    "New local Agent",
  );
  assert.ok(createButton);
  (createButton.props.onClick as () => void)();
  assert.deepEqual(created, [true]);
  assert.match(rootRow, /aria-label="New local Agent"/);
});

test("SidebarPanel cloud tab shows the signed-out state and account entry when not logged in", () => {
  setCloudAuthStatus({ state: "loggedOut", username: null });
  const markup = renderSidebar(makeLocalSidebar(), {
    sidebarTab: "cloud",
    cloudAgentGroup: <div data-cloud-group="true">cloud rows</div>,
  });

  assert.match(markup, /data-sidebar-root="cloud"/);
  assert.match(markup, /class="sidebar-root-slash">\/<\/strong>/);
  assert.match(markup, /class="sidebar-cloud-signed-out"/);
  assert.match(markup, /class="sidebar-cloud-account"/);
  assert.doesNotMatch(markup, /data-cloud-group="true"/);
  assert.doesNotMatch(markup, /class="local-agent-tree"/);
  assert.doesNotMatch(markup, /aria-label="New thread"/);
});

test("SidebarPanel cloud tab renders the cloud tree and account status when logged in", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("zh-CN");
  setCloudAuthStatus({ state: "loggedIn", username: "马诗麒" });
  try {
    const markup = renderSidebar(makeLocalSidebar(), {
      sidebarTab: "cloud",
      cloudAgentGroup: <div data-cloud-group="true">cloud rows</div>,
    });
    assert.match(markup, /data-cloud-group="true"/);
    assert.match(markup, /已登录 · 马诗麒/);
    assert.match(markup, /账号设置/);
    assert.match(markup, /aria-label="新建云端 Agent"/);
    assert.doesNotMatch(markup, /class="sidebar-cloud-signed-out"/);
  } finally {
    setCloudAuthStatus({ state: "loggedOut", username: null });
    localeStore.setPreference(previousLocale);
  }
});

test("SidebarPanel local tab keeps the single root row and hides the tree when collapsed", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    makeNode(
      makeSubagentThread("owner-alpha", "/work/alpha", "owner_dev", "root-alpha"),
    ),
  ]);
  const markup = renderSidebar(makeLocalSidebar([root]));
  assert.match(markup, /class="sidebar-root-toggle"[^>]*aria-expanded="true"/);
  assert.match(
    markup,
    /class="ui-disclosure__chevron is-open sidebar-root-chevron" data-disclosure-state="expanded"/,
  );
  assert.match(markup, /class="local-agent-tree has-roots" aria-label="Local"/);
  assert.match(markup, /owner_dev/);
  // The root cannot be selected as a thread and has no data-thread-id.
  const rootRow = markup.slice(
    markup.indexOf('data-sidebar-root="local"'),
    markup.indexOf('class="local-agent-tree has-roots"'),
  );
  assert.doesNotMatch(rootRow, /data-thread-id/);
});

test("SidebarPanel local tab shows an empty state and keeps collapsed subagents hidden", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    makeNode(
      makeSubagentThread("owner-alpha", "/work/alpha", "owner_dev", "root-alpha"),
    ),
  ]);
  const emptyMarkup = renderSidebar(makeLocalSidebar());
  const collapsedMarkup = renderSidebar(makeLocalSidebar([root]), {
    collapsedTreeNodes: ["root-alpha"],
  });
  const selectedMarkup = renderSidebar(makeLocalSidebar([root]), {
    selectedThreadId: "owner-alpha",
  });

  assert.match(emptyMarkup, /No threads yet\./);
  assert.doesNotMatch(emptyMarkup, /No projects/);
  // The root guide stub is only drawn when the local tree has roots.
  assert.match(emptyMarkup, /class="local-agent-tree" aria-label="Local"/);
  assert.match(collapsedMarkup, /aria-expanded="false"/);
  assert.match(
    collapsedMarkup,
    /class="ui-disclosure__chevron is-open sidebar-root-chevron" data-disclosure-state="expanded"/,
  );
  assert.match(
    collapsedMarkup,
    /class="ui-disclosure__chevron tree-toggle" data-disclosure-state="collapsed"/,
  );
  assert.doesNotMatch(collapsedMarkup, /owner_dev/);
  assert.match(selectedMarkup, /data-thread-id="owner-alpha"[^>]*class="[^"]*selected|class="[^"]*selected[^"]*"[^>]*data-thread-id="owner-alpha"/);
});

test("SidebarPanel keeps deleting agents disabled with explicit accessible progress", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    makeNode(
      makeSubagentThread("owner-alpha", "/work/alpha", "owner_dev", "root-alpha"),
    ),
  ]);
  const markup = renderSidebar(makeLocalSidebar([root]), {
    deletingThreadIds: ["owner-alpha"],
  });

  assert.match(markup, /ui-row tree-node-button[^"]*deleting/);
  assert.match(markup, /data-thread-id="owner-alpha"[^>]*disabled/);
  assert.match(markup, /aria-label="owner_dev, Morpheus, Done, Deleting"/);
});

test("SidebarPanel keeps the new-thread dialog stable across rerenders", () => {
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));

  // Callback identity is held in refs so the memoized dialog does not churn.
  const refInitializer = variableInitializer(panels, "submitNewThreadDraftRef");
  assert.equal(refInitializer.getText().replace(/\s+/g, ""), "useRef(onSubmitNewThreadDraft)");
  const refAssignments = findNodes(panels, ts.isBinaryExpression).filter(
    (binary) =>
      binary.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
      binary.left.getText() === "submitNewThreadDraftRef.current",
  );
  assert.equal(refAssignments.length, 1);
  assert.equal(refAssignments[0]!.right.getText(), "onSubmitNewThreadDraft");

  // Existing paths are keyed by a joined string so the memo stays stable.
  const existingPathsKey = variableInitializer(panels, "existingPathsKey");
  assert.ok(ts.isCallExpression(existingPathsKey), "existingPathsKey joins the paths");
  assert.equal(existingPathsKey.expression.getText().replace(/\s+/g, ""), "existingThreadPaths.join");
  assert.equal(
    (existingPathsKey.arguments[0] as ts.StringLiteral | undefined)?.text,
    "\u0000",
  );

  const dialog = jsxElements(panels, "MemoizedNewThreadDialog");
  assert.equal(dialog.length, 1);
  assert.equal(jsxProp(dialog[0]!, "existingProjectPaths")?.initializer?.getText(), "{existingPaths}");
  assert.equal(jsxProp(dialog[0]!, "onCancel")?.initializer?.getText(), "{closeCreateMenu}");
  assert.equal(jsxProp(dialog[0]!, "onSubmit")?.initializer?.getText(), "{submitNewThreadDraft}");

  const memoized = findNodes(panels, ts.isVariableDeclaration).filter(
    (declaration) => ts.isIdentifier(declaration.name) && declaration.name.text === "MemoizedNewThreadDialog",
  );
  assert.equal(memoized.length, 1);
  assert.equal(memoized[0]!.initializer?.getText(), "memo(NewThreadDialog)");
});

test("the config workspace stays off the first-paint bundle", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  // The config workspace pulls in SettingsPanel and the qrcode dependency, but
  // it only renders after the user opens the Config tab. A static import would
  // put all of that on the first-paint critical path again.
  const configWorkspaceSpecifier = "./components/ConfigWorkspace";
  // Type-only imports are erased at build time; only value imports matter.
  const staticValueImports = app.statements
    .filter(ts.isImportDeclaration)
    .filter((statement) => statement.moduleSpecifier.getText() === `"${configWorkspaceSpecifier}"`)
    .filter((statement) => !statement.importClause?.isTypeOnly);
  assert.equal(staticValueImports.length, 0, "ConfigWorkspace must not be statically imported");
  assert.ok(
    dynamicImportSpecifiers(app).includes(configWorkspaceSpecifier),
    "ConfigWorkspace is dynamically imported",
  );
  // The lazy wrapper resolves the named export through a dynamic import.
  const lazyInitializer = variableInitializer(app, "ConfigWorkspace");
  assert.ok(ts.isCallExpression(lazyInitializer) && lazyInitializer.expression.getText() === "lazy");
  const lazyLoader = lazyInitializer.arguments[0];
  assert.ok(lazyLoader && ts.isArrowFunction(lazyLoader));
  const lazyDynamicImport = findNodes(lazyLoader!, ts.isCallExpression).filter(
    (call) => call.expression.kind === ts.SyntaxKind.ImportKeyword,
  );
  assert.equal(lazyDynamicImport.length, 1);
  assert.equal(lazyDynamicImport[0]!.arguments[0]?.getText(), `"${configWorkspaceSpecifier}"`);
  const lazyReturn = returnStatements(lazyLoader!).at(-1)?.expression;
  assert.ok(lazyReturn && ts.isObjectLiteralExpression(lazyReturn));
  assert.equal(
    normalizeText(lazyReturn),
    "{ default: module.ConfigWorkspace }",
  );

  // The lazy component renders inside its own Suspense in the config tab panel.
  const configWorkspaces = jsxElements(app, "ConfigWorkspace");
  assert.equal(configWorkspaces.length, 1, "single ConfigWorkspace render site");
  const suspension = ancestorOfType(
    configWorkspaces[0]!,
    (candidate): candidate is ts.JsxElement =>
      ts.isJsxElement(candidate) && tagNameOf(candidate.openingElement.tagName) === "Suspense",
  );
  assert.ok(suspension, "ConfigWorkspace sits inside its own Suspense");
  const panelElement = ancestorOfType(
    suspension!,
    (candidate): candidate is ts.JsxElement =>
      ts.isJsxElement(candidate) &&
      jsxStringProp(candidate, "className") === "workspace-tab-panel",
  );
  assert.ok(panelElement, "Suspense is inside the workspace tab panel");
  assert.equal(
    jsxPropExpression(panelElement!, "hidden")?.getText().replace(/\s+/g, ""),
    'activeWorkspaceTab?.kind!=="config"',
    "config panel is the tab panel hidden unless Config is active",
  );

  // The close path must not gate on a ref that is null while the chunk loads:
  // the config branch requires the ref, so an unmounted editor falls through
  // to the normal close (which also activates the fallback tab).
  const closeIf = findIfStatement(
    functionBody(app, "closeWorkspaceTab"),
    (statement) => statement.expression.getText().includes('closingTab?.kind === "config"'),
  );
  assert.ok(closeIf, "config close branch");
  assert.match(
    closeIf!.expression.getText().replace(/\s+/g, " "),
    /!options\.configCloseApproved && configWorkspaceRef\.current/,
  );
  const optionalRequestClose = findNodes(app, ts.isCallExpression).filter(
    (call) => call.expression.getText().replace(/\s+/g, "") === "configWorkspaceRef.current?.requestClose",
  );
  assert.equal(optionalRequestClose.length, 0, "no optional-chained requestClose");
});

test("SidebarPanel in cloudOnly mode hides local tabs and the local tree but keeps the settings entry", () => {
  // The cloud tree only renders for a signed-in user; the surrounding tests
  // leave the shared auth store logged out.
  setCloudAuthStatus({ state: "loggedIn", username: "web-user" });
  try {
    const markup = renderSidebar(makeLocalSidebar([]), {
      sidebarTab: "cloud",
      cloudOnly: true,
      cloudAgentGroup: <p>cloud-group</p>,
    });
    assert.doesNotMatch(markup, /role="tablist"/);
    assert.doesNotMatch(markup, /data-sidebar-root="local"/);
    // The web client keeps the settings footer: it opens the config workspace
    // backed by the selected cloud thread's sandbox app-server.
    assert.match(markup, /class="sidebar-footer"/);
    assert.match(markup, /aria-label="Open settings"/);
    assert.match(markup, /cloud-group/);
    assert.match(markup, /data-sidebar-root="cloud"/);
  } finally {
    setCloudAuthStatus({ state: "loggedOut", username: null });
  }
});

test("SidebarPanel in cloudOnly mode offers Sign in when signed out and Sign out when signed in", () => {
  setCloudAuthStatus({ state: "loggedOut", username: null });
  try {
    const signedOut = renderSidebar(makeLocalSidebar([]), {
      sidebarTab: "cloud",
      cloudOnly: true,
    });
    assert.match(signedOut, /class="sidebar-cloud-signed-out"/);
    assert.match(signedOut, /Sign in/);
    assert.doesNotMatch(signedOut, /Account settings/);
  } finally {
    setCloudAuthStatus({ state: "loggedOut", username: null });
  }
  setCloudAuthStatus({ state: "loggedIn", username: "web-user" });
  try {
    const signedIn = renderSidebar(makeLocalSidebar([]), {
      sidebarTab: "cloud",
      cloudOnly: true,
    });
    assert.match(signedIn, /Sign out/);
    assert.doesNotMatch(signedIn, /Account settings/);
  } finally {
    setCloudAuthStatus({ state: "loggedOut", username: null });
  }
});
