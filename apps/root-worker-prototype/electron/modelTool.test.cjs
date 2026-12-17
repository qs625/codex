"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");

const {
  MODEL_TOOLS,
  LIST_MODELS_TOOL_NAME,
  SET_MODEL_TOOL_NAME,
  executeModelTool,
} = require("./modelTool.cjs");
const { createBrowserMcpTools } = require("./browserMcpTools.cjs");

function model(overrides = {}) {
  return {
    id: "id-gpt-5",
    model: "gpt-5",
    modelProvider: "openai",
    upgrade: null,
    upgradeInfo: null,
    availabilityNux: null,
    displayName: "GPT-5",
    description: "Frontier model",
    hidden: false,
    supportedReasoningEfforts: [
      { reasoningEffort: "low", description: "fast" },
      { reasoningEffort: "high", description: "deep" },
    ],
    defaultReasoningEffort: "medium",
    inputModalities: ["text"],
    contextWindow: 400000,
    maxContextWindow: 500000,
    supportsPersonality: false,
    additionalSpeedTiers: [],
    serviceTiers: [],
    isDefault: true,
    ...overrides,
  };
}

function makeAdapter({
  catalog = [model()],
  listModels,
  setThreadRunConfig,
  calls = [],
} = {}) {
  return {
    calls,
    async listModels(params) {
      calls.push({ type: "listModels", params });
      if (listModels) return listModels(params);
      return { data: catalog, nextCursor: null };
    },
    async setThreadRunConfig(payload) {
      calls.push({ type: "setThreadRunConfig", payload });
      if (setThreadRunConfig) return setThreadRunConfig(payload);
      return {
        ok: true,
        runConfig: {
          model: payload.model,
          modelProvider: payload.modelProvider,
          reasoningEffort: payload.reasoningEffort ?? null,
          serviceTier: payload.serviceTier ?? null,
        },
      };
    },
  };
}

function payloadOf(result) {
  return JSON.parse(result.content[0].text);
}

test("model tool specs expose list_models and set_model with readable schemas", () => {
  assert.deepEqual(
    MODEL_TOOLS.map((tool) => tool.name),
    [LIST_MODELS_TOOL_NAME, SET_MODEL_TOOL_NAME],
  );
  const list = MODEL_TOOLS[0];
  assert.equal(list.inputSchema.properties.includeHidden.type, "boolean");
  assert.deepEqual(list.inputSchema.required, []);
  const set = MODEL_TOOLS[1];
  assert.deepEqual(set.inputSchema.required, ["model"]);
  assert.equal(set.inputSchema.properties.model.type, "string");
  assert.equal(set.inputSchema.properties.threadId.type, "string");
  assert.deepEqual(set.inputSchema.properties.reasoningEffort.type, ["string", "null"]);
  assert.deepEqual(set.inputSchema.properties.serviceTier.type, ["string", "null"]);
});

test("list_models proxies the catalog and returns the trimmed model facts", async () => {
  const calls = [];
  const adapter = makeAdapter({
    calls,
    catalog: [
      model(),
      model({
        id: "id-hidden",
        model: "secret-model",
        modelProvider: "acme",
        displayName: "Secret",
        hidden: true,
        supportedReasoningEfforts: [{ reasoningEffort: "low", description: "" }],
        defaultReasoningEffort: "low",
        contextWindow: null,
        isDefault: false,
      }),
    ],
  });
  const result = await executeModelTool("list_models", {}, { threadId: "t1", adapter });
  assert.equal(result.isError, false);
  const payload = payloadOf(result);
  assert.equal(payload.ok, true);
  assert.deepEqual(calls, [{ type: "listModels", params: { includeHidden: false } }]);
  assert.deepEqual(payload.models[0], {
    id: "id-gpt-5",
    model: "gpt-5",
    modelProvider: "openai",
    displayName: "GPT-5",
    description: "Frontier model",
    contextWindow: 400000,
    defaultReasoningEffort: "medium",
    supportedReasoningEfforts: ["low", "high"],
    isDefault: true,
  });
  assert.deepEqual(payload.models[1], {
    id: "id-hidden",
    model: "secret-model",
    modelProvider: "acme",
    displayName: "Secret",
    description: "Frontier model",
    contextWindow: null,
    defaultReasoningEffort: "low",
    supportedReasoningEfforts: ["low"],
    isDefault: false,
  });
  // No raw protocol fields (upgrade, inputModalities, serviceTiers...) leak.
  assert.equal(Object.hasOwn(payload.models[0], "upgrade"), false);
  assert.equal(Object.hasOwn(payload.models[0], "inputModalities"), false);
});

