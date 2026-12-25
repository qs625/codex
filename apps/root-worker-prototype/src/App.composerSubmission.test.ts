import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertIdentifiersAbsent,
  assertMarkerAbsent,
  assertMarkerOrder,
  compactText,
  findNodes,
  functionBody,
  jsxByClassName,
  jsxProp,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
} from "./test/tsxSource";

const app = parseSourceFile(new URL("./App.tsx", import.meta.url));
const panels = parseSourceFile(new URL("./components/Panels.tsx", import.meta.url));

test("native file chooser captures destination before opening and selection never reads content", () => {
  const open = functionBody(app, "openFilePicker");
  // Capture the destination thread before the OS dialog opens.
  assertMarkerOrder(open, ["selectedThreadIdRef", "click"]);
  assert.ok(compactText(open).includes('imageInputRef.current.value=""'));

  const selection = functionBody(app, "handleFileSelection");
  const text = compactText(selection);
  assert.ok(text.includes("filePickerThreadIdRef.current"), "uses the captured destination");
  assert.equal(namedCalls(selection, "updateComposerDraftForThread").length, 1);
  // Selection must not read the file content.
  assertIdentifiersAbsent(selection, ["arrayBuffer", "readImage", "updateSelectedComposerDraft"]);
});

test("Add opens the file picker directly and selected files stay removable", () => {
  const tools = jsxByClassName(panels, "div", "composer-tools");
  assert.equal(tools.length, 1, "composer-tools container");
  const toolText = compactText(tools[0]!);
  assert.ok(toolText.includes('aria-label={tComposer("add")}'), "Add label");
  assert.ok(toolText.includes("onClick={()=>onOpenFilePicker()}"), "Add opens the picker directly");
  // No leftover add menu.
  assert.equal(toolText.includes('role="menu"'), false);
  assert.equal(toolText.includes('role="menuitem"'), false);
  assert.equal(toolText.includes("composer-add-menu"), false);
  assert.equal(toolText.includes("aria-haspopup"), false);
  // Image attach affordances are gone.
  assert.equal(compactText(panels).includes('aria-label="Attach image"'), false);
  assert.equal(compactText(panels).includes('accept="image/*"'), false);
  // Selected files stay removable.
  assert.ok(compactText(panels).includes("onClick={()=>onRemoveDraftFile(file.id)}"));
});

test("slash dispatch matches actual visibility without the removed add menu", () => {
  const input = jsxByClassName(panels, "textarea", "composer-input")[0];
  assert.ok(input, "composer textarea");
  const keyboard = jsxPropExpression(input!, "onKeyDown");
  assert.ok(keyboard, "composer key handler");
  // Slash keys are handled only while the slash menu is visible.
  const slashIf = findNodes(keyboard!, ts.isIfStatement).find(
    (statement) => statement.expression.getText() === "slashMenuVisible",
  );
  assert.ok(slashIf, "keyboard handler gates slash keys on slashMenuVisible");
  assert.equal(compactText(keyboard!).includes("isAddOpen"), false);
  assertIdentifiersAbsent(panels, ["isAddOpen", "addTriggerRef", "fileMenuItemRef"]);
  assert.equal(compactText(panels).includes("composer-add-menu"), false);
});

test("composer UI policy starts only after the submission gate accepts", () => {
  const sendMessage = functionBody(app, "sendComposerMessage");
  assertMarkerOrder(sendMessage, [
    "submitComposerDraftToThread",
    "accepted",
    "setIsSending",
    "setError",
    "completion",
    "setIsSending",
  ]);
  // The sending flag is only raised after the rejected early return.
  const acceptedGuard = findNodes(sendMessage, ts.isIfStatement).find((statement) =>
    compactText(statement.expression).includes("submission.accepted"),
  );
  assert.ok(acceptedGuard, "accepted guard");
  assert.ok(
    compactText(acceptedGuard!.thenStatement).includes("return"),
    "rejected submission returns before starting UI policy",
  );
  const sendingAfterGuard = namedCalls(sendMessage, "setIsSending").find(
    (call) => call.getStart() > acceptedGuard!.getStart(),
  );
  assert.ok(sendingAfterGuard, "setIsSending only after the accepted guard");
  assert.ok(
    compactText(sendingAfterGuard!).includes("setIsSending(true)"),
    "sending flag raised after the gate accepts",
  );
});

test("exact compact command uses the typed RPC without entering user message submission", () => {
  const sendMessage = functionBody(app, "sendComposerMessage");
  assertMarkerOrder(sendMessage, [
    "isCompactComposerCommand",
    "compactThread",
    "consumeSubmittedComposerDraftForThread",
    "submitComposerDraftToThread",
  ]);
  const compactCalls = findNodes(sendMessage, ts.isCallExpression).filter(
    (call) => call.expression.getText().replace(/\s+/g, "") === "window.codexDesktop.compactThread",
  );
  assert.equal(compactCalls.length, 1, "single compactThread RPC");
  // The compact branch returns before user submission; failure surfaces as error.
  const compactIf = findNodes(sendMessage, ts.isIfStatement).find((statement) =>
    compactText(statement.expression).includes("isCompactComposerCommand"),
  );
  assert.ok(compactIf, "compact command guard");
  assert.ok(compactText(compactIf!.thenStatement).includes("return"), "compact branch returns");
  const compactCatch = findNodes(compactIf!.thenStatement, ts.isCatchClause)[0];
  assert.ok(compactCatch, "compact failure catch");
  assert.ok(compactText(compactCatch!).includes("setError(toErrorMessage(compactError))"));
});

test("annotation-only Send now uses the shared gate and consumes only its matching snapshot after success", () => {
  const annotationSend = functionBody(app, "sendConversationAnnotation");
  const annotationText = compactText(annotationSend);
  assert.ok(annotationText.includes("threadId:annotation.threadId"));
  assert.ok(annotationText.includes("constdraft=annotationOnlyComposerDraft(annotation)"));
  assert.ok(
    annotationText.includes(
      "consumeDraft:(targetThreadId)=>consumeMatchingAnnotationSnapshot(targetThreadId,annotation)",
    ),
  );
  assertIdentifiersAbsent(annotationSend, ["composerDraftsRef", "getComposerDraft"]);

  const sendDraft = functionBody(app, "sendDraftToThread");
  assertMarkerOrder(sendDraft, [
    "targetThread",
    "ensureThreadSubscribed",
    "submitComposerDraftToThread",
    "accepted",
    "completion",
  ]);
  // A missing target thread throws before any subscribe/submit work.
  const targetGuard = findNodes(sendDraft, ts.isIfStatement).find(
    (statement) => statement.expression.getText() === "!targetThread",
  );
  assert.ok(targetGuard, "missing target thread guard");
  assert.ok(
    compactText(targetGuard!.thenStatement).includes("thrownewUiError("),
    "guard throws a UiError",
  );
});

test("ordinary composer emits App annotation confirmation only from consumed snapshots", () => {
  const consume = functionBody(app, "consumeSubmittedComposerDraftForThread");
  const consumeText = compactText(consume);
  assert.ok(
    consumeText.includes("consumption.consumedAnnotations.filter"),
    "filters consumed annotations",
  );
  assert.ok(consumeText.includes('annotation.source.type==="app_dom"'));
  assert.ok(consumeText.includes("if(consumedAppAnnotations.length>0)"));
  assert.ok(consumeText.includes("setAppAnnotationConfirmedConsumption"));
});
