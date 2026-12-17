"use strict";

// Client-side `list_models` / `set_model` tools, published by the in-process
// `morpheus_browser` MCP server (`browserMcpTools.cjs`).
//
// Both tools are thin proxies over app-server RPCs: `list_models` reads the
// live model catalog via `model/list`, and `set_model` updates one thread's
// run config via `thread/runConfig/set` (the same RPC the renderer's
// `codex:setThreadRunConfig` IPC uses). The client never caches or copies the
// catalog; app-server remains the sole owner of model and thread state.
//
// Caller identity comes from the MCP call's `_meta.threadId` (resolved by
// `browserMcpServer.cjs`), never from model arguments. `threadId` on
// `set_model` only selects the target thread; omitted means the calling thread.

const LIST_MODELS_TOOL_NAME = "list_models";
const SET_MODEL_TOOL_NAME = "set_model";

const MAX_MODEL_CHARS = 256;
const MAX_PROVIDER_CHARS = 256;
const MAX_EFFORT_CHARS = 128;
const MAX_SERVICE_TIER_CHARS = 128;
const MAX_THREAD_ID_CHARS = 256;
// Bounded page walk: the catalog is small, and a malformed server cursor must
// never turn one tool call into an unbounded loop.
const MAX_MODEL_PAGES = 20;

const listModelsTool = {
  name: LIST_MODELS_TOOL_NAME,
  description:
    "List the models available to this client, proxied from app-server `model/list`. " +
    "Use it before `set_model` to discover exact `model` and `modelProvider` values, " +
    "supported reasoning efforts, and context windows. Returns a trimmed catalog: " +
    "id, model, modelProvider, displayName, description, contextWindow, " +
    "defaultReasoningEffort, supportedReasoningEfforts (effort strings), and isDefault.",
  inputSchema: {
    type: "object",
    properties: {
      includeHidden: {
        type: "boolean",
        description:
          "When true, also include models hidden from the default picker list. Defaults to false.",
      },
    },
    required: [],
    additionalProperties: false,
  },
};

const setModelTool = {
  name: SET_MODEL_TOOL_NAME,
  description:
    "Change a thread's model run configuration through app-server `thread/runConfig/set`. " +
    "This persists the new runConfig on the thread and updates its live session, taking " +
    "effect for subsequent requests. `model` is required. `modelProvider` is optional: " +
    "when omitted it is resolved from the model catalog when exactly one provider offers " +
    "that model; otherwise pass it explicitly (call `list_models` first). `reasoningEffort` " +
    "and `serviceTier` are forwarded as given (null clears the override); app-server " +
    "validates them. `threadId` defaults to the calling thread; pass it only to change a " +
    "different thread.",
  inputSchema: {
    type: "object",
    properties: {
      model: {
        type: "string",
        maxLength: MAX_MODEL_CHARS,
        description: "Model value to set (the catalog's `model` field, e.g. a model slug).",
      },
      modelProvider: {
        type: "string",
        maxLength: MAX_PROVIDER_CHARS,
        description:
          "Model provider id. Optional when exactly one provider offers `model`; call " +
          "`list_models` to see providers.",
      },
      reasoningEffort: {
        type: ["string", "null"],
        description: "Reasoning effort to set, or null to clear. Validated by app-server.",
      },
      serviceTier: {
        type: ["string", "null"],
        description: "Service tier to set, or null to clear. Validated by app-server.",
      },
      threadId: {
        type: "string",
        maxLength: MAX_THREAD_ID_CHARS,
        description: "Target thread id. Defaults to the calling thread.",
      },
    },
    required: ["model"],
    additionalProperties: false,
  },
};

const MODEL_TOOLS = [listModelsTool, setModelTool];

function isModelToolName(name) {
  return name === LIST_MODELS_TOOL_NAME || name === SET_MODEL_TOOL_NAME;
}

function modelOkResult(payload) {
  return {
    isError: false,
    content: [{ type: "text", text: JSON.stringify({ ok: true, ...payload }) }],
    structuredContent: { ok: true, ...payload },
  };
}

function modelErrorResult(code, message, extra) {
  const error = { code, message, ...(extra ?? {}) };
  return {
    isError: true,
    content: [{ type: "text", text: JSON.stringify({ ok: false, error }) }],
    structuredContent: { ok: false, error },
  };
}

