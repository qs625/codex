const test = require("node:test");
const assert = require("node:assert/strict");

const {
  applyThreadRuntimeOverlay,
  buildTurnStartParams,
  mergeRuntimeOverride,
  resolveRuntimeForResume,
} = require("./turnStart.cjs");

test("buildTurnStartParams sends model and effort overrides", () => {
  const params = buildTurnStartParams(
    {
      threadId: "thread-1",
      model: "gpt-5.5",
      modelProvider: "modelhub-gpt",
      effort: "high",
    },
    [{ type: "text", text: "hello" }],
  );

  assert.deepEqual(params, {
    threadId: "thread-1",
    input: [{ type: "text", text: "hello" }],
    model: "gpt-5.5",
    modelProvider: "modelhub-gpt",
    effort: "high",
  });
  assert.equal(Object.hasOwn(params, "reasoningEffort"), false);
});

test("mergeRuntimeOverride preserves existing values when payload omits overrides", () => {
  assert.deepEqual(
    mergeRuntimeOverride(
      {
        model: "gpt-5",
        modelProvider: "openai",
        reasoningEffort: "medium",
      },
      {
        threadId: "thread-1",
      },
    ),
    {
      model: "gpt-5",
      modelProvider: "openai",
      reasoningEffort: "medium",
    },
  );
});

test("resolveRuntimeForResume preserves local overrides before the next turn starts", () => {
  assert.deepEqual(
    resolveRuntimeForResume(
      {
        model: "gpt-5.5",
        modelProvider: "modelhub-gpt",
        reasoningEffort: "high",
        localOverride: true,
      },
      {
        model: "gpt-5",
        modelProvider: "openai",
        reasoningEffort: "medium",
      },
    ),
    {
      model: "gpt-5.5",
      modelProvider: "modelhub-gpt",
      reasoningEffort: "high",
      localOverride: true,
    },
  );
});

test("resolveRuntimeForResume restores persisted run config in a fresh process", () => {
  assert.deepEqual(
    resolveRuntimeForResume(null, {
      model: "gpt-5.6-sol",
      modelProvider: "openai",
      reasoningEffort: "medium",
    }),
    {
      model: "gpt-5.6-sol",
      modelProvider: "openai",
      reasoningEffort: "medium",
    },
  );
});

test("applyThreadRuntimeOverlay preserves persisted run config when runtime is empty", () => {
  const persistedThread = {
    id: "self-thread",
    model: "gpt-5.6-sol",
    modelProvider: "openai",
    reasoningEffort: "medium",
  };

  assert.deepEqual(applyThreadRuntimeOverlay(persistedThread, null), {
    id: "self-thread",
    model: "gpt-5.6-sol",
    modelProvider: "openai",
    reasoningEffort: "medium",
  });
  assert.deepEqual(
    applyThreadRuntimeOverlay(persistedThread, {
      model: null,
      modelProvider: null,
      reasoningEffort: null,
    }),
    {
      id: "self-thread",
      model: "gpt-5.6-sol",
      modelProvider: "openai",
      reasoningEffort: "medium",
    },
  );
});

test("applyThreadRuntimeOverlay applies explicit live runtime overrides", () => {
  assert.deepEqual(
    applyThreadRuntimeOverlay(
      {
        id: "self-thread",
        model: "gpt-5.6-sol",
        modelProvider: "openai",
        reasoningEffort: "medium",
      },
      {
        model: "gpt-6-astra",
        modelProvider: "openai",
        reasoningEffort: "high",
      },
    ),
    {
      id: "self-thread",
      model: "gpt-6-astra",
      modelProvider: "openai",
      reasoningEffort: "high",
    },
  );
});

test("applyThreadRuntimeOverlay preserves explicit provider-neutral local override", () => {
  assert.deepEqual(
    applyThreadRuntimeOverlay(
      {
        id: "self-thread",
        model: "gpt-5.6-sol",
        modelProvider: "openai",
        reasoningEffort: "medium",
      },
      {
        model: "gpt-5.6",
        modelProvider: null,
        reasoningEffort: "high",
        localOverride: true,
      },
    ),
    {
      id: "self-thread",
      model: "gpt-5.6",
      modelProvider: null,
      reasoningEffort: "high",
    },
  );
});
