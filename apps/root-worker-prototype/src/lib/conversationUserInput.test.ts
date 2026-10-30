import assert from "node:assert/strict";
import test from "node:test";

import { annotationsFromUserInput } from "./conversationUserInput";

test("App DOM audit projection preserves ordinal gaps and per-selection comments", () => {
  const [annotation] = annotationsFromUserInput([{
    type: "conversationAnnotation",
    id: "annotation-1",
    destinationThreadId: "thread-1",
    source: { type: "app_dom", surface: "morpheus_app" },
    comment: "Batch fallback",
    selections: [
      { id: "selection-1", ordinal: 1, summary: "First", comment: "One" },
      { id: "selection-3", ordinal: 3, summary: "Third", comment: "Three" },
      { id: "selection-4", ordinal: 4, summary: "Fourth", comment: "Four" },
    ],
  }]);

  assert.deepEqual(
    annotation.selections.map(({ id, ordinal, comment, summary }) => ({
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
  const [annotation] = annotationsFromUserInput([{
    type: "conversationAnnotation",
    id: "legacy-annotation",
    destinationThreadId: "thread-1",
    source: { type: "app_dom", surface: "morpheus_app" },
    comment: "Legacy batch comment",
    selections: [
      {
        id: "legacy-1",
        ordinal: 0,
        summary: "First legacy target",
        comment: "",
      },
      { id: "legacy-2", summary: "Second legacy target" },
    ],
  }]);

  assert.deepEqual(
    annotation.selections.map(({ ordinal, comment, summary }) => ({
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
