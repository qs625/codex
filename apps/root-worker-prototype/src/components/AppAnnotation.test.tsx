import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { positionAnnotationEditor } from "../lib/annotationGeometry";
import {
  appAnnotationBatchComment,
  appAnnotationSnapshotKey,
  normalizeAppAnnotationComment,
  normalizeLegacyAppDomSelectionIdentity,
  resolveAppAnnotationConfirmedConsumption,
} from "../lib/appDomAnnotation";
import {
  latestAppDomAnnotationDraft,
  upsertConversationAnnotationDraft,
  type AppDomAnnotationDraft,
  type ConversationAnnotationDraft,
} from "../lib/browserAnnotation";

test("App annotation exposes one global entry with no start modal", () => {
  const source = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /useAppAnnotationController/);
  assert.match(source, /app-annotation-trigger/);
  assert.match(source, /"Annotate Morpheus UI"/);
  assert.match(source, /"Stop annotating Morpheus UI \(Esc\)"/);
  assert.doesNotMatch(
    source,
    /app-annotation-mode-bar|app-annotation-comment-editor|aria-haspopup="dialog"/,
  );
});

test("App annotation uses live DOM targets and saves into the composer", () => {
  const source = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /appAnnotationTargetFromEvent/);
  assert.match(source, /describeAppAnnotationElement/);
  assert.match(source, /ConversationAnnotationDraft/);
  assert.match(source, /onAddToPrompt/);
  assert.match(source, /onSendNow/);
  assert.match(source, /source: \{ type: "app_dom"/);
  assert.doesNotMatch(source, /Send to \/self|acknowledgement|reconcil/);
  assert.match(source, /APP_ANNOTATION_OWNER_ATTRIBUTE/);
  assert.doesNotMatch(
    source,
    /capturePage|canvas|drawRect|screenshot|pixel|startAppAnnotation/,
  );
  assert.match(
    source,
    /latestAppDomAnnotationDraft\(draftAnnotations, threadId\)[\s\S]*openDraft\(draft\)/,
  );
});

test("App annotation owns monotonic ordinals and exact dual actions", () => {
  const source = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /nextOrdinalRef\.current = ordinal \+ 1/);
  assert.match(source, /normalizeLegacyAppDomSelectionIdentity/);
  assert.match(source, />\s*Cancel\s*</);
  assert.match(source, /"Add to prompt"/);
  assert.match(source, /"Send now"/);
  assert.doesNotMatch(source, /capturePage|canvas|PNG|blob|hash/);
});

test("App annotation reentry uses the latest draft for the current thread", () => {
  const draft = (threadId: string, id: string): AppDomAnnotationDraft => ({
    version: 1,
    revision: 1,
    id,
    threadId,
    source: { type: "app_dom", surface: "morpheus_app" },
    selections: [],
    comment: id,
    createdAtMs: 1,
  });
  const annotations: ConversationAnnotationDraft[] = [
    draft("thread-a", "a-old"),
    draft("thread-b", "b"),
    draft("thread-a", "a-new"),
  ];

  assert.equal(
    latestAppDomAnnotationDraft(annotations, "thread-a")?.id,
    "a-new",
  );
  assert.equal(latestAppDomAnnotationDraft(annotations, "thread-c"), null);
});

test("App annotation legacy selection identity preserves ordinal and comment fallback semantics", () => {
  assert.deepEqual(
    normalizeLegacyAppDomSelectionIdentity(
      { ordinal: 3, comment: "Selection comment" },
      0,
      "Batch comment",
    ),
    { ordinal: 3, comment: "Selection comment" },
  );
  assert.deepEqual(
    normalizeLegacyAppDomSelectionIdentity(
      { ordinal: 0, comment: "" },
      1,
      "Batch comment",
    ),
    { ordinal: 2, comment: "Batch comment" },
  );
});