test("list_models forwards includeHidden and walks paginated cursors", async () => {
  const calls = [];
  const pages = [
    { data: [model()], nextCursor: "1" },
    { data: [model({ id: "id-2", model: "gpt-5-mini", isDefault: false })], nextCursor: null },
  ];
  const adapter = makeAdapter({
    calls,
    listModels: () => pages.shift(),
  });
  const result = await executeModelTool(
    "list_models",
    { includeHidden: true },
    { threadId: "t1", adapter },
  );
  assert.equal(result.isError, false);
  assert.deepEqual(calls, [
    { type: "listModels", params: { includeHidden: true } },
    { type: "listModels", params: { includeHidden: true, cursor: "1" } },
  ]);
  assert.deepEqual(payloadOf(result).models.map((entry) => entry.model), ["gpt-5", "gpt-5-mini"]);
});

test("list_models maps an app-server failure to a typed error result", async () => {
  const adapter = makeAdapter({
    listModels: () => {
      throw Object.assign(new Error("app-server request failed (-32600): catalog offline"), {
        rpcCode: -32600,
        rpcMessage: "catalog offline",
      });
    },
  });
  const result = await executeModelTool("list_models", {}, { threadId: "t1", adapter });
  assert.equal(result.isError, true);
  const payload = payloadOf(result);
  assert.equal(payload.ok, false);
  assert.equal(payload.error.code, "app_server_error");
  assert.equal(payload.error.message, "catalog offline");
  assert.equal(payload.error.rpcCode, -32600);
});

test("set_model defaults threadId to the calling thread", async () => {
  const calls = [];
  const adapter = makeAdapter({ calls });
  const result = await executeModelTool(
    "set_model",
    { model: "gpt-5", modelProvider: "openai" },
    { threadId: "caller-thread", adapter },
  );
  assert.equal(result.isError, false);
  const payload = payloadOf(result);
  assert.equal(payload.ok, true);
  assert.equal(payload.threadId, "caller-thread");
  assert.deepEqual(calls, [
    {
      type: "setThreadRunConfig",
      payload: {
        threadId: "caller-thread",
        model: "gpt-5",
        modelProvider: "openai",
        reasoningEffort: null,
        serviceTier: null,
      },
    },
  ]);
  assert.deepEqual(payload.runConfig, {
    model: "gpt-5",
    modelProvider: "openai",
    reasoningEffort: null,
    serviceTier: null,
  });
});

test("set_model explicit threadId overrides the calling thread and forwards effort/tier", async () => {
  const calls = [];
  const adapter = makeAdapter({ calls });
  const result = await executeModelTool(
    "set_model",
    {
      model: "gpt-5",
      modelProvider: "openai",
      reasoningEffort: "high",
      serviceTier: "priority",
      threadId: "target-thread",
    },
    { threadId: "caller-thread", adapter },
  );
  assert.equal(result.isError, false);
  const payload = payloadOf(result);
  assert.equal(payload.threadId, "target-thread");
  assert.deepEqual(calls, [
    {
      type: "setThreadRunConfig",
      payload: {
        threadId: "target-thread",
        model: "gpt-5",
        modelProvider: "openai",
        reasoningEffort: "high",
        serviceTier: "priority",
      },
    },
  ]);
});

test("set_model resolves a unique modelProvider from the catalog when omitted", async () => {
  const calls = [];
  const adapter = makeAdapter({
    calls,
    catalog: [model(), model({ id: "id-other", model: "other", modelProvider: "acme" })],
  });
  const result = await executeModelTool(
    "set_model",
    { model: "gpt-5" },
    { threadId: "caller-thread", adapter },
  );
  assert.equal(result.isError, false);
  assert.equal(payloadOf(result).runConfig.modelProvider, "openai");
  assert.deepEqual(calls.map((call) => call.type), ["listModels", "setThreadRunConfig"]);
  assert.equal(calls[0].params.includeHidden, true);
  assert.equal(calls[1].payload.modelProvider, "openai");
});

