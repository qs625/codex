import assert from "node:assert/strict";
import test from "node:test";

import {
  annotationDisplayContent,
  annotationFromUserInput,
  type ConversationAnnotationUserInput,
} from "./conversationUserInput";

function appDescriptor(label: string) {
  return {
    surface: "morpheus_app",
    region: "conversation",
    tag: "article",
    role: "article",
    label,
    textExcerpt: null,
    ancestryHints: ["main[role=main]"],
  };
}

test("App DOM audit projection preserves ordinal gaps and per-selection comments", () => {
  const annotation = annotationFromUserInput({
    type: "conversationAnnotation",
    id: "annotation-1",
    destinationThreadId: "thread-1",
    source: { type: "app_dom", surface: "morpheus_app" },
    comment: "Batch fallback",
    selections: [
      {
        type: "app_dom",
        id: "selection-1",
        ordinal: 1,
        summary: "First",
        comment: "One",
        descriptor: appDescriptor("First"),
      },
      {
        type: "app_dom",
        id: "selection-3",
        ordinal: 3,
        summary: "Third",
        comment: "Three",
        descriptor: appDescriptor("Third"),
      },
      {
        type: "app_dom",
        id: "selection-4",
        ordinal: 4,
        summary: "Fourth",
        comment: "Four",
        descriptor: appDescriptor("Fourth"),
      },
    ],
  });
  assert.ok(annotation);
  const appSelections = annotation.selections.filter(
    (selection) => selection.type === "app_dom",
  );

  assert.deepEqual(
    appSelections.map(({ id, ordinal, comment, summary }) => ({
      id,
      ordinal,
      comment,
      summary,
    })),
    [
      { id: "selection-1", ordinal: 1, comment: "One", summary: "#1 First — One" },
      { id: "selection-3", ordinal: 3, comment: "Three", summary: "#3 Third — Three" },
      { id: "selection-4", ordinal: 4, comment: "Four", summary: "#4 Fourth — Four" },
    ],
  );
});

test("legacy App DOM audit projection derives display identity", () => {
  const annotation = annotationFromUserInput({
    type: "conversationAnnotation",
    id: "legacy-annotation",
    destinationThreadId: "thread-1",
    source: { type: "app_dom", surface: "morpheus_app" },
    comment: "Legacy batch comment",
    selections: [
      {
        type: "app_dom",
        id: "legacy-1",
        ordinal: 0,
        summary: "First legacy target",
        comment: "",
        descriptor: appDescriptor("First legacy target"),
      },
      {
        type: "app_dom",
        id: "legacy-2",
        summary: "Second legacy target",
        descriptor: appDescriptor("Second legacy target"),
      },
    ],
  });
  assert.ok(annotation);
  const appSelections = annotation.selections.filter(
    (selection) => selection.type === "app_dom",
  );

  assert.deepEqual(
    appSelections.map(({ ordinal, comment, summary }) => ({
      ordinal,
      comment,
      summary,
    })),
    [
      {
        ordinal: 1,
        comment: "Legacy batch comment",
        summary: "#1 First legacy target — Legacy batch comment",
      },
      {
        ordinal: 2,
        comment: "Legacy batch comment",
        summary: "#2 Second legacy target — Legacy batch comment",
      },
    ],
  );
});

test("generated annotation wire projects only user comment and light source by default", () => {
  const annotation = {
    type: "conversationAnnotation",
    id: "internal-annotation-id",
    destinationThreadId: "internal-thread-id",
    source: {
      type: "browser_dom",
      annotationSessionId: "internal-session-id",
      browserTabId: "internal-tab-id",
      pageUrl: "https://example.com/private/path",
      pageTitle: "Private dashboard",
    },
    comment: "Make this clearer.",
    selections: [{
      type: "browser_dom",
      id: "internal-selection-id",
      summary: "Save button",
      selectorHint: "#private > button",
      role: "button",
    }],
  } satisfies ConversationAnnotationUserInput;

  const display = annotationDisplayContent(annotation);
  assert.deepEqual(display, {
    selections: ["Save button"],
    comment: "Make this clearer.",
    sourceLabel: "Browser",
  });
  const serializedDisplay = JSON.stringify(display);
  for (const internal of [
    annotation.id,
    annotation.destinationThreadId,
    annotation.source.annotationSessionId,
    annotation.source.browserTabId,
    annotation.source.pageUrl,
    annotation.selections[0].id,
    annotation.selections[0].selectorHint,
  ]) {
    assert.equal(serializedDisplay.includes(internal), false);
  }
});
