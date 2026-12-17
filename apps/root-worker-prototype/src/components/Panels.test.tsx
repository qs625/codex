import test from "node:test";
import assert from "node:assert/strict";
import { localeStore } from "../i18n";
import { readFileSync } from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { buildConversationCells } from "../lib/conversationCompact";
import { buildConversationSearchResults } from "../lib/conversationSearch";

import type {
  NewThreadDraft,
  ProjectAgentSidebar,
  SidebarProjectNode,
  Thread,
  TreeNode,
} from "../types";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const {
  ConversationPanel,
  ConversationSearchControls,
  NewThreadDialog,
  NewThreadPopover,
  ProjectSection,
  SidebarPanel,
  TreeContextMenu,
  buildBlankChatThreadDraft,
  buildNewThreadDraft,
  defaultNewThreadStartParams,
  isValidAgentPathSegment,
  isValidNewThreadAgentPath,
  resolveNewThreadAgentTypeSelection,
  resolveNewThreadProjectScopedOptions,
  resolveNewThreadProviderControls,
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
  agentType: null,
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
  depth = 1,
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
    path: thread.preview || "Complete",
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

function makeProject(
  id: string,
  label: string,
  tree: TreeNode,
  overrides: Partial<SidebarProjectNode> = {},
): SidebarProjectNode {
  return {
    id,
    label,
    subtitle: `/work/${label}`,
    cwd: `/work/${label}`,
    statusClass: "todo",
    updatedAt: 1,
    tree,
    descendantCount: 0,
    activeCount: 0,
    waitingCount: 0,
    failedCount: 0,
    ...overrides,
  };
}

function makeChatSidebar(
  overrides: Partial<ProjectAgentSidebar["chat"]> = {},
): ProjectAgentSidebar["chat"] {
  return {
    id: "chat",
    conversations: [],
    ...overrides,
  };
}

function makeSidebar(
  projects: SidebarProjectNode[] = [],
  chat: Partial<ProjectAgentSidebar["chat"]> = {},
): ProjectAgentSidebar {
  return {
    projects,
    chat: makeChatSidebar(chat),
  };
}

function renderSidebar(
  sidebar: ProjectAgentSidebar,
  options?: {
    globalAction?: React.ReactNode;
    collapsedProjects?: string[];
    deletingThreadIds?: string[];
    isCreatingChatThread?: boolean;
    selectedProjectId?: string | null;
    selectedThreadId?: string | null;
    collapsedTreeNodes?: string[];
  },
) {
  return renderToStaticMarkup(
    <SidebarPanel
      globalAction={options?.globalAction}
      collapsedProjectSet={new Set(options?.collapsedProjects ?? [])}
      collapsedSet={new Set(options?.collapsedTreeNodes ?? [])}
      deletingThreadIds={new Set(options?.deletingThreadIds ?? [])}
      isCreatingChatThread={options?.isCreatingChatThread}
      newProjectName="Project chat"
      onArchiveChatThread={() => {}}
      onArchiveProjectThread={() => {}}
      onCreateChatThread={() => {}}
      onCreateProjectThread={() => {}}
      onOpenMenu={() => {}}
      onSelectProject={() => {}}
      onSelectThread={() => {}}
      onSetNewProjectName={() => {}}
      onOpenSettings={() => {}}
      onSubmitNewThreadDraft={() => {}}
      onToggleProject={() => {}}
      onToggleTreeNode={() => {}}
      projectSidebar={sidebar}
      runModels={[]}
      runModelsError={null}
      runModelsLoading={false}
      selectedProjectId={options?.selectedProjectId ?? null}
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
      availableWorkflows={[]}
      approvalRequests={[]}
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

function assertSourceOrder(source: string, first: string, second: string) {
  assert.ok(source.indexOf(first) < source.indexOf(second));
}

test("SidebarPanel renders projects with nested subagents and no extra root row", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    makeNode(makeThread("owner-alpha", "/work/alpha", "owner_dev")),
  ]);
  const sidebar = makeSidebar([
    makeProject("project:/work/alpha", "alpha", root, {
      descendantCount: 1,
      activeCount: 1,
    }),
    makeProject(
      "project:/work/beta",
      "beta",
      makeNode(makeThread("root-beta", "/work/beta", "Beta chat")),
    ),
  ]);

  const markup = renderSidebar(sidebar);

  assert.match(markup, /Projects/);
  assert.match(markup, /sidebar-window-drag-strip/);
  assert.match(
    markup,
    /class="sidebar-section-header project-list-header"[\s\S]*section-heading[\s\S]*<h2>Projects<\/h2>[\s\S]*2 projects · 0 chats[\s\S]*class="sidebar-action-button project-create-button"/,
  );
  assert.match(markup, /alpha/);
  assert.match(markup, /beta/);
  assert.match(markup, /owner_dev/);
  assert.match(markup, /class="tree-node tree-node-root project-tree-root"/);
  assert.match(markup, /class="tree-node-button project-tree-button"/);
  assert.match(markup, /aria-expanded="true"/);
  assert.match(markup, /\/work\/alpha/);
  assert.doesNotMatch(markup, /Alpha chat/);
  assert.doesNotMatch(markup, /Beta chat/);
  assert.doesNotMatch(markup, /Agent Tree/);
  assert.doesNotMatch(markup, /New Root/);
});

