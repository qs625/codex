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

test("annotation-only Send now uses the shared gate without consuming composer state", () => {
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
  assert.match(browserSubmissionSource, /text: ""/);
  assert.match(browserSubmissionSource, /skills: \[\]/);
  assert.match(browserSubmissionSource, /images: \[\]/);
  assert.match(browserSubmissionSource, /annotations: \[annotation\]/);
  assert.match(browserSubmissionSource, /consumeDraft: \(\) => \{\}/);
  assert.doesNotMatch(
    browserSubmissionSource,
    /composerDraftsRef|getComposerDraft|consumeSubmittedComposerDraft/,
  );
});
