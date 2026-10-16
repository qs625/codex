const test = require("node:test");
const assert = require("node:assert/strict");

const {
  applyThreadRuntimeOverlay,
  buildTurnStartParams,
  mergeRuntimeOverride,
  resolveRuntimeForResume,
} = require("./turnStart.cjs");

test("buildTurnStartParams sends model, effort, and service tier overrides", () => {
  const params = buildTurnStartParams(
    {
      threadId: "thread-1",
      model: "gpt-5.5",
      modelProvider: "modelhub-gpt",
      effort: "high",
      serviceTier: "priority",
    },
    [{ type: "text", text: "hello" }],
  );

  assert.deepEqual(params, {
    threadId: "thread-1",
    input: [{ type: "text", text: "hello" }],
    model: "gpt-5.5",
    modelProvider: "modelhub-gpt",
    effort: "high",
    serviceTier: "priority",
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
        serviceTier: "priority",
      },
      {
        threadId: "thread-1",
      },
    ),
    {
      model: "gpt-5",
      modelProvider: "openai",
      reasoningEffort: "medium",
      serviceTier: "priority",
    },
  );
});

test("mergeRuntimeOverride does not invent an unknown service tier", () => {
  const runtime = mergeRuntimeOverride(
    {
      model: "gpt-5",
      modelProvider: "openai",
      reasoningEffort: "medium",
    },
    {
      threadId: "thread-1",
    },
  );

  assert.equal(Object.hasOwn(runtime, "serviceTier"), false);
});

test("resolveRuntimeForResume preserves local overrides before the next turn starts", () => {
  assert.deepEqual(
    resolveRuntimeForResume(
      {
        model: "gpt-5.5",
        modelProvider: "modelhub-gpt",
        reasoningEffort: "high",
        serviceTier: "priority",
        localOverride: true,
      },
      {
        model: "gpt-5",
        modelProvider: "openai",
        reasoningEffort: "medium",
        serviceTier: null,
      },
    ),
    {
      model: "gpt-5.5",
      modelProvider: "modelhub-gpt",
      reasoningEffort: "high",
      serviceTier: "priority",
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
      serviceTier: "priority",
    }),
    {
      model: "gpt-5.6-sol",
      modelProvider: "openai",
      reasoningEffort: "medium",
      serviceTier: "priority",
    },
  );
});

test("persisted atomic run config replaces a stale overlay including explicit defaults", () => {
  const persistedThread = {
    id: "self-thread",
    model: "gpt-6-astra",
    modelProvider: "openai",
    reasoningEffort: null,
    serviceTier: null,
  };
  const runtime = resolveRuntimeForResume(
    {
      model: "gpt-5",
      modelProvider: "legacy-provider",
      reasoningEffort: "high",
      serviceTier: "priority",
      localOverride: true,
    },
    persistedThread,
    true,
  );

  assert.deepEqual(runtime, {
    model: "gpt-6-astra",
    modelProvider: "openai",
    reasoningEffort: null,
    serviceTier: null,
  });
  assert.deepEqual(
    applyThreadRuntimeOverlay(persistedThread, runtime),
    {
      id: "self-thread",
      model: "gpt-6-astra",
      modelProvider: "openai",
      reasoningEffort: null,
      serviceTier: null,
    },
  );
});

test("resolveRuntimeForResume keeps a known tier when thread/read omits it", () => {
  assert.deepEqual(
    resolveRuntimeForResume(
      {
        model: "gpt-5",
        modelProvider: "openai",
        reasoningEffort: "medium",
        serviceTier: "priority",
      },
      {
        model: "gpt-5.6",
        modelProvider: "openai",
        reasoningEffort: "high",
      },
    ),
    {
      model: "gpt-5.6",
      modelProvider: "openai",
      reasoningEffort: "high",
      serviceTier: "priority",
    },
  );
});

test("resolveRuntimeForResume keeps an unavailable tier unknown", () => {
  const runtime = resolveRuntimeForResume(null, {
    model: "gpt-5.6",
    modelProvider: "openai",
    reasoningEffort: "high",
  });

  assert.equal(Object.hasOwn(runtime, "serviceTier"), false);
});

test("buildTurnStartParams preserves an explicit default service tier", () => {
  const params = buildTurnStartParams(
    {
      threadId: "thread-1",
      serviceTier: null,
    },
    [{ type: "text", text: "hello" }],
  );

  assert.equal(Object.hasOwn(params, "serviceTier"), true);
  assert.equal(params.serviceTier, null);
});

test("applyThreadRuntimeOverlay preserves persisted run config when runtime is empty", () => {
  const persistedThread = {
    id: "self-thread",
    model: "gpt-5.6-sol",
    modelProvider: "openai",
    reasoningEffort: "medium",
    serviceTier: "priority",
  };

  assert.deepEqual(applyThreadRuntimeOverlay(persistedThread, null), {
    id: "self-thread",
    model: "gpt-5.6-sol",
    modelProvider: "openai",
    reasoningEffort: "medium",
    serviceTier: "priority",
  });
  assert.deepEqual(
    applyThreadRuntimeOverlay(persistedThread, {
      model: null,
      modelProvider: null,
      reasoningEffort: null,
      serviceTier: null,
    }),
    {
      id: "self-thread",
      model: "gpt-5.6-sol",
      modelProvider: "openai",
      reasoningEffort: "medium",
      serviceTier: "priority",
    },
  );
});

test("applyThreadRuntimeOverlay does not invent an unavailable service tier", () => {
  const thread = {
    id: "self-thread",
    model: "gpt-5.6-sol",
    modelProvider: "openai",
    reasoningEffort: "medium",
  };

  const overlaid = applyThreadRuntimeOverlay(thread, null);

  assert.equal(Object.hasOwn(overlaid, "serviceTier"), false);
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
        serviceTier: null,
      },
    ),
    {
      id: "self-thread",
      model: "gpt-6-astra",
      modelProvider: "openai",
      reasoningEffort: "high",
      serviceTier: null,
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
        serviceTier: null,
        localOverride: true,
      },
    ),
    {
      id: "self-thread",
      model: "gpt-5.6",
      modelProvider: null,
      reasoningEffort: "high",
      serviceTier: null,
    },
  );
});
