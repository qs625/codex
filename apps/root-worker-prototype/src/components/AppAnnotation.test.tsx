import assert from "node:assert/strict";
import test from "node:test";
import ts from "typescript";
import {
  assertCssDeclarations,
  readCss,
} from "../test/cssSource";
import {
  assertCompactAbsent,
  assertCompactContains,
  assertCompactSequence,
  assertIdentifiersAbsent,
  assertMarkerOrder,
  assertStringsAbsent,
  compactText,
  findNodes,
  functionBody,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
  variableInitializer,
} from "../test/tsxSource";
import { renderToStaticMarkup } from "react-dom/server";
import { getTranslator, localeStore } from "../i18n";
import { useAppAnnotationController } from "./AppAnnotation";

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
  const annotation = parseSourceFile(new URL("./AppAnnotation.tsx", import.meta.url));
  assert.ok(
    findNodes(annotation, ts.isFunctionDeclaration).some(
      (fn) => fn.name?.text === "useAppAnnotationController",
    ),
    "exports the useAppAnnotationController hook",
  );
  assert.ok(compactText(annotation).includes("app-annotation-trigger"));
  assert.ok(compactText(annotation).includes('tComposer("annotateApp")'));
  assert.ok(compactText(annotation).includes('tComposer("stopAnnotatingApp")'));
  assertIdentifiersAbsent(annotation, ["app-annotation-mode-bar", "app-annotation-comment-editor"]);
  assert.equal(
    compactText(annotation).includes('aria-haspopup="dialog"'),
    false,
    "no start-modal trigger",
  );
  const previous = localeStore.getSnapshot().preference;
  let overlayActive: boolean | undefined;
  function InitialAnnotation() {
    const controller = useAppAnnotationController({
      threadId: "thread-1", threadPath: "/self",
      onAddToPrompt: () => {}, onSendNow: async () => {},
      draftAnnotations: [], reopenRequest: null, confirmedConsumption: null,
    });
    overlayActive = controller.overlayActive;
    return <>{controller.action}{controller.overlays}</>;
  }
  try {
    for (const [locale, label, stopLabel] of [
      ["en", "Annotate Morpheus UI", "Stop annotating Morpheus UI (Esc)"],
      ["zh-CN", "标注 Morpheus 界面", "停止标注 Morpheus 界面（Esc）"],
    ] as const) {
      localeStore.setPreference(locale);
      const markup = renderToStaticMarkup(<InitialAnnotation />);
      assert.equal(markup.match(/<button\b/g)?.length, 1);
      assert.ok(markup.includes(`aria-label="${label}"`));
      assert.ok(markup.includes(`title="${label}"`));
      assert.match(markup, /aria-pressed="false"/);
      assert.doesNotMatch(markup, /role="dialog"|app-annotation-editor|app-annotation-overlays/);
      assert.equal(overlayActive, false);
      assert.equal(getTranslator("composer", locale)("stopAnnotatingApp"), stopLabel);
    }
  } finally {
    localeStore.setPreference(previous);
  }
});

test("App annotation uses live DOM targets and saves into the composer", () => {
  const annotation = parseSourceFile(new URL("./AppAnnotation.tsx", import.meta.url));
  const text = compactText(annotation);
  assert.ok(text.includes("appAnnotationTargetFromEvent"));
  assert.ok(text.includes("describeAppAnnotationElement"));
  assert.ok(text.includes("ConversationAnnotationDraft"));
  assert.ok(text.includes("onAddToPrompt"));
  assert.ok(text.includes("onSendNow"));
  assert.ok(text.includes('source:{type:"app_dom"'));
  assert.equal(text.includes("Send to /self"), false);
  assert.equal(text.includes("acknowledgement"), false);
  assert.ok(text.includes("APP_ANNOTATION_OWNER_ATTRIBUTE"));
  assertIdentifiersAbsent(annotation, [
    "capturePage",
    "canvas",
    "drawRect",
    "screenshot",
    "pixel",
    "startAppAnnotation",
  ]);
  assertCompactSequence(annotation, [
    "latestAppDomAnnotationDraft(draftAnnotations, threadId)",
    "openDraft(draft)",
  ]);
});

test("App annotation owns monotonic ordinals and exact dual actions", () => {
  const annotation = parseSourceFile(new URL("./AppAnnotation.tsx", import.meta.url));
  assert.ok(compactText(annotation).includes("nextOrdinalRef.current=ordinal+1"));
  assert.ok(namedCalls(annotation, "normalizeLegacyAppDomSelectionIdentity").length >= 1);
  assert.ok(compactText(annotation).includes('tComposer("cancel")'));
  assert.ok(compactText(annotation).includes('tComposer("addToPrompt")'));
  assert.ok(compactText(annotation).includes('tComposer("sendNow")'));
  for (const [locale, cancel, add, send] of [
    ["en", "Cancel", "Add to prompt", "Send now"],
    ["zh-CN", "取消", "添加到输入", "立即发送"],
  ] as const) {
    const t = getTranslator("composer", locale);
    assert.equal(t("cancel"), cancel);
    assert.equal(t("addToPrompt"), add);
    assert.equal(t("sendNow"), send);
  }
  assertIdentifiersAbsent(annotation, ["capturePage", "canvas", "blob"]);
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

  const annotation = parseSourceFile(new URL("./AppAnnotation.tsx", import.meta.url));
  const text = compactText(annotation);
  assert.ok(text.includes("consthasSelections=sortedRecords.length>0"));
  assert.ok(text.includes("disabled={submissionPending||!hasSelections||snapshotSynced}"));
  assert.ok(text.includes("disabled={submissionPending||!hasSelections}"));
  assert.equal(text.includes("allCommentsPresent"), false);
  assertCompactSequence(annotation, ["await onAddToPrompt(draft)", "close(true)"]);
  assertCompactSequence(annotation, [
    "catch (error)",
    "sendingRef.current = false",
    "setIsAdding(false)",
    "setSubmissionError",
    "commentRef.current?.focus()",
  ]);
  assert.ok(text.includes('tComposer("updatePrompt")'));
  assert.equal(getTranslator("composer", "en")("updatePrompt"), "Update prompt");
  assert.equal(getTranslator("composer", "zh-CN")("updatePrompt"), "更新输入");
  assert.equal(text.includes("setEditingDraft(draft)"), false);
});

