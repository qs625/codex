"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");

const {
  REQUEST_USER_INPUT_TOOL_NAME,
  requestUserInputTool,
  normalizeQuestions,
  executeUserInputTool,
} = require("./userInputTool.cjs");

function payloadOf(result) {
  return JSON.parse(result.content[0].text);
}

test("request_user_input spec exposes bounded question schema and read-only annotations", () => {
  assert.equal(requestUserInputTool.name, REQUEST_USER_INPUT_TOOL_NAME);
  assert.deepEqual(requestUserInputTool.inputSchema.required, ["questions"]);
  const questions = requestUserInputTool.inputSchema.properties.questions;
  assert.equal(questions.minItems, 1);
  assert.equal(questions.maxItems, 3);
  assert.deepEqual(questions.items.required, ["id", "header", "question"]);
  assert.equal(questions.items.properties.isOther.type, "boolean");
  assert.equal(questions.items.properties.isSecret.type, "boolean");
  assert.equal(requestUserInputTool.annotations.readOnlyHint, true);
  assert.equal(requestUserInputTool.annotations.destructiveHint, false);
  assert.match(requestUserInputTool.description, /\{ answers: \{ <questionId>: \{ answers: string\[\] \} \} \}/);
  assert.match(requestUserInputTool.description, /typed error instead of hanging/);
});

test("normalizeQuestions validates ids, options, and flags without throwing", () => {
  const ok = normalizeQuestions({
    questions: [
      { id: "mode", header: "Mode", question: "Pick one", options: [{ label: "A", description: "first" }, { label: "B", description: "" }], isOther: true },
      { id: "token", header: "Token", question: "Paste token", isSecret: true },
    ],
  });
  assert.equal(ok.error, undefined);
  assert.equal(ok.questions.length, 2);
  assert.equal(ok.questions[0].isOther, true);
  assert.equal(ok.questions[0].isSecret, false);
  assert.deepEqual(ok.questions[0].options, [
    { label: "A", description: "first" },
    { label: "B", description: "" },
  ]);
  assert.equal(ok.questions[1].options, null);
  assert.equal(ok.questions[1].isSecret, true);

  for (const [input, fragment] of [
    [null, "expects an object"],
    [{ questions: [] }, "non-empty array"],
    [{ questions: [1, 2, 3, 4].map((i) => ({ id: `q${i}`, header: "H", question: "Q" })) }, "at most 3"],
    [{ questions: [{ id: "", header: "H", question: "Q" }] }, "id"],
    [{ questions: [{ id: "a", header: "H", question: "Q" }, { id: "a", header: "H", question: "Q" }] }, "duplicates"],
    [{ questions: [{ id: "a", header: "", question: "Q" }] }, "header"],
    [{ questions: [{ id: "a", header: "H", question: "" }] }, "question"],
    [{ questions: [{ id: "a", header: "H", question: "Q", isOther: "yes" }] }, "isOther"],
    [{ questions: [{ id: "a", header: "H", question: "Q", options: [] }] }, "options"],
    [{ questions: [{ id: "a", header: "H", question: "Q", options: [{ label: "", description: "" }] }] }, "label"],
    [{ questions: [{ id: "a", header: "H", question: "Q", options: [{ label: "A", description: "" }, { label: "A", description: "" }] }] }, "duplicates"],
  ]) {
    const result = normalizeQuestions(input);
    assert.ok(result.error, `expected error for ${JSON.stringify(input)}`);
    assert.match(result.error, new RegExp(fragment));
  }
});

test("executeUserInputTool returns typed success and typed failures", async () => {
  const answers = { mode: { answers: ["A"] } };
  const success = await executeUserInputTool(
    { questions: [{ id: "mode", header: "Mode", question: "Pick one", options: [{ label: "A", description: "first" }] }] },
    { threadId: "thread-1", adapter: { requestUserInput: async (request) => {
      assert.equal(request.threadId, "thread-1");
      assert.equal(request.questions[0].id, "mode");
      return answers;
    } } },
  );
  assert.equal(success.isError, false);
  assert.deepEqual(payloadOf(success), { answers });
  assert.deepEqual(success.structuredContent, { answers });

  const invalid = await executeUserInputTool({}, { threadId: "thread-1", adapter: { requestUserInput: async () => ({}) } });
  assert.equal(invalid.isError, true);
  assert.equal(invalid.structuredContent.error.code, "invalid_arguments");

  const noThread = await executeUserInputTool(
    { questions: [{ id: "a", header: "H", question: "Q" }] },
    { adapter: { requestUserInput: async () => ({}) } },
  );
  assert.equal(noThread.structuredContent.error.code, "thread_required");

  const unwired = await executeUserInputTool(
    { questions: [{ id: "a", header: "H", question: "Q" }] },
    { threadId: "thread-1", adapter: {} },
  );
  assert.equal(unwired.structuredContent.error.code, "unavailable");

  const cancelled = await executeUserInputTool(
    { questions: [{ id: "a", header: "H", question: "Q" }] },
    { threadId: "thread-1", adapter: { requestUserInput: async () => {
      throw Object.assign(new Error("The user input request was cancelled."), { code: "cancelled" });
    } } },
  );
  assert.equal(cancelled.isError, true);
  assert.deepEqual(cancelled.structuredContent.error, {
    code: "cancelled",
    message: "The user input request was cancelled.",
  });

  const malformed = await executeUserInputTool(
    { questions: [{ id: "a", header: "H", question: "Q" }] },
    { threadId: "thread-1", adapter: { requestUserInput: async () => [] } },
  );
  assert.equal(malformed.structuredContent.error.code, "invalid_response");
});
