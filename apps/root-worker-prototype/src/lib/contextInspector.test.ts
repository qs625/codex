import test from "node:test";
import assert from "node:assert/strict";

import {
  buildContextSectionPresentation,
  collectInitContextSnapshots,
  contextCapturedBytes,
  contextInspectorTitle,
  initContextAgentRoleFields,
  contextSectionPreferenceId,
  findVisibleInjectedContextItem,
  initialContextInspectorUiState,
  readInitContextPreferences,
  reduceContextInspectorUiState,
  resolveContextSectionIndex,
  storeInitContextPreferences,
} from "./contextInspector";
import type { ConversationCell, Thread, ThreadItem } from "../types";

test("collects atomic typed snapshots in thread history order", () => {
  const initial = {
    type: "injectedContext" as const,
    id: "context-initial",
    kind: "initialization" as const,
    title: "Initial",
    preview: "Initial context",
    sections: [{ id: "skills", label: "Skills", text: "initial skills" }],
  };
  const compact = {
    type: "injectedContext" as const,
    id: "context-compact",
    kind: "compactionBoundary" as const,
    injectionReason: "compaction",
    title: "Post compact",
    preview: "Post compact context",
    sections: [{ id: "skills", label: "Skills", text: "compact skills" }],
  };
  const thread = {
    turns: [
      {
        id: "turn-1",
        items: [initial],
        startedAt: 1_785_737_385,
        completedAt: 1_785_737_386,
      },
      {
        id: "turn-2",
        items: [compact],
        startedAt: 1_785_737_485,
        completedAt: 1_785_737_486,
      },
    ],
  } as Thread;

  const snapshots = collectInitContextSnapshots(thread);

  assert.deepEqual(
    snapshots.map((snapshot) => ({
      id: snapshot.item.id,
      ordinal: snapshot.ordinal,
      timestampMs: snapshot.timestampMs,
      text: snapshot.item.sections[0]?.text,
    })),
    [
      {
        id: "context-initial",
        ordinal: 1,
        timestampMs: 1_785_737_385_000,
        text: "initial skills",
      },
      {
        id: "context-compact",
        ordinal: 2,
        timestampMs: 1_785_737_485_000,
        text: "compact skills",
      },
    ],
  );
});

test("resolves persisted section identity without merging snapshots", () => {
  const item = {
    type: "injectedContext" as const,
    id: "context-1",
    title: "Context",
    preview: "",
    sections: [
      { id: "skills", label: "Skills", text: "skills" },
      { label: "Tools", text: "tools" },
    ],
  };

  assert.equal(contextSectionPreferenceId(item, 0), "skills");
  assert.equal(contextSectionPreferenceId(item, 1), "index:1");
  assert.equal(resolveContextSectionIndex(item, "skills"), 0);
  assert.equal(resolveContextSectionIndex(item, "index:1"), 1);
  assert.equal(resolveContextSectionIndex(item, "missing"), null);
});

test("persists only validated thread-scoped init context preferences", () => {
  let stored: string | null = null;
  const storage = {
    getItem: () => stored,
    setItem: (_key: string, value: string) => {
      stored = value;
    },
  };
  const preferences = {
    "thread-1": {
      sectionId: "skills",
      modes: { "context-1:skills": "exact" as const },
    },
  };

  storeInitContextPreferences(preferences, storage);
  assert.deepEqual(readInitContextPreferences(storage), preferences);

  stored = JSON.stringify({
    "thread-broken": {
      sectionId: 7,
      modes: {},
    },
  });
  assert.deepEqual(readInitContextPreferences(storage), {});
});

test("uses only known structured discriminants for semantic presentation", () => {
  const skills = buildContextSectionPresentation({
    type: "skills",
    skills: [],
    rootAliases: [],
    totalCount: 0,
    omittedCount: 0,
    truncatedDescriptionChars: 0,
    truncatedDescriptionCount: 0,
  });
  assert.equal(skills.kind, "skills");
  assert.equal(skills.availability, "structured");
  assert.equal(skills.summaryLabel, "Skill context UI summary");
  assert.equal(skills.structured?.type, "skills");

  assert.deepEqual(buildContextSectionPresentation(undefined), {
    kind: "exact",
    eyebrow: "Context",
    summaryLabel: "Exact text",
    structured: null,
    availability: "missing",
  });
  assert.equal(
    buildContextSectionPresentation(
      { type: "futureVariant" } as never,
    ).structured,
    null,
  );
});

