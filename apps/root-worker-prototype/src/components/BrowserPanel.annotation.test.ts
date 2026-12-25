import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertCompactAbsent,
  assertCompactContains,
  assertCompactSequence,
  assertIdentifiersAbsent,
  assertStringsAbsent,
  compactText,
  findNodes,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
} from "../test/tsxSource";

import {
  browserAnnotationCollectionRestoreState,
  browserAnnotationCollectionSelections,
  browserAnnotationSelectionSyncState,
  browserAnnotationBatchId,
  browserAnnotationDeliveryKey,
  browserAnnotationDeliveryWasReopened,
  browserAnnotationDraftDeliveryKeys,
  browserAnnotationEventMatchesGeneration,
  browserAnnotationSelectionFromEvent,
  browserAnnotationTeardownTabIds,
  browserAnnotationVisibleSelectionCount,
  browserAnnotationVisibleSelections,
  continueBrowserAnnotationDraft,
  editConversationAnnotationDraftComment,
  latestBrowserAnnotationDraft,
  nextBrowserAnnotationMode,
  upsertConversationAnnotationDraft,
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

test("explicit reopen releases only the delivered keys for that annotation", () => {
  const draft: BrowserAnnotationDraft = {
    version: 1,
    revision: 1,
    id: "draft-1",
    threadId: "thread-1",
    source: {
      type: "browser_dom",
      browserTabId: "tab-1",
      annotationSessionId: "tab-1:7",
      page: { url: "https://example.com", title: "Example" },
    },
    selections: [
      {
        id: "selection-1",
        summary: "First",
        selectorHint: "#first",
        role: null,
        bounds: { x: 0, y: 0, width: 10, height: 10 },
      },
    ],
    comment: "Initial",
    createdAtMs: 1,
  };
  const delivered = new Set([
    browserAnnotationDeliveryKey("tab-1:7", "selection-1"),
    browserAnnotationDeliveryKey("tab-1:7", "unrelated"),
  ]);

  assert.equal(
    delivered.has(browserAnnotationDeliveryKey("tab-1:7", "selection-1")),
    true,
    "duplicate selected events remain suppressed before explicit reopen",
  );
  for (const key of browserAnnotationDraftDeliveryKeys(draft)) {
    delivered.delete(key);
  }

  assert.equal(
    delivered.has(browserAnnotationDeliveryKey("tab-1:7", "selection-1")),
    false,
    "explicit reopen permits Update prompt for the same selection",
  );
  assert.equal(
    delivered.has(browserAnnotationDeliveryKey("tab-1:7", "unrelated")),
    true,
    "reopen does not release unrelated delivered selections",
  );
});

test("a deferred Add cleanup cannot relock a selection reopened in flight", () => {
  const startedEpoch = 0;
  let currentEpoch = startedEpoch;
  assert.equal(
    browserAnnotationDeliveryWasReopened(startedEpoch, currentEpoch),
    false,
  );

  currentEpoch += 1;
  assert.equal(
    browserAnnotationDeliveryWasReopened(startedEpoch, currentEpoch),
    true,
    "the stale Add settlement must restore the reopened editor instead of adding delivered suppression",
  );
});

test("projects a bounded browser selection without raw DOM", () => {
  const selection = browserAnnotationSelectionFromEvent({
    version: 1,
    type: "selected",
    action: "prompt",
    generation: 3,
    url: "https://example.com/dashboard",
    selectionId: "tab-1:3:1",
    selectorHint: "#save",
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
    selectorHint: "#save",
    role: "button",
    bounds: { x: 10.4, y: 20.6, width: 100.2, height: 32.8 },
  });
  assert.equal("element" in selection, false);
});

test("browser selection preserves the exact bounded preload locator", () => {
  const selection = browserAnnotationSelectionFromEvent({
    version: 1,
    type: "selected",
    action: "prompt",
    generation: 3,
    url: "https://example.com/dashboard",
    selectionId: "tab-1:3:2",
    selectorHint: "#radix\\:menu",
    element: {
      tag: "button",
      role: "button",
      name: "Menu",
      text: "Menu",
      attributes: {
        id: "radix:menu",
        class: "sm:hover:bg-blue/50 compact",
      },
      rect: { x: 10, y: 20, width: 100, height: 32 },
    },
  });

  assert.equal(
    selection.selectorHint,
    "#radix\\:menu",
  );
});

test("renderer consumes the typed preload locator without guessing from descriptors", () => {
  const annotation = parseSourceFile(new URL("../lib/browserAnnotation.ts", import.meta.url));
  // The typed locator is truncated to 300 chars and never re-derived.
  assertCompactContains(annotation, "selectorHint: event.selectorHint.slice(0, 300)");
  assertIdentifiersAbsent(annotation, ["browserAnnotationSelectorHint"]);
  assert.equal(
    /attributes\.class[\s\S]*selectorHint/.test(compactText(annotation)),
    false,
    "no class-attribute guess",
  );
});

test("Browser exposes one popup editor and a read-only thread binding", () => {
  const panel = parseSourceFile(new URL("BrowserPanel.tsx", import.meta.url));
  const controller = parseSourceFile(new URL("useBrowserAnnotationController.ts", import.meta.url));
  const preload = parseSourceFile(new URL("../../electron/browserPagePreload.cjs", import.meta.url));
  const panelText = compactText(panel);

  // One popup editor; the legacy inline composer is gone.
  assert.equal(panelText.includes("Browser Context"), false);
  assert.equal(panelText.includes('aria-label="Browser context"'), false);
  assert.equal(panelText.includes('aria-label="Browser comment editor"'), false);
  assert.equal(panelText.includes('className="browser-annotation-composer"'), false);
  assert.equal(/<select[\s\S]*Choose a thread/.test(panelText), false);
  assert.ok(panelText.includes('className="browser-thread-binding"'));

  // The binding is read-only and derives from the active tab.
  assert.ok(panelText.includes("constactiveRelatedThreadId=activeTab?.threadId??null"));
  assertCompactSequence(panel, ["browserTabId: tab.id", "threadId: tab.threadId ?? null"]);
  assert.ok(panelText.includes('data-thread-id={activeRelatedThreadId??""}'));
  assert.ok(
    panelText.includes(
      'tBrowser("threadBinding",{title:relatedThreadContext?.title??tBrowser("noThread")})',
    ),
  );
  assert.ok(panelText.includes("{annotationEnabled||annotationError?("));

  // Prompt delivery: mark pending, add to the prompt, mark delivered, and
  // restore the editor on failure.
  assertCompactSequence(controller, [
    'payload.event.action === "prompt"',
    "deliveryRef.current.add(deliveryKey)",
    "acceptedDraftIdsRef.current.add(draft.id)",
    "onAddBrowserAnnotationToPrompt(draft)",
    "collectionRestoreState(draft)",
    "previewSelectionId: null",
    "deliveredRef.current.add(deliveryKey)",
    "selections: collectionSelections(draft)",
    "acceptedDraftIdsRef.current.delete(draft.id)",
    "restoreEditor(payload.tabId, selection.id, promptError, draft)",
  ]);
  // A prompt event must not flip the mode off.
  assert.equal(
    /payload\.event\.action==="prompt"[\s\S]{0,2000}setMode\(payload\.tabId,false\)/.test(compactText(controller)),
    false,
    "prompt delivery does not call setMode(false)",
  );

  // Reopening a draft restores its delivery bookkeeping.
  assertCompactSequence(controller, [
    "reopenAnnotationRequest?.annotation",
    "acceptedDraftIdsRef.current.delete(annotation.id)",
    "browserAnnotationDraftDeliveryKeys(annotation)",
    "deliveredRef.current.delete(deliveryKey)",
    "deliveryEpochRef.current.set(",
    "reopenedDraftByDeliveryKeyRef.current.set(deliveryKey, annotation)",
    "browserAnnotationCollectionRestoreState(",
  ]);

  // Preload: selection-state sync clears accepted ids and closes a stale editor;
  // a delivery-pending click is swallowed; set-mode toggles annotation.
  assertCompactSequence(preload, [
    'command.type === "selection-state"',
    "acceptedSelectionIds.clear()",
    "editorSelectionId !== nextPreviewSelectionId",
    "closeEditor()",
    "deliveryPending = false",
  ]);
  assertCompactSequence(preload, [
    "event.preventDefault()",
    "event.stopImmediatePropagation()",
    "if (deliveryPending)",
    "return",
    "const selectionId",
  ]);
  assertCompactSequence(preload, [
    'command.type !== "set-mode"',
    "disableAnnotation()",
    "enabled = command.enabled",
  ]);

  // Sending switches the tab mode off; the sync payload carries generation and
  // preview selection id; the sync decision compares generations.
  assertCompactSequence(controller, [
    "onSendBrowserAnnotation(draft)",
    "setMode(payload.tabId, false)",
  ]);
  assertCompactSequence(controller, [
    "generation: payload.event.generation",
    "previewSelectionId: selection.id",
  ]);
  assertCompactSequence(controller, [
    "activeGeneration === activeSession.generation",
    "activeSession.previewSelectionId",
    "browserAnnotationSelectionSyncState(",
    "collectionState",
    "previewSelectionId",
  ]);
  assertCompactSequence(preload, [
    "restoredEditorSelection",
    "restoredEditorElement",
    "editorSelectionId !== previewSelectionId",
    "openEditor",
  ]);
});

test("unrelated controller syncs retain the active browser preview", () => {
  const accepted = {
    retainedSelectionIds: ["accepted-1"],
    acceptedSelectionIds: ["accepted-1"],
    previewSelectionId: null,
    restoredSelections: [
      {
        id: "accepted-1",
        selectorHint: "button#accepted",
        bounds: { x: 1, y: 2, width: 3, height: 4 },
        comment: "Accepted",
      },
    ],
  };
  for (const cause of [
    "parent rerender",
    "thread/status tick",
    "other annotation draft update",
    "composer text change",
    "equivalent browser tab state",
  ]) {
    assert.deepEqual(
      browserAnnotationSelectionSyncState(
        {
          ...accepted,
          retainedSelectionIds: [...accepted.retainedSelectionIds],
          restoredSelections: [...accepted.restoredSelections],
        },
        "editing-2",
      ),
      {
        ...accepted,
        retainedSelectionIds: ["accepted-1", "editing-2"],
        previewSelectionId: "editing-2",
      },
      cause,
    );
  }
  assert.equal(
    browserAnnotationSelectionSyncState(accepted, null).previewSelectionId,
    null,
    "explicit termination does not retain a preview",
  );
});

test("annotation count replaces an unaccepted preview and accumulates accepted selections", () => {
  const accepted = {
    id: "selection-1",
    summary: "First",
    selectorHint: "#first",
    role: null,
    bounds: { x: 1, y: 2, width: 3, height: 4 },
  };

  assert.equal(
    browserAnnotationVisibleSelectionCount([], "preview-1"),
    1,
    "the first real click counts its editing preview",
  );
  assert.equal(
    browserAnnotationVisibleSelectionCount([], "preview-2"),
    1,
    "a second unaccepted click replaces the preview instead of accumulating",
  );
  assert.equal(
    browserAnnotationVisibleSelectionCount([accepted], "selection-2"),
    2,
    "a click after Add to prompt accumulates after the accepted selection",
  );
  assert.equal(
    browserAnnotationVisibleSelectionCount([accepted], accepted.id),
    1,
    "reopening an accepted selection does not double count it",
  );
  const replacement = {
    ...accepted,
    id: "selection-2",
    summary: "Second",
    selectorHint: "#second",
  };
  assert.deepEqual(
    browserAnnotationVisibleSelections([], replacement).map(
      (selection) => selection.id,
    ),
    ["selection-2"],
    "the session stores the replacement preview as its only visible selection",
  );
  assert.deepEqual(
    browserAnnotationVisibleSelections([accepted], replacement).map(
      (selection) => selection.id,
    ),
    ["selection-1", "selection-2"],
    "the session stores accepted retained selections plus the current preview",
  );
  assert.deepEqual(
    browserAnnotationVisibleSelections([accepted], accepted).map(
      (selection) => selection.id,
    ),
    ["selection-1"],
    "the session deduplicates a reopened selection by selectionId",
  );
});

test("review image host rechecks async epoch and tab and pairs every handle with close", () => {
  const panel = parseSourceFile(new URL("BrowserPanel.tsx", import.meta.url));

  // Async review-image work rechecks the epoch and tab before acting.
  assertCompactContains(
    panel,
    "requestEpoch !== reviewImageRequestEpochRef.current || reviewImageActiveTabIdRef.current !== event.tabId",
  );
  // A stale-tab open closes the handle it was given.
  assertCompactSequence(panel, [
    "event.tabId !== reviewImageActiveTabIdRef.current",
    'event.type === "open"',
    "closeIssuedHandle(event)",
  ]);
  // A handle belongs to the surface that owns the tab; a non-owning panel that
  // also receives the window-level event must ignore it instead of revoking it.
  assertCompactSequence(panel, [
    'event.type === "open"',
    "event.surfaceId !== browserSurfaceIdRef.current",
    "return",
  ]);
  // Closing a preview revokes its object URL and closes the issued handle.
  assertCompactSequence(panel, [
    "URL.revokeObjectURL(preview.objectUrl)",
    "closeIssuedHandle(preview)",
  ]);
  // Unmount bumps the epoch, unsubscribes, and disposes the preview.
  assertCompactSequence(panel, [
    "reviewImageRequestEpochRef.current += 1",
    "unsubscribe()",
    "disposePreview(reviewImagePreviewRef.current)",
  ]);
  // A visible preview hides the owned native browser view.
  assertCompactSequence(panel, ["reviewImagePreview !== null", "hideBrowserViewIfOwned"]);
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

  const appended = upsertConversationAnnotationDraft([first], second);
  assert.deepEqual(
    appended.map((annotation) => annotation.id),
    [first.id, second.id],
  );

  const replaced = upsertConversationAnnotationDraft(appended, editedFirst);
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

test("reentry restores only the current thread and tab draft", () => {
  const selection = {
    id: "selection-a",
    summary: "Save",
    selectorHint: "button#save",
    role: "button",
    bounds: { x: 10, y: 20, width: 100, height: 30 },
  };
  const draft = (
    threadId: string,
    browserTabId: string,
    id: string,
  ): BrowserAnnotationDraft => ({
    version: 1,
    revision: 1,
    id,
    threadId,
    source: {
      type: "browser_dom",
      browserTabId,
      annotationSessionId: `${browserTabId}:1`,
      page: { url: "https://example.com", title: "Example" },
    },
    selections: [selection],
    comment: `${threadId}/${browserTabId}`,
    createdAtMs: 1,
  });
  const threadAOld = draft("thread-a", "tab-1", "a-old");
  const threadB = draft("thread-b", "tab-1", "b");
  const otherTab = draft("thread-a", "tab-2", "other-tab");
  const threadANew = {
    ...draft("thread-a", "tab-1", "a-new"),
    revision: 2,
  };

  const restored = latestBrowserAnnotationDraft(
    [threadAOld, threadB, otherTab, threadANew],
    "thread-a",
    "tab-1",
  );
  assert.equal(restored?.id, "a-new");
  assert.deepEqual(browserAnnotationCollectionRestoreState(
    [threadAOld, threadB, otherTab, threadANew],
    "thread-a",
    "tab-1",
    restored,
  ), {
    retainedSelectionIds: ["selection-a"],
    acceptedSelectionIds: ["selection-a"],
    previewSelectionId: "selection-a",
    restoredSelections: [
      {
        id: "selection-a",
        selectorHint: "button#save",
        bounds: { x: 10, y: 20, width: 100, height: 30 },
        comment: "thread-a/tab-1",
      },
    ],
  });
  assert.deepEqual(
    browserAnnotationCollectionRestoreState(
      [threadAOld, threadB, otherTab, threadANew],
      "thread-a",
      "tab-1",
    ),
    {
      retainedSelectionIds: ["selection-a"],
      acceptedSelectionIds: ["selection-a"],
      previewSelectionId: null,
      restoredSelections: [
        {
          id: "selection-a",
          selectorHint: "button#save",
          bounds: { x: 10, y: 20, width: 100, height: 30 },
          comment: "thread-a/tab-1",
        },
      ],
    },
  );
  assert.deepEqual(
    browserAnnotationCollectionSelections(
      [threadAOld, threadB, otherTab, threadANew],
      "thread-a",
      "tab-1",
    ),
    [selection],
  );
  assert.equal(
    latestBrowserAnnotationDraft([threadAOld], "thread-b", "tab-1"),
    null,
  );
});

test("reentry appends a new browser selection to the exact draft", () => {
  const first: BrowserAnnotationDraft = {
    version: 1,
    revision: 3,
    id: "draft-a",
    threadId: "thread-a",
    source: {
      type: "browser_dom",
      browserTabId: "tab-1",
      annotationSessionId: "tab-1:1",
      page: { url: "https://example.com", title: "Example" },
    },
    selections: [
      {
        id: "selection-a",
        summary: "A",
        selectorHint: "#a",
        role: null,
        bounds: { x: 1, y: 2, width: 3, height: 4 },
      },
    ],
    comment: "A",
    createdAtMs: 1,
  };
  const selectionB = {
    id: "selection-b",
    summary: "B",
    selectorHint: "#b",
    role: null,
    bounds: { x: 5, y: 6, width: 7, height: 8 },
  };
  const continued = continueBrowserAnnotationDraft({
    currentDraft: { ...first, id: "new-draft", selections: [selectionB] },
    fallbackDraft: first,
    selection: selectionB,
    comment: "A and B",
    createdAtMs: 2,
  });

  assert.equal(continued.id, "draft-a");
  assert.equal(continued.revision, 4);
  assert.deepEqual(
    continued.selections.map((selection) => selection.id),
    ["selection-a", "selection-b"],
  );
  assert.equal(continued.comment, "A and B");
});

test("comment edit changes only the exact draft and preserves selections", () => {
  const first: BrowserAnnotationDraft = {
    version: 1,
    revision: 1,
    id: "first",
    threadId: "thread-a",
    source: {
      type: "browser_dom",
      browserTabId: "tab-1",
      annotationSessionId: "session-1",
      page: { url: "https://example.com", title: "Example" },
    },
    selections: [
      {
        id: "selection-a",
        summary: "A",
        selectorHint: "#a",
        role: null,
        bounds: { x: 1, y: 2, width: 3, height: 4 },
      },
    ],
    comment: "Before",
    createdAtMs: 1,
  };
  const second = { ...first, id: "second", comment: "Untouched" };
  const edited = editConversationAnnotationDraftComment(
    [first, second],
    "first",
    "  After  ",
  );

  assert.equal(edited[0]?.comment, "After");
  assert.equal(edited[0]?.revision, 2);
  assert.equal(edited[0]?.selections, first.selections);
  assert.equal(edited[1], second);
});
