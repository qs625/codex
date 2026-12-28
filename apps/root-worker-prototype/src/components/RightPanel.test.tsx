import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import ts from "typescript";
import {
  assertCssDeclarations,
  assertCssPropertyAbsent,
  assertCssSelectorAbsent,
  cssRule,
  readCss,
} from "../test/cssSource";
import {
  assertIdentifiersAbsent,
  assertMarkerOrder,
  compactText,
  findIfStatement,
  findNodes,
  functionBody,
  jsxElements,
  jsxPropExpression,
  jsxStringProp,
  namedCalls,
  normalizeText,
  objectLiteralProps,
  parseSourceFile,
  templateText,
  variableInitializer,
  hasIdentifier,
  hasStringContaining,
  hasStringLiteral,
} from "../test/tsxSource";
import { renderToStaticMarkup } from "react-dom/server";
import { getTranslator, localeStore } from "../i18n";
import { TerminalPanel } from "./TerminalPanel";
import { applyStoredWorkspaceTabOrder, storeWorkspaceTabOrder, upsertWorkspaceTab, type WorkspaceObjectTab } from "../lib/workspaceTabs";

import type {
  InitContextStructured,
  FilePanelView,
  FilePreview,
  FileTreeEntry,
  RightPanelView,
  Thread,
  ThreadLifecycleStatus,
} from "../types";
import { CHAT_COMPAT_CWD_BASENAME } from "../lib/chatCompat";
import { filePreviewOpenInBrowserActionVisible } from "../lib/filePreviewBrowser";
import type { ContextUsageCategoryId } from "../lib/contextUsage";
import type { BrowserPanelTabState } from "./BrowserPanel";
import {
  createTerminalStateRequestSequencer,
  isTerminalCommandFocusRequestForThread,
  shouldApplyTerminalViewportFocusRequest,
} from "../lib/terminalCommandFocus";
import {
  createGitDiffPreviewLifecycle,
  type GitDiffPreviewState,
  filePreviewIdentity,
  shouldClearGitDiffPreviewForFilePreviewChange,
} from "./useGitDiffPreviewController";
import { displayUiError } from "../lib/shared";
import {
  createGitSnapshotLifecycle,
  type GitSnapshotControllerState,
} from "./useGitSnapshotController";
import {
  createFilePreviewEditLifecycle,
  type FilePreviewEditState,
  beginFilePreviewEdit,
  beginFilePreviewSave,
  cancelFilePreviewEdit,
  completeFilePreviewSave,
  failFilePreviewSave,
  syncFilePreviewEditState,
  updateFilePreviewDraft,
} from "./useFilePreviewEditController";
import {
  createFilePreviewDefinitionLifecycle,
  updateFilePreviewLinkDecoration,
  resolvePreviewDefinitionPosition,
} from "./useFilePreviewDefinitionController";
import {
  ContextUsageSection,
  GoalDetailPanel,
  RightPanel,
  ScheduleAgendaLayout,
  SkillLoadBadge,
  ContextInspector,
  ContextInspectorPanel,
  copyContextText,
  buildGitGraphVisualModel,
  buildGitGraphMainlineAnchors,
  buildCwdTreeExpandedDirectoryLookup,
  FilePreviewPanel,
  filePreviewCanEdit,
  filePreviewHeaderEditControlsVisible,
  filePreviewRenderMode,
  filePreviewSourceEditorVisible,
  GitChangeGroup,
  GitChangeRow,
  GitCommitFileRow,
  GitDiffPreviewPanel,
  openCwdTreeFilePreview,
  resolveMarkdownPreviewLocalFileTarget,
} from "./RightPanel";
import {
  BrowserPanel,
  browserBoundsFromElement,
  browserBoundsMatch,
  browserTabLabel,
  completeBrowserNavigationRequest,
  currentBrowserPanelApi,
  nextBrowserBoundsSequence,
  normalizeBrowserPanelState,
  resolveCreatedWorkspaceBrowserTab,
  runBrowserNavigationRequest,
  runBrowserDevToolsCommand,
  resolveBrowserPanelChromeLabels,
  resolveBrowserPanelTabSelection,
  shouldClearBrowserLocalError,
  shouldApplyBrowserCommandError,
  shouldApplyBrowserStateRevision,
} from "./BrowserPanel";
import {
  resolveThreadAnalysisCommandFocus,
} from "../lib/threadAnalysisCommandFocus";


(globalThis as typeof globalThis & { React: typeof React }).React = React;

test("Browser state revisions reject stale state and deferred command errors", async () => {
  assert.equal(shouldApplyBrowserStateRevision(12, 11), false);
  assert.equal(shouldApplyBrowserStateRevision(12, 12), true);
  assert.equal(shouldApplyBrowserStateRevision(12, 13), true);
  assert.equal(shouldApplyBrowserCommandError(11, 12), false);
  assert.equal(shouldApplyBrowserCommandError(12, 12), true);

  let rejectCommand!: (error: Error) => void;
  const commandRevision = 20;
  let lastAppliedRevision = commandRevision;
  let localError: string | null = null;
  const deferredCommand = new Promise<never>((_resolve, reject) => {
    rejectCommand = reject;
  });
  const handledCommand = deferredCommand.catch((error: Error) => {
    if (shouldApplyBrowserCommandError(commandRevision, lastAppliedRevision)) {
      localError = error.message;
    }
  });
  lastAppliedRevision = 21;
  rejectCommand(new Error("stale command failure"));
  await handledCommand;
  assert.equal(localError, null);
});

test("context inspector renders structured facts and exact model-visible text", () => {
  const item = {
    type: "injectedContext" as const,
    id: "context-1",
    title: "Init Context",
    preview: "Restored after compaction",
    sections: [
      {
        label: "Skills",
        text: "# Skills\n- exact skill text",
        structured: {
          type: "skills" as const,
          skills: [
            {
              name: "imagegen",
              description: "Create images",
              path: "/skills/imagegen",
              scope: "system",
            },
          ],
          rootAliases: ["r3"],
          totalCount: 2,
          omittedCount: 1,
          truncatedDescriptionChars: 12,
          truncatedDescriptionCount: 1,
        },
      },
      {
        label: "Permissions",
        text: "allow read",
        structured: {
          type: "permissions" as const,
          approvalPolicy: "never",
          sandboxPolicy: "workspace-write",
          networkAccess: true,
          writableRoots: ["/workspace", "/tmp"],
          approvalsReviewer: "guardian",
          execPermissionApprovals: true,
          requestPermissionsTool: false,
        },
      },
    ],
  };
  const overview = renderToStaticMarkup(
    <ContextInspector
      item={item}
      selectedSectionIndex={null}
      onSelectSection={() => {}}
    />,
  );
  const detail = renderToStaticMarkup(
    <ContextInspector
      item={item}
      selectedSectionIndex={0}
      onSelectSection={() => {}}
    />,
  );
  const permissionsDetail = renderToStaticMarkup(
    <ContextInspector
      item={item}
      selectedSectionIndex={1}
      onSelectSection={() => {}}
    />,
  );

  assert.match(overview, /Init Context/);
  assert.match(overview, /aria-label="Context section"/);
  assert.doesNotMatch(overview, /context UI summary/);
  // The tab strip lists every section with its captured size and selects one.
  assert.equal((overview.match(/role="tab"/g) ?? []).length, 2);
  assert.equal((overview.match(/aria-selected="false"/g) ?? []).length, 2);
  assert.match(overview, /class="context-inspector-tab-label">Skills<\/span>/);
  assert.match(overview, /class="context-inspector-tab-label">Permissions<\/span>/);
  // No explanatory copy: no preview paragraph, no captured-label line.
  assert.doesNotMatch(overview, /Restored after compaction/);
  assert.doesNotMatch(overview, /Captured label/);
  assert.doesNotMatch(detail, /Captured label/);
  assert.match(detail, /imagegen/);
  assert.match(detail, /Create images/);
  assert.match(detail, /\/skills\/imagegen/);
  assert.match(detail, /r3/);
  assert.match(detail, /Omitted/);
  assert.match(permissionsDetail, /never/);
  assert.match(permissionsDetail, /workspace-write/);
  assert.match(permissionsDetail, /\/workspace/);
  assert.match(permissionsDetail, /\/tmp/);
  assert.match(permissionsDetail, /guardian/);
  assert.match(detail, /Exact model-visible text/);
  assert.match(detail, /# Skills/);
  assert.match(detail, /exact skill text/);
  assert.doesNotMatch(detail, /provenance|complete source/i);
});

test("permission summaries distinguish policy absence from unknown without changing exact text", () => {
  for (const [approvalPolicy, approvalsReviewer, sandboxPolicy, writableRoots, reviewer, roots, networkAccess] of [
    ["never", undefined, "danger-full-access", [], "Not applicable", "Full disk access", true],
    ["never", null, "danger-full-access", [], "Not applicable", "Full disk access", false],
    ["on-request", undefined, "workspace-write", [], "Unknown", "None", true],
    ["unknown-policy", undefined, "read-only", [], "Unknown", "None", false],
    ["never", "guardian", "workspace-write", ["/workspace"], "guardian", "/workspace", true],
    ["on-request", "auto_review", "danger-full-access", ["/explicit"], "auto_review", "/explicit", false],
  ] as const) {
    const text = `Captured approval=${approvalPolicy}; sandbox=${sandboxPolicy}; network ${networkAccess ? "enabled" : "disabled"}.`;
    const item = {
      type: "injectedContext" as const, id: "same-snapshot", title: "Init Context", preview: "",
      sections: [{
        id: "permission-section", label: "Permissions", text,
        structured: {
          type: "permissions" as const, approvalPolicy, approvalsReviewer, sandboxPolicy,
          writableRoots: [...writableRoots], networkAccess,
          execPermissionApprovals: false, requestPermissionsTool: false,
        },
      }],
    };
    const before = JSON.stringify(item);
    const structured = renderToStaticMarkup(<ContextInspector item={item} selectedSectionIndex={0} />);
    const exact = renderToStaticMarkup(<ContextInspector item={item} selectedSectionIndex={0}
      modes={{ "same-snapshot:0:permission-section:permissions": "exact" }} />);
    assert.ok(structured.includes(`<dt>Reviewer</dt><dd>${reviewer}</dd>`));
    assert.ok(structured.includes(roots.startsWith("/") ? `<span>${roots}</span>` : `<dt>Writable roots</dt><dd>${roots}</dd>`));
    assert.ok(structured.includes(`<dt>Network access</dt><dd><span class="context-status-badge ${networkAccess ? "enabled" : "disabled"}">${networkAccess ? "Enabled" : "Disabled"}`));
    assert.match(structured, /<dt>Interactive approval<\/dt><dd><span class="context-status-badge disabled">Disabled/);
    assert.match(structured, /<dt>Permission requests<\/dt><dd><span class="context-status-badge disabled">Disabled/);
    assert.ok(structured.includes(`<dt>Approval policy</dt><dd>${approvalPolicy}</dd>`));
    assert.ok(structured.includes(`<dt>Sandbox policy</dt><dd>${sandboxPolicy}</dd>`));
    assert.ok(structured.includes(`aria-label="Exact model-visible text">${text}</pre>`));
    assert.ok(exact.includes(`aria-label="Exact model-visible text">${text}</pre>`));
    assert.doesNotMatch(exact, /<dt>Reviewer/);
    assert.equal(JSON.stringify(item), before);
  }
});

test("init context panel is a persistent route without a close control", () => {
  const item = {
    type: "injectedContext" as const,
    id: "context-panel",
    kind: "compactionBoundary" as const,
    injectionReason: "compaction",
    title: "Initialization Context",
    preview: "Captured at compaction",
    sections: [{ label: "Tools", text: "exact tools" }],
  };
  const markup = renderToStaticMarkup(
    <ContextInspectorPanel
      threadId="thread-1"
      item={item}
      requestedItemId={item.id}
      selectedSectionIndex={null}
      onSelectSection={() => {}}
    />,
  );

  assert.match(markup, /id="context-inspector-panel"/);
  assert.match(markup, /aria-labelledby="context-inspector-title"/);
  assert.match(markup, /id="context-inspector-title"/);
  assert.match(markup, /Init Context/);
  assert.doesNotMatch(markup, /Init Context snapshot|timeline|After compact/);
  assert.doesNotMatch(markup, /Current effective context/);
  assert.doesNotMatch(markup, /Close Context Inspector/);
  assert.doesNotMatch(markup, /Current Context/);
  assert.match(markup, /Tools/);
  assert.doesNotMatch(markup, /Thread Analysis/);
});

test("init context is a persistent typed RightPanel route", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  const css = readCss(new URL("../styles.css", import.meta.url));

  // Snapshots are derived from the selected thread, not stored per view.
  const snapshots = variableInitializer(app, "initContextSnapshots");
  const snapshotsMemo = namedCalls(snapshots, "useMemo")[0];
  assert.ok(snapshotsMemo, "initContextSnapshots is memoized");
  assert.ok(
    namedCalls(snapshotsMemo!.arguments[0]!, "collectInitContextSnapshots").length === 1,
    "initContextSnapshots collects from the selected thread",
  );
  assert.equal(
    snapshotsMemo!.arguments[1]?.getText().replace(/\s+/g, ""),
    "[selectedThread]",
  );

  // Selecting an injected-context section opens the typed right-panel route.
  const selection = functionBody(app, "selectInjectedContext");
  const selectionText = selection.getText();
  const order = [
    "effectiveInitContext",
    "blankThreadInitContextItem?.id",
    "updateInitContextPreference",
    'setRightPanelView("context-inspector")',
    "setIsRightPanelCollapsed(false)",
  ].map((needle) => selectionText.indexOf(needle));
  assert.ok(order.every((index) => index >= 0), "selectInjectedContext wiring");
  assert.deepEqual([...order].sort((a, b) => a - b), order, "wiring order");

  // A blank thread's live initialization snapshot (no effective identity yet)
  // resolves the same item for the transcript row and the right panel; an
  // effective identity still wins so historical snapshots are rejected.
  const selectedItem = variableInitializer(app, "selectedInjectedContextItem");
  const selectedItemText = compactText(selectedItem);
  assert.ok(
    selectedItemText.includes("resolveSelectedInitContextItem(initContextSnapshots,selectedInitContextSnapshotId,") &&
      selectedItemText.endsWith("??blankThreadInitContextItem"),
    "selected item falls back to the blank-thread snapshot",
  );
  assert.ok(
    compactText(variableInitializer(app, "blankThreadInitContextItem")).includes(
      "conversationCells.length===0?selectedBlankInitContextItem:null",
    ),
    "only a thread without transcript rows uses the blank-thread snapshot",
  );
  assert.ok(
    selectionText.includes("historicalContext"),
    "historical snapshot guard stays in place",
  );

  // No separate dock/overlay implementation survives.
  assert.equal(hasIdentifier(app, "previousContextInspectorViewRef"), false);
  assert.equal(hasIdentifier(app, "closeContextInspector"), false);
  assert.equal(hasStringLiteral(app, "has-context-inspector"), false);
  assert.equal(hasStringLiteral(app, "context-inspector-track"), false);
  assert.equal(jsxElements(app, "ContextInspectorPanel").length, 0);

  // The rail carries the init entry, and the view renders the panel in place.
  const railItem = findNodes(rightPanel, ts.isObjectLiteralExpression).find((object) => {
    const props = objectLiteralProps(object);
    return props.includes("view") && props.includes("label") &&
      object.getText().includes('view: "context-inspector"');
  });
  assert.ok(railItem, "rail item for context-inspector");
  assert.ok(railItem!.getText().replace(/\s+/g, "").includes('label:t("init")'));

  const viewBranches = findNodes(rightPanel, ts.isConditionalExpression).filter(
    (conditional) =>
      conditional.condition.getText().replace(/\s+/g, "") === 'activeView==="context-inspector"',
  );
  assert.ok(
    viewBranches.some((branch) => jsxElements(branch.whenTrue, "ContextInspectorPanel").length === 1),
    "context-inspector branch renders ContextInspectorPanel",
  );
  assert.equal(hasIdentifier(rightPanel, "effectiveActiveView"), false);
  assert.equal(hasStringLiteral(rightPanel, "context-inspector-close"), false);

  // The goal controller receives the selected thread id.
  const goalController = namedCalls(app, "useThreadGoalController");
  assert.equal(goalController.length, 1);
  assert.ok(
    goalController[0]!.arguments[0]?.getText().replace(/\s+/g, "").includes("selectedThreadId"),
  );

  assertCssDeclarations(css, ".context-inspector-view", { flex: "1" });
  assert.equal(hasStringLiteral(app, "context-inspector-dock"), false);
  assert.equal(hasStringLiteral(app, "has-context-inspector"), false);
  assert.equal(hasStringLiteral(rightPanel, "context-inspector-dock"), false);

  assert.equal(jsxElements(app, "RightPanel").length, 1, "single RightPanel render site");
});

test("init context panel stays a right-panel column instead of a fixed overlay", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));
  const overlayRules = css.filter((rule) =>
    rule.selector.includes(".right-panel.init-context-active"),
  );
  assert.deepEqual(
    overlayRules.map((rule) => rule.selector),
    [],
    "the init context panel must not switch the right panel to a fixed overlay at narrow widths",
  );
  const fixedRightPanelRules = css.filter(
    (rule) =>
      rule.selector.startsWith(".right-panel") &&
      rule.declarations.get("position") === "fixed",
  );
  assert.deepEqual(
    fixedRightPanelRules.map((rule) => rule.selector),
    [],
    "the right panel never becomes a fixed popup",
  );
});

test("init context is an always-enabled selected RightPanel rail view", () => {
  const item = {
    type: "injectedContext",
    id: "compact-context",
    kind: "compactionBoundary",
    injectionReason: "compaction",
    title: "Init Context",
    preview: "Captured after compaction",
    sections: [{ label: "Instructions", text: "exact instructions" }],
  } satisfies NonNullable<
    React.ComponentProps<typeof RightPanel>["contextInspectorItem"]
  >;
  const markup = renderRightPanel(makeThread([]), "context-inspector", {
    contextInspectorItem: item,
  });

  assert.match(markup, /aria-label="Init Context"/);
  assert.match(markup, /aria-label="Init Context"[^>]*aria-current="page"/);
  assert.match(markup, /id="context-inspector-panel"/);
  assert.match(markup, />Instructions</);
  assert.doesNotMatch(markup, /Captured after compaction/);
  assert.doesNotMatch(markup, /<h2>Thread Analysis<\/h2>/);
});

test("init context route stays active and enabled without current context", () => {
  const markup = renderRightPanel(makeThread([]), "context-inspector", {
    contextInspectorItem: null,
  });

  assert.match(markup, /No current Init Context/);
  assert.match(markup, /aria-label="Init Context"[^>]*aria-current="page"/);
  assert.doesNotMatch(markup, /aria-label="Init Context"[^>]*disabled/);
  assert.doesNotMatch(markup, /<h2>Thread Analysis<\/h2>/);
});

test("init context renders only the typed current identity", () => {
  const compact = {
    type: "injectedContext" as const,
    id: "context-compact",
    kind: "compactionBoundary" as const,
    injectionReason: "compaction",
    title: "Compact",
    preview: "Latest snapshot",
    sections: [{ id: "tools", label: "Tools", text: "latest-only" }],
  };
  const markup = renderToStaticMarkup(
    <ContextInspectorPanel
      threadId="thread-1"
      item={compact}
      requestedItemId={compact.id}
      selectedSectionIndex={null}
    />,
  );

  assert.doesNotMatch(markup, /Latest snapshot/);
  assert.match(markup, />Tools</);
  assert.doesNotMatch(markup, /New snapshot available|Snapshot|timeline/);
});

test("init context exposes stable copy labels and accessible copy status", async () => {
  const item = {
    type: "injectedContext" as const,
    id: "context-copy",
    title: "Copy",
    preview: "Copy snapshot",
    sections: [
      {
        label: "Skills",
        text: "exact skill text",
        structured: {
          type: "skills" as const,
          skills: [],
          rootAliases: [],
          totalCount: 0,
          omittedCount: 0,
          truncatedDescriptionChars: 0,
          truncatedDescriptionCount: 0,
        },
      },
    ],
  };
  const markup = renderToStaticMarkup(
    <ContextInspector
      item={item}
      selectedSectionIndex={0}
      onSelectSection={() => {}}
    />,
  );
  const writes: string[] = [];

  assert.doesNotMatch(markup, /aria-label="Copy section"/);
  assert.doesNotMatch(markup, /aria-label="Copy structured values"/);
  assert.match(markup, /aria-label="Copy exact text"/);
  assert.match(markup, /context-section-header[\s\S]*aria-label="Copy exact text"/);
  assert.equal(markup.match(/aria-label="Copy exact text"/g)?.length, 1);
  assert.equal(markup.match(/aria-live="polite"/g)?.length, 1);
  assert.equal(
    await copyContextText("exact skill text", async (value) => {
      writes.push(value);
    }),
    true,
  );
  assert.deepEqual(writes, ["exact skill text"]);
  assert.equal(
    await copyContextText("exact skill text", async () => {
      throw new Error("denied");
    }),
    false,
  );
});

test("init context reports a missing typed current identity without historical fallback", () => {
  const markup = renderToStaticMarkup(
    <ContextInspectorPanel
      threadId="thread-1"
      item={null}
      requestedItemId="context-missing"
      selectedSectionIndex={null}
    />,
  );

  assert.match(markup, /Current context unavailable/);
  assert.match(markup, /Retry current thread/);
  assert.doesNotMatch(markup, /snapshot|View latest|timeline/i);
});

test("context inspector renders every structured variant without deriving Markdown cards", () => {
  const variants = [
    {
      type: "apps" as const,
      available: true,
      expected: ["Availability", "Enabled"],
    },
    {
      type: "workflows" as const,
      workflows: [
        {
          id: "feature-dev",
          name: "Feature Development",
          description: "Ship a feature",
          source: "project",
          whenToUse: ["new feature", "complex bug"],
        },
      ],
      omittedCount: 2,
      expected: ["Feature Development", "new feature", "complex bug"],
    },
    {
      type: "agentRole" as const,
      name: "feature-owner",
      description: "Owns feature delivery end to end.",
      expected: ["feature-owner", "Owns feature delivery end to end."],
    },
    {
      type: "environment" as const,
      environments: [{ id: "local", cwd: "/repo", shell: "zsh" }],
      currentDate: "2026-10-26",
      timezone: "Asia/Shanghai",
      network: {
        allowedDomains: ["example.com", "openai.com"],
        deniedDomains: ["blocked.example"],
      },
      expected: [
        "local",
        "/repo",
        "example.com",
        "openai.com",
        "blocked.example",
      ],
    },
    {
      type: "runtimeActivity" as const,
      runningCommands: [
        {
          commandId: 7,
          callId: "call-7",
          label: "schema generator",
          tty: false,
          notifyOn: "exit",
          latestOutputTail: "generated",
          outputTruncated: true,
        },
      ],
      activeSubscriptionCount: 3,
      pendingPollEventSourceCount: 2,
      pendingPollEventItemCount: 4,
      expected: ["Command 7", "call-7", "generated", "Output truncated", "Yes"],
    },
  ];

  for (const [index, variant] of variants.entries()) {
    const { expected, ...structured } = variant;
    const markup = renderToStaticMarkup(
      <ContextInspector
        item={{
          type: "injectedContext",
          id: `context-${index}`,
          title: "Init Context",
          preview: "Structured",
          sections: [
            {
              label: structured.type,
              text: "# Markdown must stay audit-only\n- hidden-derived-card",
              structured,
            },
          ],
        }}
        selectedSectionIndex={0}
      />,
    );
    for (const fact of expected) {
      assert.match(markup, new RegExp(fact.replaceAll("/", "\\/")));
    }
    assert.doesNotMatch(
      markup.slice(0, markup.indexOf("Exact model-visible text")),
      /hidden-derived-card/,
    );
  }
});

test("init context drops legacy agents sections and renders instruction facts", () => {
  const legacyAgents = {
    type: "agents" as const,
    agents: [{ name: "reviewer", description: "Reviews code", source: "project" }],
    omittedCount: 0,
  };
  const markup = renderToStaticMarkup(
    <ContextInspector
      item={{
        type: "injectedContext",
        id: "legacy-agents",
        kind: "initialization",
        title: "Init Context",
        preview: "Init Context",
        sections: [
          { id: "agents", kind: "agents", label: "Agent types", text: "legacy agents", structured: legacyAgents as unknown as InitContextStructured },
          { id: "role", kind: "agentRole", label: "Instruction", text: "Role document", structured: { type: "agentRole", name: "owner", description: "Owns delivery end to end." } },
        ],
      }}
      selectedSectionIndex={null}
    />,
  );
  // The legacy Agent types section is gone from the selector and the overview.
  assert.doesNotMatch(markup, /Agent types/);
  assert.doesNotMatch(markup, /legacy agents/);
  assert.match(markup, /Instruction/);
  assert.doesNotMatch(markup, /agents/);
});

test("agentRole section shows name, description, and instruction file path, ignoring legacy source", () => {
  const withSource = renderToStaticMarkup(
    <ContextInspector
      item={{
        type: "injectedContext",
        id: "role-legacy",
        title: "Init Context",
        preview: "",
        sections: [
          {
            label: "Instruction",
            text: "role doc",
            structured: {
              type: "agentRole",
              name: "reviewer",
              description: "Reviews changes.",
              roleFilePath: "/tmp/sessions/rollout-demo/role.md",
              source: "/agents/reviewer.md",
            } as unknown as InitContextStructured,
          },
        ],
      }}
      selectedSectionIndex={0}
    />,
  );
  assert.match(withSource, /<dt>Name<\/dt><dd>reviewer<\/dd>/);
  assert.match(withSource, /<dt class="sr-only">Description<\/dt><dd>Reviews changes\.<\/dd>/);
  assert.match(withSource, /<dt>Instruction file<\/dt><dd>\/tmp\/sessions\/rollout-demo\/role\.md<\/dd>/);
  assert.doesNotMatch(withSource, /Source/);
  assert.doesNotMatch(withSource, /agents\/reviewer\.md/);
  // The explanatory hint is gone.
  assert.doesNotMatch(withSource, /The exact role document remains available in Exact\./);

  const descriptionOnly = renderToStaticMarkup(
    <ContextInspector
      item={{
        type: "injectedContext",
        id: "role-description-only",
        title: "Init Context",
        preview: "",
        sections: [
          {
            label: "Instruction",
            text: "role doc",
            structured: { type: "agentRole", description: "Only the description survived." },
          },
        ],
      }}
      selectedSectionIndex={0}
    />,
  );
  assert.doesNotMatch(descriptionOnly, /<dt>Name<\/dt>/);
  assert.match(descriptionOnly, /<dt class="sr-only">Description<\/dt><dd>Only the description survived\.<\/dd>/);
  assert.doesNotMatch(descriptionOnly, /The exact role document remains available in Exact\./);

  const emptyRole = renderToStaticMarkup(
    <ContextInspector
      item={{
        type: "injectedContext",
        id: "role-empty",
        title: "Init Context",
        preview: "",
        sections: [
          {
            label: "Instruction",
            text: "role doc",
            structured: { type: "agentRole" },
          },
        ],
      }}
      selectedSectionIndex={0}
    />,
  );
  assert.match(emptyRole, /No description captured/);
  assert.doesNotMatch(emptyRole, /The exact role document remains available in Exact\./);
});

test("context inspector reports complete, omitted, and unavailable tool schemas", () => {
  const markup = renderToStaticMarkup(
    <ContextInspector
      item={{
        type: "injectedContext",
        id: "tools",
        title: "Init Context",
        preview: "Tools",
        sections: [
          {
            label: "Tools",
            text: "exact tools",
            structured: {
              type: "tools",
              tools: [
                {
                  namespace: "functions",
                  name: "complete-tool",
                  description: "Complete tool description",
                  auditJson: { name: "complete-tool" },
                  inputSchema: {
                    status: "complete",
                    schema: {
                      type: "object",
                      required: ["mode"],
                      properties: {
                        mode: {
                          type: "string",
                          enum: ["safe", "fast"],
                          default: "safe",
                        },
                      },
                    },
                    captured_bytes: 42,
                  },
                },
                {
                  namespace: "functions",
                  name: "large-tool",
                  description: "Large tool",
                  auditJson: { name: "large-tool" },
                  inputSchema: {
                    status: "omittedDueToSize",
                    captured_bytes: 900,
                    max_bytes: 800,
                  },
                },
                {
                  namespace: "hosted",
                  name: "unknown-tool",
                  auditJson: { name: "unknown-tool" },
                  inputSchema: { status: "unavailable" },
                },
              ],
            },
          },
        ],
      }}
      selectedSectionIndex={0}
    />,
  );

  assert.match(markup, /Schema complete · 42 bytes/);
  assert.match(markup, /Schema omitted · 900\/800 bytes/);
  assert.match(markup, /Schema unavailable/);
  assert.match(markup, /complete-tool/);
  assert.match(markup, /functions\.complete-tool/);
  assert.match(markup, /Complete tool description/);
  assert.match(markup, /Allowed values/);
  assert.match(markup, /Default/);
  assert.match(markup, /required/);
  assert.match(markup, /large-tool/);
  assert.match(markup, /unknown-tool/);
  assert.doesNotMatch(markup, /Tool 1|Tool 2|Tool 3/);
});

test("context inspector falls back to byte-unchanged audit text without structured facts", () => {
  const exact = "# Unknown\n  preserve spacing\n<xml />";
  const markup = renderToStaticMarkup(
    <ContextInspector
      item={{
        type: "injectedContext",
        id: "legacy",
        title: "Legacy",
        preview: "",
        sections: [{ label: "Skills", text: exact }],
      }}
      selectedSectionIndex={0}
    />,
  );

  assert.doesNotMatch(markup, /Structured view unavailable|No typed representation was captured/);
  assert.match(markup, /context-inspector-tag/);
  assert.equal((markup.match(/context-inspector-tag/g) ?? []).length, 1);
  assert.match(markup, /<span class="context-inspector-tag" role="status">Exact<\/span>/);
  assert.doesNotMatch(markup, /context-inspector-mode-switch/);
  assert.doesNotMatch(markup, />Structured</);
  assert.doesNotMatch(markup, /Skill context UI summary/);
  assert.match(markup, /# Unknown\n  preserve spacing\n&lt;xml \/&gt;/);
});

test("context inspector renders an explicit empty typed-item fallback", () => {
  const markup = renderToStaticMarkup(
    <ContextInspector
      item={{
        type: "injectedContext",
        id: "empty-context",
        title: "Init Context",
        preview: "",
        sections: [],
      }}
      selectedSectionIndex={null}
    />,
  );

  assert.match(markup, /No context sections captured/);
  assert.doesNotMatch(markup, /typed item contains no section text/);
});

test("init context navigation preserves captured order and duplicate section kinds", () => {
  const sections = [
    { id: "custom-a", label: "First custom instructions", text: "\uFEFF  A\r\nB\rC\n " },
    { id: "apps-b", label: "Second apps", text: "", structured: { type: "apps" as const, available: false } },
    { id: "apps-c", label: "Third apps", text: "", structured: { type: "apps" as const, available: true } },
    { id: "future", label: "Future shape", text: "unchanged", structured: { type: "future" } as unknown as InitContextStructured },
  ];
  const item = { type: "injectedContext" as const, id: "dynamic", title: "Captured identity", preview: "Original preview", sections };
  const before = JSON.stringify(item);
  const markup = renderToStaticMarkup(<ContextInspector item={item} selectedSectionIndex={null} />);
  const tabs = [...markup.matchAll(/<button[^>]*role="tab"[^>]*>(.*?)<\/button>/g)].map(match => match[1]);
  assert.deepEqual(
    tabs.map(tab => tab.replace(/<span class="context-inspector-tab-size">[^<]*<\/span>/, "").replace(/<[^>]+>/g, "")),
    ["First custom instructions", "Second apps", "Third apps", "Future shape"],
  );
  const tabsMarkup = markup.slice(markup.indexOf('role="tablist"'));
  assert.ok(tabsMarkup.indexOf("Second apps") < tabsMarkup.indexOf("Third apps"));
  assert.doesNotMatch(markup, /Current effective context|>Captured context<|context UI summary/);
  const exact = renderToStaticMarkup(<ContextInspector item={item} selectedSectionIndex={0} />);
  assert.match(exact, /aria-label="Exact model-visible text"/);
  assert.doesNotMatch(exact, /aria-label="Copy section"/);
  assert.match(exact, /aria-label="Copy exact text"/);
  assert.equal(JSON.stringify(item), before);
});

test("context section labels agree between selector and overview after validation in both locales", (t) => {
  const previous = localeStore.getSnapshot().preference;
  t.after(() => localeStore.setPreference(previous));
  const item = {
    type: "injectedContext" as const, id: "labels", title: "Captured", preview: "",
    sections: [
      { label: "  Original  ", text: "应用" },
      { label: "  ", text: "" },
      { label: "  Malformed  ", text: "exact", structured: { type: "apps", available: "wrong" } as unknown as InitContextStructured },
      { label: "  Future  ", text: "exact", structured: { type: "future" } as unknown as InitContextStructured },
      { label: "Captured apps", text: "", structured: { type: "apps" as const, available: false } },
    ],
  };
  const before = JSON.stringify(item);
  for (const [locale, fallback, apps] of [
    ["en", "Section 2", "Apps"],
    ["zh-CN", "第 2 部分", "应用"],
  ] as const) {
    localeStore.setPreference(locale);
    const markup = renderToStaticMarkup(<ContextInspector item={item} selectedSectionIndex={null} />);
    const expected = ["Original", fallback, "Malformed", "Future", apps];
    assert.deepEqual(
      [...markup.matchAll(/<span class="context-inspector-tab-label">(.*?)<\/span>/g)].map(match => match[1]),
      expected,
    );
    assert.equal((markup.match(/context-section-kind exact/g) ?? []).length, 4);
    assert.equal((markup.match(/context-section-kind apps/g) ?? []).length, 1);
    assert.doesNotMatch(markup, /Captured label|已捕获标签/);
    assert.equal(JSON.stringify(item), before);
  }
});

test("empty captured collections retain omission and availability facts", () => {
  for (const structured of [
    { type: "workflows", workflows: [], omittedCount: 2 },
    { type: "skills", skills: [], totalCount: 8, omittedCount: 2, rootAliases: [], truncatedDescriptionCount: 1, truncatedDescriptionChars: 12 },
  ] satisfies InitContextStructured[]) {
    const markup = renderToStaticMarkup(<ContextInspector item={{
      type: "injectedContext", id: "empty-summary", title: "Captured", preview: "",
      sections: [{ label: structured.type, text: "", structured }],
    }} selectedSectionIndex={0} />);
    if (structured.type === "skills") {
      assert.match(markup, /<dt>Total<\/dt><dd>8/);
      assert.match(markup, /<dt>Omitted<\/dt><dd>2/);
      assert.match(markup, /1 \(12 chars\)/);
    } else assert.match(markup, /2 omitted/);
  }
});

test("permissions retain explicit empty strings and false without inventing unknown values", () => {
  const structured = {
    type: "permissions" as const, approvalPolicy: "", approvalsReviewer: "",
    sandboxPolicy: "", writableRoots: [], networkAccess: false,
    execPermissionApprovals: false, requestPermissionsTool: false,
  };
  const item = { type: "injectedContext" as const, id: "empty-policy", title: "", preview: "",
    sections: [{ label: "Permissions", text: "  original\r\n", structured }],
  };
  const before = JSON.stringify(item);
  const markup = renderToStaticMarkup(<ContextInspector item={item} selectedSectionIndex={0} />);
  for (const label of ["Approval policy", "Sandbox policy", "Reviewer"]) {
    assert.ok(markup.includes(`<dt>${label}</dt><dd></dd>`));
  }
  assert.equal((markup.match(/context-status-badge disabled/g) ?? []).length, 3);
  assert.match(markup, /<dt>Writable roots<\/dt><dd>None<\/dd>/);
  assert.equal(JSON.stringify(item), before);
});

test("context inspector keeps large skill collections collapsed with accessible disclosures", () => {
  const skills = Array.from({ length: 63 }, (_, index) => ({
    name: `skill-${index + 1}`,
    description: `Description ${index + 1}`,
    path: `/skills/${index + 1}/SKILL.md`,
    scope: "system",
  }));
  const markup = renderToStaticMarkup(
    <ContextInspector
      item={{
        type: "injectedContext",
        id: "skills-63",
        kind: "initialization",
        injectionReason: "initialization",
        title: "Untrusted title",
        preview: "",
        sections: [
          {
            id: "skills",
            label: "Skills",
            text: "exact skills",
            structured: {
              type: "skills",
              skills,
              rootAliases: [],
              totalCount: 63,
              omittedCount: 0,
              truncatedDescriptionChars: 0,
              truncatedDescriptionCount: 0,
            },
          },
        ],
      }}
      selectedSectionIndex={0}
    />,
  );

  assert.doesNotMatch(markup, /Current Context/);
  assert.equal((markup.match(/aria-expanded="false"/g) ?? []).length, 63);
  assert.equal((markup.match(/aria-controls=/g) ?? []).length, 63);
  assert.doesNotMatch(markup, /aria-label="Collapse all"/);
  assert.doesNotMatch(markup, /Expand all/);
  assert.match(markup, />Structured</);
  assert.match(markup, />Exact</);
  // Structured views have no copy buttons; only the Exact text view keeps one.
  assert.doesNotMatch(markup, /aria-label="Copy section"/);
  assert.doesNotMatch(markup, /aria-label="Copy structured values"/);
  assert.equal((markup.match(/aria-label="Copy exact text"/g) ?? []).length, 1);
});

test("context inspector distinguishes malformed structured data from typed empty", () => {
  const malformed = renderToStaticMarkup(
    <ContextInspector
      item={{
        type: "injectedContext",
        id: "malformed",
        title: "Legacy",
        preview: "",
        sections: [
          {
            label: "Skills",
            text: "exact malformed payload",
            structured: {
              type: "skills",
              skills: [{ name: "missing required fields" }],
              rootAliases: [],
              totalCount: 1,
              omittedCount: 0,
              truncatedDescriptionChars: 0,
              truncatedDescriptionCount: 0,
            } as never,
          },
        ],
      }}
      selectedSectionIndex={0}
    />,
  );
  const typedEmpty = renderToStaticMarkup(
    <ContextInspector
      item={{
        type: "injectedContext",
        id: "typed-empty",
        title: "Context",
        preview: "",
        sections: [
          {
            label: "Workflows",
            text: "exact empty workflows",
            structured: { type: "workflows", workflows: [], omittedCount: 0 },
          },
        ],
      }}
      selectedSectionIndex={0}
    />,
  );

  assert.doesNotMatch(malformed, /typed representation is malformed/i);
  assert.match(malformed, /context-inspector-tag/);
  assert.match(malformed, /exact malformed payload/);
  assert.equal((malformed.match(/context-inspector-tag/g) ?? []).length, 1);
  assert.doesNotMatch(malformed, /context-inspector-mode-switch/);
  assert.doesNotMatch(malformed, /disabled=""/);
  assert.match(typedEmpty, /No workflows captured/);
  assert.doesNotMatch(typedEmpty, /Structured view unavailable/);
});
const {
  WORKSPACE_OBJECT_DRAG_TYPE,
  hasWorkspaceObjectDragData,
  readWorkspaceObjectDragData,
  writeWorkspaceObjectDragData,
} = await import("../lib/workspaceObjectDrag");

const SOURCE_PATHS = {
  agentTree: "./AgentTree.tsx",
  app: "../App.tsx",
  browserPanel: "./BrowserPanel.tsx",
  filePreviewController: "./useFilePreviewController.ts",
  filePreviewEditController: "./useFilePreviewEditController.ts",
  filePreviewDefinitionController: "./useFilePreviewDefinitionController.ts",
  fileTreeController: "./useFileTreeController.ts",
  panelResizeController: "./usePanelResizeController.ts",
  panels: "./Panels.tsx",
  rightPanel: "./RightPanel.tsx",
  styles: "../styles.css",
  terminalPanel: "./TerminalPanel.tsx",
  gitDiffPreviewController: "./useGitDiffPreviewController.ts",
  gitSnapshotController: "./useGitSnapshotController.ts",
} as const;

type SourceName = keyof typeof SOURCE_PATHS;
type SourceMap<T extends SourceName> = { [K in T as `${K}Source`]: string };

function readSource<T extends SourceName>(name: T): string {
  return readFileSync(new URL(SOURCE_PATHS[name], import.meta.url), "utf8");
}

// Raw source text, for the helpers that transpile/parse real TypeScript
// (loadProductionBindings needs intact newlines so `//` comments stay comments).
function readRawSource<T extends SourceName>(name: T): string {
  return readFileSync(new URL(SOURCE_PATHS[name], import.meta.url), "utf8");
}

// Whitespace-normalized view of source text: every run of whitespace becomes a
// single space. The wiring assertions below pin call order, props and guards,
// not line breaks or indentation, so matching through this view keeps them
// stable under reformatting. (The raw text stays available for the TS-parsing
// production-binding helpers, which need real newlines for `//` comments.)
function normalizeSourceWhitespace(source: string): string {
  return source.replace(/\s+/g, " ");
}

function patternText(pattern: RegExp): string {
  return normalizeSourceWhitespace(pattern.source);
}

// Matches a pattern's source against whitespace-normalized text: a literal
// `\s*`/`\s+`/`\s` in the pattern collapses to the single-space separator, and
// `[\s\S]` (any char across lines) stays a wildcard.
function normalizedPattern(pattern: RegExp): RegExp {
  const source = pattern.source
    .replace(/\[\\s\\S\]/g, "\u0000")
    .replace(/\\s\*|\\s\+|\\s/g, " ")
    .replace(/\u0000/g, "[\\s\\S]");
  return new RegExp(source, pattern.flags);
}

function readSources<T extends SourceName>(names: readonly T[]): SourceMap<T> {
  // Normalized whitespace: assertions below pin wiring (call order, props,
  // guards), not line breaks or indentation.
  return Object.fromEntries(
    names.map((name) => [`${name}Source`, normalizeSourceWhitespace(readSource(name))]),
  ) as SourceMap<T>;
}

function sourceSlice(source: string, start: string, end: string): string {
  const normalized = normalizeSourceWhitespace(source);
  const startIndex = normalized.indexOf(normalizeSourceWhitespace(start));
  assert.notEqual(startIndex, -1, `sourceSlice start not found: ${start}`);
  const endIndex = normalized.indexOf(normalizeSourceWhitespace(end), startIndex);
  assert.notEqual(endIndex, -1, `sourceSlice end not found: ${end}`);
  return normalized.slice(startIndex, endIndex);
}

function assertMatches(source: string, patterns: RegExp[]): void {
  const normalized = normalizeSourceWhitespace(source);
  for (const pattern of patterns) {
    assert.match(
      normalized,
      normalizedPattern(pattern),
      `Expected source to match ${pattern}`,
    );
  }
}

function assertDoesNotMatchAny(source: string, patterns: RegExp[]): void {
  const normalized = normalizeSourceWhitespace(source);
  for (const pattern of patterns) {
    assert.doesNotMatch(
      normalized,
      normalizedPattern(pattern),
      `Expected source not to match ${pattern}`,
    );
  }
}

test("right panel caches only time-independent prop projections", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));

  const memoCalls = namedCalls(rightPanel, "useMemo");
  assert.equal(hasIdentifier(rightPanel, "buildTodoStats"), false);

  const analysisMemo = memoCalls.find((call) =>
    call.arguments[0]?.getText().includes("buildThreadAnalysis("),
  );
  assert.ok(analysisMemo, "threadAnalysis is memoized");
  const analysisCall = namedCalls(analysisMemo!.arguments[0]!, "buildThreadAnalysis")[0];
  assert.ok(analysisCall, "threadAnalysis calls buildThreadAnalysis");
  const analysisArgs = analysisCall!.arguments.map((argument) => argument.getText());
  for (const expected of ["thread", "availableSkillCount", "modelContextWindowOverride"]) {
    assert.ok(analysisArgs.includes(expected), `buildThreadAnalysis receives ${expected}`);
  }

  // Workflows are retired: the panel no longer builds a workflow view model.
  assert.equal(hasIdentifier(rightPanel, "buildWorkflowPanelViewModel"), false);

});

function cssBlock(
  stylesSource: string,
  selector: string,
  nextSelector: string,
): string {
  return sourceSlice(stylesSource, selector, nextSelector);
}

function makeThread(
  items: Thread["turns"][number]["items"],
  lifecycleStatus: ThreadLifecycleStatus = {
    type: "final",
    result: { type: "completed" },
  },
): Thread {
  return {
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
    lifecycleStatus,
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
        items,
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 1,
        durationMs: 0,
      },
    ],
  };
}

function createInactiveGitDiff() {
  return {
    available: false,
    root: null,
    path: null,
    originalPath: null,
    staged: false,
    status: null,
    language: "text",
    oldLabel: null,
    newLabel: null,
    oldContent: "",
    newContent: "",
    unifiedDiff: "",
    error: null,
    binary: false,
  };
}

function renderWithElectronGitDiffBridge(node: React.ReactNode): string {
  const globalWithWindow = globalThis as typeof globalThis & {
    window?: Window;
  };
  const originalDescriptor = Object.getOwnPropertyDescriptor(
    globalWithWindow,
    "window",
  );
  const originalWindow = globalWithWindow.window;
  Object.defineProperty(globalWithWindow, "window", {
    configurable: true,
    value: {
      ...originalWindow,
      codexDesktop: {
        ...originalWindow?.codexDesktop,
        readGitCommitFileDiff: async () => createInactiveGitDiff(),
        readGitFileDiff: async () => createInactiveGitDiff(),
      },
    },
  });

  try {
    return renderToStaticMarkup(node);
  } finally {
    if (originalDescriptor) {
      Object.defineProperty(globalWithWindow, "window", originalDescriptor);
    } else {
      Reflect.deleteProperty(globalWithWindow, "window");
    }
  }
}

function renderRightPanel(
  thread: Thread | null,
  activeView: RightPanelView = "skills",
  options?: {
    filePanelView?: FilePanelView;
    fileTreeEntriesByPath?: Record<string, FileTreeEntry[]>;
    fileTreeErrorsByPath?: Record<string, string>;
    fileTreeLoadingPath?: string | null;
    expandedTreeDirectories?: string[];
    isCollapsed?: boolean;
    collapseLocked?: boolean;
    modelContextWindowOverride?: number | null;
    preview?: FilePreview | null;
    previewError?: string | null;
    previewLoading?: boolean;
    workspaceTabsEnabled?: boolean;
    webRuntime?: boolean;
    cloudThreadIds?: ReadonlySet<string>;
    contextInspectorItem?: React.ComponentProps<
      typeof RightPanel
    >["contextInspectorItem"];
  },
) {
  if (
    activeView === "preview" &&
    options?.filePanelView !== "tree" &&
    (options?.preview || options?.previewError || options?.previewLoading)
  ) {
    return renderToStaticMarkup(
      <FilePreviewPanel
        expandedTreeDirectories={options?.expandedTreeDirectories ?? []}
        filePanelView="preview"
        fileTreeEntriesByPath={options?.fileTreeEntriesByPath ?? {}}
        fileTreeErrorsByPath={options?.fileTreeErrorsByPath ?? {}}
        fileTreeLoadingPath={options?.fileTreeLoadingPath ?? null}
        gitDiffPreview={null}
        gitDiffPreviewError={null}
        gitDiffPreviewLoading={false}
        onNavigateToSymbol={() => {}}
        onOpenPreviewExternally={() => {}}
        onOpenPreviewInBrowser={() => {}}
        onOpenTreeFile={() => {}}
        onPreviewUpdated={() => {}}
        onToggleTreeDirectory={() => {}}
        preview={options?.preview ?? null}
        previewError={options?.previewError ?? null}
        previewLoading={options?.previewLoading ?? false}
        previewRootId="root-1"
        thread={thread}
      />,
    );
  }
  return renderWithElectronGitDiffBridge(
    <RightPanel
      activeView={activeView}
      availableSkillCount={0}
      workspaceTabsEnabled={options?.workspaceTabsEnabled ?? false}
      isCollapsed={options?.isCollapsed ?? false}
      collapseLocked={options?.collapseLocked ?? false}
      expandedTreeDirectories={options?.expandedTreeDirectories ?? []}
      fileTreeEntriesByPath={options?.fileTreeEntriesByPath ?? {}}
      fileTreeErrorsByPath={options?.fileTreeErrorsByPath ?? {}}
      fileTreeLoadingPath={options?.fileTreeLoadingPath ?? null}
      onNavigateToSymbol={() => {}}
      onOpenPreviewExternally={() => {}}
      onOpenPreviewInBrowser={() => {}}
      onOpenTreeFile={() => {}}
      onPreviewUpdated={() => {}}
      previewRootId="root-1"
      onSetActiveView={() => {}}
      onSetCollapsed={() => {}}
      onSetFilePanelView={() => {}}
      onToggleTreeDirectory={() => {}}
      onCancelGoal={() => {}}
      onPauseGoal={() => {}}
      onResumeGoal={() => {}}
      goal={null}
      goalAction={null}
      goalActionError={null}
      preview={options?.preview ?? null}
      previewError={options?.previewError ?? null}
      previewLoading={options?.previewLoading ?? false}
      thread={thread}
      modelContextWindowOverride={options?.modelContextWindowOverride}
      contextInspectorItem={options?.contextInspectorItem}
      contextInspectorRequestedItemId={
        options?.contextInspectorItem?.id ?? null
      }
      onSelectContextInspectorSection={() => {}}
      webRuntime={options?.webRuntime ?? false}
      cloudThreadIds={options?.cloudThreadIds}
    />,
  );
}

function renderPreviewPanel(options?: Parameters<typeof renderRightPanel>[2]) {
  return renderRightPanel(makeThread([]), "preview", options);
}

function makePreview(overrides: Partial<FilePreview> = {}): FilePreview {
  return {
    path: "/tmp/README.md",
    displayPath: "README.md",
    content: "",
    language: "markdown",
    line: null,
    column: null,
    lsp: {
      enabled: false,
      languageId: null,
      lspStatus: {
        phase: "plain",
        detail: null,
      },
      serverLabel: null,
      workspaceRoot: null,
      reason: null,
    },
    image: null,
    pdf: null,
    ...overrides,
  };
}

function makeTypescriptPreview(
  overrides: Partial<FilePreview> = {},
): FilePreview {
  return makePreview({
    path: "/tmp/src/App.tsx",
    displayPath: "src/App.tsx",
    content: "export const value = 1;",
    language: "typescript",
    ...overrides,
  });
}

function makeDefinitionPreview(
  overrides: Partial<FilePreview> = {},
): FilePreview {
  return makeTypescriptPreview({
    lsp: {
      enabled: true,
      languageId: "typescript",
      lspStatus: {
        phase: "ready",
        detail: null,
      },
      serverLabel: "TypeScript",
      workspaceRoot: "/tmp",
      reason: null,
    },
    ...overrides,
  });
}

function makeMarkdownPreview(
  overrides: Partial<FilePreview> = {},
): FilePreview {
  return makePreview({
    path: "/tmp/README.md",
    displayPath: "README.md",
    content: "# Title",
    language: "markdown",
    ...overrides,
  });
}

function makeImagePreview(overrides: Partial<FilePreview> = {}): FilePreview {
  return makePreview({
    path: "/tmp/diagram.png",
    displayPath: "diagram.png",
    content: "",
    language: "plaintext",
    image: {
      path: "/tmp/diagram.png",
      mimeType: "image/png",
      name: "diagram.png",
      byteSize: 2048,
    },
    ...overrides,
  });
}

function makePdfPreview(overrides: Partial<FilePreview> = {}): FilePreview {
  return makePreview({
    path: "/tmp/spec.pdf",
    displayPath: "spec.pdf",
    content: "",
    language: "pdf",
    pdf: {
      path: "/tmp/spec.pdf",
      mimeType: "application/pdf",
      name: "spec.pdf",
      byteSize: 512,
      url: "morpheus-file-preview://pdf/token-1/spec.pdf",
    },
    ...overrides,
  });
}

function previewHeaderControlsVisible(
  options: Partial<
    Parameters<typeof filePreviewHeaderEditControlsVisible>[0]
  > = {},
) {
  return filePreviewHeaderEditControlsVisible({
    filePanelView: "preview",
    preview: makeMarkdownPreview(),
    previewError: null,
    previewLoading: false,
    ...options,
  });
}

function previewOpenInBrowserVisible(
  options: Partial<
    Parameters<typeof filePreviewOpenInBrowserActionVisible>[0]
  > = {},
) {
  return filePreviewOpenInBrowserActionVisible({
    filePanelView: "preview",
    preview: null,
    previewError: null,
    previewLoading: false,
    ...options,
  });
}

function makeGitCommit(
  graph: string,
  hash: string,
  parents: string[] = ["parent"],
  subject = hash,
) {
  return {
    type: "commit" as const,
    graph,
    hash,
    shortHash: hash.slice(0, 7),
    parents,
    refs: [],
    subject,
    author: "Author",
    relativeTime: "now",
  };
}

type GitDiffPreview = React.ComponentProps<typeof GitDiffPreviewPanel>["diff"];

function makeGitDiffPreview(
  overrides: Partial<GitDiffPreview> = {},
): GitDiffPreview {
  return {
    available: true,
    root: "/repo",
    path: "src/App.tsx",
    originalPath: null,
    staged: false,
    status: "M",
    language: "typescript",
    oldLabel: "Index",
    newLabel: "Working tree",
    oldContent: "",
    newContent: "",
    unifiedDiff: "",
    error: null,
    binary: false,
    ...overrides,
  };
}

function renderGitDiffPreview(diff: GitDiffPreview) {
  return renderToStaticMarkup(
    <GitDiffPreviewPanel diff={diff} error={null} loading={false} />,
  );
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, reject, resolve };
}

function flushPromiseChain() {
  return new Promise<void>((resolve) => setImmediate(resolve));
}

function createFilePreviewEditHarness({
  onPreviewUpdated,
}: {
  onPreviewUpdated?: (preview: FilePreview, rootId: string | null) => void;
} = {}) {
  const writes: Array<{
    path: string;
    content: string;
    pending: ReturnType<typeof deferred<void>>;
  }> = [];
  const published: FilePreviewEditState[] = [];
  const updates: Array<{ preview: FilePreview; rootId: string | null }> = [];
  const lifecycle = createFilePreviewEditLifecycle({
    writeLocalFile: (path, content) => {
      const pending = deferred<void>();
      writes.push({ path, content, pending });
      return pending.promise.then(
        () =>
          ({
            ok: true,
            path,
            byteSize: new TextEncoder().encode(content).byteLength,
          }) satisfies {
            ok: true;
            path: string;
            byteSize: number;
          },
      );
    },
  });

  function configure(
    preview: FilePreview | null,
    rootId: string | null = "root-1",
    editable = true,
  ) {
    lifecycle.configure(
      {
        editable,
        onPreviewUpdated: (updatedPreview, updatedRootId) => {
          updates.push({
            preview: updatedPreview,
            rootId: updatedRootId,
          });
          onPreviewUpdated?.(updatedPreview, updatedRootId);
        },
        preview,
        previewRootId: rootId,
      },
      (state) => published.push(state),
    );
  }

  return {
    configure,
    latest: () => published.at(-1)!,
    lifecycle,
    published,
    updates,
    writes,
  };
}

function createDefinitionEditor({
  word = { startColumn: 4, endColumn: 9 },
}: {
  word?: { startColumn: number; endColumn: number } | null;
} = {}) {
  const classes = new Set<string>();
  const decorationSets: unknown[][] = [];
  const disposals = {
    editorDispose: 0,
    mouseDown: 0,
    mouseLeave: 0,
    mouseMove: 0,
  };
  const handlers: {
    editorDispose?: () => void;
    mouseDown?: (event: any) => void;
    mouseLeave?: () => void;
    mouseMove?: (event: any) => void;
  } = {};
  const positions: unknown[] = [];
  const revealed: unknown[] = [];
  const decorations = {
    clear() {
      decorationSets.push([]);
    },
    set(next: unknown[]) {
      decorationSets.push(next);
    },
  };
  const editor = {
    createDecorationsCollection() {
      return decorations;
    },
    getDomNode() {
      return {
        classList: {
          add(name: string) {
            classes.add(name);
          },
          remove(name: string) {
            classes.delete(name);
          },
        },
      };
    },
    getModel() {
      return {
        getWordAtPosition() {
          return word;
        },
      };
    },
    onMouseDown(handler: (event: any) => void) {
      handlers.mouseDown = handler;
      return {
        dispose() {
          disposals.mouseDown += 1;
        },
      };
    },
    onDidDispose(handler: () => void) {
      handlers.editorDispose = handler;
      return {
        dispose() {
          disposals.editorDispose += 1;
        },
      };
    },
    onMouseLeave(handler: () => void) {
      handlers.mouseLeave = handler;
      return {
        dispose() {
          disposals.mouseLeave += 1;
        },
      };
    },
    onMouseMove(handler: (event: any) => void) {
      handlers.mouseMove = handler;
      return {
        dispose() {
          disposals.mouseMove += 1;
        },
      };
    },
    revealPositionInCenter(position: unknown) {
      revealed.push(position);
    },
    setPosition(position: unknown) {
      positions.push(position);
    },
  };
  return {
    classes,
    decorationSets,
    decorations,
    disposals,
    editor,
    handlers,
    positions,
    revealed,
  };
}

function definitionMouseEvent({
  button = 0,
  ctrlKey = false,
  metaKey = true,
  position = { lineNumber: 3, column: 12 },
}: {
  button?: number;
  ctrlKey?: boolean;
  metaKey?: boolean;
  position?: { lineNumber: number; column: number } | null;
} = {}) {
  const calls = {
    browserPreventDefault: 0,
    browserStopPropagation: 0,
    preventDefault: 0,
    stopPropagation: 0,
  };
  return {
    calls,
    event: {
      event: {
        browserEvent: {
          button,
          ctrlKey,
          metaKey,
          preventDefault() {
            calls.browserPreventDefault += 1;
          },
          stopPropagation() {
            calls.browserStopPropagation += 1;
          },
        },
        preventDefault() {
          calls.preventDefault += 1;
        },
        stopPropagation() {
          calls.stopPropagation += 1;
        },
      },
      target: { position },
    },
  };
}

function createFilePreviewDefinitionHarness() {
  type DefinitionResponse = Awaited<
    ReturnType<Window["codexDesktop"]["lspDefinition"]>
  >;
  const requests: Array<{
    payload: Parameters<Window["codexDesktop"]["lspDefinition"]>[0];
    pending: ReturnType<typeof deferred<DefinitionResponse>>;
  }> = [];
  const errors: Array<{ message: string; error: unknown }> = [];
  const lifecycle = createFilePreviewDefinitionLifecycle({
    lspDefinition: (payload) => {
      const pending = deferred<DefinitionResponse>();
      requests.push({ payload, pending });
      return pending.promise;
    },
    logError: (message, error) => errors.push({ message, error }),
  });
  return { errors, lifecycle, requests };
}

function createGitDiffPreviewHarness() {
  type FileDiff = Awaited<
    ReturnType<Window["codexDesktop"]["readGitFileDiff"]>
  >;
  type CommitDiff = Awaited<
    ReturnType<Window["codexDesktop"]["readGitCommitFileDiff"]>
  >;
  const fileRequests: Array<{
    cwd: string;
    options: Parameters<Window["codexDesktop"]["readGitFileDiff"]>[1];
    pending: ReturnType<typeof deferred<FileDiff>>;
  }> = [];
  const commitRequests: Array<{
    cwd: string;
    options: Parameters<Window["codexDesktop"]["readGitCommitFileDiff"]>[1];
    pending: ReturnType<typeof deferred<CommitDiff>>;
  }> = [];
  const published: GitDiffPreviewState[] = [];
  const routes: string[] = [];
  const lifecycle = createGitDiffPreviewLifecycle({
    readGitFileDiff: async (cwd, options) => {
      const pending = deferred<FileDiff>();
      fileRequests.push({ cwd, options, pending });
      return pending.promise;
    },
    readGitCommitFileDiff: async (cwd, options) => {
      const pending = deferred<CommitDiff>();
      commitRequests.push({ cwd, options, pending });
      return pending.promise;
    },
  });

  function configure({
    cwd = "/repo",
    previewIdentity = "root:/repo/src/App.tsx:1:1",
    workspaceTabsEnabled = false,
  }: {
    cwd?: string | null;
    previewIdentity?: string | null;
    workspaceTabsEnabled?: boolean;
  } = {}) {
    lifecycle.configure({
      cwd,
      onPublish: (state) => published.push(state),
      onRouteManagerPreview: () => routes.push("preview"),
      previewIdentity,
      workspaceTabsEnabled,
    });
  }

  return {
    commitRequests,
    configure,
    fileRequests,
    lifecycle,
    published,
    routes,
  };
}

function makeGitSnapshot(
  overrides: Partial<
    Awaited<ReturnType<Window["codexDesktop"]["readGitSnapshot"]>>
  > = {},
) {
  return {
    available: true,
    root: "/repo",
    treeRoot: "/repo",
    branch: "main",
    selectedRef: null,
    refs: [],
    graph: [],
    changes: [],
    error: null,
    ...overrides,
  };
}

function createGitSnapshotHarness() {
  type Snapshot = Awaited<
    ReturnType<Window["codexDesktop"]["readGitSnapshot"]>
  >;
  type CommitFiles = Awaited<
    ReturnType<Window["codexDesktop"]["readGitCommitFiles"]>
  >;
  const snapshotRequests: Array<{
    cwd: string;
    options: Parameters<Window["codexDesktop"]["readGitSnapshot"]>[1];
    pending: ReturnType<typeof deferred<Snapshot>>;
  }> = [];
  const commitFileRequests: Array<{
    cwd: string;
    hash: string;
    pending: ReturnType<typeof deferred<CommitFiles>>;
  }> = [];
  const published: GitSnapshotControllerState[] = [];
  const lifecycle = createGitSnapshotLifecycle({
    readGitSnapshot: (cwd, options) => {
      const pending = deferred<Snapshot>();
      snapshotRequests.push({ cwd, options, pending });
      return pending.promise;
    },
    readGitCommitFiles: (cwd, hash) => {
      const pending = deferred<CommitFiles>();
      commitFileRequests.push({ cwd, hash, pending });
      return pending.promise;
    },
  });
  lifecycle.configure({
    onPublish: (state) => published.push(state),
  });

  return {
    commitFileRequests,
    latest: () => published.at(-1)!,
    lifecycle,
    published,
    snapshotRequests,
    synchronize(cwd: string | null, selectedRef: string | null) {
      lifecycle.fenceRequests();
      lifecycle.synchronizeIdentity(cwd, selectedRef);
    },
  };
}

function makeScheduleAgendaGroups() {
  return [
    {
      dateKey: "2026-07-13",
      dateLabel: "Today",
      items: [
        {
          id: "schedule-1:2026-07-13T09:00:00.000Z",
          subscriptionId: "schedule-1",
          label: "standup ping",
          rule: "Every 6 hours",
          startsAt: "2026-07-13T09:00:00.000Z",
          timeLabel: "09:00",
        },
      ],
    },
    {
      dateKey: "2026-07-14",
      dateLabel: "Tomorrow",
      items: [
        {
          id: "schedule-2:2026-07-14T10:00:00.000Z",
          subscriptionId: "schedule-2",
          label: "daily digest",
          rule: "Daily 10:00 UTC",
          startsAt: "2026-07-14T10:00:00.000Z",
          timeLabel: "10:00",
        },
      ],
    },
  ];
}

function renderScheduleAgendaLayout(collapsed: boolean) {
  return renderToStaticMarkup(
    <ScheduleAgendaLayout
      groups={makeScheduleAgendaGroups()}
      collapsed={collapsed}
      onToggleCollapsed={() => {}}
    />,
  );
}

test("resolves markdown preview relative links from the current file directory", () => {
  assert.equal(
    resolveMarkdownPreviewLocalFileTarget("/tmp/docs/README.md", "./"),
    "/tmp/docs",
  );
  assert.equal(
    resolveMarkdownPreviewLocalFileTarget(
      "C:\\repo\\docs\\README.markdown",
      ".\\",
    ),
    "C:\\repo\\docs",
  );
  assert.equal(
    resolveMarkdownPreviewLocalFileTarget("/tmp/docs/README.md", "./other.md"),
    "/tmp/docs/other.md",
  );
  assert.equal(
    resolveMarkdownPreviewLocalFileTarget(
      "/tmp/docs/guides/README.md",
      "../other.md",
    ),
    "/tmp/docs/other.md",
  );
  assert.equal(
    resolveMarkdownPreviewLocalFileTarget(
      "C:\\repo\\docs\\README.markdown",
      ".\\other.md",
    ),
    "C:\\repo\\docs\\other.md",
  );
  assert.equal(
    resolveMarkdownPreviewLocalFileTarget(
      "/tmp/docs/README.md",
      "/tmp/other.md",
    ),
    "/tmp/other.md",
  );
  assert.equal(
    resolveMarkdownPreviewLocalFileTarget(
      "/tmp/docs/README.md",
      "file:///tmp/other.md",
    ),
    "file:///tmp/other.md",
  );
  assert.equal(
    resolveMarkdownPreviewLocalFileTarget("/tmp/docs/README.md", "~/other.md"),
    "~/other.md",
  );
});

test("renders thread analysis title and monitor empty states", () => {
  const markup = renderRightPanel(null);

  assert.match(markup, /<h2 class="ta__title">Thread Analysis<\/h2>/);
  assert.match(markup, /class="ta__meta"/);
  assert.doesNotMatch(markup, /analysis-section-title/);
  assert.match(markup, /class="ta__sec ta__sec-context"/);
  assert.match(
    markup,
    /<div class="ta__mon-group-title"><span class="ta__mon-dot command" aria-hidden="true"><\/span><span>Live Commands<\/span><\/div><p class="ta__empty">No live commands\.<\/p>/,
  );
  assert.match(
    markup,
    /<div class="ta__mon-group-title"><span class="ta__mon-dot schedule" aria-hidden="true"><\/span><span>Schedules<\/span><\/div><p class="ta__empty">No scheduled listeners\.<\/p>/,
  );
  assert.match(markup, /No live commands\./);
  assert.match(markup, /No scheduled listeners\./);
});

// 3a64fed58e (11-19) made the server-reported tokenUsage.modelContextWindow
// take precedence and the picker override a fallback, superseding the earlier
// 03a6ecff6b "show full model context window" behavior.
test("server-reported context window takes precedence over the picker override", () => {
  const thread = makeThread([]);
  thread.tokenUsage = {
    total: {
      totalTokens: 20_000,
      inputTokens: 18_000,
      cachedInputTokens: 0,
      outputTokens: 2_000,
      reasoningOutputTokens: 0,
    },
    last: {
      totalTokens: 20_000,
      inputTokens: 18_000,
      cachedInputTokens: 0,
      outputTokens: 2_000,
      reasoningOutputTokens: 0,
    },
    modelContextWindow: 258_400,
  };

  const markup = renderRightPanel(thread, "skills", {
    modelContextWindowOverride: 272_000,
  });

  assert.match(markup, /20K \/ 258\.4K/);
  assert.doesNotMatch(markup, /272K/);
});

test("right panel keeps file terminal and browser entry points by default", () => {
  const markup = renderRightPanel(makeThread([]), "skills", {
    preview: makePreview(),
    workspaceTabsEnabled: true,
  });

  assert.match(markup, /aria-label="File Preview"/);
  assert.match(markup, /aria-label="Terminal"/);
  assert.match(markup, /aria-label="Browser"/);
  assert.match(markup, /aria-label="Thread Analysis"/);
  assert.match(markup, /aria-label="Git Changes"/);
  // Workflow is retired from the UI; its rail entry is gone.
  assert.doesNotMatch(markup, /aria-label="Workflow"/);
  assert.doesNotMatch(markup, /aria-label="Search"/);
  assert.doesNotMatch(markup, /aria-label="Artifacts"/);
});

test("the removed project task board no longer renders a rail button", () => {
  const markup = renderRightPanel(makeThread([]), "skills", {
    preview: makePreview(),
    workspaceTabsEnabled: true,
  });
  // The standalone board view and its rail entry were deleted; the task list
  // now lives only inside Thread analysis.
  assert.doesNotMatch(markup, /aria-label="Project task board"/);
  assert.doesNotMatch(markup, /project-task-board/);
  // Exactly the remaining rail views: Thread Analysis, Init, File Preview,
  // Git Changes, Browser, Terminal (6 buttons; Workflow retired).
  const railButtons = markup.match(/class="panel-rail-button[^"]*"/g) ?? [];
  assert.equal(railButtons.length, 6);
});

test("renders browser panel and rail button", () => {
  const markup = renderRightPanel(makeThread([]), "browser");

  assert.match(markup, /aria-label="Browser"/);
  assert.match(markup, /aria-label="Browser tabs"/);
  assert.match(markup, /New tab/);
  assert.match(markup, /browser-new-tab-button/);
  assert.match(markup, /browser-new-tab-button workspace-tab-add-button/);
  assert.match(markup, /aria-label="New browser tab"/);
  assert.doesNotMatch(markup, /Browser URL/);
  assert.doesNotMatch(markup, /class="browser-go-button" disabled=""/);
  assert.match(markup, /Open a page in the right panel/);
});

test("BrowserPanel manager selection ignores workspace-owned tabs", () => {
  const tabs = [
    {
      id: "browser-a",
      title: "A",
      url: "https://detached.example",
      loading: false,
      canGoBack: false,
      canGoForward: false,
      error: null,
    },
    {
      id: "browser-b",
      title: "B",
      url: "https://visible.example",
      loading: false,
      canGoBack: true,
      canGoForward: false,
      error: null,
    },
  ];

  const onlyDetached = resolveBrowserPanelTabSelection({
    tabs: [tabs[0]],
    activeTabId: "browser-a",
    isManagerVariant: true,
    detachedBrowserTabIds: ["browser-a"],
  });
  assert.equal(onlyDetached.activeTab, null);
  assert.deepEqual(onlyDetached.renderedTabs, []);
  assert.equal(onlyDetached.managerActiveTabDetached, true);

  const withVisibleFallback = resolveBrowserPanelTabSelection({
    tabs,
    activeTabId: "browser-a",
    isManagerVariant: true,
    detachedBrowserTabIds: ["browser-a"],
  });
  assert.equal(withVisibleFallback.activeTab?.id, "browser-b");
  assert.deepEqual(
    withVisibleFallback.renderedTabs.map((tab) => tab.id),
    ["browser-b"],
  );

  const withLocalManagerSelection = resolveBrowserPanelTabSelection({
    tabs: [
      ...tabs,
      {
        id: "browser-c",
        title: "C",
        url: "https://new-right-owned.example",
        loading: false,
        canGoBack: false,
        canGoForward: false,
        error: null,
      },
    ],
    activeTabId: "browser-a",
    managerSelectedBrowserTabId: "browser-c",
    isManagerVariant: true,
    detachedBrowserTabIds: ["browser-a"],
  });
  assert.equal(withLocalManagerSelection.activeTab?.id, "browser-c");
});

test("BrowserPanel manager shows only the selected thread's tabs", () => {
  const tabs = [
    {
      id: "browser-a1",
      threadId: "thread-a",
      title: "A1",
      url: "https://a1.example",
      loading: false,
      canGoBack: false,
      canGoForward: false,
      error: null,
    },
    {
      id: "browser-b1",
      threadId: "thread-b",
      title: "B1",
      url: "https://b1.example",
      loading: false,
      canGoBack: false,
      canGoForward: false,
      error: null,
    },
    {
      id: "browser-a2",
      threadId: "thread-a",
      title: "A2",
      url: "https://a2.example",
      loading: false,
      canGoBack: false,
      canGoForward: false,
      error: null,
    },
    {
      id: "browser-none",
      threadId: null,
      title: "No thread",
      url: "https://none.example",
      loading: false,
      canGoBack: false,
      canGoForward: false,
      error: null,
    },
  ];

  const forA = resolveBrowserPanelTabSelection({
    tabs,
    activeTabId: "browser-b1",
    isManagerVariant: true,
    threadId: "thread-a",
  });
  assert.deepEqual(forA.renderedTabs.map((tab) => tab.id), [
    "browser-a1",
    "browser-a2",
  ]);
  assert.equal(forA.activeTab?.id, "browser-a1");

  const forB = resolveBrowserPanelTabSelection({
    tabs,
    activeTabId: "browser-a1",
    isManagerVariant: true,
    threadId: "thread-b",
  });
  assert.deepEqual(forB.renderedTabs.map((tab) => tab.id), ["browser-b1"]);
  assert.equal(forB.activeTab?.id, "browser-b1");

  const forNone = resolveBrowserPanelTabSelection({
    tabs,
    activeTabId: "browser-a1",
    isManagerVariant: true,
    threadId: null,
  });
  assert.deepEqual(forNone.renderedTabs.map((tab) => tab.id), ["browser-none"]);
  assert.equal(forNone.activeTab?.id, "browser-none");

  // Detached tabs from another thread do not block this thread's own tabs.
  const withOtherThreadDetached = resolveBrowserPanelTabSelection({
    tabs,
    activeTabId: "browser-a1",
    isManagerVariant: true,
    threadId: "thread-a",
    detachedBrowserTabIds: ["browser-b1"],
  });
  assert.deepEqual(
    withOtherThreadDetached.renderedTabs.map((tab) => tab.id),
    ["browser-a1", "browser-a2"],
  );
  assert.equal(withOtherThreadDetached.activeTab?.id, "browser-a1");

  // Without an explicit thread id the legacy selection stays unfiltered.
  const legacy = resolveBrowserPanelTabSelection({
    tabs,
    activeTabId: "browser-b1",
    isManagerVariant: true,
  });
  assert.equal(legacy.renderedTabs.length, tabs.length);
});

test("BrowserPanel tab selection and normalization each read indexed tabs once", () => {
  const tabs = Array.from({ length: 100 }, (_, index) => ({
    id: `browser-${index}`,
    title: `Tab ${index}`,
    url: `https://example.com/${index}`,
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
  }));
  const countedTabs = () => {
    let indexedReads = 0;
    const value = new Proxy(tabs, {
      get(target, property, receiver) {
        if (typeof property === "string" && /^\d+$/.test(property)) {
          indexedReads += 1;
        }
        return Reflect.get(target, property, receiver);
      },
    });
    return {
      value,
      indexedReads: () => indexedReads,
    };
  };

  const selectionTabs = countedTabs();
  const selection = resolveBrowserPanelTabSelection({
    tabs: selectionTabs.value,
    activeTabId: "browser-99",
    managerSelectedBrowserTabId: "browser-98",
    isManagerVariant: true,
    detachedBrowserTabIds: ["browser-0"],
  });
  assert.equal(selection.activeTab?.id, "browser-98");
  assert.equal(selectionTabs.indexedReads(), tabs.length);

  const normalizationTabs = countedTabs();
  const normalized = normalizeBrowserPanelState({
    url: "",
    title: "",
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
    activeTabId: "browser-99",
    tabs: normalizationTabs.value,
  });
  assert.equal(normalized.activeTabId, "browser-99");
  assert.equal(normalizationTabs.indexedReads(), tabs.length);
});

test("BrowserPanel resolves inactive workspace-created tabs without stealing manager active tab", () => {
  const managerTab = {
    id: "browser-manager",
    title: "Manager",
    url: "https://manager.example",
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
  };
  const workspaceTab = {
    id: "browser-workspace",
    title: "Workspace",
    url: null,
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
  };

  assert.equal(
    resolveCreatedWorkspaceBrowserTab(
      [managerTab, workspaceTab],
      new Set(["browser-manager"]),
    )?.id,
    "browser-workspace",
  );
  assert.equal(
    resolveCreatedWorkspaceBrowserTab(
      [managerTab, workspaceTab],
      new Set<string>(),
    )?.id,
    "browser-workspace",
  );
  assert.equal(
    resolveCreatedWorkspaceBrowserTab(
      [managerTab],
      new Set(["browser-manager"]),
    )?.id,
    "browser-manager",
  );
});

test("Morpheus UI navigation preserves the active tab and creates a new active tab", async () => {
  const calls: unknown[] = [];
  const activeTab = {
    id: "browser-tab-active",
    threadId: "thread-origin",
    url: "https://old.example/",
    title: "Old",
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
  };
  const nextState = {
    url: "morpheus-file-preview://document/opaque/docs/review.html",
    title: "Review",
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
    activeTabId: "browser-tab-new",
    tabs: [
      activeTab,
      {
        ...activeTab,
        id: "browser-tab-new",
        url: "morpheus-file-preview://document/opaque/docs/review.html",
      },
    ],
  };
  const result = await runBrowserNavigationRequest({
    browserApi: {
      createBrowserTab: async (options: unknown) => {
        calls.push(options);
        return nextState;
      },
    } as never,
    normalizedUrl: "morpheus-file-preview://document/opaque/docs/review.html",
    surfaceId: "browser-surface-manager",
    threadId: "thread-origin",
  });

  assert.equal(result, nextState);
  assert.deepEqual(calls, [
    {
      target: "morpheus-file-preview://document/opaque/docs/review.html",
      activate: true,
      surfaceId: "browser-surface-manager",
      threadId: "thread-origin",
    },
  ]);
  assert.equal(activeTab.url, "https://old.example/");
});

test("browser navigation creates exactly one targeted tab when the surface has no tab", async () => {
  const calls: unknown[] = [];
  const nextState = {
    url: "morpheus-file-preview://document/opaque/docs/review.html",
    title: "Review",
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
    activeTabId: "browser-tab-manager",
    tabs: [],
  };
  const result = await runBrowserNavigationRequest({
    browserApi: {
      createBrowserTab: async (options: unknown) => {
        calls.push(options);
        return nextState;
      },
    } as never,
    normalizedUrl: "morpheus-file-preview://document/opaque/docs/review.html",
    surfaceId: "browser-surface-manager",
    threadId: "thread-origin",
  });

  assert.equal(result, nextState);
  assert.deepEqual(calls, [
    {
      target: "morpheus-file-preview://document/opaque/docs/review.html",
      activate: true,
      surfaceId: "browser-surface-manager",
      threadId: "thread-origin",
    },
  ]);
});

test("consecutive Morpheus UI navigations create distinct tabs without URL deduplication", async () => {
  const calls: unknown[] = [];
  const browserApi = {
    createBrowserTab: async (options: unknown) => {
      calls.push(options);
      return { activeTabId: `browser-tab-${calls.length}`, tabs: [] };
    },
  } as never;

  await runBrowserNavigationRequest({
    browserApi,
    normalizedUrl: "https://example.com/review",
    surfaceId: "browser-surface-manager",
    threadId: "thread-a",
  });
  await runBrowserNavigationRequest({
    browserApi,
    normalizedUrl: "https://example.com/review",
    surfaceId: "browser-surface-manager",
    threadId: "thread-a",
  });

  assert.equal(calls.length, 2);
  assert.deepEqual(calls[0], calls[1]);
});

test("browser navigation completion ignores stale success and error while acknowledging exact tokens", async () => {
  let latestToken = 1;
  let resolveFirst!: (value: string) => void;
  let rejectSecond!: (reason: Error) => void;
  const successes: string[] = [];
  const errors: string[] = [];
  const handled: number[] = [];
  const first = completeBrowserNavigationRequest({
    requestToken: 1,
    isCurrent: (token) => latestToken === token,
    navigate: () =>
      new Promise<string>((resolve) => {
        resolveFirst = resolve;
      }),
    onSuccess: (value) => successes.push(value),
    onError: (error) => errors.push(String(error)),
    onHandled: (token) => handled.push(token),
  });
  latestToken = 2;
  const second = completeBrowserNavigationRequest({
    requestToken: 2,
    isCurrent: (token) => latestToken === token,
    navigate: () =>
      new Promise<string>((_resolve, reject) => {
        rejectSecond = reject;
      }),
    onSuccess: (value) => successes.push(value),
    onError: (error) => errors.push(String(error)),
    onHandled: (token) => handled.push(token),
  });

  resolveFirst("stale-success");
  await first;
  assert.deepEqual(successes, []);
  assert.deepEqual(errors, []);
  assert.deepEqual(handled, [1]);

  latestToken = 3;
  rejectSecond(new Error("stale-error"));
  await second;
  assert.deepEqual(successes, []);
  assert.deepEqual(errors, []);
  assert.deepEqual(handled, [1, 2]);
});

test("BrowserPanel workspace selection does not fall back after its tab closes", () => {
  const tabs = [
    {
      id: "browser-a",
      title: "A",
      url: "https://closed.example",
      loading: false,
      canGoBack: false,
      canGoForward: false,
      error: null,
    },
    {
      id: "browser-b",
      title: "B",
      url: "https://still-open.example",
      loading: false,
      canGoBack: true,
      canGoForward: false,
      error: null,
    },
  ];

  const selectedWorkspaceTab = resolveBrowserPanelTabSelection({
    tabs,
    activeTabId: "browser-b",
    activeBrowserTabId: "browser-a",
    isManagerVariant: false,
  });
  assert.equal(selectedWorkspaceTab.activeTab?.id, "browser-a");

  const closedWorkspaceTab = resolveBrowserPanelTabSelection({
    tabs: [tabs[1]],
    activeTabId: "browser-b",
    activeBrowserTabId: "browser-a",
    isManagerVariant: false,
  });
  assert.equal(closedWorkspaceTab.activeTab, null);
  assert.deepEqual(
    closedWorkspaceTab.renderedTabs.map((tab) => tab.id),
    ["browser-b"],
  );

  const blankWorkspaceBrowser = resolveBrowserPanelTabSelection({
    tabs: [tabs[1]],
    activeTabId: "browser-b",
    activeBrowserTabId: null,
    isManagerVariant: false,
  });
  assert.equal(blankWorkspaceBrowser.activeTab, null);
});

test("BrowserPanel workspace variant waits for a concrete tab without manager chrome", () => {
  const markup = renderToStaticMarkup(
    <BrowserPanel
      variant="workspace"
      active
      nativeOverlayActive={false}
      resizing={false}
      navigationRequest={null}
      activeBrowserTabId={null}
    />,
  );

  assert.match(markup, /Browser tab closed\./);
  assert.doesNotMatch(markup, /browser-toolbar-workspace/);
  assert.doesNotMatch(markup, /browser-tab-strip/);
  assert.doesNotMatch(markup, /aria-label="New browser tab"/);
  assert.doesNotMatch(markup, /browser-status-row/);
});

test("BrowserPanel workspace variant hides controls for a missing explicit tab", () => {
  const markup = renderToStaticMarkup(
    <BrowserPanel
      variant="workspace"
      active
      nativeOverlayActive={false}
      resizing={false}
      navigationRequest={null}
      activeBrowserTabId="closed-browser-tab"
    />,
  );

  assert.match(markup, /Browser tab closed\./);
  assert.doesNotMatch(markup, /browser-toolbar-workspace/);
  assert.doesNotMatch(markup, /aria-label="Workspace browser URL"/);
  assert.doesNotMatch(markup, /class="browser-go-button"/);
});

test("browser and terminal rail entries are real workspace drag sources", () => {
  const markup = renderRightPanel(makeThread([]), "skills");
  const writes: Array<[string, string]> = [];
  const dataTransfer: Pick<DataTransfer, "effectAllowed" | "setData"> = {
    effectAllowed: "none",
    setData(type: string, value: string) {
      writes.push([type, value]);
    },
  };

  assert.match(
    markup,
    /draggable="true"[^>]*aria-label="Browser"|aria-label="Browser"[^>]*draggable="true"/,
  );
  assert.match(
    markup,
    /draggable="true"[^>]*aria-label="Terminal"|aria-label="Terminal"[^>]*draggable="true"/,
  );

  writeWorkspaceObjectDragData(dataTransfer, "browser");
  assert.equal(dataTransfer.effectAllowed, "move");
  assert.equal(writes[0]?.[0], WORKSPACE_OBJECT_DRAG_TYPE);
  assert.deepEqual(JSON.parse(writes[0]?.[1] ?? "{}"), { kind: "browser" });
  assert.deepEqual(
    readWorkspaceObjectDragData({
      getData: (type: string) =>
        type === WORKSPACE_OBJECT_DRAG_TYPE ? "browser" : "",
    }),
    { kind: "browser" },
  );
  assert.equal(
    hasWorkspaceObjectDragData({
      types: [WORKSPACE_OBJECT_DRAG_TYPE],
    }),
    true,
  );
  assert.equal(
    hasWorkspaceObjectDragData({
      types: {
        length: 1,
        item: () => WORKSPACE_OBJECT_DRAG_TYPE,
        contains: () => true,
      },
    }),
    true,
  );
});

test("workspace object drag data carries concrete browser and terminal tab identity", () => {
  const writes: Array<[string, string]> = [];
  const dataTransfer: Pick<DataTransfer, "effectAllowed" | "setData"> = {
    effectAllowed: "none",
    setData(type: string, value: string) {
      writes.push([type, value]);
    },
  };

  writeWorkspaceObjectDragData(dataTransfer, {
    kind: "browser",
    browserTabId: "browser-tab-2",
    title: "Docs",
    url: "https://example.test/docs",
  });
  writeWorkspaceObjectDragData(dataTransfer, {
    kind: "terminal",
    terminalTabId: "terminal-tab-7",
    sessionId: "session-7",
    threadId: "thread-1",
    title: "pnpm build",
    cwd: "/repo",
    commandItemId: "command-1",
    command: "pnpm build",
    status: "running",
  });

  assert.deepEqual(JSON.parse(writes[0]?.[1] ?? "{}"), {
    kind: "browser",
    browserTabId: "browser-tab-2",
    title: "Docs",
    url: "https://example.test/docs",
  });
  assert.deepEqual(JSON.parse(writes[1]?.[1] ?? "{}"), {
    kind: "terminal",
    terminalTabId: "terminal-tab-7",
    sessionId: "session-7",
    threadId: "thread-1",
    title: "pnpm build",
    cwd: "/repo",
    commandItemId: "command-1",
    command: "pnpm build",
    status: "running",
  });
});

// Execute selected production bindings with a small closure, not a copied
// behavioral model. This does not simulate browser/React event dispatch.
function loadProductionBindings(
  source: string,
  names: string[],
  scope: Record<string, unknown>,
) {
  const file = ts.createSourceFile("production.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const declarations = new Map<string, string>();
  function visit(node: ts.Node) {
    if (ts.isFunctionDeclaration(node) && node.name && names.includes(node.name.text)) {
      declarations.set(node.name.text, node.getText(file));
    } else if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && names.includes(node.name.text) && node.initializer) {
      declarations.set(node.name.text, `const ${node.getText(file)};`);
    }
    ts.forEachChild(node, visit);
  }
  visit(file);
  for (const name of names) assert.ok(declarations.has(name), `production binding ${name}`);
  const compiled = ts.transpileModule([...declarations.values()].join("\n"), {
    fileName: "bindings.tsx",
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.None, jsx: ts.JsxEmit.React },
  });
  return new Function(...Object.keys(scope), `${compiled.outputText}\nreturn {${names.join(",")}};`)(
    ...Object.values(scope),
  );
}

test("raw workspace drag opens an unbound placeholder that still binds to a concrete tab", () => {
  const appSource = readRawSource("app");
  const workspaceTabsRef: { current: Array<Record<string, unknown>> } = { current: [] };
  const handlers = loadProductionBindings(appSource, [
    "browserWorkspaceTabId", "terminalWorkspaceTabId",
    "workspaceTabForBrowser", "workspaceTabForTerminal",
    "openBrowserInWorkspace", "openTerminalInWorkspace", "openRightPanelObjectInWorkspace",
    "bindWorkspaceTabPlaceholder",
    "bindWorkspaceBrowserTab", "bindWorkspaceTerminalTab",
  ], {
    workspaceTabsRef,
    selectedThreadIdRef: { current: "thread-1" },
    selectedThread: null,
    threads: [],
    storedWorkspaceTabOrderRef: { current: [] },
    upsertWorkspaceObjectTab: (tab: Record<string, unknown>) => { workspaceTabsRef.current = [tab]; },
    commitWorkspaceTabs: (tabs: Array<Record<string, unknown>>) => { workspaceTabsRef.current = tabs; },
    setActiveWorkspaceTabId: (update: (id: unknown) => unknown) => update(workspaceTabsRef.current[0]?.id),
    openCurrentFileInWorkspace: () => { workspaceTabsRef.current = [{ kind: "file" }]; },
  });
  for (const kind of ["browser", "terminal"]) {
    const payload = readWorkspaceObjectDragData({ getData: () => kind });
    handlers.openRightPanelObjectInWorkspace(payload);
    const placeholder = workspaceTabsRef.current[0];
    assert.ok(placeholder);
    const key = kind === "browser" ? "browserTabId" : "terminalTabId";
    assert.equal(placeholder[key], null, "raw kind must pass null, not an active ID descriptor");
    const concrete = { kind, [key]: `${kind}-7`, title: "Tab", cwd: "/repo" };
    if (kind === "browser") handlers.bindWorkspaceBrowserTab(placeholder.id, concrete);
    else handlers.bindWorkspaceTerminalTab(placeholder.id, concrete);
    assert.equal(workspaceTabsRef.current[0]?.[key], `${kind}-7`);
  }
  handlers.openRightPanelObjectInWorkspace(readWorkspaceObjectDragData({ getData: () => "file" }));
  assert.deepEqual(workspaceTabsRef.current, [{ kind: "file" }]);
});

test("return drag expands the target panel but only concrete IDs close and focus a workspace tab", () => {
  const appSource = readRawSource("app");
  const rightPanelSource = readRawSource("rightPanel");
  for (const kind of ["browser", "terminal"]) {
    const key = kind === "browser" ? "browserTabId" : "terminalTabId";
    for (const concrete of [false, true]) {
      const actions: unknown[] = [];
      const app = loadProductionBindings(appSource, ["handleReturnWorkspaceObjectToRightPanel"], {
        // The identity-free entry would match the old undefined comparison.
        workspaceTabsRef: { current: [
          { kind, id: "unbound" }, { kind, id: "workspace-7", [key]: `${kind}-7` },
        ] },
        closeWorkspaceTab: (id: string) => actions.push(["close", id]),
        setRightPanelView: (view: string) => actions.push(["app-view", view]),
        setIsRightPanelCollapsed: (value: boolean) => actions.push(["app-collapsed", value]),
        setRightPanelBrowserTabFocusRequest: (update: (current: null) => unknown) =>
          actions.push(["focus", update(null)]),
        setRightPanelTerminalTabFocusRequest: (update: (current: null) => unknown) =>
          actions.push(["focus", update(null)]),
      });
      const panel = loadProductionBindings(rightPanelSource, [
        "workspaceObjectKindForView", "getReturnableWorkspaceObject", "handleWorkspaceObjectReturnDrop",
      ], {
        collapseLocked: false,
        preview: null,
        readWorkspaceObjectDragData,
        onSetActiveView: (view: string) => actions.push(["panel-view", view]),
        onSetCollapsed: (value: boolean) => actions.push(["panel-collapsed", value]),
        onReturnWorkspaceObject: app.handleReturnWorkspaceObjectToRightPanel,
      });
      panel.handleWorkspaceObjectReturnDrop({
        dataTransfer: { getData: () => concrete ? JSON.stringify({ kind, [key]: `${kind}-7` }) : kind },
        preventDefault: () => {},
        stopPropagation: () => {},
      }, null);
      const expected: unknown[] = [["panel-view", kind], ["panel-collapsed", false]];
      if (concrete) expected.push(
        ["close", "workspace-7"], ["app-view", kind], ["app-collapsed", false],
        ["focus", { tabId: `${kind}-7`, token: 1 }],
      );
      assert.deepEqual(actions, expected);
    }
  }
});

test("detached workspace objects are hidden from the right panel while workspace-owned", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const browserPanel = parseSourceFile(new URL("./BrowserPanel.tsx", import.meta.url));
  const terminalPanel = parseSourceFile(new URL("./TerminalPanel.tsx", import.meta.url));

  // Detached ids come from workspace-owned tabs plus in-flight close markers,
  // never from the active tab.
  for (const [variable, kind] of [
    ["detachedWorkspaceBrowserTabIds", "browser"],
    ["detachedWorkspaceTerminalTabIds", "terminal"],
  ] as const) {
    const initializer = variableInitializer(app, variable);
    const text = compactText(initializer);
    assert.ok(text.includes("workspaceTabs"), `${variable} derives from workspaceTabs`);
    assert.ok(
      text.includes(`tab.kind==="${kind}"&&tab.${kind}TabId`),
      `${variable} filters ${kind} tabs with a concrete id`,
    );
    assert.ok(
      text.includes(`.map((tab)=>tab.${kind}TabIdasstring)`),
      `${variable} maps to the tab id`,
    );
    assert.equal(
      text.includes("activeWorkspaceTab"),
      false,
      `${variable} must not depend on the active tab`,
    );
  }
  assert.ok(
    compactText(variableInitializer(app, "detachedWorkspaceBrowserTabIds")).includes(
      "...closingWorkspaceBrowserTabIds,...closedWorkspaceBrowserTabIds",
    ),
    "browser detached ids include closing/closed markers",
  );

  assert.ok(
    namedCalls(browserPanel, "resolveBrowserPanelTabSelection").some((call) =>
      compactText(call).includes("detachedBrowserTabIds"),
    ),
    "browser selection respects detached ids",
  );
  assert.ok(
    compactText(terminalPanel).includes("state.tabs.filter((tab)=>!detachedTerminalTabIdSet.has(tab.id))"),
    "terminal tabs filter detached ids",
  );
  assert.ok(compactText(browserPanel).includes("managerNativeViewBlocked"));
  assert.ok(compactText(browserPanel).includes("browserSurfaceIdRef"));

  const previousLocale = localeStore.getSnapshot().preference;
  try {
    for (const locale of ["en", "zh-CN"] as const) {
      localeStore.setPreference(locale);
      const browserNotice = getTranslator("browser", locale)("inWorkspace");
      const terminalNotice = getTranslator("terminal", locale)("inWorkspace");
      assert.notEqual(browserNotice, "inWorkspace");
      assert.notEqual(terminalNotice, "inWorkspace");
      const browserProps = { nativeOverlayActive: false, resizing: false, navigationRequest: null };
      const detachedBrowser = renderToStaticMarkup(<BrowserPanel {...browserProps} detachedBrowserTabIds={["owned-browser"]} />);
      const localBrowser = renderToStaticMarkup(<BrowserPanel {...browserProps} />);
      const closedBrowser = renderToStaticMarkup(<BrowserPanel {...browserProps} variant="workspace" />);
      const closedNotice = getTranslator("browser", locale)("tabClosed");
      assert.notEqual(closedNotice, "tabClosed");
      assert.ok(closedBrowser.includes(closedNotice));
      assert.equal(localBrowser.includes(closedNotice), false);
      const detachedTerminal = renderToStaticMarkup(<TerminalPanel thread={null} detachedTerminalTabIds={["owned-terminal"]} />);
      const localTerminal = renderToStaticMarkup(<TerminalPanel thread={null} />);
      assert.ok(detachedBrowser.includes(browserNotice));
      assert.ok(detachedTerminal.includes(terminalNotice));
      assert.equal(localBrowser.includes(browserNotice), false);
      assert.equal(localTerminal.includes(terminalNotice), false);
    }
  } finally { localeStore.setPreference(previousLocale); }
});

test("workspace Browser and Terminal tabs can be explicitly returned to the right panel", () => {
  const {
    appSource,
    rightPanelSource,
    browserPanelSource,
    terminalPanelSource,
  } = readSources(["app", "rightPanel", "browserPanel", "terminalPanel"]);

  assert.match(
    appSource,
    /function workspaceObjectDragPayloadForTab\([\s\S]*tab\.kind === "browser" && tab\.browserTabId[\s\S]*kind: "browser"[\s\S]*browserTabId: tab\.browserTabId/,
  );
  assert.match(
    appSource,
    /function workspaceObjectDragPayloadForTab\([\s\S]*tab\.kind === "terminal" && tab\.terminalTabId[\s\S]*kind: "terminal"[\s\S]*terminalTabId: tab\.terminalTabId[\s\S]*sessionId: tab\.terminalSessionId/,
  );
  assert.match(
    appSource,
    /function handleWorkspaceTabDragStart[\s\S]*event\.dataTransfer\.setData\("text\/plain", tabId\)[\s\S]*workspaceObjectDragPayloadForTab\(tab\)[\s\S]*writeWorkspaceObjectDragData\(event\.dataTransfer, payload\)/,
  );
  assert.match(
    appSource,
    /function handleReturnWorkspaceObjectToRightPanel[\s\S]*payload\.kind === "browser"[\s\S]*item\.browserTabId === payload\.browserTabId[\s\S]*closeWorkspaceTab\(tab\.id\)[\s\S]*setRightPanelView\("browser"\)[\s\S]*setRightPanelBrowserTabFocusRequest\(\(current\) => \(\{[\s\S]*tabId: payload\.browserTabId/,
  );
  assert.match(
    appSource,
    /function handleReturnWorkspaceObjectToRightPanel[\s\S]*payload\.kind === "terminal"[\s\S]*item\.terminalTabId === payload\.terminalTabId[\s\S]*closeWorkspaceTab\(tab\.id\)[\s\S]*setRightPanelView\("terminal"\)[\s\S]*setRightPanelTerminalTabFocusRequest\(\(current\) => \(\{[\s\S]*tabId: payload\.terminalTabId/,
  );
  assert.match(
    appSource,
    /browserTabFocusRequest=\{rightPanelBrowserTabFocusRequest\}/,
  );
  assert.match(
    appSource,
    /terminalTabFocusRequest=\{rightPanelTerminalTabFocusRequest\}/,
  );
  assert.match(
    appSource,
    /setRightPanelBrowserTabFocusRequest\(\(current\) => \(\{[\s\S]*tabId: payload\.browserTabId,[\s\S]*token: \(current\?\.token \?\? 0\) \+ 1/,
  );
  assert.match(
    appSource,
    /setRightPanelTerminalTabFocusRequest\(\(current\) => \(\{[\s\S]*tabId: payload\.terminalTabId,[\s\S]*token: \(current\?\.token \?\? 0\) \+ 1/,
  );
  assert.match(
    appSource,
    /onReturnWorkspaceObject=\{handleReturnWorkspaceObjectToRightPanel\}/,
  );
  assert.match(
    rightPanelSource,
    /function getReturnableWorkspaceObject[\s\S]*view: RightPanelView \| null = null[\s\S]*payload\.kind !== "browser" && payload\.kind !== "terminal"[\s\S]*view != null && payload\.kind !== workspaceObjectKindForView\(view\)[\s\S]*return payload;/,
  );
  assert.match(
    rightPanelSource,
    /className="right-panel-content"[\s\S]*onDragOver=\{\(event\) =>[\s\S]*handleWorkspaceObjectReturnDragOver\(event\)[\s\S]*onDrop=\{\(event\) =>[\s\S]*handleWorkspaceObjectReturnDrop\(event, null\)/,
  );
  assert.match(
    rightPanelSource,
    /className=\{`panel-rail-button[\s\S]*onDragOver=\{\(event\) =>[\s\S]*handleWorkspaceObjectReturnDragOver\(event\)[\s\S]*onDrop=\{\(event\) =>[\s\S]*handleWorkspaceObjectReturnDrop\(event, item\.view\)/,
  );
  assert.match(
    browserPanelSource,
    /focusBrowserTabRequest\?: \{ tabId: string; token: number \} \| null/,
  );
  assert.match(
    browserPanelSource,
    /!renderedTabs\.some\(\(tab\) => tab\.id === focusBrowserTabRequest\.tabId\)[\s\S]*return;[\s\S]*focusBrowserTabRequest\.tabId === state\.activeTabId[\s\S]*lastBrowserTabFocusRequestTokenRef\.current = focusBrowserTabRequest\.token;[\s\S]*currentBrowserPanelApi\(\)[\s\S]*lastBrowserTabFocusRequestTokenRef\.current = focusBrowserTabRequest\.token;[\s\S]*selectBrowserTab\(focusBrowserTabRequest\.tabId\)/,
  );
  assert.match(
    terminalPanelSource,
    /focusTerminalTabRequest\?: \{ tabId: string; token: number \} \| null/,
  );
  assert.match(
    terminalPanelSource,
    /!visibleTabs\.some\(\(tab\) => tab\.id === focusTerminalTabRequest\.tabId\)[\s\S]*return;[\s\S]*focusTerminalTabRequest\.tabId === state\.activeTabId[\s\S]*lastTerminalTabFocusRequestTokenRef\.current =[\s\S]*focusTerminalTabRequest\.token;[\s\S]*lastTerminalTabFocusRequestTokenRef\.current = focusTerminalTabRequest\.token;[\s\S]*\.selectTerminalTab\(focusTerminalTabRequest\.tabId, currentThreadId\)[\s\S]*requestTerminalViewportFocus\(focusTerminalTabRequest\.tabId\)/,
  );
});

test("workspace Browser and Terminal close buttons close owned instances without returning them right", () => {
  const { appSource } = readSources(["app"]);
  const closeWorkspaceTabSource = sourceSlice(
    appSource,
    "function closeWorkspaceTab(",
    "function handleWorkspaceObjectDragOver",
  );
  const closeButtonStart = appSource.indexOf('className="workspace-tab-close"');
  const closeButtonSource = appSource.slice(
    closeButtonStart,
    appSource.indexOf("</span>", closeButtonStart),
  );

  assert.match(
    closeWorkspaceTabSource,
    /options: \{[\s\S]*closeOwnedBrowserTab\?: boolean;[\s\S]*closeOwnedTerminalTab\?: boolean;[\s\S]*\} = \{\}/,
  );
  assert.match(
    closeWorkspaceTabSource,
    /options\.closeOwnedBrowserTab[\s\S]*rememberClosingWorkspaceBrowserTab\(closingTab\.browserTabId\)[\s\S]*suppressClosedWorkspaceBrowserTab\(closingTab\.browserTabId\)[\s\S]*\.closeBrowserTab\(closingTab\.browserTabId\)[\s\S]*isBrowserTabNotFoundError\(error\)[\s\S]*return;[\s\S]*releaseClosedWorkspaceBrowserTab\(closingTab\.browserTabId!\)[\s\S]*restoreWorkspaceTabAfterFailedClose\(closingTab\)[\s\S]*forgetClosingWorkspaceBrowserTab\(closingTab\.browserTabId!\)/,
  );
  assert.match(
    closeWorkspaceTabSource,
    /options\.closeOwnedTerminalTab[\s\S]*rememberClosingWorkspaceTerminalTab\(closingTab\.terminalTabId\)[\s\S]*\.closeTerminalTab\(closingTab\.terminalTabId\)[\s\S]*isTerminalTabNotFoundError\(error\)[\s\S]*restoreWorkspaceTabAfterFailedClose\(closingTab\)[\s\S]*forgetClosingWorkspaceTerminalTab\(closingTab\.terminalTabId!\)/,
  );
  assert.match(
    closeButtonSource,
    /closeWorkspaceTab\(tab\.id,[\s\S]*closeOwnedBrowserTab: true,[\s\S]*closeOwnedTerminalTab: true/,
  );
  assert.doesNotMatch(closeButtonSource, /setRightPanelView/);
  assert.doesNotMatch(closeButtonSource, /FocusRequest/);
});

test("workspace close-owned Browser remains suppressed until browser state confirms it is gone", () => {
  const { appSource } = readSources(["app"]);
  const pruneMissingWorkspaceBrowserTabsSource = sourceSlice(
    appSource,
    "function pruneMissingWorkspaceBrowserTabs(",
    "function closeWorkspaceTab(",
  );
  const closeWorkspaceTabSource = sourceSlice(
    appSource,
    "function closeWorkspaceTab(",
    "function handleWorkspaceObjectDragOver",
  );
  const detachedIdsSource = sourceSlice(
    appSource,
    "const detachedWorkspaceBrowserTabIds = useMemo",
    "const detachedWorkspaceTerminalTabIds = useMemo",
  );
  const returnSource = sourceSlice(
    appSource,
    "function handleReturnWorkspaceObjectToRightPanel",
    "function handleWorkspaceTabDragStart",
  );

  assert.match(
    appSource,
    /const \[closedWorkspaceBrowserTabIds, setClosedWorkspaceBrowserTabIds\] =\s*useState<string\[\]>\(\[\]\)/,
  );
  assert.match(
    appSource,
    /function suppressClosedWorkspaceBrowserTab\(tabId: string\)[\s\S]*current\.includes\(tabId\) \? current : \[\.\.\.current, tabId\]/,
  );
  assert.match(
    appSource,
    /function releaseClosedWorkspaceBrowserTab\(tabId: string\)[\s\S]*current\.filter\(\(id\) => id !== tabId\)/,
  );
  assert.match(
    pruneMissingWorkspaceBrowserTabsSource,
    /const liveBrowserTabIds = new Set\(browserTabIds\);[\s\S]*setClosedWorkspaceBrowserTabIds\(\(current\) =>[\s\S]*current\.filter\(\(id\) => liveBrowserTabIds\.has\(id\)\)/,
  );
  assert.match(
    closeWorkspaceTabSource,
    /rememberClosingWorkspaceBrowserTab\(closingTab\.browserTabId\);[\s\S]*suppressClosedWorkspaceBrowserTab\(closingTab\.browserTabId\);[\s\S]*\.closeBrowserTab\(closingTab\.browserTabId\)/,
  );
  assert.match(
    closeWorkspaceTabSource,
    /if \(isBrowserTabNotFoundError\(error\)\) \{[\s\S]*return;[\s\S]*\}[\s\S]*releaseClosedWorkspaceBrowserTab\(closingTab\.browserTabId!\);[\s\S]*restoreWorkspaceTabAfterFailedClose\(closingTab\)/,
  );
  assert.match(
    detachedIdsSource,
    /\.\.\.closingWorkspaceBrowserTabIds,[\s\S]*\.\.\.closedWorkspaceBrowserTabIds/,
  );
  assert.doesNotMatch(returnSource, /suppressClosedWorkspaceBrowserTab/);
  assert.doesNotMatch(returnSource, /closeOwnedBrowserTab/);
});

test("browserBoundsFromElement measures the visible viewport rect with sequence", () => {
  const element = {
    getBoundingClientRect: () => ({
      left: 820.6,
      top: 168.5,
      width: 652.6,
      height: 782.5,
    }),
  } as HTMLElement;

  assert.deepEqual(browserBoundsFromElement(element, 12), {
    x: 821,
    y: 169,
    width: 653,
    height: 783,
    sequence: 12,
  });
});

test("nextBrowserBoundsSequence advances past manual wall-clock bounds", () => {
  const originalNow = Date.now;
  Date.now = () => 1_800_000;
  try {
    const sequence = { current: 9_901 };
    assert.equal(nextBrowserBoundsSequence(sequence), 1_800_000);
    assert.equal(sequence.current, 1_800_000);
    assert.equal(nextBrowserBoundsSequence(sequence), 1_800_001);
  } finally {
    Date.now = originalNow;
  }
});

test("browserBoundsMatch ignores sequence and detects layout movement", () => {
  assert.equal(
    browserBoundsMatch(
      { x: 900, y: 150, width: 700, height: 600, sequence: 42 },
      { x: 900, y: 150, width: 700, height: 600, sequence: 43 },
    ),
    true,
  );
  assert.equal(
    browserBoundsMatch(
      { x: 900, y: 150, width: 700, height: 600, sequence: 43 },
      { x: 1193, y: 169, width: 489, height: 888, sequence: 44 },
    ),
    false,
  );
});

test("browser native view hides under app overlays and restores with measured bounds", () => {
  const appSource = readRawSource("app");
  const { browserPanelSource, panelResizeControllerSource } =
    readSources(["browserPanel", "panelResizeController"]);

  assert.match(
    browserPanelSource,
    /const shouldHideNativeView =[\s\S]*!active[\s\S]*nativeOverlayActive[\s\S]*resizing[\s\S]*managerNativeViewBlocked/,
  );
  // A surface with no visible tab must hide the native view even when the
  // window-level panel still owns tabs from other threads: showing without a
  // tab lets the host fall back to panel.activeTabId and paint that page over
  // the empty state.
  assert.match(
    browserPanelSource,
    /const shouldHideNativeView =[\s\S]*managerNativeViewBlocked \|\|[\s\S]*activeTab == null;/,
  );
  assert.match(
    browserPanelSource,
    /\}, \[[\s\S]*active,[\s\S]*activeTab\?\.id,[\s\S]*managerNativeViewBlocked,[\s\S]*nativeOverlayActive,[\s\S]*resizing,[\s\S]*\]\);/,
  );
  assert.match(
    browserPanelSource,
    /if \(shouldHideNativeView\) \{[\s\S]*\.hideBrowserView\(\{ surfaceId \}\)/,
  );
  assert.match(
    browserPanelSource,
    /else \{[\s\S]*const bounds = measureBounds\(\)[\s\S]*\.showBrowserView\(bounds\)/,
  );
  assert.match(
    browserPanelSource,
    /useLayoutEffect\(\(\) => \{[\s\S]*const viewport = viewportRef\.current;[\s\S]*\.showBrowserView\(bounds\)/,
    "visible Browser surfaces must start their show handshake before paint",
  );
  assert.match(
    browserPanelSource,
    /const passiveBoundsCorrectionRef = useRef<\(\(\) => void\) \| null>\(null\)/,
  );
  assert.match(
    browserPanelSource,
    /const applyBrowserState = \(nextState: BrowserPanelState\) => \{[\s\S]*passiveBoundsCorrectionRef\.current\?\.\(\);[\s\S]*\};/,
  );
  assert.match(
    browserPanelSource,
    /passiveBoundsCorrectionRef\.current = scheduleBoundsUpdate;[\s\S]*scheduleBoundsUpdate\(\);/,
  );
  assert.match(
    browserPanelSource,
    /const sendBounds = \(\) => \{[\s\S]*\.setBrowserViewBounds\(bounds\)/,
  );
  assert.match(
    browserPanelSource,
    /const showNativeBrowserView = async \([\s\S]*browserApi: BrowserPanelApi,[\s\S]*tab: BrowserPanelTabState \| null = activeTab,[\s\S]*\) => \{[\s\S]*tabId: tab\?\.id \?\? null,[\s\S]*\.showBrowserView\(bounds\)/,
  );
  assert.match(
    browserPanelSource,
    /export function BrowserPanel\([\s\S]*nativePreviewOverlayActive = false,[\s\S]*nativePreviewOverlayActive\?: boolean/,
  );
  assert.match(
    browserPanelSource,
    /const nativePreviewRequestRef = useRef\(0\)/,
  );
  assert.match(
    browserPanelSource,
    /const nativePreviewOverlayActiveRef = useRef\(nativePreviewOverlayActive\)/,
  );
  assert.match(
    browserPanelSource,
    /const nativePreviewWasActiveRef = useRef\(false\)/,
  );
  assert.match(
    browserPanelSource,
    /const lastNativeFrozenPreviewRef = useRef<\{[\s\S]*dataUrl: string;[\s\S]*tabId: string;[\s\S]*\} \| null>\(null\)/,
  );
  assert.match(
    browserPanelSource,
    /const nativePreviewRestoreRef = useRef\(\{[\s\S]*active,[\s\S]*activeTab: null as BrowserPanelTabState \| null,[\s\S]*nativeOverlayActive,[\s\S]*resizing,[\s\S]*\}\)/,
  );
  assert.match(
    browserPanelSource,
    /nativePreviewOverlayActiveRef\.current = nativePreviewOverlayActive/,
  );
  assert.match(
    browserPanelSource,
    /nativePreviewRestoreRef\.current = \{[\s\S]*active,[\s\S]*activeTab,[\s\S]*managerNativeViewBlocked,[\s\S]*nativeOverlayActive,[\s\S]*resizing,[\s\S]*\};/,
  );
  assert.match(
    browserPanelSource,
    /const \[nativeFrozenPreview, setNativeFrozenPreview\] = useState<string \| null>/,
  );
  assert.match(
    browserPanelSource,
    /const \[nativeFrozenPreviewUnavailable, setNativeFrozenPreviewUnavailable\] =[\s\S]*useState\(false\)/,
  );
  assert.match(
    browserPanelSource,
    /const bounds = \{[\s\S]*browserBoundsFromElement\([\s\S]*surfaceId: browserSurfaceIdRef\.current,[\s\S]*tabId: tab\?\.id \?\? null,[\s\S]*\};/,
  );
  assert.match(
    browserPanelSource,
    /const measureBounds = \(\) => \(\{[\s\S]*browserBoundsFromElement\([\s\S]*surfaceId,[\s\S]*tabId: activeTab\?\.id \?\? null,[\s\S]*\}\);/,
  );
  const frozenPreviewEffectSource = sourceSlice(
    browserPanelSource,
    "useEffect(() => {\n    const browserApi = currentBrowserPanelApi();",
    "  const navigate = () => {",
  );
  assertMatches(frozenPreviewEffectSource, [
    /nativePreviewOverlayActive/,
    /const shouldRestoreNativeView = nativePreviewWasActiveRef\.current/,
    /nativePreviewWasActiveRef\.current = false/,
    /setNativeFrozenPreview\(null\)/,
    /setNativeFrozenPreviewUnavailable\(false\)/,
    /shouldRestoreNativeView &&/,
    /showNativeBrowserView\(browserApi\)/,
    /nativePreviewWasActiveRef\.current = true/,
    /try \{[\s\S]*browserApi\.captureBrowserView\(\{[\s\S]*surfaceId,[\s\S]*tabId: activeTab\.id,[\s\S]*\}\)[\s\S]*\} catch \{[\s\S]*previewDataUrl = null/,
    /const lastFrozenPreview = lastNativeFrozenPreviewRef\.current/,
    /lastFrozenPreview\?\.tabId === activeTab\.id[\s\S]*\? lastFrozenPreview\.dataUrl[\s\S]*: null/,
    /lastNativeFrozenPreviewRef\.current = \{[\s\S]*dataUrl: previewDataUrl,[\s\S]*tabId: activeTab\.id,[\s\S]*\}/,
    /setNativeFrozenPreview\(frozenPreview\)/,
    /setNativeFrozenPreviewUnavailable\(!frozenPreview\)/,
    /browserApi\.hideBrowserView\(\{ surfaceId \}\)/,
    /nativePreviewWasActiveRef\.current = true/,
    /const restore = nativePreviewRestoreRef\.current/,
    /!nativePreviewOverlayActiveRef\.current &&/,
    /showNativeBrowserView\(browserApi, restore\.activeTab\)/,
    /nativePreviewRequestRef\.current \+= 1/,
  ]);
  assert.doesNotMatch(browserPanelSource, /applyBrowserNativeTopOcclusion/);
  assert.doesNotMatch(browserPanelSource, /nativeOcclusionRects/);
  assert.match(
    browserPanelSource,
    /runBrowserNavigationRequest\(\{[\s\S]*normalizedUrl: normalized\.url,[\s\S]*surfaceId: browserSurfaceIdRef\.current/,
  );
  const showBranch = browserPanelSource.slice(
    browserPanelSource.indexOf(
      "} else {",
      browserPanelSource.indexOf("if (shouldHideNativeView)"),
    ),
    browserPanelSource.indexOf("scheduleBoundsUpdate();"),
  );
  assert.doesNotMatch(showBranch, /lastSentBounds = bounds/);
  assert.doesNotMatch(
    browserPanelSource,
    /requestAnimationFrame\(watchBounds\)/,
  );
  const modalScope = {
    isSelfCommandOpen: false, isCreatingChatThread: false,
    isToolInspectorOpen: false,
    selectedAnnotationInspectorEntry: null, appAnnotation: { overlayActive: false },
    workspaceAddMenuOpen: true, annotationEnabled: true,
  };
  const overlayActive = (overrides: Record<string, unknown>) => loadProductionBindings(
    appSource, ["browserNativeModalOverlayActive"], { ...modalScope, ...overrides },
  ).browserNativeModalOverlayActive;
  assert.equal(overlayActive({}), false, "nonmodal menu and annotation mode do not hide the native Browser");
  for (const key of ["isSelfCommandOpen", "isCreatingChatThread"]) {
    assert.equal(overlayActive({ [key]: true }), true, key);
  }
  assert.equal(overlayActive({ selectedAnnotationInspectorEntry: {} }), true);
  assert.equal(overlayActive({ appAnnotation: { overlayActive: true } }), true);
  assert.equal(overlayActive({ isToolInspectorOpen: true }), true);
  assert.match(
    appSource,
    /variant="workspace"[\s\S]*nativeOverlayActive=\{browserNativeModalOverlayActive\}[\s\S]*nativePreviewOverlayActive=\{workspaceAddMenuOpen\}/,
  );
  const modalOverlaySource = sourceSlice(
    appSource,
    "const browserNativeModalOverlayActive =",
    "return (",
  );
  assert.doesNotMatch(modalOverlaySource, /workspaceAddMenuOpen/);
  assert.doesNotMatch(
    modalOverlaySource,
    /browserAnnotation|annotationEnabled/,
  );
  assert.match(appSource, /browserPanelResizing=\{isRightPanelResizing\}/);
  assert.match(
    panelResizeControllerSource,
    /setRightPanelResizing\(panel === "right"\)/,
  );
  assert.match(panelResizeControllerSource, /setRightPanelResizing\(false\)/);
  assert.match(panelResizeControllerSource, /setPointerCapture\(pointerId\)/);
  assert.match(
    panelResizeControllerSource,
    /releasePointerCapture\(capture\.pointerId\)/,
  );
  assert.match(
    panelResizeControllerSource,
    /eventTarget\.addEventListener\("blur", finishResize\)/,
  );
});

test("browser workspace descriptors never rebind a missing tab origin to selection", () => {
  const { appSource, browserPanelSource } = readSources([
    "app",
    "browserPanel",
  ]);
  const mainSource = readFileSync(
    new URL("../../electron/main.cjs", import.meta.url),
    "utf8",
  );
  assert.match(
    appSource,
    /function workspaceTabForBrowser\([\s\S]*threadId: tab \? \(tab\.threadId \?\? null\) : threadId/,
  );
  assert.match(
    browserPanelSource,
    /browserTabId: tab\.id,[\s\S]*threadId: tab\.threadId \?\? null/,
  );
  assert.match(
    appSource,
    /setSelfThreadId\(payload\.selfProjectThreadId \?\? null\)/,
  );
  assert.match(
    mainSource,
    /materializedSelfThreadId: listResult\.materializedSelfThreadId,[\s\S]*selfProjectThreadId: listResult\.selfProjectThreadId/,
  );
});

test("workspace add menu coexists with native Browser content instead of hiding it", () => {
  const { appSource, stylesSource } = readSources(["app", "styles"]);

  const workspaceBrowserPanelSource = sourceSlice(
    appSource,
    '<BrowserPanel\n                  active\n                  variant="workspace"',
    '<div\n              className="workspace-tab-panel"\n              hidden={activeWorkspaceTab?.kind !== "terminal"}',
  );
  assert.match(
    workspaceBrowserPanelSource,
    /nativeOverlayActive=\{browserNativeModalOverlayActive\}/,
  );
  assert.match(
    workspaceBrowserPanelSource,
    /nativePreviewOverlayActive=\{workspaceAddMenuOpen\}/,
  );
  assert.doesNotMatch(workspaceBrowserPanelSource, /nativeOcclusionRects/);

  const rightPanelPropsSource = sourceSlice(
    appSource,
    "<RightPanel\n            activeView={rightPanelView}",
    "browserPanelResizing={isRightPanelResizing}",
  );
  assert.match(
    rightPanelPropsSource,
    /browserNativeOverlayActive=\{browserNativeModalOverlayActive\}/,
  );
  assert.doesNotMatch(rightPanelPropsSource, /workspaceAddMenuOpen/);

  const workspaceChromeSource = sourceSlice(
    appSource,
    "{workspaceAddMenuOpen && workspaceAddMenuPosition ? (",
    '<div className="workspace-tab-content">',
  );
  assert.match(workspaceChromeSource, /className="workspace-tab-add-menu"/);
  assert.match(workspaceChromeSource, /role="menu"/);
  assert.match(
    workspaceChromeSource,
    /selectWorkspaceAddMenuItem\("browser"\)/,
  );
  assert.doesNotMatch(appSource, /workspaceAddMenuOcclusionRect/);
  assert.doesNotMatch(appSource, /nativeOcclusionRects/);

  assertMatches(stylesSource, [
    /\.workspace-tab-add-menu \{[\s\S]*position: fixed;[\s\S]*z-index: 70;/,
    /\.workspace-tab-add-menu \{[\s\S]*-webkit-app-region: no-drag;/,
    /\.browser-native-frozen-preview \{[\s\S]*position: absolute;[\s\S]*inset: 0;[\s\S]*pointer-events: none;/,
    /\.browser-native-frozen-preview-empty \{[\s\S]*display: grid;[\s\S]*background: #ffffff;/,
    /\.browser-native-viewport \{[\s\S]*position: relative;[\s\S]*flex: 1;/,
  ]);
});

test("browser tab helpers preserve active tab state and readable labels", () => {
  const state = normalizeBrowserPanelState({
    url: "https://active.example/docs",
    title: "Active page",
    loading: false,
    canGoBack: true,
    canGoForward: false,
    error: null,
    activeTabId: "tab-2",
    tabs: [
      {
        id: "tab-1",
        url: "https://old.example/",
        title: "Old page",
        loading: false,
        canGoBack: false,
        canGoForward: true,
        error: null,
      },
      {
        id: "tab-2",
        url: "https://active.example/docs",
        title: "Active page",
        loading: true,
        canGoBack: true,
        canGoForward: false,
        error: "Loading took too long",
      },
    ],
  });

  assert.equal(state.url, "https://active.example/docs");
  assert.equal(state.title, "Active page");
  assert.equal(state.loading, true);
  assert.equal(state.error, "Loading took too long");
  assert.equal(browserTabLabel(state.tabs[0]), "Old page");
  assert.equal(
    browserTabLabel({
      id: "tab-host",
      url: "https://docs.example/path",
      title: null,
      loading: false,
      canGoBack: false,
      canGoForward: false,
      error: null,
    }),
    "docs.example",
  );
  assert.equal(
    browserTabLabel({
      id: "tab-empty",
      url: null,
      title: null,
      loading: false,
      canGoBack: false,
      canGoForward: false,
      error: null,
    }),
    "New tab",
  );

  const legacyState = normalizeBrowserPanelState({
    url: "https://legacy.example/",
    title: "Legacy page",
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
  });
  assert.equal(legacyState.activeTabId, "browser-tab-active");
  assert.equal(legacyState.tabs.length, 1);
  assert.equal(legacyState.tabs[0]?.title, "Legacy page");
});

test("authoritative empty Browser state cannot synthesize a ghost tab shell", () => {
  const emptyState = normalizeBrowserPanelState({
    revision: 27,
    url: null,
    title: null,
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
    activeTabId: null,
    tabs: [],
  });
  const selection = resolveBrowserPanelTabSelection({
    tabs: emptyState.tabs,
    activeTabId: emptyState.activeTabId,
    managerSelectedBrowserTabId: null,
    isManagerVariant: true,
    detachedBrowserTabIds: [],
  });

  assert.equal(emptyState.revision, 27);
  assert.equal(emptyState.activeTabId, null);
  assert.deepEqual(emptyState.tabs, []);
  assert.equal(selection.activeTab, null);
  assert.deepEqual(selection.renderedTabs, []);
});

test("browser panel header stays product chrome while tabs use page titles", () => {
  const browserPanel = parseSourceFile(new URL("./BrowserPanel.tsx", import.meta.url));
  const baiduTab = {
    id: "tab-baidu",
    url: "https://www.baidu.com/",
    title: "百度一下，你就知道",
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
  };
  const labels = resolveBrowserPanelChromeLabels(baiduTab);

  assert.equal(labels.headerTitle, "Browser");
  assert.equal(labels.activeTabTitle, "百度一下，你就知道");
  assert.equal(browserTabLabel(baiduTab), "百度一下，你就知道");

  // Header renders the fixed product title; tabs render page titles.
  const text = compactText(browserPanel);
  assert.ok(text.includes("<h2>{panelChromeLabels.headerTitle}</h2>"));
  assert.ok(
    text.includes('<spanclassName="browser-tab-title">{browserTabLabel(tab)}</span>'),
    "tab label uses browserTabLabel",
  );
});

test("browser successful state clears stale local errors", () => {
  const state = normalizeBrowserPanelState({
    url: "https://example.com/",
    title: "Example Domain",
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
    activeTabId: "tab-1",
    tabs: [
      {
        id: "tab-1",
        url: "https://example.com/",
        title: "Example Domain",
        loading: false,
        canGoBack: false,
        canGoForward: false,
        error: null,
      },
    ],
  });

  assert.equal(
    shouldClearBrowserLocalError(state, state.tabs[0] ?? null),
    true,
  );
});

test("browser real tab error keeps local error visible", () => {
  const state = normalizeBrowserPanelState({
    url: "https://offline.invalid/",
    title: null,
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: "Page failed to load",
    activeTabId: "tab-1",
    tabs: [
      {
        id: "tab-1",
        url: "https://offline.invalid/",
        title: null,
        loading: false,
        canGoBack: false,
        canGoForward: false,
        error: "Page failed to load",
      },
    ],
  });

  assert.equal(
    shouldClearBrowserLocalError(state, state.tabs[0] ?? null),
    false,
  );
});

test("browser API detection requires tab actions", () => {
  const originalWindow = globalThis.window;
  const baseApi = {
    browserGoBack: async () => ({}),
    browserGoForward: async () => ({}),
    captureBrowserView: async () => ({ dataUrl: null }),
    hideBrowserView: async () => ({}),
    navigateBrowserView: async () => ({}),
    openLink: async () => ({ ok: true }),
    reloadBrowserView: async () => ({}),
    setBrowserViewBounds: async () => ({}),
    showBrowserView: async () => ({}),
    stopBrowserView: async () => ({}),
    subscribeBrowserState: () => () => {},
  };
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: { codexDesktop: baseApi },
  });

  try {
    assert.equal(currentBrowserPanelApi(), null);
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        codexDesktop: {
          ...baseApi,
          createBrowserTab: async () => ({}),
          selectBrowserTab: async () => ({}),
          closeBrowserTab: async () => ({}),
        },
      },
    });
    assert.ok(currentBrowserPanelApi());
  } finally {
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: originalWindow,
    });
  }
});

test("browser DevTools keeps optional capability detection and one shared toolbar action", async () => {
  const browserPanelSource = readSource("browserPanel");
  for (const locale of ["en", "zh-CN"] as const) {
    const translator = getTranslator("browser", locale);
    const { BrowserDevToolsButton: Button } = loadProductionBindings(
      browserPanelSource, ["BrowserDevToolsButton"], {
        React, useI18n: () => ({ t: translator }), CodeIcon: () => null,
      },
    );
    let clicked = 0;
    const onClick = () => { clicked++; };
    for (const disabled of [false, true]) {
      const element = Button({ disabled, onClick });
      assert.equal(element.type, "button");
      assert.equal(element.props["aria-label"], translator("devTools"));
      assert.equal(element.props.title, translator("devTools"));
      assert.equal(element.props.disabled, disabled);
      assert.equal(element.props.onClick, onClick);
      if (!disabled) element.props.onClick();
    }
    assert.equal(clicked, 1);
  }
  for (const api of [null, {}, { openBrowserDevTools: () => {} }]) for (const hasTab of [false, true]) for (const pending of [false, true]) {
    const available = api !== null && "openBrowserDevTools" in api;
    const gate = loadProductionBindings(browserPanelSource, ["hasBrowserDevToolsApi", "devToolsButtonDisabled"], {
      currentBrowserPanelApi: () => api,
      activeTab: hasTab ? { id: "clicked-tab" } : null, openingDevTools: pending,
    });
    assert.equal(gate.hasBrowserDevToolsApi, available);
    assert.equal(gate.devToolsButtonDisabled, !available || !hasTab || pending);
    if (!available || !hasTab || pending) {
      const { openActiveTabDevTools } = loadProductionBindings(browserPanelSource, ["openActiveTabDevTools"], {
        currentBrowserPanelApi: () => api, activeTab: hasTab ? { id: "clicked-tab" } : null,
        openingDevTools: pending, setLocalError: () => assert.fail("guarded DevTools action entered"),
      });
      openActiveTabDevTools();
    }
  }
  const clickedTab = { id: "clicked-tab" };
  const nextState = { activeTabId: clickedTab.id };
  const effects: unknown[] = [];
  const api = {
    openBrowserDevTools: async (request: unknown) => {
      effects.push(["open", request]);
      return nextState;
    },
  };
  const pending = { current: false };
  const { openActiveTabDevTools } = loadProductionBindings(browserPanelSource, ["openActiveTabDevTools"], {
    currentBrowserPanelApi: () => api, activeTab: clickedTab, openingDevTools: false,
    runBrowserDevToolsCommand,
    setLocalError: (error: unknown) => effects.push(["error", error]),
    lastAppliedBrowserStateRevisionRef: { current: 7 },
    setOpeningDevTools: (value: boolean) => effects.push(["pending", value]),
    browserDevToolsCommandPendingRef: pending,
    selectBrowserTabForSurfaceIfNeeded: async (targetApi: unknown) => {
      assert.equal(targetApi, api);
      effects.push(["select"]);
    },
    showNativeBrowserView: async (targetApi: unknown, tab: unknown) => {
      assert.equal(targetApi, api);
      assert.equal(tab, clickedTab);
      effects.push(["show", tab]);
    },
    browserSurfaceIdRef: { current: "clicked-surface" },
    applyBrowserState: (state: unknown) => {
      assert.equal(state, nextState);
      effects.push(["apply", state]);
    },
    applyBrowserCommandError: (...args: unknown[]) => effects.push(["failure", ...args]),
  });
  openActiveTabDevTools();
  await new Promise<void>(resolve => setImmediate(resolve));
  assert.deepEqual(effects, [
    ["error", null], ["pending", true], ["select"], ["show", clickedTab],
    ["open", { surfaceId: "clicked-surface", tabId: clickedTab.id }],
    ["pending", false], ["apply", nextState],
  ]);
  assert.equal(pending.current, false);
  // Check binding at use sites, without fixing the number or source order of
  // toolbar variants. The gate and callback themselves are exercised above.
  const file = ts.createSourceFile("BrowserPanel.tsx", browserPanelSource, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let actions = 0;
  function visit(node: ts.Node) {
    if (ts.isJsxSelfClosingElement(node) && node.tagName.getText(file) === "BrowserDevToolsButton") {
      actions++;
      for (const [prop, binding] of [["disabled", "devToolsButtonDisabled"], ["onClick", "openActiveTabDevTools"]]) {
        const attribute: ts.JsxAttributeLike | undefined = node.attributes.properties.find(attribute => ts.isJsxAttribute(attribute) && attribute.name.getText(file) === prop);
        assert.ok(attribute && ts.isJsxAttribute(attribute) && attribute.initializer && ts.isJsxExpression(attribute.initializer));
        assert.equal(attribute.initializer.expression?.getText(file), binding);
      }
    }
    ts.forEachChild(node, visit);
  }
  visit(file);
  assert.ok(actions > 0, "the shared action must be wired into a toolbar");
});

test("browser DevTools command pins the clicked tab, suppresses duplicates, and retries after failure", async () => {
  const requests: Array<{ surfaceId: string; tabId: string }> = [];
  const pendingChanges: boolean[] = [];
  const shownTabs: string[] = [];
  const pending = { current: false };
  let releaseShow = () => {};
  let rejectOpen = true;
  const clickedTab = {
    id: "tab-a",
    url: "https://a.example/",
    title: "A",
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
  };
  const nextTab = { ...clickedTab, id: "tab-b", title: "B" };
  const showBlocked = new Promise<void>((resolve) => {
    releaseShow = resolve;
  });
  const options = {
    openDevTools: async (request: { surfaceId: string; tabId: string }) => {
      requests.push(request);
      if (rejectOpen) {
        throw new Error("DevTools failed");
      }
      return {
        revision: 1,
        url: null,
        title: null,
        loading: false,
        canGoBack: false,
        canGoForward: false,
        error: null,
        activeTabId: request.tabId,
        tabs: [],
      };
    },
    onPendingChange: (value: boolean) => pendingChanges.push(value),
    pending,
    selectTabForSurface: async () => {},
    showTab: async (tab: BrowserPanelTabState) => {
      shownTabs.push(tab.id);
      await showBlocked;
    },
    surfaceId: "workspace-surface",
    tab: clickedTab,
  };

  const firstAttempt = runBrowserDevToolsCommand(options);
  const duplicateAttempt = runBrowserDevToolsCommand({
    ...options,
    tab: nextTab,
  });
  assert.equal(await duplicateAttempt, null);
  releaseShow();
  await assert.rejects(firstAttempt, /DevTools failed/);
  assert.deepEqual(shownTabs, ["tab-a"]);
  assert.deepEqual(requests, [
    { surfaceId: "workspace-surface", tabId: "tab-a" },
  ]);
  assert.deepEqual(pendingChanges, [true, false]);
  assert.equal(pending.current, false);

  rejectOpen = false;
  const retry = await runBrowserDevToolsCommand({
    ...options,
    showTab: async (tab) => {
      shownTabs.push(tab.id);
    },
    tab: nextTab,
  });
  assert.equal(retry?.activeTabId, "tab-b");
  assert.deepEqual(requests[1], {
    surfaceId: "workspace-surface",
    tabId: "tab-b",
  });
  assert.deepEqual(pendingChanges, [true, false, true, false]);
});

test("collapsed browser panel keeps rail and omits browser content", () => {
  const markup = renderRightPanel(makeThread([]), "browser", {
    isCollapsed: true,
  });

  assert.match(markup, /right-panel collapsed/);
  assert.match(markup, /aria-label="Browser"/);
  assert.doesNotMatch(markup, /Browser URL/);
  assert.doesNotMatch(markup, /Open a page in the right panel/);
});

test("config workspace locks the right panel folded and disables the rail", () => {
  const markup = renderRightPanel(makeThread([]), "browser", {
    isCollapsed: true,
    collapseLocked: true,
  });

  assert.match(markup, /right-panel collapsed/);
  assert.match(markup, /<button[^>]*disabled=""[^>]*aria-label="Browser"/);
  assert.doesNotMatch(markup, /Browser URL/);
  assert.doesNotMatch(markup, /Open a page in the right panel/);
});

test("the rail lock disables interaction without folding the panel a second time", () => {
  // The App folds the panel (Config lock included) and passes one collapsed
  // flag; RightPanel must not re-felt the fold from its own lock.
  const markup = renderRightPanel(makeThread([]), "browser", {
    isCollapsed: false,
    collapseLocked: true,
  });
  assert.doesNotMatch(markup, /right-panel collapsed/);
  assert.match(markup, /<button[^>]*disabled=""[^>]*aria-label="Browser"/);
});

test("RightPanel handles locked return drops and command monitor focus without expanding", () => {
  const rightPanelSource = readRawSource("rightPanel");
  const panel = loadProductionBindings(rightPanelSource, [
    "workspaceObjectKindForView",
    "getReturnableWorkspaceObject",
    "handleWorkspaceObjectReturnDragOver",
    "handleWorkspaceObjectReturnDrop",
  ], {
    collapseLocked: true,
    preview: null,
    readWorkspaceObjectDragData,
    onSetActiveView: () => {
      throw new Error("locked panel must not switch views");
    },
    onSetCollapsed: () => {
      throw new Error("locked panel must not expand");
    },
    onReturnWorkspaceObject: () => {
      throw new Error("locked panel must not return objects");
    },
  });
  let prevented = false;
  panel.handleWorkspaceObjectReturnDragOver({
    dataTransfer: { getData: () => JSON.stringify({ kind: "browser", browserTabId: "browser-1" }) },
    preventDefault: () => { prevented = true; },
  });
  assert.equal(prevented, false);
  panel.handleWorkspaceObjectReturnDrop({
    dataTransfer: { getData: () => JSON.stringify({ kind: "browser", browserTabId: "browser-1" }) },
    preventDefault: () => { prevented = true; },
    stopPropagation: () => {},
  }, null);
  assert.equal(prevented, false);
});

test("RightPanel command monitor focus delegates without a terminal fallback", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  const focusCommandMonitor = findNodes(rightPanel, ts.isVariableDeclaration).find(
    (declaration) =>
      ts.isIdentifier(declaration.name) &&
      declaration.name.text === "focusCommandMonitor",
  );
  assert.ok(focusCommandMonitor?.initializer, "focusCommandMonitor declaration");
  const text = compactText(focusCommandMonitor!.initializer!);
  assert.ok(text.includes("if(collapseLocked){return;}"));
  assert.ok(text.includes("onFocusCommandMonitor?.(monitor)"));
  assert.equal(text.includes("setRightPanelView"), false);
  assert.equal(text.includes("setIsRightPanelCollapsed"), false);
  assert.equal(text.includes("setTerminalCommandFocusRequest"), false);
});

test("App command monitor focus opens the conversation item instead of terminal", () => {
  const appSource = readRawSource("app");
  const calls: unknown[] = [];
  const bindings = loadProductionBindings(
    appSource,
    ["handleThreadAnalysisCommandFocus"],
    {
      selectedThread: {
        id: "thread-1",
        turns: [],
        activeCommandItems: [
          {
            type: "commandExecution",
            id: "command-1",
            command: "tail -f /tmp/out.log",
            cwd: "/tmp",
            processId: "pid-1",
            status: "running",
            aggregatedOutput: null,
            exitCode: null,
            durationMs: null,
          },
        ],
      },
      findInspectableToolItem: () => ({ id: "command-1" }),
      openConversationWorkspaceTab: (threadId: string) =>
        calls.push(["openConversation", threadId]),
      setFocusedConversationItem: (
        update: (current: unknown) => unknown,
      ) => calls.push(["focus", update(null)]),
      setRightPanelView: (view: string) =>
        calls.push(["rightPanelView", view]),
      setIsRightPanelCollapsed: (value: boolean) =>
        calls.push(["rightPanelCollapsed", value]),
    },
  );
  bindings.handleThreadAnalysisCommandFocus({
    id: "command-1",
    subscriptionId: "command-1",
    kind: "command",
    label: "tail -f /tmp/out.log",
    detail: "/tmp",
    status: "Running",
    eventCount: 0,
    latestEvent: null,
  });
  assert.deepEqual(calls, [
    ["openConversation", "thread-1"],
    ["focus", { threadId: "thread-1", itemId: "command-1", token: 1 }],
  ]);
});

test("RightPanel derives Monaco theme from the resolved theme", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  const themes = jsxElements(rightPanel, "Editor").concat(
    jsxElements(rightPanel, "DiffEditor"),
  );

  assert.ok(
    namedCalls(rightPanel, "useResolvedTheme").length >= 2,
    "preview and git diff panels subscribe to the resolved theme",
  );
  assert.equal(themes.length, 3);
  for (const theme of themes) {
    assert.equal(
      jsxPropExpression(theme, "theme")?.getText(),
      "monacoTheme",
      "every Monaco editor receives the resolved Monaco theme",
    );
  }
  const monacoThemes = findNodes(rightPanel, ts.isVariableDeclaration)
    .filter(
      (declaration) =>
        ts.isIdentifier(declaration.name) && declaration.name.text === "monacoTheme",
    );
  assert.equal(monacoThemes.length, 2);
  for (const declaration of monacoThemes) {
    assert.ok(declaration.initializer, "monacoTheme has an initializer");
    assert.equal(
      compactText(declaration.initializer),
      'resolvedTheme==="dark"?"vs-dark":"vs"',
    );
  }
  for (const theme of themes) {
    assert.equal(jsxStringProp(theme, "theme"), undefined);
  }
});

test("renders thread goal details in thread analysis", () => {
  const markup = renderWithElectronGitDiffBridge(
    <RightPanel
      activeView="skills"
      availableSkillCount={0}
      isCollapsed={false}
      expandedTreeDirectories={[]}
      fileTreeEntriesByPath={{}}
      fileTreeErrorsByPath={{}}
      fileTreeLoadingPath={null}
      onNavigateToSymbol={() => {}}
      onOpenPreviewExternally={() => {}}
      onOpenPreviewInBrowser={() => {}}
      onOpenTreeFile={() => {}}
      onPreviewUpdated={() => {}}
      onSetActiveView={() => {}}
      onSetCollapsed={() => {}}
      onSetFilePanelView={() => {}}
      onToggleTreeDirectory={() => {}}
      onCancelGoal={() => {}}
      onPauseGoal={() => {}}
      onResumeGoal={() => {}}
      goal={{
        threadId: "thread-1",
        objective: "Ship the slash goal display.",
        status: "active",
        tokenBudget: 50_000,
        tokensUsed: 12_000,
        timeUsedSeconds: 125,
        createdAt: 1,
        updatedAt: 2,
      }}
      goalAction={null}
      goalActionError={null}
      preview={null}
      previewError={null}
      previewLoading={false}
      previewRootId={null}
      thread={makeThread([])}
    />,
  );

  assert.match(markup, /<h3 class="ta__sec-title">Goal<\/h3>/);
  assert.match(markup, /class="ui-dot ui-dot--run" aria-hidden="true"/);
  assert.match(markup, /Goal active/);
  assert.match(markup, /ui-btn ui-btn--secondary ui-btn--sm[^>]*>Pause<\/button>/);
  assert.match(markup, /Ship the slash goal display\./);
  assert.match(markup, /12K \/ 50K tokens/);
  // Goal text starts clamped with an icon-only header toggle.
  assert.match(markup, /class="ta__goal-objective is-clamped"/);
  const goalHeadStart = markup.indexOf('class="ta__sec-head"');
  const goalToggleStart = markup.indexOf("ta__toggle");
  const goalObjectiveStart = markup.indexOf('class="ta__goal-objective');
  assert.ok(goalHeadStart >= 0 && goalToggleStart > goalHeadStart);
  assert.ok(goalObjectiveStart > goalToggleStart);
  assert.match(
    markup,
    /<button[^>]*class="ui-icon-btn ta__toggle"[^>]*aria-label="Show full text"[^>]*>/,
  );
  assert.match(markup, /aria-expanded="false"/);
  assert.match(markup, /aria-controls="[^"]+"/);
  assert.match(markup, /title="Show full text"/);
  assert.doesNotMatch(markup, />Show full text</);
  assert.doesNotMatch(markup, /class="ui-disclosure/);
});

test("keeps live commands visible without output while rendering schedules", () => {
  const largeOutput = `${"changed:/tmp/out.log\n".repeat(400)}UNBOUNDED_RIGHT_PANEL_OUTPUT`;
  const activeCommand = {
    type: "commandExecution",
    id: "command-1",
    command: "tail -f /tmp/out.log",
    cwd: "/tmp",
    processId: "pid-1",
    status: "running",
    aggregatedOutput: largeOutput,
    exitCode: null,
    durationMs: null,
  } satisfies NonNullable<Thread["activeCommandItems"]>[number];
  const thread = {
    ...makeThread(
      [
        {
          type: "builtinToolCall",
          id: "schedule-1",
          tool: "schedule_subscribe",
          arguments: {
            schedule: { kind: "every_interval", interval_ms: 21_600_000 },
            label: "standup ping",
          },
          status: "completed",
          output: {
            subscription_id: "sub-schedule",
            schedule_summary: "every 21600000 ms",
          },
        },
      ],
      { type: "waiting", reason: "command" },
    ),
    activeCommandItems: [activeCommand],
    stats: { compactionCount: 2 },
  } satisfies Thread;
  const markup = renderRightPanel(thread);

  assert.match(markup, /Live Commands/);
  assert.match(markup, /tail -f \/tmp\/out\.log/);
  assert.match(markup, /Inspect tail -f \/tmp\/out\.log/);
  assert.match(markup, /Lifetime/);
  assert.match(markup, /2 compactions/);
  assert.doesNotMatch(markup, /changed:\/tmp\/out\.log/);
  assert.doesNotMatch(markup, /UNBOUNDED_RIGHT_PANEL_OUTPUT/);
  assert.doesNotMatch(markup, /No live commands\./);
  assert.match(markup, /standup ping/);
  assert.match(markup, /every_interval 6h/);
  assert.match(markup, /Upcoming/);
  assert.match(markup, /aria-expanded="true"/);
  assert.match(markup, /2 items/);
  assert.match(markup, /Every 6 hours/);
  assert.doesNotMatch(markup, /every 21600000 ms/);
  assert.match(markup, /2 items · 0 events/);
  const sectionPositions = ["Goal", "Context", "Monitors", "Skills"]
    .map((name) => markup.indexOf(`class="ta__sec-title">${name}</h3>`));
  assert.ok(sectionPositions.every((position, i) => position >= 0 && (i === 0 || position > sectionPositions[i - 1]!)));
  assert.ok(
    markup.indexOf('class="ta__sec ta__sec-context"') > sectionPositions[0]!,
    "the context section sits after the Goal section",
  );
  assert.ok(
    markup.indexOf('class="ta__sec ta__sec-context"') < sectionPositions[2]!,
    "the context section sits before the Monitors section",
  );
  assert.equal(
    markup.indexOf('class="ta__sec-title">Plan</h3>'),
    -1,
    "the plan section is removed from Thread analysis",
  );
  assert.ok(markup.indexOf('class="schedule-agenda"') > sectionPositions.at(-1)!);
  assert.equal((markup.match(/aria-label="Upcoming schedule events"/g) ?? []).length, 1);
  assert.doesNotMatch(markup, /Live Index|Monitor Activity|Loaded Skills|Skills Analysis|Current Thread|thread-analysis-summary/);
  assert.deepEqual(
    resolveThreadAnalysisCommandFocus(thread, {
      id: "command-1",
      subscriptionId: "command-1",
      kind: "command",
      label: "tail -f /tmp/out.log",
      detail: "/tmp",
      status: "Running",
      eventCount: 0,
      latestEvent: null,
    }),
    {
      threadId: "thread-1",
      commandItemId: "command-1",
      processId: "pid-1",
      command: "tail -f /tmp/out.log",
      cwd: "/tmp",
      status: "running",
    },
  );
  assert.equal(
    resolveThreadAnalysisCommandFocus(thread, {
      id: "schedule-1",
      subscriptionId: "sub-schedule",
      kind: "schedule",
      label: "standup ping",
      detail: "every_interval 6h",
      status: "Active",
      eventCount: 0,
      latestEvent: null,
    }),
    null,
  );
});

test("thread analysis active view rerenders live command section and badge from active command state", () => {
  const activeCommand = {
    type: "commandExecution",
    id: "command-1",
    command: "pnpm package:root-worker-prototype:mac",
    cwd: "/repo",
    processId: "pid-1",
    status: "running",
    aggregatedOutput: null,
    exitCode: null,
    durationMs: null,
  } satisfies NonNullable<Thread["activeCommandItems"]>[number];
  const thread = {
    ...makeThread([], { type: "waiting", reason: "eventSubscription" }),
    activeCommandItems: [activeCommand],
  } satisfies Thread;
  const initialMarkup = renderRightPanel(
    makeThread([], { type: "waiting", reason: "eventSubscription" }),
    "skills",
  );
  const updatedMarkup = renderRightPanel(thread, "skills");

  assert.match(initialMarkup, /No live commands\./);
  assert.doesNotMatch(initialMarkup, /pnpm package:root-worker-prototype:mac/);
  assert.match(updatedMarkup, /Live Commands/);
  assert.match(updatedMarkup, /pnpm package:root-worker-prototype:mac/);
  assert.doesNotMatch(updatedMarkup, /No live commands\./);
  assert.doesNotMatch(updatedMarkup, /panel-rail-badge/);
});

test("thread analysis live commands only lists running commands past the exec wait window", () => {
  const nowMs = Date.now();
  const youngCommand = {
    type: "commandExecution",
    id: "command-young",
    command: "echo quick",
    cwd: "/repo",
    processId: "pid-young",
    status: "running",
    aggregatedOutput: null,
    exitCode: null,
    durationMs: null,
    startedAtMs: nowMs - 1_000,
  } satisfies NonNullable<Thread["activeCommandItems"]>[number];
  const oldCommand = {
    ...youngCommand,
    id: "command-old",
    command: "sleep 600",
    processId: "pid-old",
    startedAtMs: nowMs - 60_000,
  } satisfies NonNullable<Thread["activeCommandItems"]>[number];
  const thread = {
    ...makeThread([], { type: "active", activeFlags: ["running"] }),
    activeCommandItems: [youngCommand, oldCommand],
  } satisfies Thread;

  const markup = renderRightPanel(thread, "skills");
  assert.match(markup, /sleep 600/);
  assert.doesNotMatch(markup, /echo quick/);
  assert.match(markup, /1 item · 0 events/);

  const youngOnly = renderRightPanel(
    { ...thread, activeCommandItems: [youngCommand] },
    "skills",
  );
  assert.match(youngOnly, /No live commands\./);
  assert.doesNotMatch(youngOnly, /echo quick/);
});

test("thread analysis live commands tick a clock while a young command is running", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  const hook = parseSourceFile(new URL("./useLiveCommandNowMs.ts", import.meta.url));

  // The panel enables the clock only while a young command is running, and
  // passes the tick into buildThreadAnalysis.
  const importsHook = rightPanel.statements
    .filter(ts.isImportDeclaration)
    .some((statement) => statement.moduleSpecifier.getText() === '"./useLiveCommandNowMs"');
  assert.ok(importsHook, "RightPanel imports useLiveCommandNowMs");
  const nowCalls = namedCalls(rightPanel, "useLiveCommandNowMs");
  assert.equal(nowCalls.length, 1);
  assert.equal(nowCalls[0]!.arguments[0]?.getText().replace(/\s+/g, ""), "liveCommandClockEnabled");

  const clockEnabled = variableInitializer(rightPanel, "liveCommandClockEnabled");
  const youngCheck = namedCalls(clockEnabled, "hasYoungRunningCommandExecution")[0];
  assert.ok(youngCheck, "clock enabled by hasYoungRunningCommandExecution(thread, Date.now())");
  assert.deepEqual(
    youngCheck!.arguments.map((argument) => normalizeText(argument)),
    ["thread", "Date.now()"],
  );

  const analysisCall = namedCalls(rightPanel, "buildThreadAnalysis")[0];
  assert.ok(analysisCall, "buildThreadAnalysis call");
  const nowArgument = analysisCall!.arguments.find((argument) =>
    argument.getText().includes("liveCommandNowMs"),
  );
  assert.ok(nowArgument, "analysis receives the ticking clock");
  assert.equal(
    normalizeText(nowArgument!).replace(/\s+/g, ""),
    "liveCommandClockEnabled?{now:liveCommandNowMs}:undefined",
  );

  // The hook ticks once per second and clears its interval on disable/unmount.
  const interval = variableInitializer(hook, "LIVE_COMMAND_CLOCK_INTERVAL_MS");
  assert.equal(interval.getText(), "1_000");
  const hookBody = functionBody(hook, "useLiveCommandNowMs");
  const setIntervalCall = namedCalls(hookBody, "setInterval")[0];
  assert.ok(setIntervalCall, "hook schedules a tick");
  assert.equal(
    setIntervalCall!.arguments[1]?.getText(),
    "LIVE_COMMAND_CLOCK_INTERVAL_MS",
  );
  assert.ok(
    namedCalls(hookBody, "clearInterval").some((call) => call.arguments[0]?.getText() === "timer"),
    "hook clears its interval",
  );
  const disabledGuard = findIfStatement(hookBody, (statement) =>
    statement.expression.getText().replace(/\s+/g, "") === "!enabled",
  );
  assert.ok(disabledGuard, "hook does nothing when disabled");
});

test("keeps newer terminal focus request current over initial state load", () => {
  const sequencer = createTerminalStateRequestSequencer();
  const initialLoad = sequencer.begin();
  const focusRequest = sequencer.begin();

  assert.equal(sequencer.isCurrent(initialLoad), false);
  assert.equal(sequencer.isCurrent(focusRequest), true);
});

test("rejects stale terminal focus requests from another thread", () => {
  assert.equal(
    isTerminalCommandFocusRequestForThread(
      {
        threadId: "thread-a",
        commandItemId: "command-1",
        processId: "pid-1",
        token: 1,
      },
      "thread-b",
    ),
    false,
  );
  assert.equal(
    isTerminalCommandFocusRequestForThread(
      {
        threadId: "thread-b",
        commandItemId: "command-1",
        processId: "pid-1",
        token: 1,
      },
      "thread-b",
    ),
    true,
  );
});

test("Git diff publication activates opens but never steals focus on ordinary completion", () => {
  const appSource = readRawSource("app");
  const conversation: WorkspaceObjectTab = { id: "conversation:thread", kind: "conversation", title: "Thread" };
  const workspaceTabsRef = { current: [conversation] };
  const storedWorkspaceTabOrderRef = { current: [conversation.id] };
  let active = conversation.id;
  const activations: string[] = [];
  let snapshots: Record<string, GitDiffPreviewState> = {};
  const { handleGitDiffPreviewChange } = loadProductionBindings(appSource, [
    "gitDiffWorkspaceTabId", "workspaceTabForGitDiff", "activateWorkspaceTab",
    "commitWorkspaceTabs", "upsertWorkspaceObjectTab", "handleGitDiffPreviewChange",
  ], {
    workspaceTabsRef, storedWorkspaceTabOrderRef, applyStoredWorkspaceTabOrder, upsertWorkspaceTab,
    storeWorkspaceTabOrder: (tabs: WorkspaceObjectTab[], _storage: unknown, order: string[]) =>
      storeWorkspaceTabOrder(tabs, null, order),
    setWorkspaceTabs: (tabs: WorkspaceObjectTab[]) => { workspaceTabsRef.current = tabs; },
    setActiveWorkspaceTabId: (id: string) => { active = id; activations.push(id); },
    setGitDiffWorkspaceStateById: (update: (current: Record<string, GitDiffPreviewState>) => Record<string, GitDiffPreviewState>) => { snapshots = update(snapshots); },
  });
  const loading: GitDiffPreviewState = { loading: true, diff: null, error: null, targetId: "git-file" };
  handleGitDiffPreviewChange(loading);
  assert.equal(active, "diff:git-file");
  active = conversation.id; // User returns to the conversation before IPC completes.
  activations.length = 0;
  const complete: GitDiffPreviewState = { ...loading, loading: false, diff: { ...createInactiveGitDiff(), path: "src/file.ts", status: "M" } };
  handleGitDiffPreviewChange(complete);
  assert.equal(snapshots["git-file"], complete);
  assert.equal(active, conversation.id, "a background completion must not reactivate its diff");
  assert.deepEqual(activations, []);
  assert.equal(workspaceTabsRef.current.length, 2, "completion updates the existing tab");
  assert.equal(workspaceTabsRef.current[1].path, "src/file.ts");
  const unknown = { ...complete, targetId: "unknown-completion" };
  handleGitDiffPreviewChange(unknown);
  assert.equal(snapshots["unknown-completion"], unknown);
  assert.equal(workspaceTabsRef.current.length, 2, "an unsolicited completion must not create a tab");
  const recorded = { ...complete, targetId: "recorded-patch", activate: true };
  handleGitDiffPreviewChange(recorded);
  assert.equal(active, "diff:recorded-patch", "explicit recorded navigation still opens its tab");
  assert.equal(workspaceTabsRef.current.length, 3);
  active = conversation.id;
  activations.length = 0;
  handleGitDiffPreviewChange({ ...recorded, activate: false });
  assert.equal(active, conversation.id);
  assert.deepEqual(activations, []);
  const beforeMissing = snapshots;
  handleGitDiffPreviewChange({ loading: false, diff: null, error: null });
  assert.equal(snapshots, beforeMissing, "a targetless clear preserves the target-indexed map");
  assert.equal(workspaceTabsRef.current.length, 3);
});

test("workspace conversation tabs use concrete thread labels and preserve layout affordances", () => {
  const {
    appSource,
    rightPanelSource,
    browserPanelSource,
    terminalPanelSource,
    panelsSource,
    agentTreeSource,
    stylesSource,
    filePreviewControllerSource,
    fileTreeControllerSource,
    gitDiffPreviewControllerSource,
  } = readSources([
    "app",
    "rightPanel",
    "browserPanel",
    "filePreviewController",
    "fileTreeController",
    "terminalPanel",
    "panels",
    "agentTree",
    "styles",
    "gitDiffPreviewController",
  ]);

  assertMatches(appSource, [
    /workspaceTabForThread/,
    /workspaceTabForFile/,
    /workspaceTabForBrowser/,
    /workspaceTabForTerminal/,
    /browserWorkspaceTabId\(tab\?\.browserTabId/,
    /terminalWorkspaceTabId\(tab\?\.terminalTabId/,
    /browserTabId: tab\?\.browserTabId/,
    /terminalTabId: tab\?\.terminalTabId/,
    /readWorkspaceObjectDragData\(event\.dataTransfer\)/,
    /aria-label=\{t\("workspaceTabs"\)\}/,
    /getWorkspaceTabThread/,
    /getThreadLabel\(thread\)/,
    /getAgentRoleLabel\(thread\)/,
    /const title = getThreadLabel\(thread\)/,
    /subtitle: isRootThread\(thread\)[\s\S]*\? getAgentRoleLabel\(thread\)[\s\S]*: getThreadPresenceLabel\(thread\)/,
    /getThreadPath\(thread\)/,
    /storedWorkspaceTabOrderRef/,
    /applyStoredWorkspaceTabOrder\([\s\S]*storedWorkspaceTabOrderRef\.current/,
    /storedWorkspaceTabOrderRef\.current = storeWorkspaceTabOrder/,
    /function commitWorkspaceTabs\([\s\S]*workspaceTabsRef\.current = next;[\s\S]*setWorkspaceTabs\(next\);[\s\S]*storedWorkspaceTabOrderRef\.current = storeWorkspaceTabOrder\([\s\S]*previousOrder/,
    /syncConversationWorkspaceTabs\(/,
    /function openConversationWorkspaceTab\(threadId: string\)/,
    /openConversationWorkspaceTab\(threadId\);[\s\S]*setSelectedThreadId\(threadId\);/,
    /const \[workspaceAddMenuOpen, setWorkspaceAddMenuOpen\] = useState\(false\)/,
    /workspaceAddButtonRef = useRef<HTMLButtonElement \| null>\(null\)/,
    /workspaceAddMenuRef = useRef<HTMLDivElement \| null>\(null\)/,
    /function closeWorkspaceAddMenuOnPointerDown\([\s\S]*workspaceAddButtonRef\.current\?\.contains\(target\)[\s\S]*workspaceAddMenuRef\.current\?\.contains\(target\)[\s\S]*setWorkspaceAddMenuOpen\(false\)/,
    /function closeWorkspaceAddMenuOnKeyDown\(event: KeyboardEvent\)[\s\S]*event\.key === "Escape"[\s\S]*setWorkspaceAddMenuOpen\(false\)/,
    /document\.addEventListener\([\s\S]*"pointerdown"[\s\S]*closeWorkspaceAddMenuOnPointerDown[\s\S]*true/,
    /document\.addEventListener\("keydown", closeWorkspaceAddMenuOnKeyDown\)/,
    /window\.addEventListener\("resize", closeWorkspaceAddMenuOnViewportChange\)/,
    /function toggleWorkspaceAddMenu\(\)[\s\S]*workspaceAddButtonRef\.current[\s\S]*getBoundingClientRect\(\)[\s\S]*setWorkspaceAddMenuPosition/,
    /function selectWorkspaceAddMenuItem\([\s\S]*kind: "terminal" \| "browser" \| "file" \| "chat"[\s\S]*setWorkspaceAddMenuOpen\(false\)[\s\S]*openTerminalInWorkspace\(\)[\s\S]*openBrowserInWorkspace\(\)[\s\S]*openFileAnywhereInWorkspace\(\)[\s\S]*void createBlankChatThread\(\)/,
    /aria-label=\{t\("addTab"\)\}[\s\S]*aria-haspopup="menu"[\s\S]*aria-expanded=\{workspaceAddMenuOpen\}[\s\S]*onClick=\{toggleWorkspaceAddMenu\}/,
    /className="workspace-tab-list"[\s\S]*role="tablist"[\s\S]*aria-label=\{t\("workspaceTabs"\)\}/,
    /role="menu"[\s\S]*aria-label=\{t\("addTab"\)\}/,
    /selectWorkspaceAddMenuItem\("terminal"\)[\s\S]*Terminal/,
    /selectWorkspaceAddMenuItem\("browser"\)[\s\S]*Browser/,
    /disabled=\{isCreatingChatThread\}[\s\S]*selectWorkspaceAddMenuItem\("chat"\)[\s\S]*t\("chat"\)/,
    /useEffect\(\(\) => \{\s*if \(selectedThreadId\)/,
    /const selectedThreadWorkspaceTabId = selectedThread[\s\S]*conversationWorkspaceTabId\(selectedThread\.id\)/,
    /return resolveActiveWorkspaceTabId\([\s\S]*workspaceTabs,[\s\S]*current,[\s\S]*selectedThreadWorkspaceTabId/,
    /const visibleWorkspaceTabId = resolveActiveWorkspaceTabId\([\s\S]*workspaceTabs,[\s\S]*activeWorkspaceTabId,[\s\S]*selectedThreadWorkspaceTabId/,
    /workspaceTabs\.find\(\(tab\) => tab\.id === visibleWorkspaceTabId\)/,
    /const active = tab\.id === visibleWorkspaceTabId;/,
    /threads\.some\(\(thread\) => thread\.id === tab\.threadId\)/,
    /const tabThread = getWorkspaceTabThread\(tab, threads\)/,
    /workspace-tab-dot \$\{threadDisplayStatusClass\(tabThread\)\}/,
    /const currentVisibleWorkspaceTabId = resolveActiveWorkspaceTabId\([\s\S]*currentTabs,[\s\S]*activeWorkspaceTabId,[\s\S]*selectedThreadWorkspaceTabId/,
    /closeWorkspaceTabById\(currentTabs, tabId\)/,
    /function activateWorkspaceFallbackTab\(tab: WorkspaceObjectTab \| null\) \{[\s\S]*setActiveWorkspaceTabId\(tab\?\.id \?\? null\)[\s\S]*tab\?\.kind === "conversation"[\s\S]*selectThread\(tab\.threadId\)[\s\S]*tab\?\.kind === "terminal"[\s\S]*setTerminalPanelFocusRequestToken[\s\S]*tab\?\.kind === "file"[\s\S]*loadFilePreview\(tab\.path, \{ preserveRightPanel: true \}\)/,
    /if \(currentVisibleWorkspaceTabId !== tabId\) \{[\s\S]*return;[\s\S]*\}[\s\S]*const fallback =[\s\S]*next\[closingIndex\][\s\S]*activateWorkspaceFallbackTab\(fallback\)/,
    /function pruneMissingWorkspaceBrowserTabs\(browserTabIds: string\[\]\)[\s\S]*tab\.kind === "browser"[\s\S]*tab\.browserTabId[\s\S]*!liveBrowserTabIds\.has\(tab\.browserTabId\)[\s\S]*commitWorkspaceTabs\(next, previousOrder\)[\s\S]*activateWorkspaceFallbackTab/,
    /function bindWorkspaceBrowserTab\([\s\S]*bindWorkspaceTabPlaceholder\(workspaceTabId, nextTab\)/,
    /function bindWorkspaceTerminalTab\([\s\S]*bindWorkspaceTabPlaceholder\(workspaceTabId, nextTab\)/,
    /function bindWorkspaceTabPlaceholder\([\s\S]*setActiveWorkspaceTabId\(\(current\) =>[\s\S]*current === workspaceTabId \? nextTab\.id : current/,
    /function isBrowserTabNotFoundError\(error: unknown\)[\s\S]*browser tab not found/,
    /event\.stopPropagation\(\);[\s\S]*closeWorkspaceTab\(tab\.id,[\s\S]*closeOwnedBrowserTab: true/,
    /async function openFilePathInWorkspace\(target: string\)/,
    /const result = await loadFilePreview\(target, \{ preserveRightPanel: true \}\)/,
    /workspaceTabForFile\(result\.preview, result\.rootId\)/,
    /title: displayPath\.split\("\/"\)\.filter\(Boolean\)\.at\(-1\) \?\? displayPath/,
    /kind: "terminal",[\s\S]*title: "Terminal"/,
    /filePanelView="preview"/,
    /useFileTreeController\(\{[\s\S]*cwd: selectedLocalProjectCwd,[\s\S]*previewActive: rightPanelView === "preview"[\s\S]*threadId: selectedThreadId/,
    /function handleOpenTreeFile\(target: string\) \{[\s\S]*openFilePathInWorkspace\(target\)/,
    /if \(rightPanelView === "preview"\) \{[\s\S]*setRightPanelView\("skills"\)/,
    /activeWorkspaceTab\?\.kind !== "file"/,
    /activeWorkspaceTab\?\.kind !== "browser"/,
    /activeWorkspaceTab\?\.kind !== "terminal"/,
    /const activeTerminalThread =/,
    /thread=\{activeTerminalThread\}/,
    /activeWorkspaceTab\?\.kind === "browser"[\s\S]*<BrowserPanel[\s\S]*variant="workspace"[\s\S]*activeBrowserTabId=\{activeWorkspaceTab\.browserTabId \?\? null\}/,
    /activeWorkspaceTab\?\.kind === "browser"[\s\S]*navigationRequest=\{null\}/,
    /activeWorkspaceTab\?\.kind === "browser"[\s\S]*onBrowserTabIdsChange=\{pruneMissingWorkspaceBrowserTabs\}/,
    /activeWorkspaceTab\?\.kind === "browser"[\s\S]*onWorkspaceBrowserTabBound=\{\(tab\) =>[\s\S]*bindWorkspaceBrowserTab\(activeWorkspaceTab\.id, tab\)/,
    /activeWorkspaceTab\?\.kind === "terminal"[\s\S]*<TerminalPanel[\s\S]*variant="workspace"[\s\S]*activeTerminalTabId=\{activeWorkspaceTab\.terminalTabId \?\? null\}/,
    /activeWorkspaceTab\?\.kind === "terminal"[\s\S]*onWorkspaceTerminalTabBound=\{\(tab\) =>[\s\S]*bindWorkspaceTerminalTab\(activeWorkspaceTab\.id, tab\)/,
    /function gitDiffWorkspaceTabId\(targetId: string\)/,
    /function workspaceTabForGitDiff\([\s\S]*state: GitDiffPreviewState,[\s\S]*\): WorkspaceObjectTab \| null/,
    /kind: "diff"/,
    /gitDiffWorkspaceStateById/,
    /onGitDiffPreviewChange=\{handleGitDiffPreviewChange\}/,
    /activeWorkspaceTab\?\.kind === "diff"[\s\S]*<GitDiffPreviewPanel[\s\S]*diff=\{activeWorkspaceDiffState\.diff\}/,
    /activeWorkspaceTab\?\.kind !== "file"[\s\S]*<FilePreviewPanel[\s\S]*variant="workspace"[\s\S]*gitDiffPreview=\{null\}/,
  ]);
  assert.match(
    filePreviewControllerSource,
    /return \{ preview: nextPreview, rootId: requestRootId \}/,
  );
  assertMatches(fileTreeControllerSource, [
    /\[target\]: payload\.entries/,
    /setExpandedDirectories\(\[\]\);[\s\S]*if \(previewActive && cwd\) \{[\s\S]*loadDirectory\(cwd\)/,
    /const previousPreviewActiveRef = useRef\(previewActive\)/,
    /const wasPreviewActive = previousPreviewActiveRef\.current;[\s\S]*!wasPreviewActive && previewActive && cwd[\s\S]*ensureDirectoryLoaded\(cwd\)/,
    /entriesByPathRef\.current\[target\] \|\|[\s\S]*loadTrackerRef\.current\.loading\.has\(target\)/,
  ]);
  assertDoesNotMatchAny(appSource, [
    /storeWorkspaceTabOrder\(workspaceTabs/,
    /setActiveWorkspaceTabId\(tab\.id\);\s*\}, \[selectedThread\]\)/,
    /workspace-tab-dot \$\{tab\.kind\}/,
    /workspaceTabForFile\(preview, selectedTreeRootIdRef\.current\)/,
    /workspace-tab-subtitle/,
    /filePanelViewRef/,
    /filePanelViewRef\.current === "tree"/,
    /function handleSetRightPanelView\(view: RightPanelView\) \{[\s\S]*ensureFileTreeDirectoryLoaded\(selectedThread\.cwd\)[\s\S]*if \(activeWorkspaceTab\?\.kind === "browser"/,
    /document\.addEventListener\([\s\S]*"scroll"[\s\S]*closeWorkspaceAddMenuOnViewportChange/,
  ]);
  assert.equal(
    appSource.match(/workspaceTabsRef\.current = next;/g)?.length,
    1,
  );
  assert.equal(appSource.match(/setWorkspaceTabs\(next\);/g)?.length, 1);
  assert.equal(
    appSource.match(
      /storedWorkspaceTabOrderRef\.current = storeWorkspaceTabOrder\(/g,
    )?.length,
    1,
  );
  assert.equal(appSource.match(/commitWorkspaceTabs\(next/g)?.length, 7);
  const workspaceBrowserPanelSource = sourceSlice(
    appSource,
    'activeWorkspaceTab?.kind === "browser"',
    'activeWorkspaceTab?.kind === "terminal"',
  );
  assertDoesNotMatchAny(workspaceBrowserPanelSource, [
    /rightPanelView/,
    /effectiveActiveView/,
  ]);
  assertDoesNotMatchAny(appSource, [
    /function openBrowserInWorkspace[\s\S]*setRightPanelView\("skills"\)/,
    /function openTerminalInWorkspace[\s\S]*setRightPanelView\("skills"\)/,
    /setRightPanelViewWithWorkspaceFallback/,
    /browserNativeViewSuppressed/,
  ]);
  assertMatches(appSource, [
    /detachedBrowserTabIds=\{detachedWorkspaceBrowserTabIds\}/,
    /onBrowserTabIdsChange=\{pruneMissingWorkspaceBrowserTabs\}/,
    /detachedTerminalTabIds=\{detachedWorkspaceTerminalTabIds\}/,
    /function handleOpenArtifactUrl\(url: string\)[\s\S]*setRightPanelView\("browser"\)/,
    /function closeWorkspaceTab\([\s\S]*closeOwnedBrowserTab\?: boolean;[\s\S]*closeOwnedTerminalTab\?: boolean;[\s\S]*options\.closeOwnedBrowserTab[\s\S]*closingTab\?\.kind === "browser"[\s\S]*window\.codexDesktop[\s\S]*\.closeBrowserTab\(closingTab\.browserTabId\)/,
    /function closeWorkspaceTab\([\s\S]*options\.closeOwnedTerminalTab[\s\S]*closingTab\?\.kind === "terminal"[\s\S]*window\.codexDesktop[\s\S]*\.closeTerminalTab\(closingTab\.terminalTabId\)/,
    /\.catch\(\(error\) => \{[\s\S]*isBrowserTabNotFoundError\(error\)[\s\S]*return;[\s\S]*setError\(toErrorMessage\(error\)\)/,
    /function closeWorkspaceTab\([\s\S]*const currentVisibleWorkspaceTabId = resolveActiveWorkspaceTabId\([\s\S]*currentTabs,[\s\S]*activeWorkspaceTabId,[\s\S]*selectedThreadWorkspaceTabId,[\s\S]*\);[\s\S]*if \(currentVisibleWorkspaceTabId !== tabId\)[\s\S]*const fallback =[\s\S]*activateWorkspaceFallbackTab\(fallback\)/,
    /className="workspace-tab-close"[\s\S]*onClick=\{\(event\) => \{[\s\S]*closeWorkspaceTab\(tab\.id,[\s\S]*closeOwnedBrowserTab: true,[\s\S]*closeOwnedTerminalTab: true[\s\S]*onKeyDown=\{\(event\) => \{[\s\S]*closeWorkspaceTab\(tab\.id,[\s\S]*closeOwnedBrowserTab: true,[\s\S]*closeOwnedTerminalTab: true/,
    /function handleReturnWorkspaceObjectToRightPanel\([\s\S]*payload\.kind === "browser"[\s\S]*closeWorkspaceTab\(tab\.id\);[\s\S]*setRightPanelView\("browser"\)[\s\S]*setRightPanelBrowserTabFocusRequest/,
  ]);
  assert.doesNotMatch(
    appSource.slice(
      appSource.indexOf("function handleReturnWorkspaceObjectToRightPanel"),
      appSource.indexOf("function handleSetRightPanelView"),
    ),
    /closeOwnedBrowserTab/,
  );
  assert.doesNotMatch(
    appSource.slice(
      appSource.indexOf("function handleReturnWorkspaceObjectToRightPanel"),
      appSource.indexOf("function handleSetRightPanelView"),
    ),
    /closeOwnedTerminalTab/,
  );
  assertMatches(appSource, [
    /function handleThreadAnalysisCommandFocus[\s\S]*openConversationWorkspaceTab\(selectedThread\.id\)[\s\S]*setFocusedConversationItem/,
    /onOpenWorkspaceObject=\{openRightPanelObjectInWorkspace\}/,
    /function lazyRightPanelComponent\(exportName: LazyRightPanelExport\)/,
    /await import\("\.\/components\/RightPanel"\)/,
    /const RightPanel = lazyRightPanelComponent\("RightPanel"\)/,
    /<Suspense[\s\S]*Loading panel\.\.\.[\s\S]*<RightPanel/,
  ]);
  // Only a type-only import of RightPanel stays static: the panel itself is
  // lazy-loaded through the dynamic import above.
  const appFileForImports = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const rightPanelStaticImports = appFileForImports.statements.filter(
    (statement): statement is ts.ImportDeclaration =>
      ts.isImportDeclaration(statement) &&
      statement.moduleSpecifier.getText() === '"./components/RightPanel"',
  );
  assert.equal(rightPanelStaticImports.length, 1, "single static RightPanel import");
  const [rightPanelImport] = rightPanelStaticImports;
  // Every named specifier is type-only (`import { type X }`), so the static
  // import is erased at build time and never pulls the panel into the bundle.
  const namedBindings = rightPanelImport.importClause?.namedBindings;
  assert.ok(namedBindings && ts.isNamedImports(namedBindings), "named import specifiers");
  assert.equal(namedBindings!.elements.length, 1);
  assert.equal(namedBindings!.elements[0]!.name.getText(), "GitDiffPreviewState");
  assert.ok(namedBindings!.elements[0]!.isTypeOnly, "specifier is type-only");
  assertMatches(appSource, [
    /hasWorkspaceObjectDragData\(event\.dataTransfer\)/,
    /const PANEL_RESIZER_WIDTH = 4/,
    /buildSidebarNavigationIndex\(localSidebar, threads\)/,
    /threadSidebarSelectionReveal\(\{[\s\S]*navigationIndex: sidebarNavigationIndex/,
    /reconcileThreadTreeSelectionReveal\(\{/,
    /suppressThreadTreeSelectionReveal\(current, threadId\)/,
    /setThreadTreeExpansionPreference\(/,
    /const conversationCells = useMemo\(\(\) => \{[\s\S]*buildConversationState\([\s\S]*selectedThread[\s\S]*foldConversationActivity\([\s\S]*filterConversationCellsForDisplay\(nextConversationState\.cells\)[\s\S]*\}, \[selectedThread, locale\]\);/,
    /const tabsByThreadId = new Map\([\s\S]*syncConversationWorkspaceTabs\([\s\S]*\}, \[workspaceTabThreadsKey, locale\]\);/,
    /catch \(sendError\) \{\s*setError\(sendError instanceof UiError \? sendError : toErrorMessage\(sendError\)\);/,
  ]);
  assertMatches(rightPanelSource, [
    /type WorkspaceOpenableRightPanelObject/,
    /draggable=\{!collapseLocked && workspaceObjectKindForView\(item\.view\) != null\}/,
    /writeWorkspaceObjectDragData\(event\.dataTransfer, kind\)/,
    /onOpenWorkspaceObject\?\.\(kind\)/,
    /hasWorkspaceObjectDragData\(event\.dataTransfer\)/,
    /detachedBrowserTabIds\?: string\[\]/,
    /onBrowserTabIdsChange\?: \(tabIds: string\[\]\) => void/,
    /detachedTerminalTabIds\?: string\[\]/,
    /onReturnWorkspaceObject\?: \([\s\S]*payload: NonNullable<ReturnType<typeof readWorkspaceObjectDragData>>/,
    /browserTabFocusRequest\?: \{ tabId: string; token: number \} \| null/,
    /terminalTabFocusRequest\?: \{ tabId: string; token: number \} \| null/,
    /detachedBrowserTabIds=\{detachedBrowserTabIds\}/,
    /onBrowserTabIdsChange=\{onBrowserTabIdsChange\}/,
    /detachedTerminalTabIds=\{detachedTerminalTabIds\}/,
  ]);
  assertDoesNotMatchAny(rightPanelSource, [
    /panel-eyebrow/,
    /preview-mode-toggle/,
    /Context mix/,
    /file-object-toolbar/,
    /browserNativeViewSuppressed\?: boolean/,
    /suppressNativeView/,
  ]);
  assertMatches(browserPanelSource, [
    /browserTabDragPayload/,
    /browserTabId: tab\.id/,
    /onOpenBrowserTabInWorkspace/,
    /onBrowserTabIdsChange\?: \(tabIds: string\[\]\) => void/,
    /onWorkspaceBrowserTabBound\?: \(tab: BrowserWorkspaceTabDescriptor\) => void/,
    /activeBrowserTabId\?: string \| null/,
    /variant = "manager"/,
    /variant\?: "manager" \| "workspace"/,
  ]);
  assert.match(terminalPanelSource, /activeTerminalTabId\?: string \| null/);
  assert.match(
    terminalPanelSource,
    /onWorkspaceTerminalTabBound\?: \([\s\S]*WorkspaceObjectDragPayload[\s\S]*\) => void/,
  );
  assertMatches(terminalPanelSource, [
    /const \[terminalStateLoaded, setTerminalStateLoaded\] = useState\(false\)/,
    /setTerminalStateLoaded\(false\)[\s\S]*getTerminalState\(currentThreadId\)[\s\S]*setTerminalStateLoaded\(true\)/,
    /useEffect\(\(\) => \{[\s\S]*isManagerVariant[\s\S]*!terminalStateLoaded[\s\S]*activeTerminalTabId != null[\s\S]*workspaceTerminalCreatePendingRef\.current[\s\S]*return;[\s\S]*createTerminal\(\{ bindWorkspaceTab: true \}\);/,
  ]);
  const browserSelectionSource = sourceSlice(
    browserPanelSource,
    "export function resolveBrowserPanelTabSelection",
    "export function BrowserPanel",
  );
  const selectForSurfaceSource = browserPanelSource.slice(
    browserPanelSource.indexOf("const selectBrowserTabForSurfaceIfNeeded"),
    browserPanelSource.indexOf(
      "useEffect(() => {",
      browserPanelSource.indexOf("const selectBrowserTabForSurfaceIfNeeded"),
    ),
  );
  const navigationRequestSource = browserPanelSource.slice(
    browserPanelSource.indexOf("if (!navigationRequest)"),
    browserPanelSource.indexOf(
      "}, [",
      browserPanelSource.indexOf("if (!navigationRequest)"),
    ),
  );
  const focusBrowserRequestSource = browserPanelSource.slice(
    browserPanelSource.lastIndexOf(
      "useEffect(() => {",
      browserPanelSource.indexOf("!focusBrowserTabRequest"),
    ),
    browserPanelSource.indexOf(
      "}, [",
      browserPanelSource.indexOf("!focusBrowserTabRequest"),
    ),
  );
  const navigateSource = sourceSlice(
    browserPanelSource,
    "const navigate = () => {",
    "const runCommand = (",
  );
  const runCommandSource = sourceSlice(
    browserPanelSource,
    "const runCommand = (",
    "const createTab = () => {",
  );
  const createTabSource = sourceSlice(
    browserPanelSource,
    "const createTab = () => {",
    "const selectTab = (",
  );
  const workspaceCreateTabSource = sourceSlice(
    browserPanelSource,
    "workspaceBrowserTabCreatePendingRef.current = true;",
    "workspaceBrowserTabCreatePendingRef.current = false;",
  );
  const nativeViewLayoutSource = sourceSlice(
    browserPanelSource,
    "const hideBrowserViewIfOwned = () => {",
    "reviewImagePreview,\n    resizing,\n  ]);",
  );
  const nativePreviewSource = sourceSlice(
    browserPanelSource,
    "const requestId = nativePreviewRequestRef.current + 1;",
    "nativePreviewOverlayActive,\n    resizing,\n  ]);",
  );
  const closeReviewImagePreviewStart = browserPanelSource.indexOf(
    "const closeRequestEpoch = reviewImageRequestEpochRef.current;",
  );
  const closeReviewImagePreviewEndMarker =
    "applyBrowserCommandError(error, commandRevision);";
  const closeReviewImagePreviewEnd = browserPanelSource.indexOf(
    closeReviewImagePreviewEndMarker,
    closeReviewImagePreviewStart,
  );
  assert.notEqual(closeReviewImagePreviewStart, -1);
  assert.notEqual(closeReviewImagePreviewEnd, -1);
  const closeReviewImagePreviewSource = browserPanelSource.slice(
    closeReviewImagePreviewStart,
    closeReviewImagePreviewEnd + closeReviewImagePreviewEndMarker.length,
  );
  const managerNewTabButtonSource = sourceSlice(
    browserPanelSource,
    "browser-new-tab-button",
    "{activeTab ? (",
  );
  const surfaceApplySource = sourceSlice(
    browserPanelSource,
    "const applyBrowserState =",
    "const showNativeBrowserView =",
  );
  const managerChromeSource = sourceSlice(
    browserPanelSource,
    "{isManagerVariant ? (",
    "{!isManagerVariant && !workspaceSelectionMissing ? (",
  );
  assertMatches(browserSelectionSource, [
    /const detachedBrowserTabIdSet = new Set\(detachedBrowserTabIds\)/,
    /managerSelectedBrowserTabId \?\? activeTabId/,
    /for \(const tab of tabs\)/,
    /normalizedActiveTab \?\?= threadFilterActive/,
    /isManagerVariant && surfaceActiveTab === null/,
  ]);
  assertMatches(browserPanelSource, [
    /function resolveBrowserPanelTabSelection/,
    /resolveBrowserPanelTabSelection\(\{/,
    /activeTabId: state\.activeTabId/,
    /managerSelectedBrowserTabId/,
    /const tabs = useMemo\(/,
    /const \{[\s\S]*renderedTabs,[\s\S]*activeTab,[\s\S]*managerHasDetachedTabs,[\s\S]*managerActiveTabDetached,[\s\S]*\} = useMemo\(/,
    /const browserTabDragPayload = useCallback\(/,
    /const managerNativeViewBlocked =\s*managerActiveTabDetached \|\|/,
    /managerHasDetachedTabs && activeTab == null/,
    /const shouldHideNativeView =[\s\S]*managerNativeViewBlocked/,
    /const shouldHideNativeView =[\s\S]*workspaceSelectionMissing[\s\S]*managerNativeViewBlocked/,
    /const shouldHideNativeView =[\s\S]*managerNativeViewBlocked \|\|[\s\S]*activeTab == null;/,
    /const workspaceSelectionMissing = !isManagerVariant && activeTab == null/,
    /workspaceBrowserTabCreatePendingRef\.current/,
    /const existingTabIds = new Set\([\s\S]*stateRef\.current\.tabs\.map\(\(tab\) => tab\.id\)[\s\S]*\);/,
    /createBrowserTab\(\{[\s\S]*activate: false,[\s\S]*threadId: relatedThreadId,[\s\S]*\}\)[\s\S]*resolveCreatedWorkspaceBrowserTab\([\s\S]*normalizedState\.tabs,[\s\S]*existingTabIds,[\s\S]*\)[\s\S]*showNativeBrowserView\(browserApi, createdTab\)[\s\S]*onWorkspaceBrowserTabBound\?\.\(\{[\s\S]*browserTabId: createdTab\.id/,
    /if \(workspaceSelectionMissing\) \{[\s\S]*return;[\s\S]*\}[\s\S]*const normalized = normalizeBrowserUrl\(address\)/,
    /if \(workspaceSelectionMissing\) \{[\s\S]*return;[\s\S]*\}[\s\S]*const browserApi = currentBrowserPanelApi\(\)/,
    /function nextBrowserPanelSurfaceId\(\)/,
    /const browserSurfaceIdRef = useRef\(nextBrowserPanelSurfaceId\(\)\)/,
    /hideBrowserView\(\{ surfaceId \}\)/,
    /const browserSurfaceRef = useRef\(\{/,
    /detachedBrowserTabIds/,
    /const onBrowserTabIdsChangeRef = useRef\(onBrowserTabIdsChange\)/,
    /onBrowserTabIdsChangeRef\.current = onBrowserTabIdsChange/,
    /onBrowserTabIdsChangeRef\.current\?\.[\s\S]*normalizedState\.tabs\.map\(\(tab\) => tab\.id\)/,
    /const addressInputFocusedRef = useRef\(false\)/,
    /const lastAddressTabIdRef = useRef<string \| null>\(null\)/,
    /const syncAddressFromTab = \(/,
    /addressInputFocusedRef\.current && !tabChanged/,
    /const handleAddressInputBlur = \([\s\S]*event: React\.FocusEvent<HTMLInputElement>,[\s\S]*\) => \{/,
    /event\.currentTarget\.form\?\.contains\(nextFocusedElement\)[\s\S]*return;[\s\S]*syncAddressFromTab\(activeTab\)/,
    /onFocus=\{\(\) => \{[\s\S]*addressInputFocusedRef\.current = true/,
    /aria-label=\{tBrowser\("url"\)\}[\s\S]*onBlur=\{handleAddressInputBlur\}/,
    /aria-label=\{tBrowser\("workspaceUrl"\)\}[\s\S]*onBlur=\{handleAddressInputBlur\}/,
    /isManagerVariant \? "browser-panel-manager" : "browser-panel-workspace"/,
    /!isManagerVariant && !workspaceSelectionMissing \? \([\s\S]*browser-toolbar browser-toolbar-workspace[\s\S]*aria-label=\{tBrowser\("workspaceUrl"\)\}[\s\S]*\) : null/,
    /<div ref=\{viewportRef\} className="browser-native-viewport">/,
  ]);
  assertDoesNotMatchAny(rightPanelSource, [/nativeViewSuppressed/]);
  assertDoesNotMatchAny(browserPanelSource, [
    /nativeViewSuppressed/,
    /runCommand\([\s\S]*selectBrowserTab\(activeBrowserTabId\)/,
  ]);
  assertMatches(selectForSurfaceSource, [
    /if \(!isManagerVariant\) \{[\s\S]*return;[\s\S]*\}/,
    /selectBrowserTab\(targetTabId\)/,
  ]);
  assertDoesNotMatchAny(selectForSurfaceSource, [/activeBrowserTabId/]);
  assertDoesNotMatchAny(focusBrowserRequestSource, [/nativeViewSuppressed/]);
  assertDoesNotMatchAny(navigationRequestSource, [/nativeViewSuppressed/]);
  assert.match(
    browserPanelSource,
    /useLayoutEffect\(\(\) => \{[\s\S]*latestNavigationRequestTokenRef\.current = navigationRequest\?\.token \?\? null;[\s\S]*\}, \[navigationRequest\]\)/,
  );
  assert.match(
    appSource,
    /browserNavigationRequestTokenRef\.current \+= 1;[\s\S]*setBrowserNavigationRequest\(\{[\s\S]*threadId: selectedThreadIdRef\.current,[\s\S]*token: browserNavigationRequestTokenRef\.current/,
  );
  assertMatches(navigationRequestSource, [
    /claimedNavigationRequestTokensRef\.current\.has\(navigationRequest\.token\)/,
    /const normalized = normalizeBrowserUrl\(navigationRequest\.url\)/,
    /completeBrowserNavigationRequest\(\{[\s\S]*requestToken,[\s\S]*latestNavigationRequestTokenRef\.current === token/,
    /runBrowserNavigationRequest\(\{[\s\S]*normalizedUrl: normalized\.url,[\s\S]*threadId: navigationRequest\.threadId/,
    /onHandled: \(token\) => onNavigationRequestHandled\?\.\(token\)/,
  ]);
  assertDoesNotMatchAny(navigationRequestSource, [
    /workspaceSelectionMissing[\s\S]*return/,
    /managerHasDetachedTabs[\s\S]*return/,
  ]);
  assertDoesNotMatchAny(navigateSource, [/nativeViewSuppressed/]);
  assertDoesNotMatchAny(runCommandSource, [/nativeViewSuppressed/]);
  assert.match(
    createTabSource,
    /createBrowserTab\(\{ threadId: relatedThreadId \}\)/,
  );
  assertMatches(workspaceCreateTabSource, [
    /const commandRevision = lastAppliedBrowserStateRevisionRef\.current/,
    /createBrowserTab\(\{[\s\S]*activate: false,[\s\S]*threadId: relatedThreadId/,
    /applyBrowserCommandError\([\s\S]*commandError,[\s\S]*commandRevision/,
    /showNativeBrowserView\(browserApi, createdTab\)\.catch\([\s\S]*applyBrowserCommandError/,
  ]);
  assertMatches(nativeViewLayoutSource, [
    /hideBrowserView\(\{ surfaceId \}\)[\s\S]*applyBrowserCommandError/,
    /setBrowserViewBounds\(bounds\)[\s\S]*applyBrowserCommandError/,
    /showBrowserView\(bounds\)[\s\S]*applyBrowserCommandError/,
  ]);
  assertMatches(nativePreviewSource, [
    /const commandRevision = lastAppliedBrowserStateRevisionRef\.current/,
    /showNativeBrowserView\(browserApi\)\.catch\([\s\S]*nativePreviewRequestRef\.current === requestId[\s\S]*applyBrowserCommandError/,
    /hideBrowserView\(\{ surfaceId \}\)[\s\S]*nativePreviewRequestRef\.current === requestId[\s\S]*applyBrowserCommandError/,
  ]);
  assertMatches(closeReviewImagePreviewSource, [
    /const commandRevision =[\s\S]*lastAppliedBrowserStateRevisionRef\.current/,
    /closeReviewImagePreview\?\.\(/,
    /reviewImageRequestEpochRef\.current === closeRequestEpoch/,
    /applyBrowserCommandError\(error, commandRevision\)/,
  ]);
  assert.match(managerNewTabButtonSource, /disabled=\{!hasBrowserApi\}/);
  assert.match(
    managerNewTabButtonSource,
    /browser-new-tab-button workspace-tab-add-button/,
  );
  assert.match(
    browserPanelSource,
    /<div className="browser-tabs">[\s\S]*browser-new-tab-button[\s\S]*<\/button>[\s\S]*<\/div>[\s\S]*<\/div>/,
  );
  assert.doesNotMatch(
    browserPanelSource.slice(
      browserPanelSource.indexOf('<div className="browser-tabs">'),
      browserPanelSource.indexOf('<button\n              type="button"\n              className="browser-icon-button browser-new-tab-button workspace-tab-add-button"'),
    ),
    /<\/div>\s*$/,
  );
  assertMatches(surfaceApplySource, [
    /shouldApplyBrowserStateRevision\([\s\S]*lastAppliedBrowserStateRevisionRef\.current,[\s\S]*nextState\.revision[\s\S]*\)[\s\S]*return stateRef\.current/,
    /lastAppliedBrowserStateRevisionRef\.current = nextState\.revision[\s\S]*projectBrowserPanelStateForSurface/,
    /projectBrowserPanelStateForSurface\([\s\S]*nextState,[\s\S]*browserSurfaceRef\.current/,
    /const \{ normalizedState, normalizedActiveTab, surfaceActiveTab \}/,
    /syncAddressFromTab\(surfaceActiveTab\)/,
    /shouldClearBrowserLocalError\(normalizedState, normalizedActiveTab\)/,
  ]);
  assert.ok(
    surfaceApplySource.indexOf("shouldApplyBrowserStateRevision") <
      surfaceApplySource.indexOf("projectBrowserPanelStateForSurface"),
    "stale Browser state must be rejected before projection or UI side effects",
  );
  assertDoesNotMatchAny(surfaceApplySource, [/\.find\(/, /\.filter\(/]);
  assertMatches(navigateSource, [
    /await selectBrowserTabForSurfaceIfNeeded\(browserApi\)/,
    /await showNativeBrowserView\(browserApi\)/,
    /navigateBrowserView\(\{[\s\S]*target: normalized\.url,[\s\S]*surfaceId: browserSurfaceIdRef\.current,[\s\S]*tabId: activeTab\?\.id \?\? null/,
  ]);
  assertDoesNotMatchAny(navigationRequestSource, [
    /navigateBrowserView\(\{[\s\S]*tabId: activeTab\?\.id \?\? null/,
    /tabId:\s*null/,
  ]);
  assertMatches(managerChromeSource, [
    /browser-tab-strip/,
    /\{activeTab \? \(/,
    /browser-toolbar/,
    /BrowserStatusRow/,
  ]);
  assertMatches(rightPanelSource, [
    /useGitDiffPreviewController\(\{[\s\S]*cwd: thread\?\.cwd \?\? null,[\s\S]*workspaceTabsEnabled,[\s\S]*\}\)/,
    /clearGitDiffPreview,[\s\S]*fileSourcePanelView,[\s\S]*gitDiffPreview,[\s\S]*openGitCommitFileDiff,[\s\S]*openGitFileDiff/,
    /onOpenCommitFileDiff=\{openGitCommitFileDiff\}/,
    /onOpenDiff=\{openGitFileDiff\}/,
    /clearGitDiffPreview,[\s\S]*openTreeFile: onOpenTreeFile/,
    /gitDiffPreview=\{[\s\S]*workspaceTabsEnabled \? null : gitDiffPreview\.diff[\s\S]*\}/,
    /filePanelView=\{fileSourcePanelView\}/,
    /export type \{ GitDiffPreviewState \} from "\.\/useGitDiffPreviewController";/,
    /variant = "manager"/,
    /variant\?: "manager" \| "workspace"/,
    /preview-workspace-status-bar/,
    /!isWorkspaceVariant \? \([\s\S]*panel-content-header preview-header/,
  ]);
  assertDoesNotMatchAny(rightPanelSource, [
    /gitDiffRequestSequenceRef/,
    /gitDiffRequestScopeByTargetRef/,
    /gitDiffBasePreviewKey/,
    /readGitFileDiff\(/,
    /readGitCommitFileDiff\(/,
    /function beginGitDiffRequest/,
    /function isCurrentGitDiffRequest/,
  ]);
  assertMatches(gitDiffPreviewControllerSource, [
    /export type GitDiffPreviewSnapshot/,
    /export type GitDiffPreviewState/,
    /createGitDiffPreviewLifecycle\(\{/,
    /const requestScopeByTarget = new Map<string, number>\(\)/,
    /if \(exclusive\) \{[\s\S]*requestScopeByTarget\.clear\(\)/,
    /if \(!configuration\.workspaceTabsEnabled\) \{[\s\S]*requestScopeByTarget\.clear\(\)/,
    /const targetId = `worktree:\$\{cwd\}:\$\{mode\}:\$\{change\.originalPath \?\? ""\}:\$\{change\.path\}`/,
    /const targetId = `commit:\$\{cwd\}:\$\{commit\.hash\}:\$\{file\.originalPath \?\? ""\}:\$\{file\.path\}`/,
    /readGitFileDiff\(cwd,/,
    /readGitCommitFileDiff\(cwd,/,
    /useLayoutEffect\(\(\) => \{[\s\S]*lifecycle\.configure\(/,
    /useLayoutEffect\(\(\) => \(\) => lifecycle\.dispose\(\), \[lifecycle\]\)/,
  ]);
  assert.doesNotMatch(
    gitDiffPreviewControllerSource,
    /useEffect\(\(\) => \(\) => lifecycle\.dispose\(\), \[lifecycle\]\)/,
  );
  assertMatches(panelsSource, [
    /data-thread-id/,
    /scrollIntoView\(\{ block: "nearest" \}\)/,
  ]);
  assert.match(agentTreeSource, /data-thread-id=\{node\.threadId\}/);
  assert.doesNotMatch(appSource, /WORKSPACE_TAB_LABELS/);
  assertMatches(appSource, [
    /<FilePreviewPanel/,
    /<BrowserPanel/,
    /<TerminalPanel/,
  ]);
  // The desktop grid is sidebar | 4px | conversation | 4px | right panel.
  const appFile = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const gridTemplates = findNodes(appFile, ts.isPropertyAssignment).filter(
    (property) => ts.isIdentifier(property.name) && property.name.text === "gridTemplateColumns",
  );
  const desktopGrid = gridTemplates.find((property) =>
    property.initializer.getText().includes("PANEL_RESIZER_WIDTH"),
  );
  assert.ok(desktopGrid, "desktop grid template");
  const gridText = templateText(desktopGrid!.initializer).replace(/\s+/g, "");
  assert.equal(
    gridText,
    "${sidebarWidth}px${PANEL_RESIZER_WIDTH}pxminmax(0,1fr)${PANEL_RESIZER_WIDTH}px${effectiveRightPanelCollapsed?RIGHT_PANEL_COLLAPSED_WIDTH:rightPanelWidth}px",
  );
  assertMatches(stylesSource, [
    /\.workspace-tab-panel > \.conversation-panel/,
    /width: 100%;/,
    /\.workspace-tab-panel > \.conversation-panel,[\s\S]*\.workspace-tab-panel > \.browser-panel \{[\s\S]*border-top: 0;[\s\S]*box-shadow: none;[\s\S]*background-image: none;/,
    /\.workspace-tab-strip \{[\s\S]*gap: 6px;[\s\S]*border-bottom: 0;[\s\S]*box-shadow: none;/,
    /\.workspace-tab-list \{[\s\S]*flex: 1 1 auto;[\s\S]*min-width: 0;[\s\S]*overflow-x: auto;/,
    /\.workspace-tab \{[\s\S]*border: 0;[\s\S]*border-radius: 999px;[\s\S]*background: rgba\(28, 25, 23, 0\.045\);/,
    /\.workspace-tab\.active \{[\s\S]*background: rgba\(15, 118, 110, 0\.12\);[\s\S]*box-shadow: inset 0 0 0 1px/,
    /\.workspace-tab-add-button \{[\s\S]*width: 28px;[\s\S]*border-radius: 999px;[\s\S]*background: rgba\(28, 25, 23, 0\.045\);/,
    /\.workspace-tab-add-button:hover,[\s\S]*\.workspace-tab-add-button\.active \{[\s\S]*background: rgba\(15, 118, 110, 0\.12\);/,
    /\.workspace-tab-add-menu \{[\s\S]*position: fixed;[\s\S]*width: 224px;[\s\S]*border-radius: 10px;/,
    /\.workspace-tab-add-menu-item \{[\s\S]*min-height: 42px;[\s\S]*border-radius: 8px;/,
    /\.workspace-tab-add-menu-label \{[\s\S]*font-size: 12px;[\s\S]*font-weight: 700;/,
    /\.browser-panel-workspace \{[\s\S]*background: #ffffff;/,
    /\.browser-toolbar-workspace \{[\s\S]*border-bottom: 0;[\s\S]*box-shadow: none;/,
    /\.browser-panel-workspace \.browser-native-viewport \{[\s\S]*min-height: 0;/,
    /\.terminal-panel-workspace \{[\s\S]*background: #f5f3f0;/,
    /\.terminal-panel-workspace \.terminal-viewport-shell \{[\s\S]*border-top: 0;[\s\S]*box-shadow: none;/,
    /\.preview-workspace-status-bar \{[\s\S]*min-height: 34px;/,
    /\.preview-panel-workspace > \.preview-editor-shell > \.preview-utility-strip,[\s\S]*display: none;/,
    /\.git-section-header \{[\s\S]*background: var\(--git-surface-raised\);/,
    /\.git-graph-row:hover \{[\s\S]*background: var\(--git-surface-hover\);/,
    /\.workspace-tab-strip \{[\s\S]*border-bottom: 0;/,
    /\.browser-tab-strip \{[\s\S]*display: flex;[\s\S]*min-height: 38px;[\s\S]*padding: 5px 8px;/,
    /\.browser-tabs \{[\s\S]*flex: 1 1 auto;[\s\S]*min-width: 0;[\s\S]*overflow-x: auto;/,
    /\.browser-tab-shell \{[\s\S]*border: 0;[\s\S]*border-radius: 999px;[\s\S]*background: rgba\(28, 25, 23, 0\.045\);/,
    /\.browser-tab-shell\.active \{[\s\S]*background: rgba\(15, 118, 110, 0\.12\);[\s\S]*box-shadow: inset 0 0 0 1px/,
    /\.browser-tab-close \{[\s\S]*width: 0;[\s\S]*flex: 0 0 0;[\s\S]*margin-left: -6px;[\s\S]*opacity: 0;[\s\S]*pointer-events: none;/,
    /\.browser-tab-shell\.active \.browser-tab-close,[\s\S]*\.browser-tab-shell:hover \.browser-tab-close,[\s\S]*\.browser-tab-shell:focus-within \.browser-tab-close \{[\s\S]*width: 18px;[\s\S]*flex: 0 0 18px;[\s\S]*margin-left: 2px;[\s\S]*opacity: 1;[\s\S]*pointer-events: auto;/,
  ]);
  assertDoesNotMatchAny(stylesSource, [
    /\.workspace-tab:active \{[\s\S]*cursor:/,
    /\.workspace-tab-list\s*\{[^}]*max-width:/,
  ]);
  for (const [selector, nextSelector] of [
    [".workspace-tab {", ".workspace-tab:hover"],
    [".workspace-tab-close {", ".workspace-tab-close:hover"],
    [".workspace-tab-add-button {", ".workspace-tab-add-button:hover"],
    [".workspace-tab-add-menu-item {", ".workspace-tab-add-menu-item:hover"],
    [".git-icon-button {", ".git-icon-button:hover"],
    [".drag-scroll-region {", ".drag-scroll-region.is-dragging"],
    [".git-graph-row-main {", ".git-graph-lanes"],
    [".git-change-group-header {", ".git-change-count {"],
    [
      ".git-change-row.clickable:hover",
      ".git-change-row.clickable:focus-visible",
    ],
  ] as const) {
    assert.doesNotMatch(
      cssBlock(stylesSource, selector, nextSelector),
      /cursor:/,
    );
  }
  assertMatches(stylesSource, [
    /UI polish: right panel content keeps structure without extra 1px separator lines\./,
    /\.right-panel \.panel-rail,[\s\S]*\.right-panel \.terminal-viewport-shell \{[\s\S]*border-top: 0;[\s\S]*border-bottom: 0;/,
    /\.right-panel \.panel-rail \{[\s\S]*border-left: 0;/,
    /\.panel-rail-button\.active \{[\s\S]*background: rgba\(28, 25, 23, 0\.05\);/,
    /\.panel-rail-button\.active::after \{[\s\S]*background: #d97706;/,
    /\.workspace-tab-panel > \.conversation-panel,\s*\.conversation-panel,\s*\.conversation-scroll \{[\s\S]*border-top: 0;[\s\S]*box-shadow: none;/,
    /\.sidebar \{[\s\S]*border-right: 0;/,
    /\.conversation-scroll \{[\s\S]*background: #ffffff;[\s\S]*background-image: none;/,
    /\.compact-row::before \{[\s\S]*display: none;/,
    /\.panel-resizer \{[\s\S]*background: transparent;/,
    /\.panel-resizer::before \{[\s\S]*left: 50%;[\s\S]*width: 1px;[\s\S]*background: rgba\(16, 24, 40, 0\.08\);/,
    /\.panel-resizer:hover::before \{[\s\S]*background: rgba\(217, 119, 6, 0\.42\);/,
    /\.is-resizing-panels \.panel-resizer::before \{[\s\S]*background: rgba\(217, 119, 6, 0\.68\);/,
  ]);
  assert.match(appSource, /const PANEL_RESIZER_WIDTH = 4/);
  assertMatches(stylesSource, [
    /\.panel-content-header \{[\s\S]*min-height: 34px;[\s\S]*padding: 6px 10px;/,
    /\.workspace-tab-dot\.doing/,
    /\.workspace-tab-dot\.waiting-subagent/,
    /\.workspace-tab-dot\.waiting-eventtool/,
    /\.workspace-tab-dot\.waiting-subscription/,
    /\.workspace-tab-dot\.blocked/,
    /\.workspace-tab-dot\.active/,
    /\.workspace-tab-dot\.running/,
    /\.workspace-tab-dot\.completed/,
    /\.workspace-tab-dot\.inactive/,
    /\.workspace-tab-close \{[\s\S]*-webkit-app-region: no-drag;/,
    /\.workspace-tab-add-button \{[\s\S]*-webkit-app-region: no-drag;/,
    /\.workspace-tab-add-menu \{[\s\S]*-webkit-app-region: no-drag;/,
  ]);
  // The workspace tab close button is hidden AND collapsed (no reserved
  // width or margin) unless the tab is active, hovered or holds keyboard
  // focus; only then does it take up its 18px box again.
  assertMatches(stylesSource, [
    /\.workspace-tab-close \{[\s\S]*width: 0;[\s\S]*flex: 0 0 0;[\s\S]*margin-left: -6px;[\s\S]*opacity: 0;[\s\S]*pointer-events: none;[\s\S]*-webkit-app-region: no-drag;/,
    /\.workspace-tab\.active \.workspace-tab-close,[\s\S]*\.workspace-tab:hover \.workspace-tab-close,[\s\S]*\.workspace-tab:focus-within \.workspace-tab-close \{[\s\S]*width: 18px;[\s\S]*flex: 0 0 18px;[\s\S]*margin-left: 2px;[\s\S]*opacity: 1;[\s\S]*pointer-events: auto;/,
  ]);
  // Same contract via the parsed stylesheet: collapsed box + hidden by
  // default, full 18px box + visible only on active / hover / focus-within.
  const stylesCss = readCss(new URL("../styles.css", import.meta.url));
  assertCssDeclarations(stylesCss, ".workspace-tab-close", {
    width: "0",
    height: "18px",
    flex: "0 0 0",
    "margin-left": "-6px",
    opacity: "0",
    "pointer-events": "none",
  });
  for (const reveal of [
    ".workspace-tab.active .workspace-tab-close",
    ".workspace-tab:hover .workspace-tab-close",
    ".workspace-tab:focus-within .workspace-tab-close",
  ]) {
    assertCssDeclarations(stylesCss, reveal, {
      width: "18px",
      flex: "0 0 18px",
      "margin-left": "2px",
      opacity: "1",
      "pointer-events": "auto",
    });
  }
  assertDoesNotMatchAny(stylesSource, [
    /\.file-object-toolbar/,
    /\.panel-eyebrow/,
    /\.preview-mode-toggle/,
    /\.conversation-header/,
    /\.conversation-panel[^{]*\{[^}]*border-right:/,
    /\.conversation-panel[^{]*\{[^}]*border-top:(?![ \t]*0[ \t]*;)/,
    /\.conversation-panel[^{]*\{[^}]*box-shadow:(?![ \t]*none[ \t]*;)/,
    /\.conversation-scroll[^{]*\{[^}]*border-top:(?![ \t]*0[ \t]*;)/,
    /\.conversation-scroll[^{]*\{[^}]*box-shadow:(?![ \t]*none[ \t]*;)/,
    /\.workspace-tab-panel[^{]*\{[^}]*border-right:/,
    /\.workspace-tab-panel\s*\{[^}]*border-top:/,
    /\.workspace-tab-panel\s*\{[^}]*box-shadow:/,
    /\.workspace-tab-strip\s*\{[^}]*border-bottom:(?![ \t]*0[ \t]*;)/,
  ]);
  // The compact row's ::before stays hidden: no position/height/gradient
  // decoration (the old comma-selector slice had silently gone vacuous).
  const compactRowCss = readCss(new URL("../styles.css", import.meta.url));
  for (const rule of compactRowCss) {
    if (!rule.selector.startsWith(".compact-row::before")) continue;
    for (const property of ["top", "height", "background"]) {
      const value = rule.declarations.get(property) ?? "";
      assert.equal(
        value.includes("linear-gradient"),
        false,
        `${rule.selector} must not paint a gradient`,
      );
      if (property !== "background") {
        assert.equal(
          rule.declarations.has(property),
          false,
          `${rule.selector} must not declare ${property}`,
        );
      }
    }
  }
  assertDoesNotMatchAny(stylesSource, [
    /\.workspace-main \{[^}]*border-right:/,
    /\.composer-shell \{[^}]*border-top:/,
    /\.composer-shell \{[^}]*box-shadow:/,
    /scrollbar[^{}]*(?::focus|:focus-within|:active)[^{]*\{/,
    /(?::focus|:focus-within|:active)[^{]*::-[^{]*scrollbar/,
  ]);
});

test("right panel terminal rail click is the explicit terminal panel focus source", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  const text = compactText(rightPanel);
  assert.ok(
    text.includes(
      "const[terminalPanelFocusRequestToken,setTerminalPanelFocusRequestToken]",
    ),
    "terminal focus request token state",
  );
  assert.ok(text.includes("focusPanelRequestToken={terminalPanelFocusRequestToken}"));
  // The rail click bumps the token that requests terminal focus.
  const railBranch = findIfStatement(
    rightPanel,
    (statement) => statement.expression.getText().replace(/\s+/g, "") === 'item.view==="terminal"',
  );
  assert.ok(railBranch, "terminal rail branch");
  const railText = compactText(railBranch!.thenStatement);
  assert.ok(
    railText.includes("setTerminalPanelFocusRequestToken((current)=>current+1)"),
    "rail click bumps the focus request token",
  );
});

test("targeted terminal focus waits for the selected tab to become active", () => {
  const request = { token: 2, tabId: "target-tab" };

  assert.equal(
    shouldApplyTerminalViewportFocusRequest({
      request,
      lastAppliedToken: 1,
      activeTabId: "old-tab",
      terminalAvailable: true,
    }),
    false,
  );
  assert.equal(
    shouldApplyTerminalViewportFocusRequest({
      request,
      lastAppliedToken: 1,
      activeTabId: "target-tab",
      terminalAvailable: false,
    }),
    false,
  );
  assert.equal(
    shouldApplyTerminalViewportFocusRequest({
      request,
      lastAppliedToken: 1,
      activeTabId: "target-tab",
      terminalAvailable: true,
    }),
    true,
  );
  assert.equal(
    shouldApplyTerminalViewportFocusRequest({
      request,
      lastAppliedToken: 2,
      activeTabId: "target-tab",
      terminalAvailable: true,
    }),
    false,
  );
});

test("renders compact context budget without category pills", () => {
  const thread = makeThread([]);
  thread.contextUsage = {
    totalBytes: 4000,
    budgetTokens: 800,
    budgetContextWindow: 40_000,
    budgetUsedPercent: 2,
    compactTriggerTokens: 32_000,
    categories: {
      compact: 0,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 200,
      toolCalls: 3800,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
    loadedSkills: {
      loadedCount: 0,
      totalCount: 0,
      skills: [],
    },
    toolBreakdown: {
      applyPatch: { input: 1200, output: 300 },
      fileOperations: { input: 0, output: 0 },
      commands: { input: 700, output: 300 },
      interAgent: { input: 200, output: 300 },
      searchMedia: { input: 0, output: 0 },
      otherTools: { input: 0, output: 0 },
    },
  };

  const markup = renderRightPanel(thread);

  assert.doesNotMatch(markup, /Tool I\/O Detail/);
  assert.doesNotMatch(markup, /estimated/);
  assert.match(markup, /class="ta__sec ta__sec-context"/);
  assert.match(markup, /<p class="ta__ctx-value">2%<\/p>/);
  assert.doesNotMatch(markup, /context-category-pill|context-category-row/);
  assert.doesNotMatch(markup, /Tool Inputs &amp; Results/);
  assert.doesNotMatch(markup, /in 1\.2 KB \/ out 300 B/);
});

test("renders flat agenda occurrences with full accessible dates and original rules", () => {
  const markup = renderScheduleAgendaLayout(false);
  assert.equal((markup.match(/<button/g) ?? []).length, 1);
  assert.match(markup, /dateTime="2026-07-13T09:00:00.000Z"/i);
  assert.match(markup, /aria-label="[^"]*2026[^"]*"/);
  assert.doesNotMatch(markup, /schedule-agenda-date|Today|Tomorrow/);
  assert.match(markup, /standup ping/);
  assert.match(markup, /Every 6 hours/);
});

test("renders schedule agenda with an overall disclosure header", () => {
  const markup = renderScheduleAgendaLayout(false);

  assert.match(markup, /aria-label="Upcoming schedule events"/);
  assert.match(markup, /aria-expanded="true"/);
  assert.match(markup, /aria-controls="schedule-agenda-groups"/);
  assert.match(markup, /Upcoming/);
  assert.match(markup, /2 items/);
  assert.match(markup, /schedule-agenda-timezone/);
  assert.match(markup, /2026/);
  assert.match(markup, /standup ping/);
  assert.match(markup, /daily digest/);
});

test("collapses the whole schedule agenda without rendering date rows", () => {
  const markup = renderScheduleAgendaLayout(true);

  assert.match(markup, /aria-expanded="false"/);
  assert.match(markup, /Upcoming/);
  assert.match(markup, /2 items/);
  assert.doesNotMatch(markup, /Today/);
  assert.doesNotMatch(markup, /Tomorrow/);
  assert.doesNotMatch(markup, /standup ping/);
  assert.doesNotMatch(markup, /daily digest/);
});

test("toggles the whole schedule agenda from the agenda header", () => {
  let clicked = false;
  let element: ReturnType<typeof ScheduleAgendaLayout> = null;
  function CaptureLayout() {
    element = ScheduleAgendaLayout({
    groups: makeScheduleAgendaGroups(),
    collapsed: false,
    onToggleCollapsed: () => {
      clicked = true;
    },
    });
    return element;
  }
  renderToStaticMarkup(<CaptureLayout />);
  if (element === null) {
    throw new Error("schedule agenda layout should render");
  }
  const [button] = React.Children.toArray(
    ((element as React.ReactElement).props as { children: React.ReactNode }).children,
  ) as React.ReactElement<{ onClick: () => void }>[];

  button.props.onClick();
  assert.equal(clicked, true);
});

test("flat agenda preserves separate same-day events and occurrence identities", () => {
  const groups = makeScheduleAgendaGroups();
  groups[0]!.items.push({ ...groups[0]!.items[0]!, id: "other", startsAt: "2026-07-13T10:00:00.000Z" });
  const markup = renderToStaticMarkup(<ScheduleAgendaLayout groups={groups} collapsed={false} onToggleCollapsed={() => {}} />);
  assert.equal((markup.match(/class="schedule-agenda-row"/g) ?? []).length, 3);
  assert.equal((markup.match(/class="schedule-agenda-label">standup ping/g) ?? []).length, 2);
  assert.ok(markup.indexOf('data-occurrence-id="other"') > markup.indexOf('data-occurrence-id="schedule-1:'));
  assert.match(markup, /3 items/);
});

test("empty agenda groups hide the entire upcoming surface", () => {
  assert.equal(renderToStaticMarkup(<ScheduleAgendaLayout groups={[]} collapsed={false} onToggleCollapsed={() => {}} />), "");
});

test("skill kind and actual load count share one badge with complete accessible meaning", () => {
  for (const kind of ["implicit", "explicit"] as const) {
    for (const loadCount of [0, 1, 2, 1000000]) {
      const markup = renderToStaticMarkup(<SkillLoadBadge skill={{ kind, loadCount }} />);
      assert.match(markup, new RegExp(`aria-hidden="true">${kind === "implicit" ? "Implicit" : "Explicit"} · ${loadCount}`));
      assert.ok(markup.includes(`skill, loaded ${loadCount} time${loadCount === 1 ? "" : "s"}`));
      assert.doesNotMatch(markup, /tabindex|title=/);
    }
    for (const loadCount of [undefined, null, NaN, Infinity, -1, 1.5]) {
      const markup = renderToStaticMarkup(<SkillLoadBadge skill={{ kind, loadCount }} />);
      assert.match(markup, /load count unavailable/);
      assert.doesNotMatch(markup, / · |loaded [01] time/);
    }
  }
});

test("does not render todo items inside thread analysis", () => {
  const markup = renderRightPanel(makeThread([]), "skills");

  assert.match(markup, /Thread Analysis/);
  assertDoesNotMatchAny(markup, [
    /current-plan-card/,
    /plan-status-label/,
    /No plan published yet\./,
    /analysis-section-title">Plan</,
    /Plan Work/,
    /Execution Queue/,
    /Open Project/,
    /New Task/,
    /Wire plan into analysis/,
    /Move the existing work queue into the analysis view\./,
    /\/my_codex\/owner_dev/,
    /No tasks for this filter/,
    /Todo List/,
    /Todo Board/,
  ]);
});

test("Git rail does not present conversation changes as a repository count before snapshot load", () => {
  const markup = renderRightPanel(
    makeThread([
      {
        type: "fileChange",
        id: "change-1",
        status: "completed",
        changes: [
          { path: "/tmp/src/app.tsx", kind: "modified" },
          { path: "/tmp/README.md", kind: "added" },
        ],
      },
      {
        type: "fileChange",
        id: "change-2",
        status: "completed",
        changes: [{ path: "/tmp/src/app.tsx", kind: "deleted" }],
      },
    ]),
    "git");

  assertMatches(markup, [
    /Git graph/,
    /Graph/,
    /graph-toolbar/,
    />Auto</,
    /Changes/,
    /aria-expanded="true"/,
    /Collapse Changes/,
    /Select Git branch or ref/,
    /Refresh Git view/,
    /Resize Git graph and changes panes/,
  ]);
  assertDoesNotMatchAny(markup, [
    /panel-rail-badge/,
    /Focus current Git ref/,
    /Fetch Git refs/,
    /Pull Git refs/,
    /More Git actions/,
    /Thread File Deltas/,
    /git-section-marker/,
  ]);
  // The graph header has no toggle/collapse affordance, so it must not render
  // a static chevron; only the Changes header carries the real disclosure.
  assert.equal((markup.match(/git-section-toggle/g) ?? []).length, 1);
  assert.match(markup, /Collapse Changes/);
  assert.match(markup, /aria-expanded="true"/);
  const graphHeader = markup.slice(
    markup.indexOf("git-section-header graph-toolbar"),
    markup.indexOf("git-graph-list"),
  );
  assert.doesNotMatch(graphHeader, /git-section-marker/);
  assert.doesNotMatch(graphHeader, /git-section-toggle/);
  assert.doesNotMatch(graphHeader, /ui-disclosure/);
});

test("git change groups hide rows when collapsed and expose row diff navigation semantics", () => {
  const change = {
    path: "src/App.tsx",
    originalPath: "src/OldApp.tsx",
    stagedStatus: "R",
    unstagedStatus: null,
    staged: true,
    unstaged: false,
  };
  const expandedMarkup = renderToStaticMarkup(
    <GitChangeGroup
      changes={[change]}
      collapsed={false}
      mode="staged"
      onOpenDiff={() => {}}
      onToggle={() => {}}
      title="Staged Changes"
    />,
  );
  const collapsedMarkup = renderToStaticMarkup(
    <GitChangeGroup
      changes={[change]}
      collapsed={true}
      mode="staged"
      onOpenDiff={() => {}}
      onToggle={() => {}}
      title="Staged Changes"
    />,
  );
  const rowMarkup = renderToStaticMarkup(
    <GitChangeRow change={change} mode="staged" onOpenDiff={() => {}} />,
  );

  assert.match(expandedMarkup, /aria-expanded="true"/);
  assert.match(expandedMarkup, /Open staged diff for src\/App\.tsx/);
  assert.match(expandedMarkup, /from src\/OldApp\.tsx/);
  assert.match(collapsedMarkup, /aria-expanded="false"/);
  assert.doesNotMatch(collapsedMarkup, /Open staged diff for src\/App\.tsx/);
  assert.match(rowMarkup, /role="button"/);
  assert.match(rowMarkup, /tabindex="0"/);
  assert.doesNotMatch(rowMarkup, /git-status-letter/);
  assert.equal((rowMarkup.match(/git-change-state /g) ?? []).length, 1);
  assert.match(rowMarkup, /title="R" aria-label="R"/);
});

test("git commit file rows expose commit diff navigation without toggling the commit row", () => {
  const file = {
    path: "src/thread.ts",
    originalPath: "src/old-thread.ts",
    status: "R",
    score: "91",
  } satisfies React.ComponentProps<typeof GitCommitFileRow>["file"];
  let openedFile: React.ComponentProps<typeof GitCommitFileRow>["file"] | null =
    null;
  let stopped = false;
  let capturedRow: React.ReactElement | null = null;
  function CaptureRow() {
    capturedRow = GitCommitFileRow({
    file,
    onOpenDiff: (nextFile) => {
      openedFile = nextFile;
    },
    });
    return capturedRow;
  }
  renderToStaticMarkup(<CaptureRow />);
  const row = capturedRow as unknown as React.ReactElement<{
    "aria-label": string;
    "className": string;
    "onClick": (event: { stopPropagation: () => void }) => void;
    "onKeyDown": (event: { stopPropagation: () => void }) => void;
    "title": string;
    "type": string;
  }>;
  const markup = renderToStaticMarkup(
    <GitCommitFileRow file={file} onOpenDiff={() => {}} />,
  );

  row.props.onClick({
    stopPropagation: () => {
      stopped = true;
    },
  });
  let keyStopped = false;
  row.props.onKeyDown({
    stopPropagation: () => {
      keyStopped = true;
    },
  });

  assert.equal(row.props.type, "button");
  assert.equal(row.props["aria-label"], "Open commit diff for src/thread.ts");
  assert.equal(row.props.title, "Open commit diff for src/thread.ts");
  assert.equal(stopped, true);
  assert.equal(keyStopped, true);
  assert.equal(openedFile, file);
  assert.match(markup, /git-commit-file-row/);
  assert.match(markup, /Open commit diff for src\/thread\.ts/);
  assert.match(markup, /from src\/old-thread\.ts/);
});

test("git diff previews render as read-only preview content without edit controls", () => {
  const markup = renderGitDiffPreview(
    makeGitDiffPreview({
      available: false,
      error: "Binary files cannot be previewed as side-by-side text.",
      binary: true,
    }),
  );

  assert.match(markup, />DIFF</);
  assert.match(markup, />unstaged</);
  assert.doesNotMatch(markup, /preview-edit-action/);
});

test("git diff previews label commit file diffs as commit scope", () => {
  const markup = renderGitDiffPreview(
    makeGitDiffPreview({
      path: "src/thread.ts",
      oldLabel: "abc1234^",
      newLabel: "abc1234",
      oldContent: "before\n",
      newContent: "after\n",
      modeLabel: "commit",
      commit: "abc1234",
      parent: "abc1234^",
    }),
  );

  assert.match(markup, />commit</);
  assert.doesNotMatch(markup, />unstaged</);
});

test("git snapshot controller owns data loading and request fencing", () => {
  const { gitSnapshotControllerSource, rightPanelSource } = readSources([
    "gitSnapshotController",
    "rightPanel",
  ]);

  assertMatches(rightPanelSource, [
    /useGitSnapshotController\(\{ cwd: thread\?\.cwd \?\? null \}\)/,
    /commitFilesByHash,[\s\S]*commitFilesLoadingByHash,[\s\S]*hasProjectCwd,[\s\S]*loading,[\s\S]*refresh,[\s\S]*selectedCommitHash,[\s\S]*selectedGraphRef,[\s\S]*setSelectedGraphRef,[\s\S]*snapshot,[\s\S]*toggleSelectedCommit/,
    /onClick=\{refresh\}/,
    /onToggleCommit=\{toggleSelectedCommit\}/,
  ]);
  assertDoesNotMatchAny(rightPanelSource, [
    /readGitSnapshot\(/,
    /readGitCommitFiles\(/,
    /gitRequestScope/,
    /lastGitCwd/,
    /setCommitFilesByHash/,
    /setCommitFilesLoadingByHash/,
    /setSelectedCommitHash/,
  ]);
  assertMatches(gitSnapshotControllerSource, [
    /export function createGitSnapshotLifecycle\(\{/,
    /let state = INITIAL_GIT_SNAPSHOT_CONTROLLER_STATE/,
    /let requestScope = 0/,
    /function fenceRequests\(\) \{[\s\S]*requestScope \+= 1/,
    /if \(requestScope !== scope\)/,
    /readGitSnapshot\(/,
    /readGitCommitFiles\(/,
    /snapshot: unavailableGitSnapshot\(error\)/,
    /unavailableCommitFiles\(error\)/,
    /useLayoutEffect\(\(\) => \{[\s\S]*lifecycle\.configure/,
    /return lifecycle\.fenceRequests/,
  ]);
});

test("git snapshot lifecycle preserves exact IPC, loading, and errors", async () => {
  const harness = createGitSnapshotHarness();
  harness.synchronize("/repo", null);

  assert.deepEqual(harness.snapshotRequests[0], {
    cwd: "/repo",
    options: undefined,
    pending: harness.snapshotRequests[0]?.pending,
  });
  assert.equal(harness.latest().loading, true);
  const snapshot = makeGitSnapshot();
  harness.snapshotRequests[0]?.pending.resolve(snapshot);
  await harness.snapshotRequests[0]?.pending.promise;
  await flushPromiseChain();
  assert.equal(harness.latest().snapshot, snapshot);
  assert.equal(harness.latest().loading, false);

  harness.lifecycle.selectGraphRef("release");
  harness.synchronize("/repo", "release");
  assert.deepEqual(harness.snapshotRequests[1]?.options, { ref: "release" });
  harness.snapshotRequests[1]?.pending.reject(new Error("snapshot failed"));
  await assert.rejects(harness.snapshotRequests[1]!.pending.promise);
  await flushPromiseChain();
  assert.equal(harness.latest().snapshot?.available, false);
  assert.equal(harness.latest().snapshot?.error, "snapshot failed");
  assert.equal(harness.latest().loading, false);

  const commit = makeGitCommit("*", "abcdef123456");
  harness.lifecycle.toggleSelectedCommit("/repo", commit);
  assert.deepEqual(
    {
      cwd: harness.commitFileRequests[0]?.cwd,
      hash: harness.commitFileRequests[0]?.hash,
    },
    { cwd: "/repo", hash: "abcdef123456" },
  );
  assert.equal(harness.latest().commitFilesLoadingByHash["abcdef123456"], true);
  harness.commitFileRequests[0]?.pending.reject("commit files failed");
  await assert.rejects(harness.commitFileRequests[0]!.pending.promise);
  await flushPromiseChain();
  assert.deepEqual(harness.latest().commitFilesByHash["abcdef123456"], {
    available: false,
    files: [],
    error: "commit files failed",
  });
  assert.equal(
    harness.latest().commitFilesLoadingByHash["abcdef123456"],
    false,
  );
});

test("git snapshot lifecycle fences stale identity and disposed completions", async () => {
  const harness = createGitSnapshotHarness();
  harness.synchronize("/repo-a", null);
  const staleSnapshot = harness.snapshotRequests[0]!;
  const staleCommit = makeGitCommit("*", "old1111");
  harness.lifecycle.toggleSelectedCommit("/repo-a", staleCommit);
  const staleCommitFiles = harness.commitFileRequests[0]!;

  harness.synchronize("/repo-b", null);
  const currentSnapshot = harness.snapshotRequests[1]!;
  const publicationCount = harness.published.length;
  staleSnapshot.pending.resolve(makeGitSnapshot({ root: "/repo-a" }));
  staleCommitFiles.pending.resolve({
    available: true,
    files: [],
    error: null,
  });
  await Promise.all([
    staleSnapshot.pending.promise,
    staleCommitFiles.pending.promise,
  ]);
  await flushPromiseChain();
  assert.equal(harness.published.length, publicationCount);

  const repoBSnapshot = makeGitSnapshot({ root: "/repo-b" });
  currentSnapshot.pending.resolve(repoBSnapshot);
  await currentSnapshot.pending.promise;
  await flushPromiseChain();
  assert.equal(harness.latest().snapshot, repoBSnapshot);

  harness.lifecycle.refresh();
  harness.synchronize("/repo-b", null);
  const refreshSnapshot = harness.snapshotRequests[2]!;
  harness.lifecycle.fenceRequests();
  const afterDisposeCount = harness.published.length;
  refreshSnapshot.pending.resolve(makeGitSnapshot({ branch: "disposed" }));
  await refreshSnapshot.pending.promise;
  await flushPromiseChain();
  assert.equal(harness.published.length, afterDisposeCount);
});

test("Git badge snapshot is cleared on repo changes and refresh, and stale refreshes cannot replace it", async () => {
  const harness = createGitSnapshotHarness();
  harness.synchronize("/repo-a", null);
  harness.snapshotRequests[0]!.pending.resolve(makeGitSnapshot());
  await flushPromiseChain();
  assert.ok(harness.latest().snapshot);

  harness.lifecycle.refresh();
  harness.synchronize("/repo-a", null);
  const staleRefresh = harness.snapshotRequests[1]!;
  assert.equal(harness.latest().snapshot, null);
  harness.lifecycle.refresh();
  harness.synchronize("/repo-a", null);
  const currentRefresh = harness.snapshotRequests[2]!;
  currentRefresh.pending.resolve(makeGitSnapshot({ branch: "newest" }));
  await flushPromiseChain();
  staleRefresh.pending.resolve(makeGitSnapshot({ branch: "stale" }));
  await flushPromiseChain();
  assert.equal(harness.latest().snapshot?.branch, "newest");

  harness.synchronize("/repo-b", null);
  assert.equal(harness.latest().snapshot, null);
  harness.synchronize(null, null);
  harness.snapshotRequests[3]!.pending.resolve(makeGitSnapshot({ root: "/repo-b" }));
  await flushPromiseChain();
  assert.equal(harness.latest().snapshot, null);
  assert.equal(harness.latest().loading, false);
  assert.equal(harness.snapshotRequests.length, 4);
});

test("git snapshot lifecycle preserves ref fallback and atomic commit toggles", async () => {
  const harness = createGitSnapshotHarness();
  harness.lifecycle.selectGraphRef("old-ref");
  harness.synchronize("/repo", "old-ref");
  assert.equal(harness.snapshotRequests.length, 0);
  assert.equal(harness.latest().selectedGraphRef, null);

  harness.synchronize("/repo", null);
  assert.equal(harness.snapshotRequests[0]?.options, undefined);
  harness.snapshotRequests[0]?.pending.resolve(makeGitSnapshot());
  await harness.snapshotRequests[0]!.pending.promise;
  await flushPromiseChain();

  harness.lifecycle.selectGraphRef("missing-ref");
  harness.synchronize("/repo", "missing-ref");
  harness.snapshotRequests[1]?.pending.resolve(
    makeGitSnapshot({ selectedRef: null }),
  );
  await harness.snapshotRequests[1]!.pending.promise;
  await flushPromiseChain();
  assert.equal(harness.latest().selectedGraphRef, null);
  harness.synchronize("/repo", null);
  assert.equal(harness.snapshotRequests[2]?.options, undefined);

  const firstCommit = makeGitCommit("*", "first111");
  harness.lifecycle.toggleSelectedCommit("/repo", firstCommit);
  harness.lifecycle.toggleSelectedCommit("/repo", firstCommit);
  assert.equal(harness.latest().selectedCommitHash, null);
  assert.equal(harness.commitFileRequests.length, 1);

  harness.lifecycle.toggleSelectedCommit("/repo", firstCommit);
  const secondCommit = makeGitCommit("*", "second22");
  harness.lifecycle.toggleSelectedCommit("/repo", secondCommit);
  assert.equal(harness.commitFileRequests.length, 2);
  const firstFiles = {
    available: true,
    files: [],
    error: null,
  };
  const secondFiles = {
    available: true,
    files: [],
    error: null,
  };
  harness.commitFileRequests[0]?.pending.resolve(firstFiles);
  harness.commitFileRequests[1]?.pending.resolve(secondFiles);
  await Promise.all(
    harness.commitFileRequests.map(({ pending }) => pending.promise),
  );
  await flushPromiseChain();
  assert.equal(harness.latest().commitFilesByHash.first111, firstFiles);
  assert.equal(harness.latest().commitFilesByHash.second22, secondFiles);
});

test("git diff controller preserves request payloads and publication order", async () => {
  const harness = createGitDiffPreviewHarness();
  harness.configure();

  const fileLoad = harness.lifecycle.openWorktreeDiff(
    { path: "src/App.tsx", originalPath: "src/OldApp.tsx" },
    "staged",
  );
  assert.deepEqual(harness.fileRequests[0]?.options, {
    path: "src/App.tsx",
    originalPath: "src/OldApp.tsx",
    staged: true,
  });
  assert.equal(harness.routes.length, 1);
  assert.deepEqual(harness.published[0], {
    loading: true,
    diff: null,
    error: null,
    targetId: "worktree:/repo:staged:src/OldApp.tsx:src/App.tsx",
    title: "App.tsx",
    subtitle: "staged diff · src/App.tsx",
  });
  const typedUnavailable = makeGitDiffPreview({
    available: false,
    error: "Binary diff unavailable",
  })!;
  harness.fileRequests[0]?.pending.resolve(typedUnavailable);
  await fileLoad;
  assert.deepEqual(harness.published[1], {
    loading: false,
    diff: typedUnavailable,
    error: "Binary diff unavailable",
    targetId: "worktree:/repo:staged:src/OldApp.tsx:src/App.tsx",
    title: "App.tsx",
    subtitle: "staged diff · src/App.tsx",
  });

  const commitLoad = harness.lifecycle.openCommitFileDiff(
    { hash: "abcdef123456" },
    { path: "src/thread.ts", originalPath: null, status: "M" },
  );
  assert.deepEqual(harness.commitRequests[0]?.options, {
    hash: "abcdef123456",
    path: "src/thread.ts",
    originalPath: null,
    status: "M",
  });
  assert.equal(harness.routes.length, 2);
  assert.deepEqual(harness.published[2], {
    loading: true,
    diff: null,
    error: null,
    targetId: "commit:/repo:abcdef123456::src/thread.ts",
    title: "thread.ts diff",
    subtitle: "abcdef1 · src/thread.ts",
  });
  harness.commitRequests[0]?.pending.reject("commit failed");
  await commitLoad;
  assert.deepEqual(harness.published[3], {
    loading: false,
    diff: null,
    error: "commit failed",
    targetId: "commit:/repo:abcdef123456::src/thread.ts",
    title: "thread.ts diff",
    subtitle: "abcdef1 · src/thread.ts",
  });

  harness.lifecycle.clear();
  assert.deepEqual(harness.published[4], {
    loading: false,
    diff: null,
    error: null,
  });
});

test("git diff controller fences manager stale, invalidated, and disposed requests", async () => {
  const harness = createGitDiffPreviewHarness();
  harness.configure();

  const firstLoad = harness.lifecycle.openWorktreeDiff(
    { path: "src/first.ts" },
    "unstaged",
  );
  assert.deepEqual(harness.fileRequests[0]?.options, {
    path: "src/first.ts",
    originalPath: undefined,
    staged: false,
  });
  const secondLoad = harness.lifecycle.openWorktreeDiff(
    { path: "src/second.ts" },
    "unstaged",
  );
  harness.fileRequests[0]?.pending.resolve(makeGitDiffPreview()!);
  await firstLoad;
  assert.equal(harness.published.length, 2);

  const secondDiff = makeGitDiffPreview({ path: "src/second.ts" })!;
  harness.fileRequests[1]?.pending.resolve(secondDiff);
  await secondLoad;
  assert.equal(harness.published.at(-1)?.diff, secondDiff);

  const invalidatedLoad = harness.lifecycle.openWorktreeDiff(
    { path: "src/invalidated.ts" },
    "unstaged",
  );
  harness.lifecycle.invalidatePreview(true, "root:/repo/src/Other.tsx:1:1");
  assert.deepEqual(harness.published.at(-1), {
    loading: false,
    diff: null,
    error: null,
  });
  const afterInvalidationCount = harness.published.length;
  harness.fileRequests[2]?.pending.resolve(makeGitDiffPreview()!);
  await invalidatedLoad;
  assert.equal(harness.published.length, afterInvalidationCount);

  const clearedLoad = harness.lifecycle.openWorktreeDiff(
    { path: "src/cleared.ts" },
    "unstaged",
  );
  const clearedRequest = harness.fileRequests.at(-1)!;
  harness.lifecycle.clear();
  const afterClearCount = harness.published.length;
  clearedRequest.pending.resolve(makeGitDiffPreview()!);
  await clearedLoad;
  assert.equal(harness.published.length, afterClearCount);

  const disposedLoad = harness.lifecycle.openWorktreeDiff(
    { path: "src/disposed.ts" },
    "unstaged",
  );
  harness.lifecycle.dispose();
  const afterDisposeCount = harness.published.length;
  harness.fileRequests.at(-1)?.pending.resolve(makeGitDiffPreview()!);
  await disposedLoad;
  assert.equal(harness.published.length, afterDisposeCount);
});

test("git diff controller preserves workspace per-target completions across clear", async () => {
  const harness = createGitDiffPreviewHarness();
  harness.configure({ workspaceTabsEnabled: true });

  const firstLoad = harness.lifecycle.openWorktreeDiff(
    { path: "src/first.ts" },
    "unstaged",
  );
  const secondLoad = harness.lifecycle.openWorktreeDiff(
    { path: "src/second.ts" },
    "unstaged",
  );
  assert.deepEqual(harness.routes, []);
  harness.lifecycle.invalidatePreview(true, "root:/repo/src/Other.tsx:1:1");
  assert.deepEqual(harness.published.at(-1), {
    loading: false,
    diff: null,
    error: null,
  });

  const firstDiff = makeGitDiffPreview({ path: "src/first.ts" })!;
  const secondDiff = makeGitDiffPreview({ path: "src/second.ts" })!;
  harness.fileRequests[0]?.pending.resolve(firstDiff);
  harness.fileRequests[1]?.pending.resolve(secondDiff);
  await Promise.all([firstLoad, secondLoad]);
  assert.deepEqual(
    harness.published.slice(-2).map((state) => state.diff),
    [firstDiff, secondDiff],
  );

  const clearedLoad = harness.lifecycle.openWorktreeDiff(
    { path: "src/cleared.ts" },
    "unstaged",
  );
  const clearedRequest = harness.fileRequests.at(-1)!;
  harness.lifecycle.clear();
  const afterClearCount = harness.published.length;
  const clearedDiff = makeGitDiffPreview({ path: "src/cleared.ts" })!;
  clearedRequest.pending.resolve(clearedDiff);
  await clearedLoad;
  assert.equal(harness.published.length, afterClearCount + 1);
  assert.equal(harness.published.at(-1)?.diff, clearedDiff);

  const staleSameTarget = harness.lifecycle.openWorktreeDiff(
    { path: "src/replaced.ts" },
    "unstaged",
  );
  const currentSameTarget = harness.lifecycle.openWorktreeDiff(
    { path: "src/replaced.ts" },
    "unstaged",
  );
  const beforeSameTargetCompletion = harness.published.length;
  harness.fileRequests.at(-2)?.pending.resolve(makeGitDiffPreview()!);
  await staleSameTarget;
  assert.equal(harness.published.length, beforeSameTargetCompletion);
  const currentDiff = makeGitDiffPreview({ path: "src/replaced.ts" })!;
  harness.fileRequests.at(-1)?.pending.resolve(currentDiff);
  await currentSameTarget;
  assert.equal(harness.published.at(-1)?.diff, currentDiff);
});

test("git diff controller ignores missing and chat-compatible projects", async () => {
  for (const cwd of [null, `/tmp/${CHAT_COMPAT_CWD_BASENAME}`]) {
    const harness = createGitDiffPreviewHarness();
    harness.configure({ cwd });

    await harness.lifecycle.openWorktreeDiff(
      { path: "src/App.tsx" },
      "unstaged",
    );
    await harness.lifecycle.openCommitFileDiff(
      { hash: "abcdef1" },
      { path: "src/App.tsx", status: "M" },
    );

    assert.equal(harness.fileRequests.length, 0);
    assert.equal(harness.commitRequests.length, 0);
    assert.deepEqual(harness.published, []);
    assert.deepEqual(harness.routes, []);
  }
});

test("git diff preview clears when normal file preview changes target", () => {
  const firstPreview = makePreview({
    path: "/repo/src/App.tsx",
    line: 1,
    column: 1,
  });
  const samePreview = makePreview({
    path: "/repo/src/App.tsx",
    line: 1,
    column: 1,
  });
  const nextPreview = makePreview({
    path: "/repo/src/Other.tsx",
    line: 1,
    column: 1,
  });

  const baseKey = filePreviewIdentity(firstPreview, "root-1");

  assert.equal(filePreviewIdentity(samePreview, "root-1"), baseKey);
  assert.equal(
    shouldClearGitDiffPreviewForFilePreviewChange({
      active: true,
      basePreviewKey: baseKey,
      currentPreviewKey: filePreviewIdentity(samePreview, "root-1"),
    }),
    false,
  );
  assert.equal(
    shouldClearGitDiffPreviewForFilePreviewChange({
      active: true,
      basePreviewKey: baseKey,
      currentPreviewKey: filePreviewIdentity(nextPreview, "root-1"),
    }),
    true,
  );
  assert.equal(
    shouldClearGitDiffPreviewForFilePreviewChange({
      active: true,
      basePreviewKey: baseKey,
      currentPreviewKey: filePreviewIdentity(firstPreview, "root-2"),
    }),
    true,
  );
  assert.equal(
    shouldClearGitDiffPreviewForFilePreviewChange({
      active: false,
      basePreviewKey: baseKey,
      currentPreviewKey: filePreviewIdentity(nextPreview, "root-1"),
    }),
    false,
  );
});

test("cwd tree file opens stay on normal file preview routing", () => {
  const calls: string[] = [];

  openCwdTreeFilePreview({
    clearGitDiffPreview: () => calls.push("clear-diff"),
    openTreeFile: (path: string) => calls.push(`open:${path}`),
    path: "/repo/src/modified.ts",
  });

  assert.deepEqual(calls, ["clear-diff", "open:/repo/src/modified.ts"]);
});

test("cwd tree subscribes to live disk changes with session cleanup", () => {
  const { fileTreeControllerSource } = readSources(["fileTreeController"]);
  assert.match(
    fileTreeControllerSource,
    /subscribeLocalDirectoryChanges\([\s\S]*sessionTokenRef\.current !== sessionToken[\s\S]*fileTreeDirectoriesToRefresh\([\s\S]*refreshDirectory\(directory\)/,
  );
  assert.match(
    fileTreeControllerSource,
    /startLocalDirectoryWatch\(cwd\)[\s\S]*return \(\) => \{[\s\S]*unsubscribe\(\);[\s\S]*stopLocalDirectoryWatch\(watchId\)/,
  );
  assert.match(
    fileTreeControllerSource,
    /reconcileFileTreeDirectory\([\s\S]*current,[\s\S]*payload\.path,[\s\S]*payload\.entries/,
  );
  assert.match(
    fileTreeControllerSource,
    /requestFileTreeDirectoryRefresh\([\s\S]*loadTrackerRef\.current,[\s\S]*target[\s\S]*loadDirectory\(target\)/,
  );
});

test("cwd tree file routing does not keep changed-file diff status lookups", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  assertIdentifiersAbsent(rightPanel, [
    "readGitStatusSnapshot",
    "resolveGitTreeFileOpen",
    "gitDiffTargetForTreePath",
    "onGitSnapshotChange",
  ]);
});

test("builds a commit-level git graph visual model with a spine and curved branches", () => {
  const graph = [
    makeGitCommit("* ", "merge-a", ["parent-a", "parent-b"], "Merge feature"),
    { type: "connector" as const, graph: "|\\" },
    makeGitCommit("| * ", "side-a", ["merge-a"], "feature work"),
    { type: "connector" as const, graph: "|/" },
    makeGitCommit("* ", "merge-b", ["parent-c", "side-a"], "Merge feature"),
  ];

  const visualModel = buildGitGraphVisualModel(graph);

  assert.equal(visualModel.width, 52.5);
  assert.equal(visualModel.height, 126);
  assert.deepEqual(
    visualModel.commits.map((commit) => ({
      hash: commit.commit.hash,
      lane: commit.lane,
      x: commit.x,
      y: commit.y,
    })),
    [
      { hash: "merge-a", lane: 0, x: 18, y: 21 },
      { hash: "side-a", lane: 1, x: 41, y: 63 },
      { hash: "merge-b", lane: 0, x: 18, y: 105 },
    ],
  );
  assert.deepEqual(visualModel.paths, [
    {
      id: "main-spine",
      lane: 0,
      colorLane: 0,
      kind: "main",
      d: "M 18 21 L 18 105",
    },
    {
      id: "branch:1:2:1",
      lane: 1,
      colorLane: 1,
      kind: "branch",
      d: "M 18 21 C 41 21 41 48.72 41 63 C 41 77.28 41 105 18 105",
    },
  ]);

  const expandedVisualModel = buildGitGraphVisualModel(graph, {
    expandedHeightsByHash: { "merge-a": 62 },
  });
  assert.equal(expandedVisualModel.height, 188);
  assert.deepEqual(
    expandedVisualModel.commits.map((commit) => ({
      hash: commit.commit.hash,
      y: commit.y,
    })),
    [
      { hash: "merge-a", y: 21 },
      { hash: "side-a", y: 125 },
      { hash: "merge-b", y: 167 },
    ],
  );
});

test("keeps git graph branch anchors and paths stable across boundary layouts", () => {
  const scenarios = [
    {
      graph: [
        makeGitCommit("| * ", "leading", ["parent"], "Leading branch"),
        makeGitCommit("* ", "main-a", ["parent"], "Main"),
      ],
      paths: [
        {
          id: "main-spine",
          lane: 0,
          colorLane: 0,
          kind: "main",
          d: "M 18 21 L 18 63",
        },
        {
          id: "branch:0:1:1",
          lane: 1,
          colorLane: 1,
          kind: "branch",
          d: "M 18 -21 C 41 -21 41 6.719999999999999 41 21 C 41 35.28 41 63 18 63",
        },
      ],
    },
    {
      graph: [
        makeGitCommit("* ", "main-a", ["parent"], "Main"),
        makeGitCommit("| * ", "side-a", ["parent"], "Side A"),
        makeGitCommit("| * ", "side-b", ["parent"], "Side B"),
      ],
      paths: [
        {
          id: "main-spine",
          lane: 0,
          colorLane: 0,
          kind: "main",
          d: "M 18 21 L 18 105",
        },
        {
          id: "branch:1:3:1",
          lane: 1,
          colorLane: 1,
          kind: "branch",
          d: "M 18 21 C 41 21 41 48.72 41 63 L 41 105 C 41 119.28 41 147 18 147",
        },
      ],
    },
    {
      graph: [
        makeGitCommit("| * ", "side-a", ["parent"], "Side A"),
        makeGitCommit("|| * ", "side-b", ["parent"], "Side B"),
        makeGitCommit("| * ", "side-c", ["parent"], "Side C"),
      ],
      paths: [
        {
          id: "main-spine",
          lane: 0,
          colorLane: 0,
          kind: "main",
          d: "M 18 21 L 18 105",
        },
        {
          id: "branch:0:1:1",
          lane: 1,
          colorLane: 1,
          kind: "branch",
          d: "M 18 -21 C 41 -21 41 6.719999999999999 41 21 C 41 35.28 41 63 18 63",
        },
        {
          id: "branch:1:2:2",
          lane: 2,
          colorLane: 2,
          kind: "branch",
          d: "M 18 21 C 51.12 21 64 48.72 64 63 C 64 77.28 51.12 105 18 105",
        },
        {
          id: "branch:2:3:1",
          lane: 1,
          colorLane: 1,
          kind: "branch",
          d: "M 18 63 C 41 63 41 90.72 41 105 C 41 119.28 41 147 18 147",
        },
      ],
    },
  ];

  for (const scenario of scenarios) {
    assert.deepEqual(
      buildGitGraphVisualModel(scenario.graph).paths,
      scenario.paths,
    );
  }
});

test("precomputes git graph mainline anchors with linear indexed reads", () => {
  for (const size of [120, 1_000]) {
    const commits = Array.from({ length: size }, (_, index) => ({
      index,
      lane: index % 2 === 0 ? 1 : 2,
    }));
    let indexedReads = 0;
    const measuredCommits = new Proxy(commits, {
      get(target, property, receiver) {
        if (typeof property === "string" && /^\d+$/.test(property)) {
          indexedReads += 1;
        }
        return Reflect.get(target, property, receiver);
      },
    });

    const anchors = buildGitGraphMainlineAnchors(measuredCommits);

    assert.equal(indexedReads, size * 2);
    assert.equal(anchors.previousMainlineBefore.length, size + 1);
    assert.equal(anchors.nextMainlineAtOrAfter.length, size + 1);
    assert.ok(
      anchors.previousMainlineBefore.every((anchor) => anchor === null),
    );
    assert.ok(anchors.nextMainlineAtOrAfter.every((anchor) => anchor === null));
  }
});

test("git graph styles keep a light theme and full-size visible rail overlay", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  const css = readCss(new URL("../styles.css", import.meta.url));
  const themeCss = readCss(new URL("../theme.css", import.meta.url));

  // The graph header no longer renders a static marker chevron, so both the
  // light and dark `.git-section-marker` rules are gone.
  assertCssSelectorAbsent(css, ".git-section-marker");
  assertCssSelectorAbsent(css, ".git-graph-section .git-section-marker");
  assertCssSelectorAbsent(
    themeCss,
    '[data-resolved-theme="dark"] .git-section-marker',
  );
  assertCssSelectorAbsent(
    themeCss,
    '[data-resolved-theme="dark"] .git-graph-section .git-section-marker',
  );

  assertCssDeclarations(css, ".git-panel", {
    "--git-surface": "rgba(252, 251, 249, 0.58)",
    background: "var(--git-surface)",
  });
  assertCssDeclarations(css, ".git-graph-section", { background: "var(--git-surface)" });
  assertCssDeclarations(css, ".git-graph-overlay", {
    width: "var(--git-graph-visual-width, 58px)",
    height: "var(--git-graph-visual-height, 42px)",
  });
  assertCssDeclarations(css, ".git-graph-row-main", {
    "min-height": "42px",
    "grid-template-columns": "var(--git-graph-visual-width, 58px) minmax(0, 1fr) 28px",
  });
  for (const selector of [".git-graph-list", ".git-changes-list"]) {
    assertCssDeclarations(css, selector, { "overflow-x": "hidden" });
  }
  assertCssDeclarations(css, ".git-graph-visual-stack", {
    width: "100%",
    "max-width": "100%",
  });
  assertCssDeclarations(css, ".git-graph-copy", { overflow: "hidden" });
  assertCssDeclarations(css, ".git-commit-file-row", {
    "grid-template-columns": "20px minmax(0, 1fr) 22px",
  });
  assertCssDeclarations(css, ".git-change-row", {
    "grid-template-columns": "minmax(0, 1fr) 20px",
  });
  assertCssDeclarations(css, ".git-graph-dot.main", {
    fill: "#fbfaf8",
    "stroke-width": "3.4",
  });
  assertCssDeclarations(css, ".git-graph-dot.branch", { fill: "currentColor" });
  assertCssDeclarations(css, ".git-head-ref", { background: "#2563eb" });
  // No dark-theme git surface.
  for (const rule of css) {
    if (!rule.selector.startsWith(".git-panel")) continue;
    assert.equal(
      rule.declarations.get("background") === "#0f1419",
      false,
      "git panel stays light",
    );
  }

  const heightProperty = findNodes(rightPanel, ts.isPropertyAssignment).find(
    (property) =>
      ts.isStringLiteral(property.name) && property.name.text === "--git-graph-visual-height",
  );
  assert.ok(heightProperty, "--git-graph-visual-height style");
  assert.equal(
    templateText(heightProperty!.initializer).replace(/\s+/g, ""),
    "${visualModel.height}px",
  );
});

test("renders cwd tree inside the preview panel", () => {
  const thread = makeThread([]);
  const markup = renderRightPanel(thread, "preview", {
    filePanelView: "tree",
    expandedTreeDirectories: ["/tmp/src"],
    fileTreeEntriesByPath: {
      "/tmp": [
        { path: "/tmp/src", name: "src", kind: "directory" },
        { path: "/tmp/README.md", name: "README.md", kind: "file" },
      ],
      "/tmp/src": [{ path: "/tmp/src/App.tsx", name: "App.tsx", kind: "file" }],
    },
  });

  assertDoesNotMatchAny(markup, [
    /aria-label="Show current file"/,
    /aria-label="Show file tree"/,
    /CWD Tree/,
  ]);
  assertMatches(markup, [
    /Thread cwd file tree/,
    /README\.md/,
    /App\.tsx/,
    /title="\/tmp\/src"/,
    /title="\/tmp\/src\/App\.tsx"/,
  ]);
});

test("builds cwd tree expanded membership with one indexed read per entry", () => {
  for (const size of [120, 1_000, 5_000]) {
    const expandedDirectories = Array.from(
      { length: size },
      (_, index) => `/tmp/directory-${index}`,
    );
    let indexedReads = 0;
    const measuredDirectories = new Proxy(expandedDirectories, {
      get(target, property, receiver) {
        if (typeof property === "string" && /^\d+$/.test(property)) {
          indexedReads += 1;
        }
        return Reflect.get(target, property, receiver);
      },
    });

    const lookup = buildCwdTreeExpandedDirectoryLookup(measuredDirectories);

    assert.equal(indexedReads, size);
    assert.equal(lookup.size, size);
    assert.equal(lookup.has(`/tmp/directory-${size - 1}`), true);
  }

  assert.deepEqual(
    [...buildCwdTreeExpandedDirectoryLookup(["/tmp/b", "/tmp/a", "/tmp/b"])],
    ["/tmp/b", "/tmp/a"],
  );
});

test("cwd tree expansion preserves deep broad mixed and collapsed rendering", () => {
  const thread = makeThread([]);
  const markup = renderRightPanel(thread, "preview", {
    filePanelView: "tree",
    expandedTreeDirectories: [
      "/tmp/src/nested",
      "/tmp/src",
      "/tmp/collapsed",
      "/tmp/src",
    ],
    fileTreeEntriesByPath: {
      "/tmp": [
        { path: "/tmp/src", name: "src", kind: "directory" },
        { path: "/tmp/docs", name: "docs", kind: "directory" },
        { path: "/tmp/collapsed", name: "collapsed", kind: "directory" },
        { path: "/tmp/README.md", name: "README.md", kind: "file" },
      ],
      "/tmp/src": [
        { path: "/tmp/src/nested", name: "nested", kind: "directory" },
        { path: "/tmp/src/App.tsx", name: "App.tsx", kind: "file" },
      ],
      "/tmp/src/nested": [
        { path: "/tmp/src/nested/deep.ts", name: "deep.ts", kind: "file" },
      ],
      "/tmp/docs": [
        { path: "/tmp/docs/hidden.md", name: "hidden.md", kind: "file" },
      ],
      "/tmp/collapsed": [],
    },
  });

  assertMatches(markup, [
    /aria-expanded="true"[^>]*>[\s\S]*title="\/tmp\/src"/,
    /title="\/tmp\/src\/nested"/,
    /title="\/tmp\/src\/nested\/deep\.ts"/,
    /title="\/tmp\/src\/App\.tsx"/,
    /title="\/tmp\/README\.md"/,
    /Empty directory/,
  ]);
  assert.doesNotMatch(markup, /hidden\.md/);
  assert.ok(
    markup.indexOf('title="/tmp/src"') < markup.indexOf('title="/tmp/docs"'),
  );
  assert.ok(
    markup.indexOf('title="/tmp/docs"') <
      markup.indexOf('title="/tmp/collapsed"'),
  );
  assert.match(markup, /padding-left:44px/);
});

test("workspace tree heading follows locale while retaining the real root and file access", () => {
  try {
    for (const [locale, heading] of [["en", "Workspace"], ["zh-CN", "工作目录"]] as const) {
      localeStore.setPreference(locale);
      const markup = renderPreviewPanel({
        filePanelView: "tree",
        fileTreeEntriesByPath: {
          "/tmp": [{ path: "/tmp/README.md", name: "README.md", kind: "file" }],
        },
      });
      assert.match(markup, new RegExp(`<h2 title="/tmp">${heading}</h2>`));
      assert.match(markup, /class="preview-utility-cwd">\/tmp<\/span>/);
      assert.match(markup, /title="\/tmp\/README\.md"/);
      const preview = renderPreviewPanel({ preview: makeMarkdownPreview() });
      assert.doesNotMatch(preview, new RegExp(`<h2[^>]*>${heading}</h2>`));
    }
  } finally { localeStore.setPreference("en"); }
});

test("cwd tree keeps root and expanded directory loading and empty states", () => {
  const thread = makeThread([]);
  const rootLoadingMarkup = renderRightPanel(thread, "preview", {
    filePanelView: "tree",
    fileTreeLoadingPath: "/tmp",
  });
  const rootEmptyMarkup = renderRightPanel(thread, "preview", {
    filePanelView: "tree",
  });
  const childLoadingMarkup = renderRightPanel(thread, "preview", {
    filePanelView: "tree",
    expandedTreeDirectories: ["/tmp/src"],
    fileTreeEntriesByPath: {
      "/tmp": [{ path: "/tmp/src", name: "src", kind: "directory" }],
    },
    fileTreeLoadingPath: "/tmp/src",
  });

  assert.match(rootLoadingMarkup, /Loading file tree…/);
  assert.match(rootEmptyMarkup, /No files found in this cwd\./);
  assert.match(childLoadingMarkup, /Loading…/);
  assert.doesNotMatch(childLoadingMarkup, /Empty directory/);
});

test("renders markdown file previews as markdown content", () => {
  const markup = renderPreviewPanel({
    preview: makePreview({
      content:
        "# Title\n\nThis is **bold**.\n\n[Other](./other.md)\n\n![Diagram](./diagram.png)",
      language: "markdown",
    }),
  });

  assertMatches(markup, [
    /<h1>Title<\/h1>/,
    /This is <strong>bold<\/strong>\./,
    /href="#"/,
    /class="markdown-image-loading"/,
    /aria-label="Loading Diagram"/,
  ]);
  assert.doesNotMatch(markup, /Loading editor/);
});

test("keeps non-markdown file previews on the editor render path", () => {
  assert.equal(filePreviewRenderMode(makeTypescriptPreview()), "editor");
  assert.equal(
    filePreviewRenderMode(
      makePreview({
        path: "/tmp/src/main.go",
        displayPath: "src/main.go",
        content: "package main\n\nfunc main() {}\n",
        language: "go",
      }),
    ),
    "editor",
  );
});

test("enables edit actions for editable text previews while keeping image and PDF read-only", () => {
  const editorPreview = makeTypescriptPreview();
  const markdownPreview = makeMarkdownPreview();
  const imagePreview = makeImagePreview();
  const pdfPreview = makePdfPreview();

  const markdownMarkup = renderPreviewPanel({
    preview: markdownPreview,
  });
  const imageMarkup = renderPreviewPanel({
    preview: imagePreview,
  });
  const pdfMarkup = renderPreviewPanel({
    preview: pdfPreview,
  });

  assert.equal(filePreviewCanEdit(editorPreview), true);
  assert.equal(filePreviewCanEdit(markdownPreview), true);
  assert.equal(filePreviewCanEdit(imagePreview), false);
  assert.equal(filePreviewCanEdit(pdfPreview), false);
  assert.match(
    markdownMarkup,
    /<div class="preview-header-actions">[\s\S]*preview-edit-action[\s\S]*<\/header>/,
  );
  assert.match(markdownMarkup, />Edit<\/button>/);
  assert.doesNotMatch(
    markdownMarkup,
    /preview-utility-strip[\s\S]*preview-edit-action/,
  );
  assert.doesNotMatch(imageMarkup, /preview-edit-action/);
  assert.doesNotMatch(pdfMarkup, /preview-edit-action/);
});

test("header edit controls appear only for loaded editable previews", () => {
  const editorPreview = makeTypescriptPreview();
  const imagePreview = makeImagePreview();

  assert.equal(previewHeaderControlsVisible(), true);
  assert.equal(previewHeaderControlsVisible({ preview: editorPreview }), true);
  assert.equal(previewHeaderControlsVisible({ filePanelView: "tree" }), false);
  assert.equal(previewHeaderControlsVisible({ previewLoading: true }), false);
  assert.equal(previewHeaderControlsVisible({ previewError: "Failed" }), false);
  assert.equal(previewHeaderControlsVisible({ preview: imagePreview }), false);
  assert.equal(previewHeaderControlsVisible({ preview: null }), false);

  const loadingMarkup = renderPreviewPanel({
    preview: makeMarkdownPreview(),
    previewLoading: true,
  });
  const errorMarkup = renderPreviewPanel({
    preview: makeMarkdownPreview(),
    previewError: "Failed to load",
  });
  const emptyMarkup = renderPreviewPanel();

  assert.doesNotMatch(loadingMarkup, /preview-edit-action/);
  assert.doesNotMatch(errorMarkup, /preview-edit-action/);
  assert.doesNotMatch(emptyMarkup, /preview-edit-action/);
});

test("shows the Browser open action only for loaded HTML previews", () => {
  const htmlPreview = makePreview({
    path: "/tmp/docs/share page.html",
    displayPath: "docs/share page.html",
    language: "html",
    content: "<main>Hello</main>",
    localDocument: {
      handle: "html-1",
      url: "morpheus-file-preview://document/html-1/docs/share%20page.html",
    },
  });
  const htmPreview = makePreview({
    path: "/tmp/docs/share.htm",
    displayPath: "docs/share.htm",
    language: "plaintext",
    content: "<main>Hello</main>",
    localDocument: {
      handle: "html-2",
      url: "morpheus-file-preview://document/html-2/docs/share.htm",
    },
  });
  const nonHtmlMarkup = renderPreviewPanel({
    preview: makePreview({
      path: "/tmp/docs/share.md",
      displayPath: "docs/share.md",
      language: "markdown",
      content: "# Share",
    }),
  });
  const loadingMarkup = renderPreviewPanel({
    preview: makePreview({
      path: "/tmp/docs/share.html",
      displayPath: "docs/share.html",
      language: "html",
    }),
    previewLoading: true,
  });
  const errorMarkup = renderPreviewPanel({
    preview: makePreview({
      path: "/tmp/docs/share.html",
      displayPath: "docs/share.html",
      language: "html",
    }),
    previewError: "Failed to load",
  });
  const treeMarkup = renderPreviewPanel({
    filePanelView: "tree",
    preview: makePreview({
      path: "/tmp/docs/share.html",
      displayPath: "docs/share.html",
      language: "html",
    }),
  });

  assert.equal(previewOpenInBrowserVisible({ preview: htmlPreview }), true);
  assert.equal(previewOpenInBrowserVisible({ preview: htmPreview }), true);
  assert.doesNotMatch(nonHtmlMarkup, /Open preview in Browser/);
  assert.match(nonHtmlMarkup, /aria-label="Open preview in system editor"/);
  assert.doesNotMatch(loadingMarkup, /Open preview in Browser/);
  assert.doesNotMatch(errorMarkup, /Open preview in Browser/);
  assert.doesNotMatch(treeMarkup, /Open preview in Browser/);
  assert.equal(previewOpenInBrowserVisible(), false);
});

test("HTML Web action uses only the backend-issued local document handle", () => {
  const { appSource, filePreviewControllerSource } = readSources([
    "app",
    "filePreviewController",
  ]);
  const openPreviewSource = sourceSlice(
    appSource,
    "function openPreviewInBrowser()",
    "function selectWorkspaceTab(",
  );

  assert.match(
    filePreviewControllerSource,
    /if \(!preview\.localDocument\?\.url\) \{\s*return \{\s*type: "unavailable",?\s*\};\s*\}/,
  );
  assert.match(
    openPreviewSource,
    /const result = browserPreviewResult\(\);\s*if \(result\.type === "ignored"\) \{\s*return;\s*\}\s*if \(result\.type === "unavailable"\) \{\s*setError\(\{ messageKey: "browserUnavailable" \}\);\s*return;\s*\}\s*handleOpenArtifactUrl\(result\.url\);/,
  );
  assert.doesNotMatch(
    `${filePreviewControllerSource}\n${openPreviewSource}`,
    /file:\/\//,
  );
});

test("markdown previews keep rendered readonly mode until editing or saving", () => {
  const markdownPreview = makeMarkdownPreview();
  const editorPreview = makeTypescriptPreview();
  const imagePreview = makeImagePreview();
  const markup = renderPreviewPanel({
    preview: markdownPreview,
  });

  assert.match(markup, /<h1>Title<\/h1>/);
  assert.doesNotMatch(markup, /Loading editor/);
  assert.equal(
    filePreviewSourceEditorVisible(markdownPreview, "readonly"),
    false,
  );
  assert.equal(
    filePreviewSourceEditorVisible(markdownPreview, "editing"),
    true,
  );
  assert.equal(filePreviewSourceEditorVisible(markdownPreview, "saving"), true);
  assert.equal(filePreviewSourceEditorVisible(editorPreview, "readonly"), true);
  assert.equal(filePreviewSourceEditorVisible(imagePreview, "editing"), false);
});

test("file preview edit controller owns save lifecycle and commit-phase binding", () => {
  const { filePreviewEditControllerSource, rightPanelSource } = readSources([
    "filePreviewEditController",
    "rightPanel",
  ]);

  assertMatches(rightPanelSource, [
    /useFilePreviewEditController\(\{[\s\S]*editable: previewIsEditable,[\s\S]*onPreviewUpdated,[\s\S]*preview,[\s\S]*previewRootId/,
    /cancelEdit,[\s\S]*editState,[\s\S]*isDirty: previewDirty,[\s\S]*isEditing: isEditingPreview,[\s\S]*isSaving: isSavingPreview,[\s\S]*previewDraft,[\s\S]*save: savePreviewDraft,[\s\S]*startEditing,[\s\S]*updateDraft/,
    /useLayoutEffect\(\(\) => \{[\s\S]*savePreviewDraftRef\.current = \(\) => \{[\s\S]*void savePreviewDraft\(\)/,
    /onClick=\{startEditing\}/,
    /onClick=\{cancelEdit\}/,
    /updateDraft\(value \?\? ""\)/,
  ]);
  assertDoesNotMatchAny(rightPanelSource, [
    /writeLocalFile\(/,
    /setEditState/,
    /function savePreviewDraft/,
  ]);
  assertMatches(filePreviewEditControllerSource, [
    /export function createFilePreviewEditLifecycle\(\{/,
    /let state = initialFilePreviewEditState\(\)/,
    /await writeLocalFile\(preview\.path, draft\)/,
    /onPreviewUpdated\(updatedPreview, previewRootId\)/,
    /if \(state\.path === preview\.path\) \{[\s\S]*completeFilePreviewSave/,
    /useLayoutEffect\(\(\) => \{[\s\S]*lifecycle\.configure/,
    /useEffect\(\(\) => \{[\s\S]*lifecycle\.synchronizePreview/,
  ]);
});

test("file preview edit lifecycle preserves initialization and external reconciliation", () => {
  const preview = makeTypescriptPreview({ content: "base" });
  const harness = createFilePreviewEditHarness();
  harness.configure(preview);
  harness.lifecycle.synchronizePreview(preview, true);
  assert.deepEqual(harness.latest(), {
    mode: "readonly",
    path: preview.path,
    baseContent: "base",
    draft: "base",
    error: null,
  });

  harness.lifecycle.beginEdit();
  harness.lifecycle.updateDraft("dirty");
  const external = { ...preview, content: "external" };
  harness.configure(external);
  harness.lifecycle.synchronizePreview(external, true);
  assert.equal(harness.latest().draft, "dirty");
  assert.equal(harness.latest().baseContent, "base");

  harness.lifecycle.cancelEdit();
  harness.lifecycle.synchronizePreview(external, true);
  assert.equal(harness.latest().baseContent, "external");
  assert.equal(harness.latest().draft, "external");

  const nextPreview = makeTypescriptPreview({
    path: "/tmp/src/Next.tsx",
    displayPath: "src/Next.tsx",
    content: "next",
  });
  harness.configure(nextPreview, "root-2");
  harness.lifecycle.synchronizePreview(nextPreview, true);
  assert.equal(harness.latest().path, nextPreview.path);
  assert.equal(harness.latest().draft, "next");
  harness.lifecycle.synchronizePreview(nextPreview, false);
  assert.deepEqual(harness.latest(), {
    mode: "readonly",
    path: null,
    baseContent: "",
    draft: "",
    error: null,
  });
});

test("file preview edit lifecycle preserves save ordering and stale completion", async () => {
  const preview = makeTypescriptPreview({ content: "base" });
  const events: string[] = [];
  const harness = createFilePreviewEditHarness({
    onPreviewUpdated: () => events.push("updated"),
  });
  harness.configure(preview, "root-1");
  harness.lifecycle.synchronizePreview(preview, true);
  harness.lifecycle.beginEdit();
  harness.lifecycle.updateDraft("saved");
  const save = harness.lifecycle.save();
  events.push("save-started");

  assert.deepEqual(
    {
      path: harness.writes[0]?.path,
      content: harness.writes[0]?.content,
    },
    { path: preview.path, content: "saved" },
  );
  assert.equal(harness.latest().mode, "saving");
  void harness.lifecycle.save();
  assert.equal(harness.writes.length, 1);

  harness.writes[0]?.pending.resolve();
  await save;
  assert.deepEqual(events, ["save-started", "updated"]);
  assert.deepEqual(harness.updates[0], {
    preview: { ...preview, content: "saved" },
    rootId: "root-1",
  });
  assert.equal(harness.latest().mode, "readonly");
  assert.equal(harness.latest().baseContent, "saved");

  harness.lifecycle.beginEdit();
  harness.lifecycle.updateDraft("old-file-save");
  const staleSave = harness.lifecycle.save();
  const nextPreview = makeTypescriptPreview({
    path: "/tmp/src/Next.tsx",
    displayPath: "src/Next.tsx",
    content: "next",
  });
  harness.configure(nextPreview, "root-2");
  harness.lifecycle.synchronizePreview(nextPreview, true);
  harness.writes[1]?.pending.resolve();
  await staleSave;
  assert.deepEqual(harness.updates[1], {
    preview: { ...preview, content: "old-file-save" },
    rootId: "root-1",
  });
  assert.equal(harness.latest().path, nextPreview.path);
  assert.equal(harness.latest().draft, "next");
});

test("file preview edit lifecycle keeps failed drafts and error messages", async () => {
  const preview = makeTypescriptPreview({ content: "base" });
  const harness = createFilePreviewEditHarness();
  harness.configure(preview);
  harness.lifecycle.synchronizePreview(preview, true);
  harness.lifecycle.beginEdit();
  harness.lifecycle.updateDraft("dirty");
  const save = harness.lifecycle.save();
  harness.writes[0]?.pending.reject(new Error("Permission denied"));
  await save;

  assert.equal(harness.latest().mode, "editing");
  assert.equal(harness.latest().draft, "dirty");
  assert.equal(harness.latest().error, "Permission denied");
  assert.deepEqual(harness.updates, []);
});

test("unknown file-save and Git-diff failures retain local display identity across locale changes", async () => {
  const preview = makeTypescriptPreview({ content: "base" });
  const edit = createFilePreviewEditHarness();
  edit.configure(preview);
  edit.lifecycle.synchronizePreview(preview, true);
  edit.lifecycle.beginEdit();
  edit.lifecycle.updateDraft("dirty");
  const save = edit.lifecycle.save();
  edit.writes[0]!.pending.reject({});
  await save;
  const git = createGitDiffPreviewHarness();
  git.configure();
  const load = git.lifecycle.openCommitFileDiff(
    { hash: "abcdef123456" }, { path: "src/raw.ts", originalPath: null, status: "M" },
  );
  git.commitRequests[0]!.pending.reject({});
  await load;
  const error = git.published.at(-1)!.error;
  try {
    localeStore.setPreference("en");
    assert.equal(displayUiError(edit.latest().error), "Failed to save file.");
    assert.equal(displayUiError(error), "Failed to read Git commit diff.");
    localeStore.setPreference("zh-CN");
    assert.equal(displayUiError(edit.latest().error), "保存文件失败。");
    const markup = renderToStaticMarkup(<GitDiffPreviewPanel diff={null} error={error} loading={false} />);
    assert.match(markup, /读取 Git 提交差异失败/);
    assert.equal(edit.latest().draft, "dirty");
    assert.equal(edit.latest().mode, "editing");
  } finally { localeStore.setPreference("en"); }
});

test("unknown Git snapshot failures omit invented diagnostics for the localized renderer fallback", async () => {
  const git = createGitSnapshotHarness();
  git.synchronize("/repo", null);
  git.snapshotRequests[0]!.pending.reject({});
  await assert.rejects(git.snapshotRequests[0]!.pending.promise);
  await flushPromiseChain();
  assert.equal(git.latest().snapshot?.available, false);
  assert.equal(git.latest().snapshot?.error, null);
  git.lifecycle.toggleSelectedCommit("/repo", makeGitCommit("*", "abcdef123456"));
  git.commitFileRequests[0]!.pending.reject({});
  await assert.rejects(git.commitFileRequests[0]!.pending.promise);
  await flushPromiseChain();
  assert.equal(git.latest().commitFilesByHash["abcdef123456"]?.error, null);
});

test("file preview edit lifecycle blocks path-window saves", async () => {
  const preview = makeTypescriptPreview({ content: "base" });
  const nextPreview = makeTypescriptPreview({
    path: "/tmp/src/Next.tsx",
    displayPath: "src/Next.tsx",
    content: "next",
  });
  const harness = createFilePreviewEditHarness();
  harness.configure(preview);
  harness.lifecycle.synchronizePreview(preview, true);
  harness.lifecycle.beginEdit();
  harness.lifecycle.updateDraft("old draft");

  harness.configure(nextPreview, "root-2");
  await harness.lifecycle.save();

  assert.equal(harness.writes.length, 0);
  assert.equal(harness.latest().path, preview.path);
  assert.equal(harness.latest().draft, "old draft");
});

test("file preview edit lifecycle turns callback failures into save errors", async () => {
  const preview = makeTypescriptPreview({ content: "base" });
  const harness = createFilePreviewEditHarness({
    onPreviewUpdated: () => {
      throw new Error("Update callback failed");
    },
  });
  harness.configure(preview);
  harness.lifecycle.synchronizePreview(preview, true);
  harness.lifecycle.beginEdit();
  harness.lifecycle.updateDraft("dirty");
  const save = harness.lifecycle.save();
  harness.writes[0]?.pending.resolve();
  await save;

  assert.equal(harness.latest().mode, "editing");
  assert.equal(harness.latest().draft, "dirty");
  assert.equal(harness.latest().error, "Update callback failed");
});

test("file preview edit lifecycle captures root identity when saving", async () => {
  const preview = makeTypescriptPreview({ content: "base" });
  const harness = createFilePreviewEditHarness();
  harness.configure(preview, "root-2");
  harness.lifecycle.synchronizePreview(preview, true);
  harness.lifecycle.beginEdit();
  harness.lifecycle.updateDraft("saved");
  const save = harness.lifecycle.save();
  harness.configure(preview, "root-3");
  harness.writes[0]?.pending.resolve();
  await save;

  assert.equal(harness.updates[0]?.rootId, "root-2");
  assert.equal(harness.updates[0]?.preview.content, "saved");
});

test("file preview edit lifecycle ignores stale path save failures", async () => {
  const preview = makeTypescriptPreview({ content: "base" });
  const nextPreview = makeTypescriptPreview({
    path: "/tmp/src/Next.tsx",
    displayPath: "src/Next.tsx",
    content: "next",
  });
  const harness = createFilePreviewEditHarness();
  harness.configure(preview, "root-1");
  harness.lifecycle.synchronizePreview(preview, true);
  harness.lifecycle.beginEdit();
  harness.lifecycle.updateDraft("old draft");
  const save = harness.lifecycle.save();

  harness.configure(nextPreview, "root-2");
  harness.lifecycle.synchronizePreview(nextPreview, true);
  harness.writes[0]?.pending.reject(new Error("Old save failed"));
  await save;

  assert.equal(harness.latest().path, nextPreview.path);
  assert.equal(harness.latest().draft, "next");
  assert.equal(harness.latest().error, null);
  assert.deepEqual(harness.updates, []);
});

test("file preview edit state saves, cancels, keeps failures, and resets on file switch", () => {
  const preview = makeTypescriptPreview({
    content: "const value = 1;",
  });
  const nextPreview = makeTypescriptPreview({
    path: "/tmp/src/Other.tsx",
    displayPath: "src/Other.tsx",
    content: "const other = 1;",
  });

  let state = syncFilePreviewEditState(
    {
      mode: "readonly",
      path: null,
      baseContent: "",
      draft: "",
      error: null,
    },
    preview,
    "editor",
  );
  state = beginFilePreviewEdit(state);
  state = updateFilePreviewDraft(state, "const value = 2;");

  assert.equal(state.mode, "editing");
  assert.equal(state.draft, "const value = 2;");

  const saving = beginFilePreviewSave(state);
  assert.equal(saving.mode, "saving");
  const failed = failFilePreviewSave(saving, "Permission denied");
  assert.equal(failed.mode, "editing");
  assert.equal(failed.draft, "const value = 2;");
  assert.equal(failed.error, "Permission denied");

  const saved = completeFilePreviewSave(failed, failed.draft);
  assert.equal(saved.mode, "readonly");
  assert.equal(saved.baseContent, "const value = 2;");
  assert.equal(saved.draft, "const value = 2;");

  const editing = updateFilePreviewDraft(beginFilePreviewEdit(saved), "dirty");
  const cancelled = cancelFilePreviewEdit(editing);
  assert.equal(cancelled.mode, "readonly");
  assert.equal(cancelled.draft, "const value = 2;");
  assert.equal(cancelled.error, null);

  const switched = syncFilePreviewEditState(editing, nextPreview, "editor");
  assert.equal(switched.mode, "readonly");
  assert.equal(switched.path, "/tmp/src/Other.tsx");
  assert.equal(switched.draft, "const other = 1;");
});

test("file preview save button and Cmd+S use the same save handler", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  const text = compactText(rightPanel);
  assert.ok(text.includes("onClick={()=>voidsavePreviewDraft()}"), "save button handler");
  assert.ok(
    text.includes("monaco.KeyMod.CtrlCmd|monaco.KeyCode.KeyS"),
    "Cmd+S binding",
  );
  assert.ok(text.includes("savePreviewDraftRef.current()"), "keybinding uses the latest handler");
});

test("renders PDF file previews with an embedded PDF object", () => {
  const markup = renderPreviewPanel({
    preview: makePdfPreview({
      path: "/tmp/Project Docs/spec.PDF",
      displayPath: "Project Docs/spec.PDF",
      pdf: {
        path: "/tmp/Project Docs/spec.PDF",
        mimeType: "application/pdf",
        name: "spec.PDF",
        byteSize: 4096,
        url: "morpheus-file-preview://pdf/token-1/spec.PDF",
      },
    }),
  });

  assert.equal(
    filePreviewRenderMode(
      makePdfPreview({
        language: "markdown",
        pdf: {
          path: "/tmp/spec.pdf",
          mimeType: "application/pdf",
          name: "spec.pdf",
          byteSize: 512,
          url: "morpheus-file-preview://pdf/token-2/spec.pdf",
        },
      }),
    ),
    "pdf",
  );
  assert.match(markup, /PDF/);
  assert.match(markup, /application\/pdf/);
  assert.match(markup, /4\.0 KB/);
  assert.match(markup, /aria-label="PDF preview for spec\.PDF"/);
  assert.match(
    markup,
    /data="morpheus-file-preview:\/\/pdf\/token-1\/spec\.PDF"/,
  );
  assert.doesNotMatch(markup, /Loading editor/);
});

test("resolves preview definition clicks to a column inside the current word", () => {
  const editor = {
    getModel() {
      return {
        getWordAtPosition() {
          return {
            word: "Button",
            startColumn: 12,
            endColumn: 18,
          };
        },
      };
    },
  };

  assert.deepEqual(
    resolvePreviewDefinitionPosition(editor, { lineNumber: 3, column: 18 }),
    { lineNumber: 3, column: 17 },
  );
  assert.deepEqual(
    resolvePreviewDefinitionPosition(editor, { lineNumber: 3, column: 14 }),
    { lineNumber: 3, column: 14 },
  );
});

test("file preview definition controller owns interaction lifecycle", () => {
  const { filePreviewDefinitionControllerSource, rightPanelSource } =
    readSources(["filePreviewDefinitionController", "rightPanel"]);

  assertMatches(rightPanelSource, [
    /useFilePreviewDefinitionController\(\{[\s\S]*editMode: editState\.mode,[\s\S]*onNavigateToSymbol,[\s\S]*preview/,
    /bindPreviewDefinitionEditor\(editor\)/,
    /monaco\.KeyMod\.CtrlCmd \| monaco\.KeyCode\.KeyS/,
    /<Editor/,
    /onChange=\{\(value\) =>/,
  ]);
  assertDoesNotMatchAny(rightPanelSource, [
    /lspDefinition\(/,
    /pendingDefinitionRef/,
    /modifierPressedRef/,
    /hoverPositionRef/,
    /decorationCollectionRef/,
    /previewEnabledRef/,
    /function updateLinkDecoration/,
    /function resolvePreviewDefinitionPosition/,
    /window\.addEventListener\("(?:keydown|keyup|blur)"/,
  ]);
  assertMatches(filePreviewDefinitionControllerSource, [
    /export function createFilePreviewDefinitionLifecycle\(\{/,
    /let pendingDefinition = false/,
    /function bindEditor\(nextEditor: DefinitionEditor\)/,
    /pendingDefinition = true/,
    /void lspDefinition\(\{/,
    /const previewPath = requestConfiguration\.preview\.path/,
    /const onNavigateToSymbol =[\s\S]*requestConfiguration\.onNavigateToSymbol/,
    /\.finally\(\(\) => \{[\s\S]*pendingDefinition = false;[\s\S]*redraw\(requestEditor, requestDecorations\)/,
    /target\.addEventListener\("keydown", handleModifierKey\)/,
    /target\.removeEventListener\("keydown", handleModifierKey\)/,
  ]);
});

test("file preview definition lifecycle captures request-start identity and gates pending clicks", async () => {
  const previewA = makeDefinitionPreview({
    path: "/tmp/src/A.tsx",
    displayPath: "src/A.tsx",
  });
  const previewB = makeDefinitionPreview({
    path: "/tmp/src/B.tsx",
    displayPath: "src/B.tsx",
  });
  const navigationA: unknown[] = [];
  const navigationB: unknown[] = [];
  const harness = createFilePreviewDefinitionHarness();
  const definitionEditor = createDefinitionEditor();
  harness.lifecycle.configure({
    editMode: "readonly",
    onNavigateToSymbol: (...args) => navigationA.push(args),
    preview: previewA,
  });
  harness.lifecycle.bindEditor(definitionEditor.editor as any);

  const firstClick = definitionMouseEvent();
  definitionEditor.handlers.mouseDown?.(firstClick.event);
  assert.deepEqual(harness.requests[0]?.payload, {
    path: "/tmp/src/A.tsx",
    line: 3,
    column: 8,
  });
  assert.deepEqual(firstClick.calls, {
    browserPreventDefault: 1,
    browserStopPropagation: 1,
    preventDefault: 1,
    stopPropagation: 1,
  });

  harness.lifecycle.configure({
    editMode: "readonly",
    onNavigateToSymbol: (...args) => navigationB.push(args),
    preview: previewB,
  });
  const blockedClick = definitionMouseEvent();
  definitionEditor.handlers.mouseDown?.(blockedClick.event);
  assert.equal(harness.requests.length, 1);
  assert.deepEqual(blockedClick.calls, {
    browserPreventDefault: 0,
    browserStopPropagation: 0,
    preventDefault: 0,
    stopPropagation: 0,
  });

  const destination = {
    path: "/tmp/src/Target.tsx",
    line: 7,
    column: 2,
  };
  harness.requests[0]?.pending.resolve({
    enabled: true,
    locations: [destination],
    reason: null,
  });
  await harness.requests[0]!.pending.promise;
  await flushPromiseChain();
  assert.deepEqual(navigationA, [
    [destination, { path: "/tmp/src/A.tsx", line: 3, column: 8 }],
  ]);
  assert.deepEqual(navigationB, []);

  definitionEditor.handlers.mouseDown?.(definitionMouseEvent().event);
  assert.equal(harness.requests.length, 2);
  harness.requests[1]?.pending.resolve({
    enabled: true,
    locations: [],
    reason: null,
  });
  await harness.requests[1]!.pending.promise;
  await flushPromiseChain();
  assert.deepEqual(navigationB, []);
});

test("file preview definition lifecycle preserves click gates and reopens after rejection", async () => {
  const preview = makeDefinitionPreview();
  const navigation: unknown[] = [];
  const harness = createFilePreviewDefinitionHarness();
  const definitionEditor = createDefinitionEditor();
  harness.lifecycle.configure({
    editMode: "editing",
    onNavigateToSymbol: (...args) => navigation.push(args),
    preview,
  });
  harness.lifecycle.bindEditor(definitionEditor.editor as any);

  const disabledEvent = definitionMouseEvent();
  definitionEditor.handlers.mouseDown?.(disabledEvent.event);
  assert.equal(harness.requests.length, 0);
  assert.equal(disabledEvent.calls.preventDefault, 0);

  harness.lifecycle.configure({
    editMode: "readonly",
    onNavigateToSymbol: (...args) => navigation.push(args),
    preview,
  });
  for (const gatedEvent of [
    definitionMouseEvent({ button: 1 }),
    definitionMouseEvent({ metaKey: false }),
    definitionMouseEvent({ position: null }),
  ]) {
    definitionEditor.handlers.mouseDown?.(gatedEvent.event);
    assert.equal(harness.requests.length, 0);
    assert.equal(gatedEvent.calls.preventDefault, 0);
  }

  const accepted = definitionMouseEvent({
    metaKey: false,
    ctrlKey: true,
  });
  definitionEditor.handlers.mouseDown?.(accepted.event);
  assert.equal(harness.requests.length, 1);
  const definitionError = new Error("definition failed");
  harness.requests[0]?.pending.reject(definitionError);
  await assert.rejects(harness.requests[0]!.pending.promise);
  await flushPromiseChain();
  assert.deepEqual(harness.errors, [
    {
      message: "Failed to resolve definition",
      error: definitionError,
    },
  ]);

  definitionEditor.handlers.mouseDown?.(definitionMouseEvent().event);
  assert.equal(harness.requests.length, 2);
  harness.requests[1]?.pending.resolve({
    enabled: false,
    locations: [{ path: "/tmp/src/Target.tsx", line: 1, column: 1 }],
    reason: "disabled",
  });
  await harness.requests[1]!.pending.promise;
  await flushPromiseChain();
  assert.deepEqual(navigation, []);
});

test("file preview definition lifecycle cleans listeners and editor rebinds", () => {
  const preview = makeDefinitionPreview({ line: 4, column: 6 });
  const harness = createFilePreviewDefinitionHarness();
  const firstEditor = createDefinitionEditor();
  const secondEditor = createDefinitionEditor({ word: null });
  const added: Array<{ type: string; listener: EventListener }> = [];
  const removed: Array<{ type: string; listener: EventListener }> = [];
  const target = {
    addEventListener(type: string, listener: EventListener) {
      added.push({ type, listener });
    },
    removeEventListener(type: string, listener: EventListener) {
      removed.push({ type, listener });
    },
  };
  harness.lifecycle.configure({
    editMode: "readonly",
    onNavigateToSymbol: () => {},
    preview,
  });
  const detach = harness.lifecycle.attachWindowListeners(target as any);
  assert.deepEqual(
    added.map(({ type }) => type),
    ["keydown", "keyup", "blur"],
  );
  detach();
  const reattach = harness.lifecycle.attachWindowListeners(target as any);

  harness.lifecycle.bindEditor(firstEditor.editor as any);
  assert.deepEqual(firstEditor.revealed.at(-1), {
    lineNumber: 4,
    column: 6,
  });
  firstEditor.handlers.mouseMove?.(definitionMouseEvent().event);
  assert.equal(firstEditor.classes.has("preview-editor-link-mode"), true);
  added
    .find(({ type }) => type === "keyup")
    ?.listener({ metaKey: false, ctrlKey: false } as unknown as Event);
  assert.equal(firstEditor.classes.has("preview-editor-link-mode"), false);
  added
    .find(({ type }) => type === "keydown")
    ?.listener({ metaKey: true, ctrlKey: false } as unknown as Event);
  assert.equal(firstEditor.classes.has("preview-editor-link-mode"), true);
  added.find(({ type }) => type === "blur")?.listener({} as Event);
  assert.equal(firstEditor.classes.has("preview-editor-link-mode"), false);

  harness.lifecycle.bindEditor(secondEditor.editor as any);
  assert.deepEqual(firstEditor.disposals, {
    editorDispose: 1,
    mouseDown: 1,
    mouseLeave: 1,
    mouseMove: 1,
  });
  const secondDecorationCount = secondEditor.decorationSets.length;
  firstEditor.handlers.mouseMove?.(definitionMouseEvent().event);
  assert.equal(secondEditor.decorationSets.length, secondDecorationCount);
  secondEditor.handlers.mouseMove?.(definitionMouseEvent().event);
  assert.equal(secondEditor.classes.has("preview-editor-link-mode"), false);
  secondEditor.handlers.mouseLeave?.();
  harness.lifecycle.configure({
    editMode: "editing",
    onNavigateToSymbol: () => {},
    preview,
  });
  assert.deepEqual(secondEditor.decorationSets.at(-1), []);

  reattach();
  assert.deepEqual(
    removed.map(({ type }) => type),
    ["keydown", "keyup", "blur", "keydown", "keyup", "blur"],
  );
  for (let index = 0; index < added.length; index += 1) {
    assert.equal(removed[index]?.listener, added[index % 3]?.listener);
  }
  secondEditor.handlers.editorDispose?.();
  assert.deepEqual(secondEditor.disposals, {
    editorDispose: 1,
    mouseDown: 1,
    mouseLeave: 1,
    mouseMove: 1,
  });
});

test("file preview definition lifecycle keeps editor binding across listener effect replay", () => {
  const preview = makeDefinitionPreview();
  const harness = createFilePreviewDefinitionHarness();
  const definitionEditor = createDefinitionEditor();
  const target = {
    addEventListener() {},
    removeEventListener() {},
  };
  harness.lifecycle.configure({
    editMode: "readonly",
    onNavigateToSymbol: () => {},
    preview,
  });
  harness.lifecycle.bindEditor(definitionEditor.editor as any);

  const firstCleanup = harness.lifecycle.attachWindowListeners(target as any);
  firstCleanup();
  const secondCleanup = harness.lifecycle.attachWindowListeners(target as any);
  definitionEditor.handlers.mouseDown?.(definitionMouseEvent().event);
  assert.equal(harness.requests.length, 1);
  assert.deepEqual(definitionEditor.disposals, {
    editorDispose: 0,
    mouseDown: 0,
    mouseLeave: 0,
    mouseMove: 0,
  });

  secondCleanup();
  definitionEditor.handlers.editorDispose?.();
  assert.deepEqual(definitionEditor.disposals, {
    editorDispose: 1,
    mouseDown: 1,
    mouseLeave: 1,
    mouseMove: 1,
  });
});

test("file preview definition stale completion cannot revive a replaced editor binding", async () => {
  const preview = makeDefinitionPreview();
  const harness = createFilePreviewDefinitionHarness();
  const firstEditor = createDefinitionEditor();
  const secondEditor = createDefinitionEditor();
  harness.lifecycle.configure({
    editMode: "readonly",
    onNavigateToSymbol: () => {},
    preview,
  });
  harness.lifecycle.bindEditor(firstEditor.editor as any);
  firstEditor.handlers.mouseDown?.(definitionMouseEvent().event);
  assert.equal(harness.requests.length, 1);

  harness.lifecycle.bindEditor(secondEditor.editor as any);
  secondEditor.handlers.mouseMove?.(definitionMouseEvent().event);
  assert.equal(secondEditor.classes.has("preview-editor-link-mode"), true);
  const oldDecorationCount = firstEditor.decorationSets.length;
  harness.requests[0]?.pending.resolve({
    enabled: true,
    locations: [],
    reason: null,
  });
  await harness.requests[0]!.pending.promise;
  await flushPromiseChain();

  assert.equal(firstEditor.classes.has("preview-editor-link-mode"), false);
  assert.deepEqual(firstEditor.decorationSets.at(-1), []);
  assert.equal(firstEditor.decorationSets.length, oldDecorationCount + 1);
  assert.equal(secondEditor.classes.has("preview-editor-link-mode"), true);
  secondEditor.handlers.mouseDown?.(definitionMouseEvent().event);
  assert.equal(harness.requests.length, 2);
});

test("file preview link decoration clears without a word or modifier", () => {
  const definitionEditor = createDefinitionEditor({ word: null });
  updateFilePreviewLinkDecoration(
    definitionEditor.editor as any,
    definitionEditor.decorations as any,
    {
      enabled: true,
      modifierPressed: true,
      position: { lineNumber: 1, column: 1 } as any,
    },
  );
  assert.equal(definitionEditor.classes.has("preview-editor-link-mode"), false);
  assert.deepEqual(definitionEditor.decorationSets.at(-1), []);

  updateFilePreviewLinkDecoration(
    definitionEditor.editor as any,
    definitionEditor.decorations as any,
    {
      enabled: true,
      modifierPressed: false,
      position: { lineNumber: 1, column: 1 } as any,
    },
  );
  assert.deepEqual(definitionEditor.decorationSets.at(-1), []);
});

test("keeps image file previews on the image path", () => {
  const markup = renderPreviewPanel({
    preview: makeImagePreview(),
  });

  assertMatches(markup, [/IMAGE/, /image\/png/, /diagram\.png/]);
  assert.doesNotMatch(markup, /markdown-content/);
});

test("hides chat compat cwd from the preview tree", () => {
  const thread = {
    ...makeThread([]),
    cwd: `/tmp/root-worker/${CHAT_COMPAT_CWD_BASENAME}`,
  };
  const markup = renderRightPanel(thread, "preview", {
    filePanelView: "tree",
    fileTreeEntriesByPath: {
      [thread.cwd]: [
        {
          path: `${thread.cwd}/scratch.txt`,
          name: "scratch.txt",
          kind: "file",
        },
      ],
    },
  });

  assert.match(markup, /This chat has no project cwd to browse\./);
  assertDoesNotMatchAny(markup, [
    /aria-label="Show file tree"/,
    /CWD Tree/,
    /Thread cwd file tree/,
    /scratch\.txt/,
  ]);
});

test("renders directory-specific cwd tree errors instead of empty state", () => {
  const thread = makeThread([]);
  const markup = renderRightPanel(thread, "preview", {
    expandedTreeDirectories: ["/tmp/src"],
    filePanelView: "tree",
    fileTreeEntriesByPath: {
      "/tmp": [{ path: "/tmp/src", name: "src", kind: "directory" }],
    },
    fileTreeErrorsByPath: { "/tmp/src": "Permission denied" },
  });

  assert.match(markup, /Permission denied/);
  assert.doesNotMatch(markup, /Empty directory/);
});

test("RightPanel Chinese captions preserve raw Git paths, diagnostics and typed status classes", () => {
  try {
    localeStore.setPreference("zh-CN");
    const row = renderToStaticMarkup(<GitChangeRow change={{
      path: "src/Provider_ID.tsx", originalPath: null, stagedStatus: "M", unstagedStatus: null,
      staged: true, unstaged: false,
    }} mode="staged" onOpenDiff={() => {}} />);
    assert.match(row, /打开 src\/Provider_ID\.tsx 的已暂存差异/);
    assert.match(row, /git-change-state modified/);
    const badge = renderToStaticMarkup(<SkillLoadBadge skill={{ kind: "explicit", loadCount: 2 }} />);
    assert.match(badge, /显式 Skill，已加载 2 次/);
    const preview = renderPreviewPanel({ preview: makePreview({
      content: "RAW_USER_CONTENT", lsp: {
        ...makePreview().lsp, lspStatus: { phase: "error", detail: "RAW_LSP_ERROR" },
      },
    }) });
    assert.match(preview, /错误/);
    assert.match(preview, /RAW_LSP_ERROR/);
    assert.match(preview, /preview-lsp-button error/);
    const defaultReady = renderPreviewPanel({ preview: makePreview({ lsp: {
      ...makePreview().lsp, lspStatus: { phase: "ready", detail: null },
    } }) });
    assert.match(defaultReady, /就绪/);
    assert.doesNotMatch(defaultReady, />Ready</);
    const rawReady = renderPreviewPanel({ preview: makePreview({ lsp: {
      ...makePreview().lsp, lspStatus: { phase: "indexing", detail: "Ready" },
    } }) });
    assert.match(rawReady, />Ready</);
    assert.match(renderPreviewPanel({ previewLoading: true }), /正在加载文件/);
  } finally { localeStore.setPreference("en"); }
});

test("the add-tab menu offers Open file… and reuses the existing preview chain", () => {
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const menu = sourceSlice(
    appSource,
    "{workspaceAddMenuOpen && workspaceAddMenuPosition ? (",
    '<div className="workspace-tab-content">',
  );
  // Same item shape as Terminal/Browser/Chat: icon + label + description.
  assert.match(
    menu,
    /className="workspace-tab-add-menu-item"\s*onClick=\{\(\) => selectWorkspaceAddMenuItem\("file"\)\}/,
  );
  assert.match(menu, /<DocumentIcon \/>/);
  assert.match(menu, /t\("openFile"\)/);
  assert.match(menu, /t\("openFileDescription"\)/);

  // The handler only picks a path; opening goes through the existing
  // `openFilePathInWorkspace` -> `loadFilePreview` -> `readLocalFile` chain.
  const handler = sourceSlice(
    appSource,
    "async function openFileAnywhereInWorkspace()",
    "function handleGitDiffPreviewChange",
  );
  assert.match(handler, /window\.codexDesktop\.selectLocalFile\(/);
  assert.match(handler, /await openFilePathInWorkspace\(selectedPath\)/);
  assert.doesNotMatch(handler, /readLocalFile\(|readLocalFileTarget|fs\.readFile/);
  // Cancel is silent: no error, no toast.
  assert.match(handler, /if \(!selectedPath\) \{\s*return;\s*\}/);
});

test("Open file… keeps the workspace-internal display path unchanged", () => {
  const mainSource = readFileSync(
    new URL("../../electron/main.cjs", import.meta.url),
    "utf8",
  );
  // Inside the workspace the relative path still wins; only paths that escape
  // it fall back to the absolute path. `..cache/` stays inside the workspace,
  // so the check compares whole path segments, not a `..` prefix.
  assert.match(mainSource, /const displayPath = localFileDisplayPath\(defaultWorkspace, filePath\)/);
  const fallbackSource = readFileSync(
    new URL("../../electron/localFileFallback.cjs", import.meta.url),
    "utf8",
  );
  assert.match(
    fallbackSource,
    /relativePath === "\.\." \|\| relativePath\.startsWith\(`\.\.\$\{path\.sep\}`\)/,
  );
});

test("in-workspace file opening still goes straight to the preview chain", () => {
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  // The tree/link entry points must not start going through the file dialog.
  const treeHandler = sourceSlice(
    appSource,
    "function handleOpenTreeFile(target: string) {",
    "async function openPreviewExternally",
  );
  assert.match(treeHandler, /openFilePathInWorkspace\(target\)/);
  assert.doesNotMatch(treeHandler, /selectLocalFile/);

  const linkHandler = sourceSlice(
    appSource,
    "async function handleOpenLocalFile(target: string) {",
    "function handleOpenArtifactUrl",
  );
  assert.doesNotMatch(linkHandler, /selectLocalFile/);
  assert.match(linkHandler, /readFilePreview\(target\)|openFilePathInWorkspace\(target\)/);
});

test("thread analysis places the task list between Goal and Context", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));

  // Order inside the analysis scroll: Goal, then Context, then the task list.
  const panel = functionBody(rightPanel, "ThreadAnalysisPanel");
  const goalElement = jsxElements(panel, "GoalDetailPanel")[0];
  const listElement = jsxElements(panel, "ProjectTaskListSection")[0];
  const contextElement = jsxElements(panel, "ContextUsageSection")[0];
  assert.ok(goalElement, "Thread analysis renders the Goal section");
  assert.ok(listElement, "Thread analysis renders the task list");
  assert.ok(contextElement, "Thread analysis renders the context section");
  // Document order inside the analysis scroll: Goal, Context, task list.
  assert.ok(contextElement!.getStart() > goalElement!.getStart(), "context follows the goal section");
  assert.ok(listElement!.getStart() > contextElement!.getStart(), "task list follows the context section");

  // The plan section is gone, not merely hidden.
  assert.equal(hasIdentifier(rightPanel, "CurrentPlanCard"), false);
  assert.equal(hasStringContaining(rightPanel, "current-plan-card"), false);
  assert.equal(hasStringContaining(rightPanel, "current-plan"), false);
  assert.equal(hasStringContaining(rightPanel, "plan-status"), false);

  // The task list uses the shared analysis section surface and segmented tabs.
  const analysisCss = readCss(new URL("./ThreadAnalysis.css", import.meta.url));
  assertCssDeclarations(analysisCss, ".ta__task-tabs.ui-segmented", { display: "flex", width: "100%" });
  assertCssDeclarations(analysisCss, ".context-usage-panel .ta__task-list > .project-task-card.compact", { "border-radius": "0" });
});

test("right panel folds while no thread is selected and reuses the stored state for a thread", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));

  // The fold is derived: stored flag plus whether a thread is selected.
  const collapsed = variableInitializer(app, "effectiveRightPanelCollapsed");
  const resolve = namedCalls(collapsed, "resolveRightPanelCollapsed");
  assert.equal(resolve.length, 1, "effectiveRightPanelCollapsed derives from resolveRightPanelCollapsed");
  assert.deepEqual(
    resolve[0]!.arguments.map((argument) => normalizeText(argument)),
    [
      "isRightPanelCollapsed",
      "selectedThread !== null",
      "isConfigWorkspaceTabActive",
    ],
  );

  // The panel receives the derived fold, and the grid's right column follows it.
  const rightPanels = jsxElements(app, "RightPanel");
  assert.equal(rightPanels.length, 1);
  assert.equal(
    jsxPropExpression(rightPanels[0]!, "isCollapsed")?.getText(),
    "effectiveRightPanelCollapsed",
  );
  assert.equal(
    jsxPropExpression(rightPanels[0]!, "collapseLocked")?.getText(),
    "isConfigWorkspaceTabActive",
  );
  const activeConfigTab = variableInitializer(app, "isConfigWorkspaceTabActive");
  assert.equal(compactText(activeConfigTab), 'activeWorkspaceTab?.kind==="config"');
  const collapseSetter = findNodes(
    app,
    (node): node is ts.FunctionDeclaration =>
      ts.isFunctionDeclaration(node) &&
      node.name?.text === "setIsRightPanelCollapsed",
  )[0];
  assert.ok(collapseSetter?.body, "setIsRightPanelCollapsed is a function declaration");
  const configGuard = findIfStatement(
    collapseSetter!.body!,
    (statement) => compactText(statement.expression) === "isConfigWorkspaceTabActiveRef.current",
  );
  assert.ok(configGuard, "Config tab active state blocks persisted collapse changes");
  assert.equal(compactText(configGuard!.thenStatement), "{return;}");
  const widthProperty = findNodes(app, ts.isPropertyAssignment).find(
    (property) => ts.isStringLiteral(property.name) && property.name.text === "--right-panel-width",
  );
  assert.ok(widthProperty, "--right-panel-width style property");
  assert.equal(
    templateText(widthProperty!.initializer).replace(/\s+/g, ""),
    "${effectiveRightPanelCollapsed?RIGHT_PANEL_COLLAPSED_WIDTH:rightPanelWidth}px",
  );

  // The stored collapse flag is only toggled for an actual selected thread;
  // the no-thread fold is derived, never persisted.
  const unfoldIf = findIfStatement(app, (statement) =>
    compactText(statement.expression) ===
      "effectiveRightPanelCollapsed&&selectedThread!==null",
  );
  assert.ok(unfoldIf, "resizer drag only persists an unfold for a selected thread");
  assert.ok(
    namedCalls(unfoldIf!.thenStatement, "setIsRightPanelCollapsed").some(
      (call) => call.arguments[0]?.getText() === "false",
    ),
  );
});

test("thread analysis scopes the task list to the selected thread, with root-only history", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));

  // The task scope derives from the thread's identity and cwd.
  const rootFlag = variableInitializer(rightPanel, "threadProjectTaskIsRoot");
  const rootCall = namedCalls(rootFlag, "isProjectTaskRootThread")[0];
  assert.ok(rootCall, "threadProjectTaskIsRoot calls isProjectTaskRootThread");
  assert.deepEqual(
    rootCall!.arguments.map((argument) => normalizeText(argument)),
    ["thread?.agentPath", "threadProjectTaskCwd"],
  );

  // The analysis panel forwards the scope to the list, and the list forwards it
  // to the task board (the selected thread id is the real thread id or null).
  const analysisPanels = jsxElements(rightPanel, "ThreadAnalysisPanel");
  assert.equal(analysisPanels.length, 1);
  assert.equal(jsxPropExpression(analysisPanels[0]!, "projectTaskThreadId")?.getText(), "thread?.id ?? null");
  assert.equal(jsxPropExpression(analysisPanels[0]!, "projectTaskCwd")?.getText(), "threadProjectTaskCwd");
  assert.equal(jsxPropExpression(analysisPanels[0]!, "projectTaskIsRootThread")?.getText(), "threadProjectTaskIsRoot");

  const list = jsxElements(rightPanel, "ProjectTaskListSection");
  assert.equal(list.length, 1);
  assert.equal(jsxPropExpression(list[0]!, "cwd")?.getText(), "projectTaskCwd");
  assert.equal(jsxPropExpression(list[0]!, "threadId")?.getText(), "projectTaskThreadId");
  assert.equal(jsxPropExpression(list[0]!, "isRootThread")?.getText(), "projectTaskIsRootThread");
  assert.equal(jsxPropExpression(list[0]!, "cloud")?.getText(), "projectTaskIsCloud");
  // The cloud flag is derived from the app's cloud thread set and forwarded to
  // the analysis panel, so a cloud thread reads its board from the control
  // service instead of the local IPC store.
  assert.equal(jsxPropExpression(analysisPanels[0]!, "projectTaskIsCloud")?.getText(), "threadIsCloud");
});

test("web runtime offers Thread analysis, Init Context and the terminal in the right panel rail", () => {
  const markup = renderRightPanel(makeThread([]), "skills", {
    webRuntime: true,
  });
  // Cloud-backed views stay reachable.
  assert.match(markup, /aria-label="Thread Analysis"/);
  assert.match(markup, /aria-label="Init Context"/);
  assert.match(markup, /aria-label="Terminal"/);
  assert.match(markup, /<h2 class="ta__title">Thread Analysis<\/h2>/);
  // Local-only views (preview/git/browser) are dropped from the rail.
  for (const localOnly of ["File Preview", "Git Changes", "Browser"]) {
    assert.doesNotMatch(markup, new RegExp(`aria-label="${localOnly}"`));
  }
  const railButtons = markup.match(/class="panel-rail-button[^"]*"/g) ?? [];
  assert.equal(railButtons.length, 3);
});

test("web runtime keeps the Init Context view renderable", () => {
  const item = {
    type: "injectedContext" as const,
    id: "web-context",
    kind: "compactionBoundary" as const,
    injectionReason: "compaction",
    title: "Init Context",
    preview: "Captured after compaction",
    sections: [{ label: "Instructions", text: "exact instructions" }],
  };
  const markup = renderRightPanel(makeThread([]), "context-inspector", {
    webRuntime: true,
    contextInspectorItem: item,
  });
  assert.match(markup, /aria-label="Init Context"[^>]*aria-current="page"/);
  assert.match(markup, /id="context-inspector-panel"/);
  assert.match(markup, />Instructions</);
});

test("web runtime hides the local project task list and command monitor links", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  // The project task list needs local project task storage (web bridge returns
  // an empty snapshot), so the web analysis hides the task scope.
  const taskCwd = variableInitializer(rightPanel, "threadProjectTaskCwd");
  // Local threads keep the local board only outside the web runtime; cloud
  // threads resolve their scope from the instance path in both runtimes.
  assert.ok(
    compactText(taskCwd).includes("threadIsCloud||(!webRuntime&&!isChatCompatCwd(thread.cwd))"),
    "web runtime hides the local task list scope but keeps cloud scopes",
  );
  // Command monitors inspect conversation tool items; the inspector is
  // renderer-only, so the link stays available in the web runtime.
  const monitorConditional = findNodes(rightPanel, ts.isConditionalExpression).find(
    (conditional) =>
      compactText(conditional.condition) === 'monitor.kind==="command"',
  );
  assert.ok(monitorConditional, "command monitor rows remain clickable in the web runtime");
  assert.equal(jsxElements(monitorConditional!.whenTrue, "button").length, 1);
  assert.equal(jsxElements(monitorConditional!.whenFalse, "article").length, 1);
});

test("web runtime restores the right panel, its resizer and its grid column", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  // The web client renders the same right panel as the desktop client.
  assert.equal(jsxElements(app, "RightPanel").length, 1);
  assert.equal(hasStringLiteral(app, "webRuntime ? null : <Suspense"), false);
  // The grid keeps the right resizer + panel columns for both runtimes: no
  // web-specific gridTemplateColumns override remains.
  const gridTemplates = findNodes(app, ts.isPropertyAssignment).filter(
    (property) =>
      ts.isIdentifier(property.name) && property.name.text === "gridTemplateColumns",
  );
  assert.equal(gridTemplates.length, 1, "single desktop/web grid template");
  assert.match(
    gridTemplates[0]!.initializer.getText(),
    /PANEL_RESIZER_WIDTH/,
  );
  // The panel receives the runtime flag so its rail can filter local-only views.
  const rightPanel = jsxElements(app, "RightPanel")[0]!;
  assert.equal(
    jsxPropExpression(rightPanel, "webRuntime")?.getText(),
    "webRuntime",
  );
});

test("cloud threads scope their task board from the instance path in both runtimes", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  const cloudFlag = variableInitializer(rightPanel, "threadIsCloud");
  assert.ok(
    compactText(cloudFlag).includes("cloudThreadIds?.has(thread.id)"),
    "cloud flag reads the app's cloud thread set",
  );
  const taskCwd = variableInitializer(rightPanel, "threadProjectTaskCwd");
  // Cloud threads keep their scope even in the web runtime; the cloud branch
  // must not pass the (empty) cwd as a fallback project path.
  assert.ok(compactText(taskCwd).includes("threadIsCloud?null:thread.cwd"));
});

// --- Thread analysis hierarchy (T69-77) -----------------------------------

test("ContextUsageSection shows the big percent, segmented bar, Top-4 and expands to the remaining categories in order", () => {
  const categories: Array<{ id: ContextUsageCategoryId; label: string; sharePercent: number }> = [
    { id: "compact", label: "Compact", sharePercent: 22 },
    { id: "toolsMetadata", label: "Tools Metadata", sharePercent: 30 },
    { id: "fileReads", label: "File Reads", sharePercent: 26 },
    { id: "userMessages", label: "User Messages", sharePercent: 14 },
    { id: "reasoning", label: "Reasoning", sharePercent: 1 },
    { id: "commands", label: "Commands", sharePercent: 2 },
  ];
  const contextUsage = {
    hasBudgetData: true,
    budgetUsedPercent: 51,
    usedTokens: 258_300,
    contextWindowTokens: 500_000,
    compactTriggerTokens: 450_000,
    loadedSkills: 2,
    totalSkills: 55,
    categories,
    loadedConcreteSkills: [],
  };
  const collapsed = renderToStaticMarkup(
    <ContextUsageSection
      contextUsage={contextUsage}
      expanded={false}
      onToggleExpanded={() => {}}
    />,
  );
  assert.match(collapsed, /<p class="ta__ctx-value">51%<\/p>/);
  assert.match(collapsed, /258\.3K \/ 500K/);
  // One segment per category, width from sharePercent and colour from --ctx-*.
  assert.equal((collapsed.match(/class="ta__ctx-seg"/g) ?? []).length, 6);
  assert.match(collapsed, /style="width:22%;background:var\(--ctx-compact\)"/);
  assert.match(collapsed, /style="width:30%;background:var\(--ctx-tools-metadata\)"/);
  // Auto-compact marker sits at compactTriggerTokens / contextWindowTokens.
  assert.match(collapsed, /class="ta__ctx-marker" style="left:90%"/);
  assert.match(collapsed, /Auto-compact at 450K/);
  assert.match(collapsed, />90%<\/span>/);
  // Top-4 only, in categories order, with exact sharePercent values.
  assert.equal((collapsed.match(/class="[^"]*ta__ctx-top-item/g) ?? []).length, 4);
  assert.equal((collapsed.match(/class="ui-context-swatch"/g) ?? []).length, 4);
  assert.match(collapsed, /class="ui-context-swatch" style="background:var\(--ctx-compact\)"/);
  assert.match(collapsed, /Compact<\/span><span class="ta__ctx-value-share">22%<\/span>/);
  assert.match(collapsed, /User Messages<\/span><span class="ta__ctx-value-share">14%<\/span>/);
  assert.doesNotMatch(collapsed, /Reasoning/);
  // Header carries only the token metric; the toggle follows the category list.
  const headStart = collapsed.indexOf('class="ta__sec-head"');
  const metricStart = collapsed.indexOf('class="ta__sec-metric"');
  const valueStart = collapsed.indexOf('class="ta__ctx-value"');
  const topStart = collapsed.indexOf('class="ta__ctx-list"');
  const toggleStart = collapsed.indexOf("ta__toggle");
  assert.ok(headStart >= 0 && metricStart > headStart);
  assert.ok(valueStart > metricStart);
  assert.ok(topStart > valueStart);
  assert.ok(toggleStart > topStart);
  assert.match(
    collapsed,
    /<button[^>]*class="ui-icon-btn ta__toggle"[^>]*aria-label="Show 2 more categories"[^>]*>/,
  );
  assert.match(collapsed, /aria-expanded="false"/);
  assert.match(collapsed, /title="Show 2 more categories"/);
  assert.match(collapsed, /aria-controls="[^"]+"/);
  assert.doesNotMatch(collapsed, />Show all 6 categories</);
  assert.doesNotMatch(collapsed, /class="ui-disclosure/);
  assert.doesNotMatch(collapsed, /class="ta__ctx-detail"/);

  const expanded = renderToStaticMarkup(
    <ContextUsageSection
      contextUsage={contextUsage}
      expanded
      onToggleExpanded={() => {}}
    />,
  );
  assert.match(expanded, /aria-expanded="true"/);
  assert.match(expanded, /aria-label="Hide breakdown"/);
  assert.match(expanded, /class="ui-icon-btn ta__toggle is-open"/);
  assert.doesNotMatch(expanded, />Hide breakdown</);
  assert.equal((expanded.match(/class="[^"]*ta__ctx-top-item/g) ?? []).length, 4);
  assert.equal((expanded.match(/class="[^"]*ta__ctx-detail-row/g) ?? []).length, 2);
  const detailStart = expanded.indexOf('class="ta__ctx-detail"');
  const detail = expanded.slice(detailStart, expanded.indexOf('class="ta__ctx-toggle-row"'));
  const order = ["Reasoning", "Commands"]
    .map((label) => detail.indexOf(`>${label}</span>`));
  assert.ok(order.every((position, index) => position >= 0 && (index === 0 || position > order[index - 1]!)));
  for (const label of ["Compact", "Tools Metadata", "File Reads", "User Messages"]) {
    assert.doesNotMatch(detail, new RegExp(`>${label}</span>`));
  }
  assert.match(expanded, /Reasoning<\/span><span class="ta__ctx-value-share">1%<\/span>/);
  assert.ok(detailStart > expanded.indexOf('class="ta__ctx-top-item"'));
  assert.ok(expanded.indexOf("ta__toggle") > expanded.indexOf('class="ta__ctx-detail"'));
  assert.ok(expanded.indexOf('class="ta__ctx-toggle-row"') > detailStart);
  assert.match(expanded, /class="ui-context-swatch" style="background:var\(--ctx-reasoning\)"/);
  // Top-4 sum stays a subset of the full breakdown (no normalisation).
  const topSum = categories.slice(0, 4).reduce((sum, category) => sum + category.sharePercent, 0);
  const allSum = categories.reduce((sum, category) => sum + category.sharePercent, 0);
  assert.equal(topSum, 92);
  assert.equal(allSum, 95);
});

test("ContextUsageSection hides the disclosure when every category fits in Top-4", () => {
  const categories: Array<{ id: ContextUsageCategoryId; label: string; sharePercent: number }> = [
    { id: "compact", label: "Compact", sharePercent: 22 },
    { id: "toolsMetadata", label: "Tools Metadata", sharePercent: 30 },
    { id: "fileReads", label: "File Reads", sharePercent: 26 },
    { id: "userMessages", label: "User Messages", sharePercent: 14 },
  ];
  const contextUsage = {
    hasBudgetData: true,
    budgetUsedPercent: 51,
    usedTokens: 258_300,
    contextWindowTokens: 500_000,
    compactTriggerTokens: 450_000,
    loadedSkills: 2,
    totalSkills: 55,
    categories,
    loadedConcreteSkills: [],
  };
  for (const expanded of [false, true]) {
    const markup = renderToStaticMarkup(
      <ContextUsageSection
        contextUsage={contextUsage}
        expanded={expanded}
        onToggleExpanded={() => {}}
      />,
    );
    assert.equal((markup.match(/class="[^"]*ta__ctx-top-item/g) ?? []).length, 4);
    assert.doesNotMatch(markup, /class="ta__toggle/);
    assert.doesNotMatch(markup, /class="ta__ctx-detail"/);
  }
});

test("ContextUsageSection empty state renders a dash and no bar segments", () => {
  const markup = renderToStaticMarkup(
    <ContextUsageSection
      contextUsage={{
        hasBudgetData: false,
        budgetUsedPercent: 0,
        usedTokens: null,
        contextWindowTokens: null,
        compactTriggerTokens: null,
        loadedSkills: 0,
        totalSkills: 0,
        categories: [
          { id: "compact", label: "Compact", sharePercent: 0 },
          { id: "reasoning", label: "Reasoning", sharePercent: 0 },
        ],
        loadedConcreteSkills: [],
      }}
      expanded={false}
      onToggleExpanded={() => {}}
    />,
  );
  assert.match(markup, /<p class="ta__ctx-value">—<\/p>/);
  assert.match(markup, /Waiting for token usage/);
  assert.doesNotMatch(markup, /ta__ctx-bar|ta__ctx-seg|ta__ctx-marker/);
  assert.doesNotMatch(markup, /NaN|undefined/);
  assert.match(markup, /Usage and composition appear after the first reply\./);
});

test("GoalDetailPanel clamps the objective to three lines and toggles aria-expanded", () => {
  const goal = {
    threadId: "thread-1",
    objective: "A long objective that would otherwise fill the first screen.",
    status: "active" as const,
    tokenBudget: 50_000,
    tokensUsed: 12_000,
    timeUsedSeconds: 125,
    createdAt: 1,
    updatedAt: 2,
  };
  const baseProps = {
    action: null,
    actionError: null,
    goal,
    onCancel: () => {},
    onPause: () => {},
    onResume: () => {},
    onToggleExpanded: () => {},
  };
  const collapsed = renderToStaticMarkup(
    <GoalDetailPanel {...baseProps} expanded={false} />,
  );
  assert.match(collapsed, /class="ta__goal-objective is-clamped"/);
  assert.match(collapsed, /aria-expanded="false"/);
  assert.match(collapsed, /aria-label="Show full text"/);
  assert.match(
    collapsed,
    /<button[^>]*class="ui-icon-btn ta__toggle"[^>]*aria-label="Show full text"[^>]*>/,
  );
  assert.match(collapsed, /aria-expanded="false"/);
  assert.match(collapsed, /title="Show full text"/);
  assert.match(collapsed, /aria-controls="[^"]+"/);
  assert.doesNotMatch(collapsed, /class="ui-disclosure/);
  assert.doesNotMatch(collapsed, />Show full text</);
  assert.match(collapsed, /class="ui-dot ui-dot--run"/);
  assert.match(collapsed, /class="ui-btn ui-btn--secondary ui-btn--sm"/);
  assert.match(collapsed, /class="ui-btn ui-btn--ghost ui-btn--sm"/);

  const expanded = renderToStaticMarkup(
    <GoalDetailPanel {...baseProps} expanded />,
  );
  assert.doesNotMatch(expanded, /is-clamped/);
  assert.match(expanded, /aria-expanded="true"/);
  assert.match(expanded, /aria-label="Collapse"/);
  assert.match(expanded, /class="ui-icon-btn ta__toggle is-open"/);
  assert.doesNotMatch(expanded, />Collapse</);

  const errored = renderToStaticMarkup(
    <GoalDetailPanel {...baseProps} expanded={false} actionError="boom" />,
  );
  assert.match(errored, /class="ta__goal-error" role="status"/);
  assert.match(errored, /Could not update goal: boom/);

  const empty = renderToStaticMarkup(
    <GoalDetailPanel {...baseProps} goal={null} expanded={false} />,
  );
  assert.match(empty, /No active goal\./);
  assert.doesNotMatch(empty, /is-clamped|ta__goal-objective/);
  assert.doesNotMatch(empty, /ta__toggle/);
  assert.match(empty, /disabled=""/);
});

test("ThreadAnalysisPanel keeps the section order and the upcoming agenda last", () => {
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  const panel = functionBody(rightPanel, "ThreadAnalysisPanel");
  const order = [
    jsxElements(panel, "GoalDetailPanel")[0],
    jsxElements(panel, "ContextUsageSection")[0],
    jsxElements(panel, "ProjectTaskListSection")[0],
  ];
  assert.ok(order.every(Boolean), "Goal, Context and Tasks render in ThreadAnalysisPanel");
  assert.ok(order[1]!.getStart() > order[0]!.getStart(), "Context follows Goal");
  assert.ok(order[2]!.getStart() > order[1]!.getStart(), "Tasks follow Context");
  const panelStart = panel.getStart();
  const monitors = panelStart + panel.getText().indexOf("ta__sec-monitors");
  const skills = panelStart + panel.getText().indexOf("ta__sec-skills");
  assert.ok(monitors > order[2]!.getStart(), "Monitors follow Tasks");
  assert.ok(skills > monitors, "Skills follow Monitors");
  assert.ok(panelStart + panel.getText().indexOf("<ScheduleAgenda") > skills, "Upcoming agenda stays last");
  // Expansion state resets when the selected thread changes: one panel-local
  // record keyed by the selected thread id.
  const compactPanel = compactText(panel);
  assert.ok(compactPanel.includes("expandedSection?.threadId===projectTaskThreadId"));
  assert.ok(compactPanel.includes("setExpandedSection"));
});

test("Thread analysis task rows keep the avatar flush with the title instead of nesting a grid-area", () => {
  // The compact row's avatar is a child of `.project-task-card-actor`, not a
  // direct grid item of the card. A `grid-area: avatar` on the avatar is dead
  // CSS, and an `avatar actor` template puts the whole actor line in column 2,
  // pushing the avatar and name right of the title (the reported bug).
  const parsed = readCss(new URL("./ThreadAnalysis.css", import.meta.url));
  const card =
    ".context-usage-panel .ta__task-list > .project-task-card.compact";
  assertCssDeclarations(parsed, card, {
    "grid-template-columns": "minmax(0, 1fr)",
  });
  assert.doesNotMatch(
    cssRule(parsed, card).get("grid-template-areas") ?? "",
    /avatar/,
    "the avatar must not be its own outer grid area",
  );
  assertCssDeclarations(parsed, ".context-usage-panel .ta__task-list .project-task-card-actor", {
    "grid-area": "actor",
  });
  assertCssDeclarations(parsed, ".context-usage-panel .ta__task-list .project-task-card-title", {
    "grid-area": "title",
  });
  assertCssPropertyAbsent(
    parsed,
    ".context-usage-panel .ta__task-list .project-task-card-avatar",
    "grid-area",
  );
});

test("ThreadAnalysis.css is token-only and does not hardcode light-only colours", () => {
  const css = readFileSync(new URL("./ThreadAnalysis.css", import.meta.url), "utf8");
  assert.doesNotMatch(css, /#[0-9a-fA-F]{3,8}\b/);
  assert.doesNotMatch(css, /\brgba?\(/);
  assert.doesNotMatch(css, /data-resolved-theme|prefers-color-scheme/);
  assert.match(css, /\.ta__sec\b/);
  assert.match(css, /var\(--ctx-/);
  const parsed = readCss(new URL("./ThreadAnalysis.css", import.meta.url));
  assertCssDeclarations(parsed, ".ta__sec", {
    "border-top": "1px solid var(--border-subtle)",
  });
  assertCssDeclarations(parsed, ".ta__head", { display: "flex" });
  assertCssDeclarations(parsed, ".ta__ctx-value", { "font-size": "20px" });
  assertCssDeclarations(parsed, ".ta__ctx-detail", {
    display: "contents",
  });
  assertCssDeclarations(parsed, ".ta__ctx-list", {
    display: "flex",
    "flex-direction": "column",
  });
  assertCssDeclarations(parsed, ".ta__ctx-item", {
    display: "grid",
    "grid-template-columns": "8px minmax(0, 1fr) auto",
  });
  assertCssDeclarations(parsed, ".ta__ctx-toggle-row", {
    display: "flex",
    "justify-content": "flex-end",
  });
  assertCssDeclarations(parsed, ".ta__ctx-bar", { height: "6px" });
  assertCssDeclarations(parsed, ".ta__sec-head-actions", {
    display: "flex",
    "align-items": "center",
  });
  assertCssDeclarations(parsed, ".ta__toggle", {
    width: "24px",
    height: "24px",
    "border-radius": "var(--radius-sm)",
  });
  assertCssDeclarations(parsed, ".ta__toggle.is-open svg", {
    transform: "rotate(180deg)",
  });
  assertCssSelectorAbsent(parsed, ".ta__link");
  assertCssSelectorAbsent(parsed, ".ta__ctx-swatch");
});
