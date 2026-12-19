const assert = require("node:assert/strict");
const test = require("node:test");

const {
  normalizeRunConfig,
  threadRunConfigFromNotification,
  buildThreadRunConfigUpdatedNotification,
} = require("./runConfigNotification.cjs");

test("normalizeRunConfig canonicalizes nullable fields", () => {
  assert.deepEqual(
    normalizeRunConfig({
      model: "gpt-6",
      modelProvider: "openai",
      reasoningEffort: "low",
      serviceTier: undefined,
    }),
    {
      model: "gpt-6",
      modelProvider: "openai",
      reasoningEffort: "low",
      serviceTier: null,
    },
  );
  assert.equal(normalizeRunConfig(null), null);
  assert.equal(normalizeRunConfig("bad"), null);
});

test("threadRunConfigFromNotification accepts only run-config notifications", () => {
  assert.deepEqual(
    threadRunConfigFromNotification({
      method: "thread/runConfig/updated",
      params: {
        threadId: "thread-1",
        runConfig: {
          model: "gpt-6",
          modelProvider: "openai",
          reasoningEffort: null,
          serviceTier: "priority",
        },
      },
    }),
    {
      threadId: "thread-1",
      runConfig: {
        model: "gpt-6",
        modelProvider: "openai",
        reasoningEffort: null,
        serviceTier: "priority",
      },
    },
  );
  assert.equal(
    threadRunConfigFromNotification({ method: "thread/name/updated" }),
    null,
  );
  assert.equal(
    threadRunConfigFromNotification({
      method: "thread/runConfig/updated",
      params: { threadId: "", runConfig: {} },
    }),
    null,
  );
});

test("buildThreadRunConfigUpdatedNotification builds the renderer payload", () => {
  assert.deepEqual(
    buildThreadRunConfigUpdatedNotification("thread-1", {
      model: "gpt-6",
      modelProvider: "openai",
      reasoningEffort: null,
      serviceTier: null,
    }),
    {
      method: "thread/runConfig/updated",
      params: {
        threadId: "thread-1",
        runConfig: {
          model: "gpt-6",
          modelProvider: "openai",
          reasoningEffort: null,
          serviceTier: null,
        },
      },
    },
  );
  assert.equal(buildThreadRunConfigUpdatedNotification("thread-1", null), null);
});
