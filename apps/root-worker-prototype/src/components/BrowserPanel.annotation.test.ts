import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import {
  browserAnnotationBatchId,
  browserAnnotationEventMatchesGeneration,
  browserAnnotationKey,
  browserAnnotationSelectionFromEvent,
  browserAnnotationTeardownTabIds,
  nextBrowserAnnotationMode,
  upsertBrowserAnnotationDraft,
  type BrowserAnnotationDraft,
} from "../lib/browserAnnotation";

test("annotation toggle treats pending activation as on so a second click cancels", () => {
  assert.equal(
    nextBrowserAnnotationMode({ enabled: false, pending: false }),
    true,
  );
  assert.equal(
    nextBrowserAnnotationMode({ enabled: false, pending: true }),
    false,
  );
  assert.equal(
    nextBrowserAnnotationMode({ enabled: true, pending: false }),
    false,
  );
});

test("annotation lifecycle events match monotonic request generations", () => {
  const matches = (
    eventType: "ready" | "editing" | "selected" | "cancelled" | "error",
    eventGeneration: number,
    requestGeneration: number | null,
    enabledGeneration: number | null = null,
  ) =>
    browserAnnotationEventMatchesGeneration({
      enabledGeneration,
      eventGeneration,
      eventType,
      requestGeneration,
    });

  assert.equal(matches("ready", 3, 3), true);
  assert.equal(matches("editing", 3, 3), true);
  assert.equal(matches("ready", 2, 3), false);
  assert.equal(matches("cancelled", 4, 3), true);
  assert.equal(matches("error", 3, 3), true);
  assert.equal(matches("cancelled", 2, 3), false);
  assert.equal(matches("selected", 4, null, 4), true);
  assert.equal(matches("error", 5, null, 4), true);
  assert.equal(matches("ready", 4, null, 4), false);
});

test("annotation teardown includes both ready and pending tabs without duplicates", () => {
  assert.deepEqual(
    browserAnnotationTeardownTabIds(
      new Set(["ready", "shared"]),
      new Map([
        ["pending", null],
        ["shared", null],
      ]).keys(),
    ),
    ["ready", "shared", "pending"],
  );
});

test("projects a bounded browser selection without raw DOM", () => {
  const selection = browserAnnotationSelectionFromEvent({
    version: 1,
    revision: 1,
    type: "selected",
    action: "prompt",
    generation: 3,
    url: "https://example.com/dashboard",
    selectionId: "tab-1:3:1",
    element: {
      tag: "button",
      role: "button",
      name: "Save",
      text: "Save changes",
      attributes: {
        "id": "save",
        "class": "primary compact extra",
        "aria-label": "Save",
      },
      rect: { x: 10.4, y: 20.6, width: 100.2, height: 32.8 },
    },
  });

  assert.deepEqual(selection, {
    id: "tab-1:3:1",
    summary: "Save",
    selectorHint: "button#save.primary.compact",
    role: "button",
    bounds: { x: 10.4, y: 20.6, width: 100.2, height: 32.8 },
  });
  assert.equal("element" in selection, false);
});

