import test from "node:test";
import assert from "node:assert/strict";

import {
  buildContextSectionPresentation,
  contextCapturedBytes,
  contextScanLines,
  contextSectionKind,
  findInjectedContextItem,
  findVisibleInjectedContextItem,
} from "./contextInspector";
import type { ThreadItem } from "../types";

test("classifies the supported context section labels conservatively", () => {
  assert.deepEqual(
    [
      "Skills",
      "Plugins",
      "Apps",
      "Agent definitions",
      "Workflows",
      "Permission instructions",
      "Agent Role",
      "Project instructions",
    ].map(contextSectionKind),
    [
      "skills",
      "plugins",
      "apps",
      "agents",
      "workflows",
      "permissions",
      "agentRole",
      "generic",
    ],
  );
});

test("builds bounded UI scan lines without changing exact section text", () => {
  const exactText = [
    "# Skills",
    "- First skill",
    "- First skill",
    `- ${"x".repeat(160)}`,
    "- Fourth",
    "- Fifth",
    "- Sixth",
    "- Seventh",
  ].join("\n");
  const presentation = buildContextSectionPresentation("Skills", exactText);

  assert.equal(presentation.summaryLabel, "Skill context UI summary");
  assert.equal(presentation.scanLines.length, 6);
  assert.equal(presentation.scanLines[2]?.length, 120);
  assert.equal(exactText.includes("# Skills"), true);
  assert.deepEqual(contextScanLines(""), []);
  assert.equal(buildContextSectionPresentation("Unknown", "").isEmpty, true);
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
              title: "Init Context",
              preview: "Restored",
              sections: [{ label: "Skills", text: "exact" }],
            },
          },
        ],
      },
    ],
    selection,
  );

  assert.equal(visible?.id, "context-visible");
  assert.equal(visible?.sections[0]?.text, "exact");
  assert.equal(findVisibleInjectedContextItem([], selection), null);
});