test("App annotation draft keeps its captured destination and repeated Add is keyed upsert", () => {
  const annotation = parseSourceFile(new URL("./AppAnnotation.tsx", import.meta.url));
  const text = compactText(annotation);
  assert.ok(text.includes("setSessionThreadId(threadId)"));
  assert.ok(text.includes("threadId:sessionThreadId"));
  assert.ok(text.includes("constsessionIsVisible=active&&sessionThreadId===threadId"));
  assert.ok(text.includes("return{action,overlayActive:sessionIsVisible,overlays}"));
  assert.ok(text.includes("constoverlays=sessionIsVisible?("));
  assert.ok(text.includes('tComposer("threadBinding",{path:threadPath??""})'));
  assert.equal(getTranslator("composer", "en")("threadBinding", { path: "/self" }), "Thread: /self");
  assert.equal(getTranslator("composer", "zh-CN")("threadBinding", { path: "/self" }), "Thread：/self");
  assert.equal(
    /sessionThreadId!==threadId[\s\S]{0,160}close\(\)/.test(text),
    false,
    "a thread mismatch does not close the editor",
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
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const text = compactText(app);
  assert.ok(text.includes("setSelfThreadId(payload.selfProjectThreadId??null)"));
  assertCompactSequence(app, [
    "getComposerDraft",
    "composerDraftsByThreadId",
    "selfThreadId",
  ]);
  const hook = namedCalls(app, "useAppAnnotationController")[0];
  assert.ok(hook, "useAppAnnotationController call");
  const config = compactText(hook!.arguments[0]!);
  assert.ok(config.includes("threadId:selfThreadId"), "destination is the self thread");
  assert.ok(config.includes('threadPath:"/self"'), "thread path is /self");
  assert.ok(config.includes("draftAnnotations:selfComposerDraft.annotations??[]"));
  assert.equal(
    config.includes("threadId:selectedThreadId"),
    false,
    "annotations are not bound to the selected thread",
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
  const styles = readCss(new URL("../styles.css", import.meta.url));
  assertCssDeclarations(styles, ".app-annotation-outline", {
    border: "2px solid #2563eb",
    "border-radius": "3px",
  });
  assertCssDeclarations(styles, ".app-annotation-outline.prospective", {
    background: "rgba(37, 99, 235, 0.04)",
  });
  assertCssDeclarations(styles, ".app-annotation-outline.committed", {
    background: "rgba(37, 99, 235, 0.08)",
    opacity: "1",
  });
  assertCssDeclarations(styles, ".app-annotation-outline.committed.current", {
    opacity: "1",
  });
  assertCssDeclarations(styles, ".app-annotation-badge", {
    width: "20px",
    height: "20px",
    "border-radius": "999px",
    background: "#2563eb",
  });
  assertCssDeclarations(styles, ".app-annotation-editor", {
    position: "fixed",
    width: "min(340px, calc(100vw - 24px))",
    background: "#202124",
  });
  assert.equal(
    styles.some((rule) => rule.selector.includes("app-annotation-draft-card")),
    false,
    "draft card styles removed",
  );
  for (const rule of styles) {
    if (!rule.selector.includes("app-annotation-outline")) continue;
    for (const value of rule.declarations.values()) {
      assert.equal(value.includes("#60a5fa") || value.includes("#0b57d0"), false, rule.selector);
    }
  }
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
  const appAnnotation = parseSourceFile(new URL("./AppAnnotation.tsx", import.meta.url));
  const browserPanel = parseSourceFile(new URL("./BrowserPanel.tsx", import.meta.url));
  assertIdentifiersAbsent(appAnnotation, ["browserTabId"]);
  assertIdentifiersAbsent(browserPanel, ["AppAnnotation", "appAnnotation"]);
});

test("App annotation closes when an editor click leaves the active selection", () => {
  const annotation = parseSourceFile(new URL("./AppAnnotation.tsx", import.meta.url));
  assert.ok(compactText(annotation).includes("if(editorRef.current)return;"));
  assertCompactSequence(annotation, [
    "editorRef.current && !clickedEditor",
    "const activeElement = records.find(",
    "if (element !== activeElement)",
    "close()",
  ]);
});

test("App annotation has no dedicated delivery IPC", () => {
  const preload = parseSourceFile(new URL("../../electron/preload.cjs", import.meta.url));
  assertIdentifiersAbsent(preload, [
    "probeAppAnnotation",
    "submitAppAnnotation",
    "reconcileAppAnnotation",
  ]);
});