function asObject(input) {
  return input && typeof input === "object" && !Array.isArray(input) ? input : null;
}

function boundedString(value, maxChars) {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > maxChars) return null;
  return trimmed;
}

function optionalNullableString(value, maxChars) {
  if (value === undefined || value === null) {
    return { ok: true, value: null };
  }
  if (typeof value !== "string") {
    return { ok: false };
  }
  const trimmed = value.trim();
  if (trimmed.length > maxChars) {
    return { ok: false };
  }
  return { ok: true, value: trimmed || null };
}

// The model catalog entry has both `id` and `model`; thread run configs carry
// the `model` value, so only that field is matched here.
function trimModel(entry) {
  if (!entry || typeof entry !== "object") {
    return null;
  }
  const supported = Array.isArray(entry.supportedReasoningEfforts)
    ? entry.supportedReasoningEfforts
        .map((option) => (typeof option === "string" ? option : option?.reasoningEffort))
        .filter((effort) => typeof effort === "string" && effort.length > 0)
    : [];
  return {
    id: typeof entry.id === "string" ? entry.id : "",
    model: typeof entry.model === "string" ? entry.model : "",
    modelProvider: typeof entry.modelProvider === "string" ? entry.modelProvider : null,
    displayName: typeof entry.displayName === "string" ? entry.displayName : "",
    description: typeof entry.description === "string" ? entry.description : "",
    contextWindow: typeof entry.contextWindow === "number" ? entry.contextWindow : null,
    defaultReasoningEffort:
      typeof entry.defaultReasoningEffort === "string" ? entry.defaultReasoningEffort : null,
    supportedReasoningEfforts: supported,
    isDefault: entry.isDefault === true,
  };
}

function appServerErrorMessage(error) {
  if (typeof error?.rpcMessage === "string" && error.rpcMessage.trim()) {
    return error.rpcMessage.trim();
  }
  if (error instanceof Error && error.message) {
    return error.message;
  }
  return String(error ?? "app-server request failed");
}

async function fetchAllModels(adapter, includeHidden) {
  const models = [];
  let cursor = null;
  for (let page = 0; page < MAX_MODEL_PAGES; page += 1) {
    const response = await adapter.listModels({
      includeHidden,
      ...(cursor ? { cursor } : {}),
    });
    const data = Array.isArray(response?.data) ? response.data : [];
    models.push(...data);
    const next = typeof response?.nextCursor === "string" && response.nextCursor
      ? response.nextCursor
      : null;
    if (!next || next === cursor) {
      break;
    }
    cursor = next;
  }
  return models;
}

async function executeListModels(input, { adapter }) {
  const args = asObject(input);
  if (!args) {
    return modelErrorResult("invalid_arguments", "list_models expects an object argument.");
  }
  if (Object.hasOwn(args, "includeHidden") && typeof args.includeHidden !== "boolean") {
    return modelErrorResult("invalid_arguments", "includeHidden must be a boolean.");
  }
  if (typeof adapter?.listModels !== "function") {
    return modelErrorResult("unavailable", "Model catalog is unavailable: listModels is not wired.");
  }
  try {
    const raw = await fetchAllModels(adapter, args.includeHidden === true);
    const models = raw.map(trimModel).filter((entry) => entry !== null);
    return modelOkResult({ models });
  } catch (error) {
    return modelErrorResult("app_server_error", appServerErrorMessage(error), {
      ...(error?.rpcCode != null ? { rpcCode: error.rpcCode } : {}),
    });
  }
}