test("Browser exposes one popup editor and a read-only thread binding", () => {
  const source = readFileSync(
    fileURLToPath(new URL("BrowserPanel.tsx", import.meta.url)),
    "utf8",
  );

  assert.doesNotMatch(source, /Browser Context/);
  assert.doesNotMatch(source, /aria-label="Browser context"/);
  assert.doesNotMatch(source, /aria-label="Browser comment editor"/);
  assert.doesNotMatch(source, /className="browser-annotation-composer"/);
  assert.doesNotMatch(source, /<select[\s\S]*Choose a thread/);
  assert.match(source, /className="browser-thread-binding"/);
  assert.match(source, /data-thread-id=\{activeRelatedThreadId \?\? ""\}/);
  assert.match(
    source,
    /Thread: \{relatedThreadContext\?\.title \?\? "No thread"\}/,
  );
  assert.match(source, /\{annotationEnabled \|\| annotationError \? \(/);
  assert.match(
    source,
    /payload\.event\.action === "prompt"[\s\S]*onAddBrowserAnnotationToPrompt\(draft\)/,
  );
  assert.match(
    source,
    /onSendBrowserAnnotation\(draft\)[\s\S]*setAnnotationMode\(payload\.tabId, false\)/,
  );
});

test("review image host rechecks async epoch and tab and pairs every handle with close", () => {
  const source = readFileSync(
    fileURLToPath(new URL("BrowserPanel.tsx", import.meta.url)),
    "utf8",
  );

  assert.match(
    source,
    /requestEpoch !== reviewImageRequestEpochRef\.current \|\|[\s\S]*reviewImageActiveTabIdRef\.current !== event\.tabId/,
  );
  assert.match(
    source,
    /event\.tabId !== reviewImageActiveTabIdRef\.current[\s\S]*event\.type === "open"[\s\S]*closeIssuedHandle\(event\)/,
  );
  assert.match(
    source,
    /URL\.revokeObjectURL\(preview\.objectUrl\);[\s\S]*closeIssuedHandle\(preview\)/,
  );
  assert.match(
    source,
    /return \(\) => \{[\s\S]*reviewImageRequestEpochRef\.current \+= 1;[\s\S]*unsubscribe\(\);[\s\S]*disposePreview\(reviewImagePreviewRef\.current\)/,
  );
  assert.match(
    source,
    /reviewImagePreview !== null[\s\S]*hideBrowserViewIfOwned/,
  );
});

test("annotation state keys are explicitly scoped to thread, tab, and session", () => {
  const draft: BrowserAnnotationDraft = {
    version: 1,
    id: "annotation-1",
    threadId: "thread-1",
    source: {
      type: "browser_dom",
      browserTabId: "tab-1",
      annotationSessionId: "tab-1:3",
      page: {
        url: "https://example.com/dashboard",
        title: "Dashboard",
      },
    },
    selections: [],
    comment: "Make this action less prominent.",
    createdAtMs: 123,
  };

  assert.equal(
    browserAnnotationKey({
      threadId: draft.threadId,
      browserTabId: draft.source.browserTabId,
      annotationSessionId: draft.source.annotationSessionId,
    }),
    "thread-1\u001ftab-1\u001ftab-1:3",
  );
});

test("completed selection batches append, while reopening replaces the same draft", () => {
  const first: BrowserAnnotationDraft = {
    version: 1,
    revision: 1,
    id: browserAnnotationBatchId(
      {
        threadId: "thread-1",
        browserTabId: "tab-1",
        annotationSessionId: "tab-1:3",
      },
      "3:1",
    ),
    threadId: "thread-1",
    source: {
      type: "browser_dom",
      browserTabId: "tab-1",
      annotationSessionId: "tab-1:3",
      page: { url: "https://example.com", title: "Example" },
    },
    selections: [],
    comment: "First batch",
    createdAtMs: 1,
  };
  const second = {
    ...first,
    id: browserAnnotationBatchId(
      {
        threadId: "thread-1",
        browserTabId: "tab-1",
        annotationSessionId: "tab-1:3",
      },
      "3:2",
    ),
    comment: "Second batch",
    createdAtMs: 2,
  };
  const editedFirst = {
    ...first,
    comment: "Edited first batch",
    createdAtMs: 3,
  };

  const appended = upsertBrowserAnnotationDraft([first], second);
  assert.deepEqual(
    appended.map((annotation) => annotation.id),
    [first.id, second.id],
  );

  const replaced = upsertBrowserAnnotationDraft(appended, editedFirst);
  assert.equal(replaced.length, 2);
  assert.equal(replaced[0]?.comment, "Edited first batch");
  assert.equal(replaced[1]?.comment, "Second batch");
});

test("selection IDs from different tabs cannot collide as draft IDs", () => {
  const tabOneId = browserAnnotationBatchId(
    {
      threadId: "thread-1",
      browserTabId: "tab-1",
      annotationSessionId: "tab-1:2",
    },
    "2:1",
  );
  const tabTwoId = browserAnnotationBatchId(
    {
      threadId: "thread-1",
      browserTabId: "tab-2",
      annotationSessionId: "tab-2:2",
    },
    "2:1",
  );

  assert.notEqual(tabOneId, tabTwoId);
});