test("App annotation treats comments as optional while requiring a selection", () => {
  assert.equal(normalizeAppAnnotationComment("   "), "");
  assert.equal(
    appAnnotationBatchComment([
      { ordinal: 1, comment: "" },
      { ordinal: 2, comment: "   " },
    ]),
    "",
  );
  assert.equal(
    appAnnotationBatchComment([
      { ordinal: 1, comment: "" },
      { ordinal: 2, comment: "  Increase spacing.  " },
    ]),
    "#2 Increase spacing.",
  );

  const source = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /const hasSelections = sortedRecords\.length > 0/);
  assert.match(
    source,
    /disabled=\{submissionPending \|\| !hasSelections \|\| snapshotSynced\}/,
  );
  assert.match(source, /disabled=\{submissionPending \|\| !hasSelections\}/);
  assert.doesNotMatch(source, /allCommentsPresent/);
  assert.match(
    source,
    /await onAddToPrompt\(draft\);[\s\S]*close\(true\)/,
  );
  assert.match(
    source,
    /catch \(error\) \{[\s\S]*sendingRef\.current = false;[\s\S]*setIsAdding\(false\);[\s\S]*setSubmissionError\([\s\S]*commentRef\.current\?\.focus\(\)/,
  );
  assert.match(source, /"Update prompt"/);
  assert.doesNotMatch(source, /setEditingDraft\(draft\)/);
});

test("App annotation draft keeps its captured destination and repeated Add is keyed upsert", () => {
  const source = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /setSessionThreadId\(threadId\)/);
  assert.match(source, /threadId: sessionThreadId/);
  assert.match(
    source,
    /const sessionIsVisible = active && sessionThreadId === threadId/,
  );
  assert.match(
    source,
    /return \{ action, overlayActive: sessionIsVisible, overlays \}/,
  );
  assert.match(source, /const overlays = sessionIsVisible \? \(/);
  assert.match(source, /Thread: \{threadPath\}/);
  assert.doesNotMatch(
    source,
    /sessionThreadId !== threadId[\s\S]{0,160}close\(\)/,
  );

  const first = {
    version: 1 as const,
    revision: 1,
    id: "app-dom-draft-1",
    threadId: "thread-1",
    source: { type: "app_dom" as const, surface: "morpheus_app" as const },
    selections: [],
    comment: "",
    createdAtMs: 1,
  };
  const updated = { ...first, revision: 2, comment: "Updated" };
  assert.deepEqual(
    upsertConversationAnnotationDraft(
      upsertConversationAnnotationDraft([], first),
      updated,
    ),
    [updated],
  );
});

test("App annotation destination and draft authority are the materialized self thread", () => {
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  assert.match(
    appSource,
    /setSelfThreadId\(payload\.selfProjectThreadId \?\? null\)/,
  );
  assert.match(
    appSource,
    /const selfComposerDraft = getComposerDraft\([\s\S]*composerDraftsByThreadId,[\s\S]*selfThreadId/,
  );
  assert.match(
    appSource,
    /useAppAnnotationController\(\{[\s\S]*threadId: selfThreadId,[\s\S]*threadPath: "\/self",[\s\S]*draftAnnotations: selfComposerDraft\.annotations \?\? \[\]/,
  );
  assert.doesNotMatch(
    appSource,
    /useAppAnnotationController\(\{[\s\S]{0,120}threadId: selectedThreadId/,
  );
});

test("App annotation clears only an exact synced confirmed snapshot", () => {
  const selections = [
    {
      id: "selection-1",
      ordinal: 1,
      summary: "Assistant response",
      comment: "",
      descriptor: {
        surface: "morpheus_app" as const,
        region: "conversation" as const,
        tag: "article",
        role: "article",
        label: "Assistant response",
        textExcerpt: null,
        ancestryHints: [],
      },
    },
  ];
  const editingDraft = {
    threadId: "thread-1",
    id: "app-dom-draft-1",
    revision: 2,
    selections,
  };
  const liveSnapshotKey = appAnnotationSnapshotKey(selections);

  assert.equal(
    resolveAppAnnotationConfirmedConsumption({
      editingDraft,
      liveSnapshotKey,
      snapshotPresent: true,
      consumedAnnotations: [editingDraft],
    }),
    "close",
  );
  assert.equal(
    resolveAppAnnotationConfirmedConsumption({
      editingDraft,
      liveSnapshotKey: `${liveSnapshotKey}:dirty`,
      snapshotPresent: true,
      consumedAnnotations: [editingDraft],
    }),
    "detach-snapshot",
  );
  for (const stale of [
    { ...editingDraft, threadId: "thread-2" },
    { ...editingDraft, id: "other-draft" },
    { ...editingDraft, revision: 1 },
  ]) {
    assert.equal(
      resolveAppAnnotationConfirmedConsumption({
        editingDraft,
        liveSnapshotKey,
        snapshotPresent: true,
        consumedAnnotations: [stale],
      }),
      "ignore",
    );
  }
});

test("production styles match Browser overlays and anchored editor", () => {
  const styles = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  assert.match(
    styles,
    /\.app-annotation-outline\s*\{[^}]*border:\s*2px solid #2563eb[^}]*border-radius:\s*3px/s,
  );
  assert.match(
    styles,
    /\.app-annotation-outline\.prospective\s*\{[^}]*background:\s*rgba\(37,\s*99,\s*235,\s*0\.04\)/s,
  );
  assert.match(
    styles,
    /\.app-annotation-outline\.committed\s*\{[^}]*background:\s*rgba\(37,\s*99,\s*235,\s*0\.08\)[^}]*opacity:\s*0\.45/s,
  );
  assert.match(
    styles,
    /\.app-annotation-badge\s*\{[^}]*width:\s*20px[^}]*height:\s*20px[^}]*border-radius:\s*999px[^}]*background:\s*#2563eb/s,
  );
  assert.match(
    styles,
    /\.app-annotation-editor\s*\{[^}]*position:\s*fixed[^}]*width:\s*min\(340px,\s*calc\(100vw - 24px\)\)[^}]*background:\s*#202124/s,
  );
  assert.doesNotMatch(
    styles,
    /#60a5fa[^}]*app-annotation-outline|#0b57d0[^}]*app-annotation-outline|app-annotation-draft-card/,
  );
});

