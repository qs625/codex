import test from "node:test";
import assert from "node:assert/strict";

import { readSource, sourceIndex, sourceSlice } from "./test/sourceAssertions";

const appSource = readSource(new URL("./App.tsx", import.meta.url));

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
  const targetIndex = sourceIndex(
    browserSubmissionSource,
    'throw new Error("Related thread is unavailable.");',
  );
  const subscriptionIndex = sourceIndex(
    browserSubmissionSource,
    "await ensureThreadSubscribed(threadId);",
    targetIndex,
  );
  const submissionIndex = sourceIndex(
    browserSubmissionSource,
    "const submission = submitComposerDraftToThread({",
    subscriptionIndex,
  );
  const acceptedIndex = sourceIndex(
    browserSubmissionSource,
    "if (!submission.accepted) {",
    submissionIndex,
  );
  const completionIndex = sourceIndex(
    browserSubmissionSource,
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
  assert.match(
    browserSubmissionSource,
    /const threadId = annotation\.threadId/,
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
