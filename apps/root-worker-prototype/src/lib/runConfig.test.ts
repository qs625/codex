import test from "node:test";
import assert from "node:assert/strict";

import {
  ensureCurrentModelVisible,
  getModelServiceTiers,
  getRunModelLabel,
  groupRunModelsByProvider,
  normalizeModelListResponse,
  resolveModelContextWindow,
  resolveRunConfigDisplaySummary,
  resolveServiceTierForModel,
  resolveSelectionForModel,
} from "./runConfig";
import type { RunModel, Thread } from "../types";

test("provider groups preserve typed identity and catalog order without merging same-name models", () => {
  const models = [
    makeModel({ id: "a1", model: "same", modelProvider: "a" }),
    makeModel({ id: "b1", model: "same", modelProvider: "b" }),
    makeModel({ id: "a2", model: "other", modelProvider: "a" }),
    makeModel({ id: "unknown", modelProvider: null }),
    makeModel({ id: "empty", modelProvider: "" }),
  ];
  const groups = groupRunModelsByProvider(models);
  assert.deepEqual(groups.map((group) => group.provider), ["a", "b", null, ""]);
  assert.deepEqual(groups.map((group) => group.models.map((model) => model.id)), [["a1", "a2"], ["b1"], ["unknown"], ["empty"]]);
  assert.equal(groups[0].models[0], models[0]);
});

function makeModel(overrides: Partial<RunModel>): RunModel {
  return {
    id: "model-a",
    model: "model-a",
    displayName: "Model A",
    description: "",
    hidden: false,
    supportedReasoningEfforts: [
      { reasoningEffort: "low", description: "" },
      { reasoningEffort: "medium", description: "" },
    ],
    defaultReasoningEffort: "medium",
    isDefault: false,
    ...overrides,
  };
}

function makeThread(overrides: Partial<Thread> = {}): Thread {
  return {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: null,
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "appServer",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [],
    ...overrides,
  };
}

test("normalizeModelListResponse filters hidden models and sorts default first", () => {
  const models = normalizeModelListResponse({
    data: [
      makeModel({
        id: "hidden",
        model: "hidden",
        displayName: "Hidden",
        hidden: true,
      }),
      makeModel({
        id: "secondary",
        model: "secondary",
        displayName: "Secondary",
      }),
      makeModel({
        id: "default",
        model: "default",
        displayName: "Default",
        isDefault: true,
      }),
    ],
  });

  assert.deepEqual(
    models.map((model) => model.model),
    ["default", "secondary"],
  );
});

test("normalizeModelListResponse keeps configured models near the top", () => {
  const models = normalizeModelListResponse({
    data: [
      makeModel({
        id: "secondary",
        model: "secondary",
        displayName: "Secondary",
      }),
      makeModel({
        id: "configured:corp:configured",
        model: "configured",
        displayName: "Configured",
        description: "当前配置中的模型 · Corp Gateway",
      }),
      makeModel({
        id: "default",
        model: "default",
        displayName: "Default",
        isDefault: true,
      }),
    ],
  });

  assert.deepEqual(
    models.map((model) => model.model),
    ["default", "configured", "secondary"],
  );
  assert.equal(models[1]?.configured, true);
});

test("normalizeModelListResponse uses serviceTiers without mixing deprecated speed tiers", () => {
  const model = makeModel({
    serviceTiers: [
      {
        id: "priority",
        name: "快速",
        description: "更快返回输出",
      },
    ],
  }) as RunModel & { additionalSpeedTiers: string[] };
  model.additionalSpeedTiers = ["legacy-fast"];

  const [normalized] = normalizeModelListResponse({ data: [model] });

  assert.deepEqual(getModelServiceTiers(normalized!), [
    {
      id: "priority",
      name: "快速",
      description: "更快返回输出",
    },
  ]);
});

test("ensureCurrentModelVisible keeps an unknown current model selected", () => {
  const models = ensureCurrentModelVisible(
    normalizeModelListResponse({
      data: [
        makeModel({
          id: "default",
          model: "default",
          displayName: "Default",
          isDefault: true,
        }),
      ],
    }),
    "thread-model",
    "provider-a",
    "high",
  );

  assert.deepEqual(
    models.map((model) => model.model),
    ["thread-model", "default"],
  );
  assert.deepEqual(models[0], {
    id: "current:provider-a:thread-model",
    model: "thread-model",
    modelProvider: "provider-a",
    displayName: "thread-model",
    description: "Current Thread model, absent from model/list",
    hidden: false,
    supportedReasoningEfforts: [{ reasoningEffort: "high", description: "" }],
    defaultReasoningEffort: "high",
    serviceTiers: [],
    isDefault: false,
    current: true,
  });
});

