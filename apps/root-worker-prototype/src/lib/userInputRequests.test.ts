import assert from "node:assert/strict";
import test from "node:test";
import {
  USER_INPUT_NOTE_PREFIX,
  buildUserInputAnswers,
  emptyDraft,
  normalizeUserInputRequest,
} from "./userInputRequests";

function requestPayload(overrides: Record<string, unknown> = {}) {
  return {
    requestId: "req-1",
    threadId: "thread-1",
    questions: [
      {
        id: "mode",
        header: "Mode",
        question: "Pick one",
        options: [
          { label: "Fast", description: "Quick" },
          { label: "Careful", description: "Slow" },
        ],
        isOther: true,
      },
      { id: "token", header: "Token", question: "Paste a token", isSecret: true },
    ],
    ...overrides,
  };
}

test("normalizeUserInputRequest projects questions, options, and the localized other choice", () => {
  const request = normalizeUserInputRequest(requestPayload());
  assert.ok(request);
  assert.equal(request.requestId, "req-1");
  assert.equal(request.threadId, "thread-1");
  assert.equal(request.questions.length, 2);
  assert.deepEqual(request.questions[0].options, [
    { label: "Fast", description: "Quick" },
    { label: "Careful", description: "Slow" },
  ]);
  assert.equal(request.questions[0].isOther, true);
  assert.equal(request.questions[0].isSecret, false);
  assert.equal(request.questions[1].isSecret, true);
});

test("normalizeUserInputRequest drops malformed questions and rejects unusable payloads", () => {
  const request = normalizeUserInputRequest(
    requestPayload({
      questions: [
        { id: "", header: "H", question: "Q" },
        { id: "ok", header: "H", question: "Q", options: [{ label: "" }, { label: "A" }] },
      ],
    }),
  );
  assert.ok(request);
  assert.deepEqual(request.questions.map((question) => question.id), ["ok"]);
  assert.deepEqual(request.questions[0].options, [{ label: "A", description: "" }]);

  for (const payload of [
    null,
    [],
    { requestId: "", threadId: "t", questions: [] },
    { requestId: "r", threadId: "", questions: [] },
    { requestId: "r", threadId: "t", questions: [{ id: "" }] },
  ]) {
    assert.equal(normalizeUserInputRequest(payload), null);
  }
});

test("buildUserInputAnswers mirrors the option + user_note answer semantics", () => {
  const request = normalizeUserInputRequest(requestPayload());
  assert.ok(request);
  const answers = buildUserInputAnswers(request, {
    mode: { selectedIndex: 1, notes: "because reasons" },
    token: { selectedIndex: null, notes: "secret-value" },
  });
  assert.deepEqual(answers, {
    mode: { answers: ["Careful", `${USER_INPUT_NOTE_PREFIX}because reasons`] },
    token: { answers: [`${USER_INPUT_NOTE_PREFIX}secret-value`] },
  });
});

test("buildUserInputAnswers submits the other choice and empty answers for skipped questions", () => {
  const request = normalizeUserInputRequest(requestPayload());
  assert.ok(request);
  const otherIndex = request.questions[0].options.length;
  assert.deepEqual(
    buildUserInputAnswers(request, {
      mode: { selectedIndex: otherIndex, notes: "custom" },
    }),
    {
      mode: { answers: ["None of the above", `${USER_INPUT_NOTE_PREFIX}custom`] },
      token: { answers: [] },
    },
  );
  // A free-form question with no options ignores any selection index.
  const freeform = normalizeUserInputRequest({
    requestId: "r",
    threadId: "t",
    questions: [{ id: "q", header: "H", question: "Q" }],
  });
  assert.ok(freeform);
  assert.deepEqual(buildUserInputAnswers(freeform, { q: { selectedIndex: 0, notes: "text" } }), {
    q: { answers: [`${USER_INPUT_NOTE_PREFIX}text`] },
  });
  assert.deepEqual(buildUserInputAnswers(freeform, {}), { q: { answers: [] } });
  assert.deepEqual(emptyDraft(), { selectedIndex: null, notes: "" });
});