test("set_model rejects ambiguous or unknown modelProvider resolution", async () => {
  const ambiguous = makeAdapter({
    catalog: [
      model({ model: "shared", modelProvider: "openai" }),
      model({ id: "id-2", model: "shared", modelProvider: "acme" }),
    ],
  });
  const ambiguousResult = await executeModelTool(
    "set_model",
    { model: "shared" },
    { threadId: "caller-thread", adapter: ambiguous },
  );
  assert.equal(ambiguousResult.isError, true);
  assert.equal(payloadOf(ambiguousResult).error.code, "invalid_arguments");
  assert.match(payloadOf(ambiguousResult).error.message, /multiple providers/);
  assert.equal(ambiguous.calls.some((call) => call.type === "setThreadRunConfig"), false);

  const missing = makeAdapter({ catalog: [model()] });
  const missingResult = await executeModelTool(
    "set_model",
    { model: "not-in-catalog" },
    { threadId: "caller-thread", adapter: missing },
  );
  assert.equal(missingResult.isError, true);
  assert.equal(payloadOf(missingResult).error.code, "invalid_arguments");
  assert.match(payloadOf(missingResult).error.message, /No catalog entry/);
  assert.equal(missing.calls.some((call) => call.type === "setThreadRunConfig"), false);
});

test("set_model validates arguments and requires a calling thread", async () => {
  const adapter = makeAdapter();
  for (const [input, code] of [
    [{}, "invalid_arguments"],
    [{ model: "   " }, "invalid_arguments"],
    [{ model: "gpt-5", modelProvider: "" }, "invalid_arguments"],
    [{ model: "gpt-5", modelProvider: "openai", reasoningEffort: 3 }, "invalid_arguments"],
    [{ model: "gpt-5", modelProvider: "openai", serviceTier: {} }, "invalid_arguments"],
    [{ model: "gpt-5", modelProvider: "openai", threadId: "" }, "invalid_arguments"],
    [{ model: "x".repeat(257), modelProvider: "openai" }, "invalid_arguments"],
  ]) {
    const result = await executeModelTool("set_model", input, { threadId: "caller-thread", adapter });
    assert.equal(result.isError, true, JSON.stringify(input));
    assert.equal(payloadOf(result).error.code, code, JSON.stringify(input));
  }
  const noThread = await executeModelTool(
    "set_model",
    { model: "gpt-5", modelProvider: "openai" },
    { adapter },
  );
  assert.equal(noThread.isError, true);
  assert.equal(payloadOf(noThread).error.code, "thread_required");
  assert.equal(adapter.calls.length, 0);
});

test("set_model maps an app-server failure to isError without an ok payload", async () => {
  const adapter = makeAdapter({
    setThreadRunConfig: () => {
      throw Object.assign(new Error("app-server request failed (-32600): thread not found"), {
        rpcCode: -32600,
        rpcMessage: "thread not found",
      });
    },
  });
  const result = await executeModelTool(
    "set_model",
    { model: "gpt-5", modelProvider: "openai" },
    { threadId: "caller-thread", adapter },
  );
  assert.equal(result.isError, true);
  const payload = payloadOf(result);
  assert.equal(payload.ok, false);
  assert.equal(payload.error.code, "app_server_error");
  assert.equal(payload.error.message, "thread not found");
});

test("browserMcpTools wires list_models/set_model and uses the MCP caller thread", async () => {
  const calls = [];
  const tools = createBrowserMcpTools({
    entries: () => [],
    listModels: async (params) => {
      calls.push({ type: "listModels", params });
      return { data: [model()], nextCursor: null };
    },
    setThreadRunConfig: async (payload) => {
      calls.push({ type: "setThreadRunConfig", payload });
      return { ok: true, runConfig: { ...payload } };
    },
  });
  assert.ok(tools.tools.some((tool) => tool.name === "list_models"));
  assert.ok(tools.tools.some((tool) => tool.name === "set_model"));
  const list = await tools.callTool(
    "list_models",
    {},
    { threadId: "mcp-caller", signal: new AbortController().signal },
  );
  assert.equal(list.mcpResult.isError, false);
  assert.equal(JSON.parse(list.mcpResult.content[0].text).models[0].model, "gpt-5");
  const set = await tools.callTool(
    "set_model",
    { model: "gpt-5", modelProvider: "openai" },
    { threadId: "mcp-caller", signal: new AbortController().signal },
  );
  assert.equal(set.mcpResult.isError, false);
  const setPayload = JSON.parse(set.mcpResult.content[0].text);
  assert.equal(setPayload.threadId, "mcp-caller");
  assert.equal(
    calls.find((call) => call.type === "setThreadRunConfig").payload.threadId,
    "mcp-caller",
  );
});