test("distinguishes typed empty, missing, malformed, and unknown payloads", () => {
  const typedEmpty = buildContextSectionPresentation({
    type: "workflows",
    workflows: [],
    omittedCount: 0,
  });
  assert.equal(typedEmpty.availability, "structured");

  const malformed = buildContextSectionPresentation({
    type: "skills",
    skills: [{ name: "broken" }],
    rootAliases: [],
    totalCount: 1,
    omittedCount: 0,
    truncatedDescriptionChars: 0,
    truncatedDescriptionCount: 0,
  } as never);
  assert.equal(malformed.availability, "malformed");
  assert.equal(malformed.structured, null);

  const unknown = buildContextSectionPresentation({
    type: "instructions",
    documents: [],
  } as never);
  assert.equal(unknown.availability, "unknown");
  assert.equal(
    buildContextSectionPresentation(undefined).availability,
    "missing",
  );
});

test("context inspector state retains per-section state and resets for a new item", () => {
  let state = initialContextInspectorUiState("context-1");
  state = reduceContextInspectorUiState(state, {
    type: "setMode",
    sectionKey: "skills:skills",
    mode: "exact",
  });
  state = reduceContextInspectorUiState(state, {
    type: "toggleDisclosure",
    disclosureKey: "skills:skills:0:item",
  });
  state = reduceContextInspectorUiState(state, {
    type: "toggleDisclosure",
    disclosureKey: "tools:tools:0:item",
  });

  assert.equal(state.modes["skills:skills"], "exact");
  assert.equal(state.expandedKeys.has("skills:skills:0:item"), true);
  assert.equal(state.expandedKeys.has("tools:tools:0:item"), true);

  state = reduceContextInspectorUiState(state, {
    type: "collapseSection",
    sectionKey: "skills:skills",
  });
  assert.equal(state.expandedKeys.has("skills:skills:0:item"), false);
  assert.equal(state.expandedKeys.has("tools:tools:0:item"), true);

  state = reduceContextInspectorUiState(state, {
    type: "resetItem",
    itemId: "context-2",
  });
  assert.deepEqual(state.modes, {});
  assert.equal(state.expandedKeys.size, 0);
});

test("context title stays current-only across initialization and compaction kinds", () => {
  const item = {
    type: "injectedContext" as const,
    id: "context",
    title: "Misleading persisted title",
    preview: "",
    sections: [],
  };
  assert.equal(contextInspectorTitle(item), "Current Context");
  assert.equal(
    contextInspectorTitle({ ...item, kind: "initialization" }),
    "Current Context",
  );
  assert.equal(
    contextInspectorTitle({
      ...item,
      kind: "compactionBoundary",
      injectionReason: "compaction",
    }),
    "Current Context",
  );
  assert.equal(
    contextInspectorTitle({
      ...item,
      kind: "compactionBoundary",
      injectionReason: "initialization",
    }),
    "Current Context",
  );
});

test("legacy agents sections are dropped from init context snapshots", () => {
  const thread = {
    turns: [
      {
        id: "turn-1",
        items: [
          {
            type: "injectedContext" as const,
            id: "context-initial",
            kind: "initialization" as const,
            title: "Init Context",
            preview: "Init",
            sections: [
              {
                id: "agents",
                kind: "agents",
                label: "Agent types",
                text: "legacy agents",
                structured: { type: "agents", agents: [], omittedCount: 0 },
              },
              {
                id: "role",
                kind: "agentRole",
                label: "Agent Role",
                text: "role doc",
                structured: { type: "agentRole", name: "owner" },
              },
            ],
          },
        ],
      },
    ],
  } as unknown as Thread;
  const [snapshot] = collectInitContextSnapshots(thread);
  assert.deepEqual(
    snapshot!.item.sections.map((section) => section.id),
    ["role"],
  );
  // The source thread item is not mutated.
  assert.equal(
    (thread.turns[0]!.items[0] as { sections: unknown[] }).sections.length,
    2,
  );
});