test("ensureCurrentModelVisible does not duplicate an existing current model", () => {
  const models = ensureCurrentModelVisible(
    normalizeModelListResponse({
      data: [makeModel({ model: "model-a" })],
    }),
    "model-a",
    null,
    "high",
  );

  assert.deepEqual(
    models.map((model) => model.model),
    ["model-a"],
  );
});

test("ensureCurrentModelVisible keeps missing reasoning unselectable", () => {
  const models = ensureCurrentModelVisible([], "thread-model", null, null);

  assert.deepEqual(models, [
    {
      id: "current::thread-model",
      model: "thread-model",
      modelProvider: null,
      displayName: "thread-model",
      description: "Current Thread model, absent from model/list",
      hidden: false,
      supportedReasoningEfforts: [],
      defaultReasoningEffort: "unknown",
      serviceTiers: [],
      isDefault: false,
      current: true,
    },
  ]);
});

test("resolveSelectionForModel keeps supported current effort", () => {
  assert.deepEqual(
    resolveSelectionForModel(makeModel({ modelProvider: "provider-a" }), "low"),
    {
      model: "model-a",
      modelProvider: "provider-a",
      reasoningEffort: "low",
      serviceTier: null,
      contextWindow: null,
      maxContextWindow: null,
      autoCompactTokenLimit: null,
    },
  );
});

test("resolveSelectionForModel falls back to model default effort", () => {
  assert.deepEqual(resolveSelectionForModel(makeModel({}), "high"), {
    model: "model-a",
    modelProvider: null,
    reasoningEffort: "medium",
    serviceTier: null,
    contextWindow: null,
    maxContextWindow: null,
    autoCompactTokenLimit: null,
  });
});

test("resolveSelectionForModel falls back to first supported effort when default is not listed", () => {
  assert.deepEqual(
    resolveSelectionForModel(
      makeModel({
        supportedReasoningEfforts: [
          { reasoningEffort: "low", description: "" },
          { reasoningEffort: "high", description: "" },
        ],
        defaultReasoningEffort: "medium",
      }),
      null,
    ),
    {
      model: "model-a",
      modelProvider: null,
      reasoningEffort: "low",
      serviceTier: null,
      contextWindow: null,
      maxContextWindow: null,
      autoCompactTokenLimit: null,
    },
  );
});

test("resolveSelectionForModel carries model context metadata", () => {
  assert.deepEqual(
    resolveSelectionForModel(
      makeModel({
        contextWindow: 128000,
        maxContextWindow: 256000,
        autoCompactTokenLimit: 90000,
      }),
      "medium",
    ),
    {
      model: "model-a",
      modelProvider: null,
      reasoningEffort: "medium",
      serviceTier: null,
      contextWindow: 128000,
      maxContextWindow: 256000,
      autoCompactTokenLimit: 90000,
    },
  );
});

test("resolveRunConfigDisplaySummary resolves inherited provider default from catalog", () => {
  assert.deepEqual(
    resolveRunConfigDisplaySummary(makeThread(), [
      makeModel({
        model: "gpt-5.6",
        displayName: "GPT-5.6",
        modelProvider: "openai",
        defaultReasoningEffort: "high",
        supportedReasoningEfforts: [
          { reasoningEffort: "medium", description: "" },
          { reasoningEffort: "high", description: "" },
        ],
        isDefault: true,
      }),
    ]),
    {
      modelLabel: "GPT-5.6 · openai",
      reasoningLabel: "high",
      speedLabel: null,
      selection: {
        model: "gpt-5.6",
        modelProvider: "openai",
        reasoningEffort: "high",
        serviceTier: null,
        contextWindow: null,
        maxContextWindow: null,
        autoCompactTokenLimit: null,
      },
    },
  );
});

test("resolveModelContextWindow prefers an explicit per-thread override", () => {
  assert.equal(
    resolveModelContextWindow(
      makeThread({ model: "gpt-5.6-sol" }),
      [
        makeModel({
          model: "gpt-5.6-sol",
          modelProvider: "openai",
          contextWindow: 272_000,
        }),
      ],
      128_000,
    ),
    128_000,
  );
});

test("resolveModelContextWindow tolerates startup before a thread is selected", () => {
  assert.equal(
    resolveModelContextWindow(null, [
      makeModel({
        model: "gpt-5.6-sol",
        modelProvider: "openai",
        contextWindow: 272_000,
      }),
    ]),
    null,
  );
});