test("annotation editor geometry prefers below then flips and clamps", () => {
  assert.deepEqual(
    positionAnnotationEditor({
      target: { x: 80, y: 100, width: 120, height: 32 },
      editorWidth: 340,
      editorHeight: 160,
      viewportWidth: 800,
      viewportHeight: 600,
    }),
    { left: 80, top: 140, arrowLeft: 52, placement: "below" },
  );
  assert.deepEqual(
    positionAnnotationEditor({
      target: { x: 380, y: 390, width: 40, height: 32 },
      editorWidth: 340,
      editorHeight: 180,
      viewportWidth: 400,
      viewportHeight: 450,
    }),
    { left: 48, top: 202, arrowLeft: 312, placement: "above" },
  );
  assert.deepEqual(
    positionAnnotationEditor({
      target: { x: -40, y: -20, width: 20, height: 10 },
      editorWidth: 176,
      editorHeight: 200,
      viewportWidth: 200,
      viewportHeight: 300,
    }),
    { left: 12, top: 12, arrowLeft: 12, placement: "below" },
  );
  assert.deepEqual(
    positionAnnotationEditor({
      target: { x: 190, y: 100, width: 20, height: 20 },
      editorWidth: 340,
      editorHeight: 600,
      viewportWidth: 200,
      viewportHeight: 300,
    }),
    { left: 12, top: 12, arrowLeft: 180, placement: "above" },
  );
});

test("App and BrowserPanel selection controllers keep distinct ownership", () => {
  const appSource = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  const browserSource = readFileSync(
    new URL("./BrowserPanel.tsx", import.meta.url),
    "utf8",
  );
  assert.doesNotMatch(appSource, /browserTabId/);
  assert.doesNotMatch(browserSource, /AppAnnotation|appAnnotation/);
});

test("App annotation has no dedicated delivery IPC", () => {
  const preload = readFileSync(
    new URL("../../electron/preload.cjs", import.meta.url),
    "utf8",
  );
  assert.doesNotMatch(
    preload,
    /probeAppAnnotation|submitAppAnnotation|reconcileAppAnnotation/,
  );
});