test("agentRole structured facts accept legacy source and optional name/description", () => {
  const legacy = buildContextSectionPresentation({
    type: "agentRole",
    name: "reviewer",
    source: "/agents/reviewer.md",
  } as never);
  assert.equal(legacy.availability, "structured");
  assert.deepEqual(
    legacy.structured?.type === "agentRole"
      ? initContextAgentRoleFields(legacy.structured)
      : null,
    { name: "reviewer", description: null },
  );

  const descriptionOnly = buildContextSectionPresentation({
    type: "agentRole",
    description: "Owns delivery.",
  } as never);
  assert.equal(descriptionOnly.availability, "structured");
  assert.deepEqual(
    descriptionOnly.structured?.type === "agentRole"
      ? initContextAgentRoleFields(descriptionOnly.structured)
      : null,
    { name: null, description: "Owns delivery." },
  );

  const empty = buildContextSectionPresentation({ type: "agentRole" } as never);
  assert.equal(empty.availability, "structured");

  const malformed = buildContextSectionPresentation({
    type: "agentRole",
    name: 42,
  } as never);
  assert.equal(malformed.availability, "malformed");
});

test("counts captured context text in UTF-8 bytes", () => {
  const contextItem: Extract<ThreadItem, { type: "injectedContext" }> = {
    type: "injectedContext",
    id: "context-1",
    title: "Init Context",
    preview: "Restored",
    sections: [{ label: "Apps", text: "应用" }],
  };
  assert.equal(contextCapturedBytes(contextItem), 6);
});

test("resolves selection only from the active visible conversation projection", () => {
  const selection = {
    threadId: "thread-1",
    itemId: "context-visible",
    sectionIndex: 3,
  };
  const visible = findVisibleInjectedContextItem(
    [
      {
        id: "context-visible",
        kind: "context",
        entries: [
          {
            id: "context-visible",
            kind: "context",
            author: "system",
            role: "system",
            text: "Restored",
            timestamp: "09:41",
            attachments: [],
            injectedContext: {
              kind: "compactionBoundary",
              injectionReason: "compaction",
              title: "Init Context",
              preview: "Restored",
              sections: [
                {
                  id: "skills",
                  kind: "skills",
                  label: "Skills",
                  text: "exact",
                  structured: {
                    type: "skills",
                    skills: [],
                    rootAliases: [],
                    totalCount: 0,
                    omittedCount: 0,
                    truncatedDescriptionChars: 0,
                    truncatedDescriptionCount: 0,
                  },
                },
              ],
            },
          },
        ],
      },
    ],
    selection,
  );

  assert.equal(visible?.id, "context-visible");
  assert.equal(visible?.kind, "compactionBoundary");
  assert.equal(visible?.injectionReason, "compaction");
  assert.equal(visible?.sections[0]?.text, "exact");
  assert.equal(visible?.sections[0]?.structured?.type, "skills");
  assert.equal(findVisibleInjectedContextItem([], selection), null);
});

test("does not resolve ordinary initialization context as inspectable", () => {
  const selection = {
    threadId: "thread-1",
    itemId: "ordinary-init",
    sectionIndex: null,
  };
  const cells: ConversationCell[] = [
    {
      id: "ordinary-init",
      kind: "context",
      entries: [
        {
          id: "ordinary-init",
          kind: "context",
          author: "system",
          role: "system",
          text: "Initialization",
          timestamp: "09:41",
          attachments: [],
          injectedContext: {
            kind: "initialization",
            injectionReason: "initialization",
            title: "Init Context",
            preview: "Ordinary startup context",
            sections: [],
          },
        },
      ],
    },
  ];

  assert.equal(findVisibleInjectedContextItem(cells, selection), null);
});