test("ProjectSection uses the same identity and lifecycle hierarchy as agent rows", () => {
  const rootThread = {
    ...makeThread("root-alpha", "/work/alpha", "Alpha chat"),
    agentRole: "project-pm",
    lifecycleStatus: {
      type: "waiting" as const,
      reason: "child" as const,
    },
  };
  const root = {
    ...makeNode(rootThread),
    path: "project-pm",
  };
  const project = makeProject("project:/work/alpha", "alpha", root, {
    subtitle: "project-pm",
    statusClass: "waiting-subagent",
    descendantCount: 12,
  });

  const markup = renderSidebar(makeSidebar([project]));

  assert.match(
    markup,
    /class="tree-node-copy project-tree-copy"[\s\S]*class="tree-node-identity"[\s\S]*<strong[^>]*>alpha<\/strong>[\s\S]*class="tree-node-role"[^>]*>project-pm<\/span>[\s\S]*class="tree-node-status">Waiting on subagent<\/span>/,
  );
  assert.match(
    markup,
    /tree-inline-status waiting-subagent[^>]*aria-label="Waiting on subagent"/,
  );
  assert.match(
    markup,
    /aria-label="alpha, project-pm, Waiting on subagent, 12 agents"/,
  );
  assert.match(
    markup,
    /class="tree-count project-tree-count">12 agents<\/span>/,
  );
  const previousLocale = localeStore.getSnapshot().preference;
  const raw = JSON.stringify(project);
  try {
    for (const locale of ["zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      const switched = renderSidebar(makeSidebar([project]));
      assert.match(switched, locale === "en" ? /12 agents/ : /12 个 Agent/);
      assert.match(switched, locale === "en" ? /Waiting on subagent/ : /等待子 Agent/);
      assert.equal(JSON.stringify(project), raw);
    }
  } finally { localeStore.setPreference(previousLocale); }
});

test("active project aggregate does not recolor a completed child", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    makeNode(
      makeSubagentThread(
        "completed-child",
        "/work/alpha",
        "completed_child",
        "root-alpha",
      ),
    ),
  ]);
  const project = makeProject("project:/work/alpha", "alpha", root, {
    statusClass: "doing",
    activeCount: 1,
    descendantCount: 1,
  });

  const markup = renderSidebar(makeSidebar([project]));

  assert.match(
    markup,
    /project-tree-button[\s\S]*tree-inline-status doing[^>]*aria-label="Done"/,
  );
  assert.match(
    markup,
    /completed_child[\s\S]*tree-inline-status done[^>]*aria-label="Done"/,
  );
});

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
  const source = readFileSync(new URL("./Panels.tsx", import.meta.url), "utf8");
  const shortcutStart = source.indexOf(
    '(event.metaKey || event.ctrlKey) && event.key === "Enter"',
  );
  assert.ok(shortcutStart >= 0);
  const shortcutBody = source.slice(shortcutStart, shortcutStart + 600);
  assert.match(shortcutBody, /onSendMessage\(\)/);
  assert.doesNotMatch(shortcutBody, /onQueueMessage\(\)/);
  assert.doesNotMatch(shortcutBody, /canQueueMessage/);

  const queueButtonStart = source.indexOf('className="queue-send-button"');
  assert.ok(queueButtonStart >= 0);
  const queueButton = source.slice(queueButtonStart, queueButtonStart + 900);
  assert.match(queueButton, /onClick=\{onQueueMessage\}/);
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
      assert.ok(markup.includes(`aria-label="${add}" title="${add}" aria-haspopup="menu"`));
      assert.match(markup, /class="composer-selected-file-name" title="report\.txt">report\.txt</);
      assert.ok(markup.includes(`class="composer-selected-file-size">${bytes}</span>`));
      assert.ok(markup.includes(`aria-label="${remove}"`));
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
  const source = readFileSync(new URL("./Panels.tsx", import.meta.url), "utf8");

  assert.equal(
    [...source.matchAll(/restoreAnnotationEditFocus\(annotation\.id\)/g)]
      .length,
    3,
  );
  assert.match(
    source,
    /useEffect\(\(\) => \{\s*setEditingAnnotationId\(null\);\s*setEditingAnnotationComment\(""\);\s*annotationEditButtonRefs\.current\.clear\(\);\s*\}, \[selectedThreadId\]\);/,
  );
  assert.match(
    source,
    /ref=\{\(button\) => \{[\s\S]*annotationEditButtonRefs\.current\.set\(\s*annotation\.id,\s*button,[\s\S]*annotationEditButtonRefs\.current\.delete\(\s*annotation\.id,/,
  );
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

test("existing search results translate source labels without changing preview, match offsets or ids", () => {
  const cells = buildConversationCells([{
    id: "stable-search-entry", kind: "message", role: "agent", author: "",
    text: "needle 原始 text", timestamp: "", toolName: "needle Tool",
    toolStatus: "needle status", toolOutput: { label: "raw", text: "needle output" },
    toolDetails: "needle details", attachments: [{ kind: "file", label: "needle file",
      url: "https://example.com/needle", path: "/raw/needle" }],
  }]);
  const results = buildConversationSearchResults(cells, "needle");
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
      assert.deepEqual(buildConversationSearchResults(cells, "needle"), results);
    }
  } finally { localeStore.setPreference(previousLocale); }
});

test("ConversationPanel does not submit or select suggestions during IME composition", () => {
  const source = readFileSync(new URL("./Panels.tsx", import.meta.url), "utf8");

  assert.match(
    source,
    /onKeyDown=\{\(event\) => \{\s+if \(event\.nativeEvent\.isComposing\) \{\s+return;/,
  );
});

test("SidebarPanel exposes the settings action", () => {
  const sidebar = makeSidebar();

  const markup = renderSidebar(sidebar);

  assert.match(markup, /aria-label="Open settings"/);
  assert.match(markup, /Settings/);
});

test("sidebar project lists avoid internal separators while preserving panel resizers", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");

  assert.match(
    css,
    /UI polish: source sidebars use fill, spacing, and type instead of hard internal separators\./,
  );
  assert.match(
    css,
    /\.sidebar-section-header,[\s\S]*\.sidebar-footer \{[\s\S]*border-top: 0;[\s\S]*border-bottom: 0;/,
  );
  assert.match(css, /\.sidebar \{[\s\S]*border-right: 0;/);
  assert.match(
    css,
    /\.conversation-scroll \{[\s\S]*background: #ffffff;[\s\S]*background-image: none;/,
  );
  assert.match(css, /\.tree-node::before \{[\s\S]*display: none;/);
  assert.match(css, /\.panel-resizer \{[\s\S]*background: transparent;/);
  assert.match(
    css,
    /\.panel-resizer::before \{[\s\S]*left: 50%;[\s\S]*width: 1px;[\s\S]*background: rgba\(16, 24, 40, 0\.08\);/,
  );
  assert.match(
    css,
    /\.is-resizing-panels \.panel-resizer::before \{[\s\S]*background: rgba\(217, 119, 6, 0\.68\);/,
  );
});

test("workspace keeps 4px resizers outside sidebar project-list polish", () => {
  const source = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");

  assert.match(source, /const PANEL_RESIZER_WIDTH = 4/);
  assert.match(
    source,
    /gridTemplateColumns: `\$\{sidebarWidth\}px \$\{PANEL_RESIZER_WIDTH\}px minmax\(0, 1fr\) \$\{PANEL_RESIZER_WIDTH\}px/,
  );
});

test("SidebarPanel indents project subagents relative to the project header", () => {
  const owner = makeNode(
    makeSubagentThread("owner-alpha", "/work/alpha", "owner_dev", "root-alpha"),
    [
      makeNode(
        makeSubagentThread(
          "reviewer-alpha",
          "/work/alpha",
          "reviewer",
          "owner-alpha",
          2,
        ),
      ),
    ],
  );
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    owner,
  ]);
  const sidebar = makeSidebar(
    [makeProject("project:/work/alpha", "alpha", root)],
    { conversations: [makeNode(makeThread("chat-1", "", "General Q&A"))] },
  );

  const markup = renderSidebar(sidebar);

  assert.match(markup, /class="tree-node " style="--depth:1"[\s\S]*owner_dev/);
  assert.match(markup, /class="tree-node " style="--depth:2"[\s\S]*reviewer/);
  assert.match(markup, /class="chat-list-row"[\s\S]*General Q&amp;A/);
  assert.match(markup, /aria-label="Delete chat General Q&amp;A"/);
  assert.doesNotMatch(markup, /tree-node-copy"><strong>General Q&amp;A/);
});

test("SidebarPanel keeps collapsed project children hidden across sidebar updates", () => {
  const child = makeNode(makeThread("owner-alpha", "/work/alpha", "owner_dev"));
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    child,
  ]);
  const baseSidebar = makeSidebar([
    makeProject("project:/work/alpha", "alpha", root),
  ]);
  const updatedSidebar: ProjectAgentSidebar = {
    ...baseSidebar,
    projects: [
      makeProject("project:/work/alpha", "alpha", root, {
        activeCount: 1,
        waitingCount: 1,
        descendantCount: 1,
      }),
    ],
  };

  const baseMarkup = renderSidebar(baseSidebar, {
    collapsedProjects: ["project:/work/alpha"],
  });
  const updatedMarkup = renderSidebar(updatedSidebar, {
    collapsedProjects: ["project:/work/alpha"],
  });

  assert.match(baseMarkup, /aria-expanded="false"/);
  assert.doesNotMatch(baseMarkup, /owner_dev/);
  assert.match(updatedMarkup, /aria-expanded="false"/);
  assert.match(updatedMarkup, /active/);
  assert.match(updatedMarkup, /waiting/);
  assert.doesNotMatch(updatedMarkup, /owner_dev/);
});

test("SidebarPanel exposes project create and chat quick create", () => {
  const sidebar = makeSidebar();

  const markup = renderSidebar(sidebar);

  assert.match(markup, /aria-label="New project or chat"/);
  assert.match(markup, /class="sidebar-action-button project-create-button"/);
  assert.match(markup, /aria-label="New chat"/);
  assert.match(markup, /class="chat-create-button"/);
  assert.doesNotMatch(markup, /New Chat/);
  assert.doesNotMatch(markup, /Open Project/);
  assert.doesNotMatch(markup, /id="new-thread-popover"/);
});

test("SidebarPanel keeps Annotate in global chrome outside Projects actions", () => {
  const markup = renderSidebar(makeSidebar(), {
    globalAction: (
      <button type="button" aria-label="Annotate Morpheus UI">
        Annotate
      </button>
    ),
  });

  const globalChrome = markup.slice(
    markup.indexOf('class="sidebar-global-chrome"'),
    markup.indexOf('class="sidebar-section-header project-list-header"'),
  );
  const projectActions = markup.slice(
    markup.indexOf('class="sidebar-section-header project-list-header"'),
    markup.indexOf('class="tree-scroll"'),
  );
  assert.match(globalChrome, /aria-label="Annotate Morpheus UI"/);
  assert.doesNotMatch(projectActions, /aria-label="Annotate Morpheus UI"/);
  assert.match(projectActions, /aria-label="New project or chat"/);
  assert.equal(markup.match(/aria-label="Annotate Morpheus UI"/g)?.length, 1);
});

test("SidebarPanel keeps project header actions compact and visible", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");

  assert.match(
    css,
    /\.project-create-button,\s*\.app-annotation-trigger \{[\s\S]*width: 24px;[\s\S]*height: 24px;[\s\S]*background: transparent;[\s\S]*color: #78716c;/,
  );
  assert.match(
    css,
    /\.project-list-header \{[\s\S]*grid-template-areas:[\s\S]*"heading actions";[\s\S]*-webkit-app-region: no-drag;/,
  );
  assert.match(
    css,
    /\.sidebar-window-drag-strip \{[\s\S]*grid-area: drag;[\s\S]*-webkit-app-region: drag;/,
  );
  assert.match(
    css,
    /\.sidebar-action-button \{[\s\S]*opacity: 0;[\s\S]*pointer-events: none;[\s\S]*transition:[\s\S]*opacity 120ms ease;/,
  );
  assert.match(
    css,
    /\.project-create-button,\s*\.app-annotation-trigger \{[\s\S]*opacity: 1;[\s\S]*pointer-events: auto;/,
  );
  assert.match(
    css,
    /\.chat-list-header:hover \.chat-create-button,[\s\S]*\.chat-list-header:focus-within \.chat-create-button \{[\s\S]*opacity: 1;[\s\S]*pointer-events: auto;/,
  );
});

test("SidebarPanel keeps project create dialog stable during unrelated rerenders", () => {
  const source = readFileSync(new URL("./Panels.tsx", import.meta.url), "utf8");

  assert.match(source, /const submitNewThreadDraftRef = useRef/);
  assert.match(
    source,
    /submitNewThreadDraftRef\.current = onSubmitNewThreadDraft/,
  );
  assert.match(
    source,
    /const projectPathKey = projectSidebar\.projects[\s\S]*\.join\("\\u0000"\)/,
  );
  assert.match(
    source,
    /projectPathsRef\.current\?\.key !== projectPathKey[\s\S]*paths: projectSidebar\.projects\.map\(\(project\) => project\.cwd\)/,
  );
  assert.match(source, /const closeCreateMenu = useCallback/);
  assert.match(source, /const submitNewThreadDraft = useCallback/);
  assert.match(
    source,
    /<MemoizedNewThreadDialog[\s\S]*existingProjectPaths=\{projectPaths\}[\s\S]*onCancel=\{closeCreateMenu\}[\s\S]*onSubmit=\{submitNewThreadDraft\}/,
  );
  assert.match(
    source,
    /const MemoizedNewThreadDialog = memo\(NewThreadDialog\)/,
  );
});

test("queued-input refresh reads only the metadata projection and never polls", () => {
  const source = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");

  assert.match(
    source,
    /async function refreshQueuedInputSnapshot\([\s\S]*readThread\(threadId, false\)/,
  );
  assert.doesNotMatch(
    source,
    /setInterval\([\s\S]{0,120}refreshQueuedInputSnapshot/,
  );
});

test("SidebarPanel disables chat quick create while a chat is being created", () => {
  const sidebar = makeSidebar();

  const markup = renderSidebar(sidebar, { isCreatingChatThread: true });

  assert.match(markup, /class="chat-create-button"/);
  assert.match(markup, /aria-label="New chat"/);
  assert.match(markup, /disabled=""/);
});

test("buildBlankChatThreadDraft creates a cwd-free chat draft", () => {
  assert.deepEqual(buildBlankChatThreadDraft(), BLANK_THREAD_DRAFT);
});

test("Chat creation keeps its display title independent of the agent name field", () => {
  const source = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");

  assert.match(
    source,
    /if \(draft\.mode === "chat"\) \{\s*await createProjectThread\("Chat", undefined, draft\);/,
  );
  assert.doesNotMatch(
    source,
    /if \(draft\.mode === "chat"\) \{\s*await createProjectThread\(draft\.taskName/,
  );
});

test("Project creation no longer sends an agent identity to thread/start", () => {
  const source = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");

  // Identity is client-owned now: createProjectThread must not send
  // `agentPath`/`taskName` to thread/start (the server no longer receives them).
  const createCall = source.slice(
    source.indexOf("window.codexDesktop.createThread({"),
    source.indexOf("serviceTier: draft?.serviceTier,") + 40,
  );
  assert.doesNotMatch(createCall, /agentPath/);
  assert.doesNotMatch(createCall, /taskName/);
  assert.doesNotMatch(source, /rootAgentPathFromTaskName/);
  assert.doesNotMatch(
    source,
    /threadMode: draft\?\.mode === "chat" \? "chat" : "project",\s*name,\s*taskName:/,
  );
});

test("Workspace project lookup uses the same default identity as creation", () => {
  const source = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");

  assert.match(
    source,
    /async function openWorkspaceProject\(\)[\s\S]*findProjectByRootIdentity\([\s\S]*projectCwd,[\s\S]*defaultNewThreadStartParams\(projectCwd\)\.pathPreview,[\s\S]*\)/,
  );
});

test("NewThreadPopover renders thread/start parameter fields", () => {
  const markup = renderNewThreadPopover();

  assert.match(markup, /New conversation/);
  assert.match(markup, /Project path/);
  assert.match(markup, /aria-label="Choose project folder"/);
  assert.doesNotMatch(markup, /<span>Title<\/span>/);
  assert.match(markup, /Agent name/);
  assert.match(markup, /Path preview/);
  assert.match(markup, /threadProvider/);
  assert.match(markup, /agentType/);
  assert.match(markup, /modelProvider/);
  assert.match(markup, /<select>/);
  assert.match(markup, /Use default/);
  assert.match(markup, /reasoningEffort/);
  assert.match(markup, /serviceTier/);
  assert.match(markup, /chats without a project stay in Chat/);
  assert.match(markup, /Chat without project/);
  assert.doesNotMatch(markup, /value="chat" disabled=""/);
});

test("NewThreadDialog renders centered overlay around the existing form", () => {
  const markup = renderNewThreadDialog();

  assert.match(markup, /class="new-thread-dialog-layer"/);
  assert.match(markup, /class="new-thread-dialog-shell"/);
  assert.match(markup, /role="dialog"/);
  assert.match(markup, /aria-modal="true"/);
  assert.match(markup, /id="new-thread-popover"/);
  assert.match(markup, /Project path/);
  assert.match(markup, /Agent name/);
  assert.match(markup, /Path preview/);
});

test("buildNewThreadDraft trims thread start params", () => {
  assert.deepEqual(
    buildNewThreadDraft("project", "  /work/new  ", {
      taskName: "  owner_dev  ",
      threadProvider: "  native  ",
      agentType: "  feature-owner  ",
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
      agentType: "feature-owner",
      model: "gpt-5.4",
      modelProvider: "openai",
      reasoningEffort: "high",
      serviceTier: "priority",
    },
  );
  assert.equal(
    buildNewThreadDraft("project", "/work/new").taskName,
    defaultNewThreadStartParams("/work/new").taskName,
  );
  assert.equal(
    buildNewThreadDraft("project", "/work/new", {
      model: "   ",
    }).model,
    null,
  );
  assert.deepEqual(
    buildNewThreadDraft("project", "/work/new", {
      taskName: " ",
    }),
    { ...BLANK_THREAD_DRAFT, mode: "project", projectPath: "/work/new" },
  );
});

test("new thread provider controls gate provider-default model and role fields", () => {
  const nativeControls = resolveNewThreadProviderControls({
    fallbackAgentTypes: [{ name: "feature-owner", builtIn: false }],
    selectedThreadProvider: null,
  });
  assert.equal(nativeControls.effectiveThreadProvider, "native");
  assert.equal(nativeControls.canSelectModel, true);
  assert.equal(nativeControls.canStartThread, true);
  assert.deepEqual(nativeControls.agentTypes, [
    { name: "feature-owner", builtIn: false },
  ]);

  const externalControls = resolveNewThreadProviderControls({
    fallbackAgentTypes: [{ name: "feature-owner", builtIn: false }],
    selectedThreadProvider: {
      id: "claude_cli",
      displayName: "Claude Code",
      kind: "native",
      description: "External Claude CLI",
      agentTypes: [],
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
  assert.deepEqual(externalControls.agentTypes, []);
  assert.deepEqual(externalControls.modelProviders, []);
});

test("new thread agent type selection is scoped to the selected project cwd", () => {
  const sourceWorkspaceAgentTypes = [
    { name: "code-review", builtIn: false },
    { name: "project-pm", builtIn: false },
  ];

  assert.deepEqual(
    resolveNewThreadProjectScopedOptions({
      options: sourceWorkspaceAgentTypes,
      optionsProjectPath: "/Users/bytedance/.morpheus/source_workspace",
      projectPath: "/telebot",
    }),
    [],
  );
  assert.deepEqual(
    resolveNewThreadProjectScopedOptions({
      options: [{ name: "telebot-owner", builtIn: false }],
      optionsProjectPath: "/telebot",
      projectPath: " /telebot ",
    }),
    [{ name: "telebot-owner", builtIn: false }],
  );
  assert.equal(
    resolveNewThreadAgentTypeSelection({
      agentType: "project-pm",
      effectiveThreadProvider: "native",
      providerAgentTypes: sourceWorkspaceAgentTypes,
    }),
    "project-pm",
  );
  assert.equal(
    resolveNewThreadAgentTypeSelection({
      agentType: "shared-owner",
      effectiveThreadProvider: "native",
      providerAgentTypes: [{ name: "shared-owner", builtIn: false }],
    }),
    "shared-owner",
  );
  assert.equal(
    resolveNewThreadAgentTypeSelection({
      agentType: "project-pm",
      effectiveThreadProvider: "native",
      providerAgentTypes: [{ name: "telebot-owner", builtIn: false }],
    }),
    "",
  );
  assert.equal(
    resolveNewThreadAgentTypeSelection({
      agentType: "telebot-owner",
      effectiveThreadProvider: "codex_cli",
      providerAgentTypes: [{ name: "telebot-owner", builtIn: false }],
    }),
    "",
  );
});

test("new thread project path changes clear cwd-scoped provider and role option lists before reloading", () => {
  const source = readFileSync(new URL("./Panels.tsx", import.meta.url), "utf8");
  const effectStart = source.indexOf(
    "  useEffect(() => {\n    setThreadProviders([]);",
  );
  const effectEnd = source.indexOf("  }, [trimmedProjectPath]);", effectStart);
  const effectSource = source.slice(effectStart, effectEnd);

  assert.notEqual(effectStart, -1);
  assert.notEqual(effectEnd, -1);
  assertSourceOrder(
    effectSource,
    "setThreadProviders([]);",
    ".listThreadProviders(trimmedProjectPath)",
  );
  assertSourceOrder(
    effectSource,
    'setThreadProvidersProjectPath("");',
    ".listThreadProviders(trimmedProjectPath)",
  );
  assertSourceOrder(
    effectSource,
    "setAgentTypes([]);",
    ".listAgentTypes(trimmedProjectPath)",
  );
  assertSourceOrder(
    effectSource,
    'setAgentTypesProjectPath("");',
    ".listAgentTypes(trimmedProjectPath)",
  );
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

test("SidebarPanel renders Chat group conversations separately", () => {
  const activeChat = {
    ...makeThread("chat-1", "", "Explain thread status updates"),
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
  } satisfies Thread;
  const waitingChat = {
    ...makeThread("chat-2", "", "API question"),
    lifecycleStatus: { type: "waiting", reason: "eventSubscription" },
  } satisfies Thread;
  const sidebar = makeSidebar([], {
    conversations: [makeNode(activeChat), makeNode(waitingChat)],
  });

  const markup = renderSidebar(sidebar);

  assert.match(markup, /Chat/);
  assert.match(markup, /Explain thread status updates/);
  assert.match(markup, /API question/);
  assert.match(markup, /class="chat-list-row-shell"/);
  assert.match(
    markup,
    /class="chat-list-row"[\s\S]*tree-inline-status chat-inline-status doing/,
  );
  assert.match(
    markup,
    /class="chat-list-row"[\s\S]*tree-inline-status chat-inline-status waiting-subscription/,
  );
  assert.match(markup, /aria-label="Active"/);
  assert.match(markup, /aria-label="Waiting on subscription"/);
  assert.match(
    markup,
    /aria-label="Delete chat Explain thread status updates"/,
  );
  assert.match(markup, /aria-label="Delete chat API question"/);
  assert.match(markup, /No projects yet/);
});

test("SidebarPanel exposes project delete only on project roots", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    makeNode(makeThread("owner-alpha", "/work/alpha", "owner_dev")),
  ]);
  const sidebar = makeSidebar(
    [makeProject("project:/work/alpha", "alpha", root)],
    { conversations: [makeNode(makeThread("chat-1", "", "General Q&A"))] },
  );

  const markup = renderSidebar(sidebar);

  assert.match(markup, /aria-label="Delete project alpha"/);
  assert.match(markup, /aria-label="Delete chat General Q&amp;A"/);
  assert.doesNotMatch(markup, /Delete project owner_dev/);
  assert.doesNotMatch(markup, /Delete project General Q&amp;A/);
  assert.doesNotMatch(markup, /Delete chat owner_dev/);
  assert.doesNotMatch(markup, /Delete chat Alpha chat/);
});

test("SidebarPanel project delete avoids hidden layout space and reveals for pointer or keyboard focus", () => {
  const css = readFileSync(new URL("../styles.css", import.meta.url), "utf8");

  assert.match(
    css,
    /\.project-delete-button \{[\s\S]*width: 0;[\s\S]*min-width: 0;[\s\S]*flex: 0 0 0;[\s\S]*margin: 0;[\s\S]*padding: 0;[\s\S]*overflow: hidden;[\s\S]*opacity: 0;[\s\S]*pointer-events: none;/,
  );
  assert.match(
    css,
    /\.project-tree-root:hover \.project-delete-button,\s*\.project-tree-root:focus-within \.project-delete-button,\s*\.project-delete-button:focus-visible \{[\s\S]*width: 24px;[\s\S]*flex-basis: 24px;[\s\S]*margin: 7px 5px 0 0;[\s\S]*opacity: 1;[\s\S]*pointer-events: auto;/,
  );
});

test("ProjectSection delete calls project archive without selecting the row", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    makeNode(makeThread("owner-alpha", "/work/alpha", "owner_dev")),
  ]);
  const project = makeProject("project:/work/alpha", "alpha", root);
  const archivedThreadIds: string[] = [];
  const selectedThreadIds: string[] = [];
  let stoppedPropagation = false;
  const element = ProjectSection({
    collapsedProjectSet: new Set(),
    collapsedSet: new Set(),
    deletingThreadIds: new Set(),
    onArchiveProjectThread: (threadId: string) => {
      archivedThreadIds.push(threadId);
    },
    onOpenMenu: (_menu) => {},
    onSelectProject: (_projectId: string, threadId: string) => {
      selectedThreadIds.push(threadId);
    },
    onSelectThread: (_threadId) => {},
    onToggleProject: (_projectId) => {},
    onToggleTreeNode: (_threadId) => {},
    project,
    selectedProjectId: null,
    selectedThreadId: null,
  });
  const deleteButton = findElementByAriaLabel(element, "Delete project alpha");

  assert.ok(deleteButton);
  const onClick = deleteButton.props.onClick as (event: {
    stopPropagation: () => void;
  }) => void;
  onClick({
    stopPropagation: () => {
      stoppedPropagation = true;
    },
  });

  assert.deepEqual(archivedThreadIds, ["root-alpha"]);
  assert.deepEqual(selectedThreadIds, []);
  assert.equal(stoppedPropagation, true);
});

test("TreeContextMenu routes project root deletion to the project archive callback", () => {
  const root = makeThread("root-alpha", "/work/alpha", "Alpha chat");
  const child = makeSubagentThread(
    "owner-alpha",
    "/work/alpha",
    "owner_dev",
    "root-alpha",
  );
  const archivedProjectThreadIds: string[] = [];
  const archivedAgentThreadIds: string[] = [];
  const props: React.ComponentProps<typeof TreeContextMenu> = {
    deletingThreadIds: new Set(),
    threads: [root, child],
    treeMenu: { threadId: "root-alpha", kind: "project", x: 10, y: 20 },
    onArchiveProjectThread: (threadId: string) =>
      archivedProjectThreadIds.push(threadId),
    onArchiveThread: (threadId: string) =>
      archivedAgentThreadIds.push(threadId),
  };
  const rendered: { element: React.ReactNode } = { element: null };
  function MenuHarness() {
    rendered.element = TreeContextMenu(props);
    return rendered.element;
  }
  const markup = renderToStaticMarkup(<MenuHarness />);

  assert.match(markup, /Delete Project Tree/);
  const menuItem = findElementByClassName(
    rendered.element,
    "tree-context-menu-item danger",
  );
  assert.ok(menuItem);
  const onClick = menuItem.props.onClick as () => void;
  onClick();

  assert.deepEqual(archivedProjectThreadIds, ["root-alpha"]);
  assert.deepEqual(archivedAgentThreadIds, []);
});

test("SidebarPanel keeps deleting agents disabled with explicit accessible progress", () => {
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    makeNode(makeThread("owner-alpha", "/work/alpha", "owner_dev")),
  ]);
  const markup = renderSidebar(
    makeSidebar([makeProject("project:/work/alpha", "alpha", root)]),
    { deletingThreadIds: ["owner-alpha"] },
  );

  assert.match(markup, /tree-node-button[^"]*deleting/);
  assert.match(markup, /data-thread-id="owner-alpha"[^>]*disabled/);
  assert.match(markup, /aria-label="owner_dev, Complete, Done, Deleting"/);
});

test("SidebarPanel keeps chat as a flat list outside tree collapse", () => {
  const child = makeNode(
    makeThread("owner-alpha", "/work/alpha", "owner_dev"),
    [makeNode(makeThread("reviewer-alpha", "/work/alpha", "reviewer"))],
  );
  const root = makeNode(makeThread("root-alpha", "/work/alpha", "Alpha chat"), [
    child,
  ]);
  const sidebar = makeSidebar(
    [makeProject("project:/work/alpha", "alpha", root)],
    { conversations: [makeNode(makeThread("chat-1", "", "General Q&A"))] },
  );

  const projectCollapsed = renderSidebar(sidebar, {
    collapsedProjects: ["project:/work/alpha"],
  });
  const treeCollapsed = renderSidebar(sidebar, {
    collapsedTreeNodes: ["owner-alpha"],
  });
  const selectedChat = renderSidebar(sidebar, { selectedThreadId: "chat-1" });

  assert.doesNotMatch(projectCollapsed, /owner_dev/);
  assert.match(treeCollapsed, /owner_dev/);
  assert.doesNotMatch(treeCollapsed, /reviewer/);
  assert.match(treeCollapsed, /Chat/);
  assert.match(treeCollapsed, /General Q&amp;A/);
  assert.match(selectedChat, /class="chat-list-row-shell selected"/);
  assert.match(selectedChat, /data-thread-id="chat-1"/);
  assert.doesNotMatch(selectedChat, /tree-node-copy"><strong>General Q&amp;A/);
});

test("the config workspace stays off the first-paint bundle", () => {
  const source = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  // The config workspace pulls in SettingsPanel and the qrcode dependency, but
  // it only renders after the user opens the Config tab. A static import would
  // put all of that on the first-paint critical path again.
  assert.doesNotMatch(
    source,
    /import\s*\{[^}]*\bConfigWorkspace\b[^}]*\}\s*from\s*"\.\/components\/ConfigWorkspace"/,
  );
  assert.doesNotMatch(
    source,
    /import\s+ConfigWorkspace\s+from\s*"\.\/components\/ConfigWorkspace"/,
  );
  assert.match(
    source,
    /const ConfigWorkspace = lazy\(async \(\) => \{\s*const module = await import\("\.\/components\/ConfigWorkspace"\);\s*return \{ default: module\.ConfigWorkspace \};/,
  );
  // Slice exactly the config panel: from its hidden= guard to the next panel
  // boundary, so a removed Suspense cannot borrow the neighbouring one.
  const panelStart = source.indexOf('hidden={activeWorkspaceTab?.kind !== "config"}');
  assert.ok(panelStart !== -1, "config panel not found");
  const nextPanel = source.indexOf(
    'className="workspace-tab-panel"',
    panelStart,
  );
  const configPanel = source.slice(
    panelStart,
    nextPanel === -1 ? undefined : nextPanel,
  );
  // The lazy component must sit directly inside its own Suspense.
  assert.match(
    configPanel,
    /<Suspense\b[\s\S]*?>\s*<ConfigWorkspace\b/,
  );
  // The close path must not gate on a ref that is null while the chunk loads:
  // the config branch requires the ref, so an unmounted editor falls through
  // to the normal close (which also activates the fallback tab).
  assert.match(
    source,
    /closingTab\?\.kind === "config" &&\s*!options\.configCloseApproved &&\s*configWorkspaceRef\.current/,
  );
  assert.doesNotMatch(source, /configWorkspaceRef\.current\?\.requestClose\(\)/);
});
