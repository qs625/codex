import test from "node:test";
import assert from "node:assert/strict";

import { readSource, sourceIndex, sourceSlice } from "./test/sourceAssertions";

const appSource = readSource(new URL("./App.tsx", import.meta.url));
const panelsSource = readSource(new URL("./components/Panels.tsx", import.meta.url));

test("native file chooser captures destination before opening and selection never reads content", () => {
  const open = sourceSlice(appSource, "  function openFilePicker()", "  function handleFileSelection(");
  assert.ok(sourceIndex(open, "filePickerThreadIdRef.current = selectedThreadIdRef.current") <
    sourceIndex(open, "imageInputRef.current.click()"));
  assert.match(open, /imageInputRef\.current\.value = ""/);
  const selection = sourceSlice(appSource, "  function handleFileSelection(", "  function removeDraftFile(");
  assert.match(selection, /const threadId = filePickerThreadIdRef\.current/);
  assert.match(selection, /updateComposerDraftForThread\(threadId,/);
  assert.doesNotMatch(selection, /arrayBuffer|readImage|updateSelectedComposerDraft/);
});

test("Add wires only File with keyboard controls and selected-file removal", () => {
  const toolbar = sourceSlice(panelsSource, '<div className="composer-tools"', '<div className="composer-actions">');
  assert.equal([...toolbar.matchAll(/role="menuitem"/g)].length, 1);
  assert.match(toolbar, /\{tComposer\("file"\)\}/);
  assert.match(toolbar, /onOpenFilePicker\(\)/);
  assert.match(toolbar, /event\.key === "Escape"/);
  assert.match(toolbar, /event\.key === "ArrowDown"/);
  assert.doesNotMatch(panelsSource, /aria-label="Attach image"|accept="image\/\*"/);
  assert.match(panelsSource, /onClick=\{\(\) => onRemoveDraftFile\(file\.id\)\}/);
});

test("Add closes on focus leaving its region and slash dispatch matches actual visibility", () => {
  const toolbar = sourceSlice(panelsSource, '<div className="composer-tools"', '<div className="composer-actions">');
  const blur = sourceSlice(toolbar, "onBlur=", "onKeyDown=");
  assert.match(blur, /event\.currentTarget\.contains\(event\.relatedTarget\)/);
  assert.match(blur, /setIsAddOpen\(false\)/);
  assert.doesNotMatch(blur, /\.focus\(/);
  const keyboard = sourceSlice(panelsSource, 'className="composer-input"', '{slashMenuVisible && !isAddOpen ?');
  assert.match(keyboard, /if \(slashMenuVisible && !isAddOpen\)/);
  assert.doesNotMatch(keyboard, /if \(slashMenuVisible\)/);
});

test("composer UI policy starts only after the submission gate accepts", () => {
  const sendMessageSource = sourceSlice(
    appSource,
    "  async function sendMessage() {",
    "  function submitComposerDraftToThread(",
  );
  const submissionIndex = sourceIndex(
    sendMessageSource,
    "const submission = submitComposerDraftToThread({",
  );
  const rejectedGuardIndex = sourceIndex(
    sendMessageSource,
    "if (!submission.accepted) {",
    submissionIndex,
  );
  const rejectedReturnIndex = sourceIndex(
    sendMessageSource,
    "return;",
    rejectedGuardIndex,
  );
  const sendingStartIndex = sourceIndex(
    sendMessageSource,
    "setIsSending(true);",
    rejectedReturnIndex,
  );
  const errorClearIndex = sourceIndex(
    sendMessageSource,
    "setError(null);",
    sendingStartIndex,
  );
  const completionIndex = sourceIndex(
    sendMessageSource,
    "await submission.completion;",
    errorClearIndex,
  );
  const sendingEndIndex = sourceIndex(
    sendMessageSource,
    "setIsSending(false);",
    completionIndex,
  );

  assert.ok(
    submissionIndex <
      rejectedGuardIndex &&
      rejectedGuardIndex < rejectedReturnIndex &&
      rejectedReturnIndex < sendingStartIndex &&
      sendingStartIndex < errorClearIndex &&
      errorClearIndex < completionIndex &&
      completionIndex < sendingEndIndex,
  );
});

test("exact compact command uses the typed RPC without entering user message submission", () => {
  const sendMessageSource = sourceSlice(
    appSource,
    "  async function sendMessage() {",
    "  function submitComposerDraftToThread(",
  );
  const compactGuardIndex = sourceIndex(
    sendMessageSource,
    "if (isCompactComposerCommand(draftToSend)) {",
  );
  const compactRequestIndex = sourceIndex(
    sendMessageSource,
    "await window.codexDesktop.compactThread(threadId);",
    compactGuardIndex,
  );
  const consumeDraftIndex = sourceIndex(
    sendMessageSource,
    "consumeSubmittedComposerDraftForThread(threadId, draftToSend);",
    compactRequestIndex,
  );
  const compactReturnIndex = sourceIndex(
    sendMessageSource,
    "return;",
    consumeDraftIndex,
  );
  const userSubmissionIndex = sourceIndex(
    sendMessageSource,
    "const submission = submitComposerDraftToThread({",
    compactReturnIndex,
  );

  assert.ok(
    compactGuardIndex <
      compactRequestIndex &&
      compactRequestIndex < consumeDraftIndex &&
      consumeDraftIndex < compactReturnIndex &&
      compactReturnIndex < userSubmissionIndex,
  );
  assert.equal(
    sendMessageSource.match(/window\.codexDesktop\.compactThread\(/g)?.length,
    1,
  );
  assert.match(
    sendMessageSource,
    /catch \(compactError\) \{\s*setError\(toErrorMessage\(compactError\)\);/,
  );
});

test("annotation-only Send now uses the shared gate and consumes only its matching snapshot after success", () => {
  const browserSubmissionSource = sourceSlice(
    appSource,
    "  async function sendConversationAnnotation(",
    "  function runComposerSlashCommand(",
  );
  assert.match(
    browserSubmissionSource,
    /threadId: annotation\.threadId/,
  );
  assert.match(
    browserSubmissionSource,
    /const draft = annotationOnlyComposerDraft\(annotation\)/,
  );
  assert.match(
    browserSubmissionSource,
    /consumeDraft: \(targetThreadId\) =>\s*consumeMatchingAnnotationSnapshot\(targetThreadId, annotation\)/,
  );
  assert.doesNotMatch(
    browserSubmissionSource,
    /composerDraftsRef|getComposerDraft/,
  );

  const sendDraftSource = sourceSlice(
    appSource,
    "  async function sendDraftToThread(",
    "  function addAnnotationToPrompt(",
  );
  const targetIndex = sourceIndex(sendDraftSource, "if (!targetThread) {");
  assert.match(
    sendDraftSource.slice(targetIndex),
    /^if \(!targetThread\) \{\s*throw new UiError\([^;]+\);\s*\}/,
  );
  const subscriptionIndex = sourceIndex(
    sendDraftSource,
    "await ensureThreadSubscribed(threadId);",
    targetIndex,
  );
  const submissionIndex = sourceIndex(
    sendDraftSource,
    "const submission = submitComposerDraftToThread({",
    subscriptionIndex,
  );
  const acceptedIndex = sourceIndex(
    sendDraftSource,
    "if (!submission.accepted) {",
    submissionIndex,
  );
  const completionIndex = sourceIndex(
    sendDraftSource,
    "await submission.completion;",
    acceptedIndex,
  );
  assert.ok(
    targetIndex <
      subscriptionIndex &&
      subscriptionIndex < submissionIndex &&
      submissionIndex < acceptedIndex &&
      acceptedIndex < completionIndex,
  );
});

test("ordinary composer emits App annotation confirmation only from consumed snapshots", () => {
  const consumeSource = sourceSlice(
    appSource,
    "  function consumeSubmittedComposerDraftForThread(",
    "  function consumeMatchingAnnotationSnapshot(",
  );
  assert.match(
    consumeSource,
    /consumption\.consumedAnnotations\.filter\([\s\S]*annotation\.source\.type === "app_dom"/,
  );
  assert.match(
    consumeSource,
    /if \(consumedAppAnnotations\.length > 0\)[\s\S]*setAppAnnotationConfirmedConsumption/,
  );
});
