import test from "node:test";
import assert from "node:assert/strict";

import {
  buildContextSectionPresentation,
  contextCapturedBytes,
  findInjectedContextItem,
  findVisibleInjectedContextItem,
} from "./contextInspector";
import type { ThreadItem } from "../types";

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
  assert.equal(skills.summaryLabel, "Skill context UI summary");
  assert.equal(skills.structured?.type, "skills");

  assert.deepEqual(buildContextSectionPresentation(undefined), {
    kind: "exact",
    eyebrow: "Context",
    summaryLabel: "Exact text",
    structured: null,
  });
  assert.equal(
    buildContextSectionPresentation(
      { type: "futureVariant" } as never,
    ).structured,
    null,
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
              injectionReason: "context compacted",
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
  assert.equal(visible?.injectionReason, "context compacted");
  assert.equal(visible?.sections[0]?.text, "exact");
  assert.equal(visible?.sections[0]?.structured?.type, "skills");
  assert.equal(findVisibleInjectedContextItem([], selection), null);
});
