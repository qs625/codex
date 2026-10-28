import test from "node:test";
import assert from "node:assert/strict";

import {
  buildContextSectionPresentation,
  contextCapturedBytes,
  contextInspectorTitle,
  findInjectedContextItem,
  findVisibleInjectedContextItem,
  initialContextInspectorUiState,
  reduceContextInspectorUiState,
} from "./contextInspector";
import type { ConversationCell, ThreadItem } from "../types";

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
    type: "agents",
    agents: [],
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

test("context titles use only authoritative kind and reason", () => {
  const item = {
    type: "injectedContext" as const,
    id: "context",
    title: "Misleading persisted title",
    preview: "",
    sections: [],
  };
  assert.equal(contextInspectorTitle(item), "Context");
  assert.equal(
    contextInspectorTitle({ ...item, kind: "initialization" }),
    "Initialization Context",
  );
  assert.equal(
    contextInspectorTitle({
      ...item,
      kind: "compactionBoundary",
      injectionReason: "compaction",
    }),
    "Context after compaction",
  );
  assert.equal(
    contextInspectorTitle({
      ...item,
      kind: "compactionBoundary",
      injectionReason: "initialization",
    }),
    "Context",
  );
});

test("counts UTF-8 bytes and finds only the requested typed context item", () => {
  const contextItem: Extract<ThreadItem, { type: "injectedContext" }> = {
    type: "injectedContext",
    id: "context-1",
    title: "Init Context",
    preview: "Restored",
    sections: [{ label: "Apps", text: "应用" }],
  };
  const items: ThreadItem[] = [
    {
      type: "agentMessage",
      id: "message-1",
      text: "hello",
      phase: null,
      memoryCitation: null,
    },
    contextItem,
  ];

  assert.equal(contextCapturedBytes(contextItem), 6);
  assert.equal(findInjectedContextItem(items, "context-1"), contextItem);
  assert.equal(findInjectedContextItem(items, "message-1"), null);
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