async function executeSetModel(input, { threadId, adapter }) {
  const args = asObject(input);
  if (!args) {
    return modelErrorResult("invalid_arguments", "set_model expects an object argument.");
  }
  const model = boundedString(args.model, MAX_MODEL_CHARS);
  if (!model) {
    return modelErrorResult(
      "invalid_arguments",
      `model is required and must be a non-empty string of at most ${MAX_MODEL_CHARS} characters.`,
    );
  }
  if (args.modelProvider !== undefined) {
    if (typeof args.modelProvider !== "string" || !args.modelProvider.trim()) {
      return modelErrorResult("invalid_arguments", "modelProvider must be a non-empty string when provided.");
    }
    if (args.modelProvider.trim().length > MAX_PROVIDER_CHARS) {
      return modelErrorResult("invalid_arguments", "modelProvider is too long.");
    }
  }
  const reasoningEffort = optionalNullableString(args.reasoningEffort, MAX_EFFORT_CHARS);
  if (!reasoningEffort.ok) {
    return modelErrorResult("invalid_arguments", "reasoningEffort must be a string or null.");
  }
  const serviceTier = optionalNullableString(args.serviceTier, MAX_SERVICE_TIER_CHARS);
  if (!serviceTier.ok) {
    return modelErrorResult("invalid_arguments", "serviceTier must be a string or null.");
  }
  let targetThreadId;
  if (args.threadId !== undefined) {
    if (typeof args.threadId !== "string" || !args.threadId.trim()) {
      return modelErrorResult("invalid_arguments", "threadId must be a non-empty string when provided.");
    }
    if (args.threadId.trim().length > MAX_THREAD_ID_CHARS) {
      return modelErrorResult("invalid_arguments", "threadId is too long.");
    }
    targetThreadId = args.threadId.trim();
  } else {
    targetThreadId = typeof threadId === "string" && threadId.trim() ? threadId.trim() : null;
  }
  if (!targetThreadId) {
    return modelErrorResult("thread_required", "Core thread metadata is required.");
  }
  if (typeof adapter?.setThreadRunConfig !== "function") {
    return modelErrorResult("unavailable", "Model changes are unavailable: setThreadRunConfig is not wired.");
  }

  let modelProvider =
    typeof args.modelProvider === "string" ? args.modelProvider.trim() : null;
  if (!modelProvider) {
    if (typeof adapter?.listModels !== "function") {
      return modelErrorResult(
        "invalid_arguments",
        "modelProvider is required because the model catalog is unavailable. Call list_models and pass modelProvider explicitly.",
      );
    }
    let catalog;
    try {
      catalog = await fetchAllModels(adapter, /*includeHidden*/ true);
    } catch (error) {
      return modelErrorResult("app_server_error", appServerErrorMessage(error), {
        ...(error?.rpcCode != null ? { rpcCode: error.rpcCode } : {}),
      });
    }
    const providers = new Set();
    for (const entry of catalog) {
      if (entry?.model !== model) continue;
      if (typeof entry.modelProvider === "string" && entry.modelProvider.trim()) {
        providers.add(entry.modelProvider.trim());
      }
    }
    if (providers.size !== 1) {
      return modelErrorResult(
        "invalid_arguments",
        providers.size === 0
          ? `No catalog entry offers model "${model}". Call list_models and pass modelProvider explicitly.`
          : `Model "${model}" is offered by multiple providers (${[...providers].join(", ")}); call list_models and pass modelProvider explicitly.`,
      );
    }
    modelProvider = [...providers][0];
  }

  try {
    const result = await adapter.setThreadRunConfig({
      threadId: targetThreadId,
      model,
      modelProvider,
      reasoningEffort: reasoningEffort.value,
      serviceTier: serviceTier.value,
    });
    return modelOkResult({
      threadId: targetThreadId,
      runConfig: result?.runConfig ?? null,
    });
  } catch (error) {
    return modelErrorResult("app_server_error", appServerErrorMessage(error), {
      ...(error?.rpcCode != null ? { rpcCode: error.rpcCode } : {}),
    });
  }
}

// Execute one model tool call. `threadId` is the server-resolved calling
// thread (from MCP `_meta.threadId`). Always returns a complete MCP
// CallToolResult; nothing throws into the MCP transport.
async function executeModelTool(toolName, input, { threadId, adapter } = {}) {
  if (toolName === LIST_MODELS_TOOL_NAME) {
    return executeListModels(input, { adapter });
  }
  if (toolName === SET_MODEL_TOOL_NAME) {
    return executeSetModel(input, { threadId, adapter });
  }
  return modelErrorResult("unknown_tool", "Unknown model tool.");
}

module.exports = {
  MODEL_TOOLS,
  LIST_MODELS_TOOL_NAME,
  SET_MODEL_TOOL_NAME,
  isModelToolName,
  executeModelTool,
};