test("resolveModelContextWindow restores persisted model context from catalog", () => {
  assert.equal(
    resolveModelContextWindow(
      makeThread({ model: "gpt-5.6-sol" }),
      [
        makeModel({
          model: "gpt-5.6-sol",
          modelProvider: "openai",
          contextWindow: 272_000,
        }),
      ],
    ),
    272_000,
  );
});

test("resolveModelContextWindow restores a persisted hidden model from catalog", () => {
  assert.equal(
    resolveModelContextWindow(
      makeThread({ model: "retired-model" }),
      [
        makeModel({
          model: "retired-model",
          modelProvider: "openai",
          contextWindow: 272_000,
          hidden: true,
        }),
      ],
    ),
    272_000,
  );
});

test("resolveModelContextWindow tracks the current persisted model", () => {
  const models = [
    makeModel({
      model: "gpt-5.6-sol",
      modelProvider: "openai",
      contextWindow: 272_000,
    }),
    makeModel({
      id: "model-b",
      model: "gpt-5.6-luna",
      modelProvider: "openai",
      contextWindow: 128_000,
    }),
  ];

  assert.equal(
    resolveModelContextWindow(
      makeThread({ model: "gpt-5.6-sol" }),
      models,
    ),
    272_000,
  );
  assert.equal(
    resolveModelContextWindow(
      makeThread({ model: "gpt-5.6-luna" }),
      models,
    ),
    128_000,
  );
});

test("resolveModelContextWindow returns null for an unknown catalog model", () => {
  assert.equal(
    resolveModelContextWindow(
      makeThread({ model: "unknown-model" }),
      [
        makeModel({
          model: "gpt-5.6-sol",
          modelProvider: "openai",
          contextWindow: 272_000,
        }),
      ],
    ),
    null,
  );
});

test("resolveRunConfigDisplaySummary keeps explicit current-only model concrete", () => {
  assert.deepEqual(
    resolveRunConfigDisplaySummary(
      makeThread({
        model: "thread-model",
        modelProvider: "provider-a",
        reasoningEffort: null,
      }),
      [],
    ),
    {
      modelLabel: "thread-model · provider-a",
      reasoningLabel: "unresolved reasoning",
      speedLabel: null,
      selection: null,
    },
  );
});

test("resolveRunConfigDisplaySummary reports inherited provider default", () => {
  assert.deepEqual(resolveRunConfigDisplaySummary(makeThread(), []), {
    modelLabel: "openai",
    reasoningLabel: "default",
    speedLabel: null,
    selection: null,
  });
});

test("resolveRunConfigDisplaySummary does not use another provider default", () => {
  assert.deepEqual(
    resolveRunConfigDisplaySummary(makeThread({ modelProvider: "openai" }), [
      makeModel({
        model: "claude-sonnet",
        displayName: "Claude Sonnet",
        modelProvider: "anthropic",
        isDefault: true,
      }),
    ]),
    {
      modelLabel: "openai",
      reasoningLabel: "default",
      speedLabel: null,
      selection: null,
    },
  );
});

test("resolveSelectionForModel preserves only supported service tiers", () => {
  const model = makeModel({
    serviceTiers: [
      {
        id: "priority",
        name: "快速",
        description: "更快返回输出",
      },
    ],
  });

  assert.equal(resolveServiceTierForModel(model, "priority"), "priority");
  assert.equal(resolveServiceTierForModel(model, "unsupported"), null);
  assert.equal(
    resolveSelectionForModel(model, "medium", "priority").serviceTier,
    "priority",
  );
  assert.equal(
    resolveSelectionForModel(model, "medium", "unsupported").serviceTier,
    null,
  );
});

test("resolveRunConfigDisplaySummary uses the server tier name", () => {
  const model = makeModel({
    model: "gpt-5.6",
    modelProvider: "openai",
    serviceTiers: [
      {
        id: "priority",
        name: "快速",
        description: "更快返回输出",
      },
    ],
  });

  assert.equal(
    resolveRunConfigDisplaySummary(
      makeThread({
        model: "gpt-5.6",
        serviceTier: "priority",
      }),
      [model],
    ).speedLabel,
    "快速",
  );
});

test("getRunModelLabel includes provider when present", () => {
  assert.equal(
    getRunModelLabel(
      makeModel({ displayName: "Model A", modelProvider: "modelhub-gpt" }),
    ),
    "Model A · modelhub-gpt",
  );
});

test("ensureCurrentModelVisible distinguishes providers for the same model", () => {
  const models = ensureCurrentModelVisible(
    normalizeModelListResponse({
      data: [makeModel({ model: "model-a", modelProvider: "openai" })],
    }),
    "model-a",
    "corp",
    "high",
  );

  assert.deepEqual(
    models.map((model) => model.modelProvider),
    ["corp", "openai"],
  );
});
