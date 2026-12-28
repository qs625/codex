"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { randomUUID } = require("node:crypto");
const { createAcpClient, acpError } = require("./acpClient.cjs");
const {
  contextUsageFromAcpUsage,
  createAcpEventProjector,
  tokenUsageFromAcpUsage,
} = require("./acpEvents.cjs");
const { createAcpProviderCatalog } = require("./acpProviders.cjs");
const { prependExecutableDirsToEnv } = require("./acpExecutable.cjs");
const { DEFAULT_PROMPT_IDLE_MS, nowMs, nowSeconds } = require("./acpShared.cjs");

const CACHE_VERSION = 1;
const DEFAULT_IDLE_MS = 30 * 60 * 1000;
const MAX_CACHED_THREADS = 500;
const MAX_PERMISSION_TEXT = 4_000;

function readJsonFileSync(filePath) {
  try {
    const raw = fs.readFileSync(filePath, "utf8");
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? parsed : null;
  } catch {
    return null;
  }
}

function atomicWriteJson(filePath, value) {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  const tmp = `${filePath}.${process.pid}.${Date.now()}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(value, null, 2), "utf8");
  fs.renameSync(tmp, filePath);
}

function readObject(value) {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {};
}

// ACP `session/new` / `session/set_config_option` / `config_option_update`
// expose adapter-owned select lists. The model picker reads the `model` and
// `thought_level` categories; other categories (mode, speed, ...) stay in the
// projector untouched.
function configOptionFor(configOptions, category) {
  if (!Array.isArray(configOptions)) return null;
  return (
    configOptions.find(
      (option) => option && option.category === category,
    ) ?? null
  );
}

function configOptionCurrentValue(configOptions, category) {
  const option = configOptionFor(configOptions, category);
  return option && typeof option.currentValue === "string" && option.currentValue
    ? option.currentValue
    : null;
}

function acpModelsFromConfigOptions(configOptions, providerId) {
  const modelOption = configOptionFor(configOptions, "model");
  if (!modelOption || !Array.isArray(modelOption.options)) return [];
  const effortOption = configOptionFor(configOptions, "thought_level");
  const supportedReasoningEfforts = Array.isArray(effortOption?.options)
    ? effortOption.options
        .filter(
          (option) => option && typeof option.value === "string" && option.value,
        )
        .map((option) => ({
          reasoningEffort: option.value,
          description:
            typeof option.description === "string" ? option.description : "",
        }))
    : [];
  const defaultReasoningEffort =
    configOptionCurrentValue(configOptions, "thought_level") ??
    supportedReasoningEfforts[0]?.reasoningEffort ??
    "";
  return modelOption.options
    .filter((option) => option && typeof option.value === "string" && option.value)
    .map((option) => ({
      id: `${providerId}:${option.value}`,
      model: option.value,
      modelProvider: providerId,
      configured: false,
      displayName:
        typeof option.name === "string" && option.name
          ? option.name
          : option.value,
      description:
        typeof option.description === "string" ? option.description : "",
      hidden: false,
      supportedReasoningEfforts: supportedReasoningEfforts.map((entry) => ({
        ...entry,
      })),
      defaultReasoningEffort,
      serviceTiers: [],
      isDefault: false,
    }));
}

function extractPromptInputs(payload = {}) {
  const inputs = Array.isArray(payload.input)
    ? payload.input
    : payload.input
      ? [payload.input]
      : Array.isArray(payload.inputItems)
        ? payload.inputItems
        : [];
  const prompt = [];
  for (const input of inputs) {
    if (!input || typeof input !== "object") continue;
    if (input.type === "text" && typeof input.text === "string" && input.text) {
      prompt.push({ type: "text", text: input.text });
      continue;
    }
    if (input.type === "image" || input.type === "input_image") {
      const imageUrl =
        typeof input.image_url === "string" && input.image_url
          ? input.image_url
          : typeof input.url === "string" && input.url
            ? input.url
            : "";
      const match = imageUrl ? /^data:([^;]+);base64,(.*)$/s.exec(imageUrl) : null;
      if (match) {
        prompt.push({
          type: "image",
          mimeType: match[1],
          data: match[2],
        });
      }
      continue;
    }
    if (
      input.type === "conversationAnnotation" &&
      typeof input.comment === "string"
    ) {
      const comment = input.comment.trim();
      if (comment) {
        prompt.push({ type: "text", text: comment });
      }
      continue;
    }
    if (input.type === "skill" && input.name) {
      prompt.push({
        type: "text",
        text: `Use the ${input.name} skill${input.path ? ` at ${input.path}` : ""}.`,
      });
      continue;
    }
    if (input.type === "inter_agent") {
      const text = interAgentEnvelopeText(input);
      if (text) {
        prompt.push({ type: "text", text });
      }
    }
  }
  return prompt;
}

function textFromPrompt(prompt) {
  return prompt
    .filter((item) => item.type === "text")
    .map((item) => item.text)
    .join("\n");
}

// Inter-agent envelopes arrive as the client-owned `inter_agent` input kind.
// ACP adapters only understand plain prompts, so fold the envelope into the
// same model-visible text the native runtime uses (`inter_agent_envelope_text`).
function interAgentEnvelopeText(input) {
  const author = typeof input.author === "string" ? input.author.trim() : "";
  const recipient =
    typeof input.recipient === "string" ? input.recipient.trim() : "";
  const content = typeof input.content === "string" ? input.content.trim() : "";
  if (!author || !recipient || !content) {
    return null;
  }
  const operation =
    typeof input.operation === "string" && input.operation.trim()
      ? input.operation.trim()
      : "unknown";
  return [
    "Inter-agent communication received.",
    `Author: ${author}`,
    `Recipient: ${recipient}`,
    `Operation: ${operation}`,
    "Content:",
    content,
  ].join("\n");
}

function permissionKind(option) {
  const kind = typeof option?.kind === "string" ? option.kind : "";
  if (kind === "allow_once" || kind === "allow_always" || kind === "allow_session") {
    return kind;
  }
  if (kind === "reject_once" || kind === "reject_always") return kind;
  const id = String(option?.optionId ?? "").toLowerCase();
  if (id.includes("reject") || id.includes("cancel") || id.includes("deny")) {
    return "reject_once";
  }
  if (id.includes("always") || id.includes("session")) return "allow_always";
  return "allow_once";
}

function choosePermissionOption(options, decision) {
  const list = Array.isArray(options) ? options : [];
  const normalizedDecision =
    decision === "accept"
      ? "allow_once"
      : decision === "acceptForSession"
        ? "allow_always"
        : decision === "decline"
          ? "reject_once"
          : decision === "cancel"
            ? "cancel"
            : "cancel";
  if (normalizedDecision === "cancel") return null;
  if (normalizedDecision === "allow_always") {
    return (
      list.find((option) => permissionKind(option) === "allow_always") ??
      list.find((option) => permissionKind(option) === "allow_session") ??
      list.find((option) => permissionKind(option) === "allow_once") ??
      null
    );
  }
  if (normalizedDecision === "reject_once") {
    return (
      list.find((option) => permissionKind(option) === "reject_once") ??
      list.find((option) => permissionKind(option) === "reject_always") ??
      null
    );
  }
  return (
    list.find((option) => permissionKind(option) === "allow_once") ??
    list.find((option) => permissionKind(option) === "allow_always") ??
    list.find((option) => permissionKind(option) === "allow_session") ??
    null
  );
}

function formatToolCallForApproval(toolCall = {}) {
  const rawInput = readObject(toolCall.rawInput);
  const text = (value) =>
    typeof value === "string" && value.trim() ? value.trim() : null;
  // Prefer the adapter-provided human title, then the tool name, then an
  // MCP-style `server: tool` label from rawInput. Codex's `session/request_permission`
  // for an MCP tool carries `{ toolCallId, kind: "execute", status: "pending" }`
  // only (no title/name), while the preceding `tool_call` update has both
  // `title` and `rawInput` — falling back to `rawInput` keeps the approval
  // strip from degrading to a bare "ACP tool call".
  const serverTool =
    text(rawInput.server) && text(rawInput.tool)
      ? `${text(rawInput.server)}: ${text(rawInput.tool)}`
      : null;
  const title =
    text(toolCall.title) ??
    text(toolCall.name) ??
    serverTool ??
    text(rawInput.tool) ??
    "ACP tool call";
  const command =
    typeof rawInput.command === "string" && rawInput.command.trim()
      ? rawInput.command
      : title;
  const content = Array.isArray(toolCall.content)
    ? toolCall.content
        .map((entry) => {
          if (typeof entry === "string") return entry;
          if (entry?.type === "content" && entry.content?.type === "text") {
            return entry.content.text;
          }
          if (entry?.type === "text") return entry.text;
          return "";
        })
        .filter(Boolean)
        .join("\n")
    : "";
  return { command, title, rawInput, content };
}

/// Fill in the descriptive fields an ACP permission request omits. Codex's
/// `session/request_permission` for an MCP tool carries only
/// `{ toolCallId, kind, status }`; the tool call the adapter announced just
/// before it (`session/update` `tool_call`) has the title and rawInput. Pull
/// those from the projector so the approval strip names the tool instead of
/// showing the generic "ACP tool call".
function enrichToolCallForApproval(toolCall, projector) {
  const toolCallId =
    typeof toolCall.toolCallId === "string" && toolCall.toolCallId
      ? toolCall.toolCallId
      : null;
  if (!toolCallId || typeof projector?.toolItemFor !== "function") {
    return toolCall;
  }
  const item = projector.toolItemFor(toolCallId);
  if (!item) return toolCall;
  const hasTitle = typeof toolCall.title === "string" && toolCall.title.trim();
  const hasRawInput =
    toolCall.rawInput && typeof toolCall.rawInput === "object";
  if (hasTitle && hasRawInput) return toolCall;
  const rawInput =
    hasRawInput
      ? toolCall.rawInput
      : item.type === "commandExecution"
        ? { command: item.command }
        : item.type === "mcpToolCall"
          ? {
              ...(item.arguments && typeof item.arguments === "object"
                ? item.arguments
                : {}),
              server: item.server,
              tool: item.tool,
            }
          : item.arguments ?? null;
  const title =
    hasTitle
      ? toolCall.title
      : item.type === "mcpToolCall" && item.server && item.tool
        ? `${item.server}: ${item.tool}`
        : item.type === "commandExecution" && item.command
          ? item.command
          : item.tool ?? toolCall.name ?? toolCall.title;
  return { ...toolCall, title, rawInput };
}

function createAcpThreadService({
  resolver,
  providers = resolver
    ? createAcpProviderCatalog({ resolver })
    : createAcpProviderCatalog(),
  browserMcpServer,
  cachePath,
  emitNotification = () => {},
  emitRequest = () => {},
  hasLiveWindow = () => true,
  spawnImpl,
  now = Date.now,
  idleMs = DEFAULT_IDLE_MS,
  promptIdleMs = DEFAULT_PROMPT_IDLE_MS,
  warn = (...args) => console.warn(...args),
  clientFactory = createAcpClient,
} = {}) {
  if (!cachePath || typeof cachePath !== "string") {
    throw new Error("createAcpThreadService requires cachePath");
  }
  const cache = readCache();
  const threads = new Map();
  const pendingPermissions = new Map();
  const activePrompts = new Map();
  // Inputs accepted while a prompt is already running (the native
  // thread/input semantics: inject/queue rather than reject). Flushed in order
  // as each prompt settles.
  const queuedPrompts = new Map();
  const idleTimers = new Map();
  const closingThreads = new Map();
  let permissionSequence = 0;
  let cacheWriteScheduled = false;

  function readCache() {
    const parsed = readJsonFileSync(cachePath);
    if (!parsed || parsed.version !== CACHE_VERSION || !Array.isArray(parsed.threads)) {
      return { version: CACHE_VERSION, threads: [] };
    }
    return {
      version: CACHE_VERSION,
      threads: parsed.threads.filter(
        (entry) =>
          entry &&
          typeof entry.threadId === "string" &&
          typeof entry.sessionId === "string" &&
          typeof entry.providerId === "string",
      ),
    };
  }

  function persistCache() {
    cache.threads = cache.threads.slice(-MAX_CACHED_THREADS);
    try {
      atomicWriteJson(cachePath, cache);
    } catch (error) {
      warn("[acp] cache write failed", error?.message ?? error);
    }
  }

  function scheduleCachePersist() {
    if (cacheWriteScheduled) return;
    cacheWriteScheduled = true;
    queueMicrotask(() => {
      cacheWriteScheduled = false;
      persistCache();
    });
  }

  function cacheEntry(threadId) {
    return cache.threads.find((entry) => entry.threadId === threadId) ?? null;
  }

  function upsertCacheEntry(entry) {
    const index = cache.threads.findIndex(
      (candidate) => candidate.threadId === entry.threadId,
    );
    if (index >= 0) {
      cache.threads[index] = { ...cache.threads[index], ...entry };
    } else {
      cache.threads.push(entry);
    }
    scheduleCachePersist();
  }

  function removeCacheEntry(threadId) {
    cache.threads = cache.threads.filter((entry) => entry.threadId !== threadId);
    scheduleCachePersist();
  }

  function idleTouch(threadId) {
    // Never arm a timer for a thread that is already closing or gone: the
    // close path awaits `session/close` and would otherwise be re-armed by a
    // concurrent read/permission touch and leak a timer past teardown.
    if (!threads.has(threadId)) return;
    if (stateFor(threadId)?.closing) return;
    const existing = idleTimers.get(threadId);
    if (existing) clearTimeout(existing);
    if (!idleMs || idleMs <= 0) return;
    const timer = setTimeout(() => {
      idleTimers.delete(threadId);
      const state = stateFor(threadId);
      if (!state || state.closing) return;
      void closeThread(threadId, { reason: "idle" });
    }, idleMs);
    timer.unref?.();
    idleTimers.set(threadId, timer);
  }

  function clearIdle(threadId) {
    const timer = idleTimers.get(threadId);
    if (timer) clearTimeout(timer);
    idleTimers.delete(threadId);
  }

  function stateFor(threadId) {
    return threads.get(threadId) ?? null;
  }

  function isAcpThread(threadId) {
    if (typeof threadId !== "string" || !threadId) return false;
    if (threads.has(threadId)) return true;
    return Boolean(cacheEntry(threadId));
  }

  function providerForThread(threadId) {
    const state = stateFor(threadId);
    if (state) return providers.get(state.providerId);
    const cached = cacheEntry(threadId);
    return cached ? providers.get(cached.providerId) : null;
  }

  function cachedThread(threadId) {
    const entry = cacheEntry(threadId);
    if (!entry) return null;
    const provider = providers.get(entry.providerId);
    if (!provider) return null;
    const tokenUsage = entry.tokenUsage ?? null;
    const contextUsage = entry.contextUsage ?? null;
    return {
      id: entry.threadId,
      threadId: entry.threadId,
      sessionId: entry.sessionId,
      runtimeSessionId: entry.sessionId,
      forkedFromId: null,
      preview: entry.preview ?? "",
      ephemeral: false,
      modelProvider: provider.id,
      model: entry.model ?? null,
      reasoningEffort: entry.reasoningEffort ?? null,
      serviceTier: entry.serviceTier ?? null,
      createdAt: entry.createdAt ?? nowSeconds(now),
      updatedAt: entry.updatedAt ?? entry.createdAt ?? nowSeconds(now),
      lifecycleStatus: { type: "final", result: { type: "completed" } },
      path: null,
      cwd: entry.cwd,
      cliVersion: "",
      source: "appServer",
      threadSource: "user",
      agentNickname: null,
      agentRole: null,
      threadProviderId: provider.id,
      threadProviderKind: "acp",
      roleDescription: null,
      gitInfo: null,
      name: entry.name ?? null,
      skills: [],
      threadUsage:
        tokenUsage || contextUsage ? { tokenUsage, contextUsage } : null,
      tokenUsage,
      contextUsage,
      cacheUsage: null,
      stats: null,
      turns: Array.isArray(entry.turns) ? entry.turns : [],
      activeSubscriptionItems: [],
      activeCommandItems: [],
      effectiveInitContext: null,
    };
  }

  function listCachedThreads() {
    const seen = new Set();
    const result = [];
    for (const entry of cache.threads) {
      seen.add(entry.threadId);
      const live = stateFor(entry.threadId);
      result.push(live ? live.thread : cachedThread(entry.threadId));
    }
    for (const [threadId, state] of threads) {
      if (!seen.has(threadId)) result.push(state.thread);
    }
    return result.filter(Boolean);
  }

  function mcpServersFor(threadId) {
    if (!browserMcpServer?.issueThreadToken) {
      throw acpError(
        "acp_mcp_unavailable",
        "The Morpheus browser MCP server is unavailable; ACP threads require it.",
      );
    }
    const issued = browserMcpServer.issueThreadToken(threadId, { kind: "acp" });
    const endpoint = browserMcpServer.getInternalEndpoint?.();
    if (!issued?.token) {
      throw acpError(
        "acp_mcp_unavailable",
        "The Morpheus browser MCP endpoint is unavailable.",
      );
    }
    let mcpUrl = null;
    if (typeof browserMcpServer.getEndpoint === "function") {
      mcpUrl = browserMcpServer.getEndpoint();
    } else if (typeof endpoint === "string" && endpoint) {
      const base = endpoint.replace(INTERNAL_TOKEN_PATH_SUFFIX, "");
      mcpUrl = base.endsWith("/mcp")
        ? base
        : `${base.replace(/\/$/, "")}/mcp`;
    }
    if (!mcpUrl) {
      throw acpError(
        "acp_mcp_unavailable",
        "The Morpheus browser MCP endpoint is unavailable.",
      );
    }
    return {
      token: issued.token,
      servers: [
        {
          name: "morpheus_browser",
          type: "http",
          url: mcpUrl,
          headers: [
            {
              name: "Authorization",
              value: `Bearer ${issued.token}`,
            },
          ],
        },
      ],
    };
  }

  function buildSessionParams({ cwd, mcpServers, provider, sessionId = null }) {
    const adapter = provider.adapter;
    const params = {
      cwd,
      mcpServers,
    };
    if (adapter.sessionMeta) params._meta = adapter.sessionMeta;
    if (sessionId) params.sessionId = sessionId;
    return params;
  }

  function createAdapterState({ threadId, provider, cwd, sessionId = null }) {
    const providerAdapter = provider.adapter;
    const projector = createAcpEventProjector({
      threadId,
      providerId: provider.id,
      cwd,
      now,
      emit: (notification) => emitNotification(threadId, notification),
    });
    projector.sessionId = sessionId;
    const state = {
      threadId,
      providerId: provider.id,
      provider,
      cwd,
      sessionId,
      client: null,
      projector,
      thread: projector.threadSnapshot({
        sessionId: sessionId ?? threadId,
        runtimeSessionId: sessionId ?? threadId,
        cwd,
      }),
      activeTurnId: null,
      closing: false,
    };

    const inheritedEnv = { ...process.env };
    delete inheritedEnv.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN;
    delete inheritedEnv.MORPHEUS_BROWSER_MCP_INTERNAL_URL;
    const client = clientFactory({
      command: providerAdapter.command,
      args: providerAdapter.args,
      cwd,
      env: prependExecutableDirsToEnv(
        {
          ...inheritedEnv,
          ...providerAdapter.env,
        },
        providerAdapter.resolvedDirs ?? [],
      ),
      secrets: [browserMcpServer?.getAdminEnvironment?.()?.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN],
      spawnImpl,
      onNotification: (params, method) => {
        if (method === "auth/status_update" || method === "_auth/status_update") {
          projector.handleNotification(method, params);
          syncThreadFromProjector(state);
          return;
        }
        if (params?.update?.sessionUpdate) {
          const beforeModel = state.thread.model;
          const beforeEffort = state.thread.reasoningEffort;
          projector.handleUpdate(params);
          syncThreadFromProjector(state);
          if (
            state.thread.model !== beforeModel ||
            state.thread.reasoningEffort !== beforeEffort
          ) {
            saveThreadCache(state);
            emitThreadRunConfigUpdated(state);
          }
        }
      },
      onPermissionRequest: ({ params }) => {
        return handlePermissionRequest(state, params);
      },
      onUnexpectedRequest: () => {},
      onExit: (facts) => {
        if (state.client !== client) return;
        state.client = null;
        if (!state.closing && !facts?.closing) {
          for (const pending of [...pendingPermissions.values()]) {
            if (pending.threadId === threadId) {
              pendingPermissions.delete(pending.requestId);
              try {
                pending.resolve({ outcome: { outcome: "cancelled" } });
              } catch {
                // Ignore a permission already settled.
              }
              emitNotification(threadId, {
                method: "serverRequest/resolved",
                params: { threadId, requestId: pending.requestId },
              });
            }
          }
          if (state.activeTurnId) {
            projector.endPrompt({
              stopReason: "error",
              error: new Error(facts?.stderrTail || "ACP adapter exited unexpectedly"),
            });
            syncThreadFromProjector(state);
            state.activeTurnId = null;
            activePrompts.delete(threadId);
          }
          queuedPrompts.delete(threadId);
          // Only persist a thread that actually got a session: an adapter that
          // died before session/new must not leave a sessionId-less cache row.
          if (state.sessionId) saveThreadCache(state);
          // Drop the dead state so the next request resumes from the cached
          // session instead of failing forever with acp_not_connected.
          threads.delete(threadId);
        }
      },
      onStderr: (chunk) => {
        if (chunk.trim()) {
          warn("[acp] adapter stderr", chunk.trim().slice(-2_000));
        }
      },
    });
    state.client = client;
    return state;
  }

  function registerSession(state) {
    threads.set(state.threadId, state);
    state.thread.sessionId = state.sessionId ?? state.thread.sessionId;
    state.thread.runtimeSessionId = state.thread.sessionId;
    state.thread.updatedAt = nowSeconds(now);
    idleTouch(state.threadId);
  }

  function syncThreadFromProjector(state) {
    const projector = state.projector;
    state.thread.turns = projector.turnsSnapshot();
    state.thread.sessionId = projector.sessionId ?? state.thread.sessionId;
    state.thread.runtimeSessionId = state.thread.sessionId;
    state.thread.updatedAt = nowSeconds(now);
    if (projector.lifecycleStatus) {
      state.thread.lifecycleStatus = projector.lifecycleStatus;
    }
    if (projector.title) state.thread.name = projector.title;
    if (projector.usage) {
      const tokenUsage = tokenUsageFromAcpUsage(projector.usage);
      const contextUsage = contextUsageFromAcpUsage(projector.usage);
      state.thread.tokenUsage = tokenUsage;
      state.thread.contextUsage = contextUsage;
      state.thread.threadUsage = { tokenUsage, contextUsage };
    }
    const configOptions = projector.configOptions ?? [];
    if (configOptions.length > 0) {
      const model = configOptionCurrentValue(configOptions, "model");
      const effort = configOptionCurrentValue(configOptions, "thought_level");
      if (model) state.thread.model = model;
      if (effort) state.thread.reasoningEffort = effort;
    }
  }

  function emitThreadRunConfigUpdated(state) {
    // `thread/runConfig/updated` requires a concrete model: an empty model
    // would blank the runtime overlay the renderer reads.
    if (!state.thread.model) return null;
    const runConfig = {
      model: state.thread.model,
      modelProvider: state.thread.modelProvider ?? state.providerId,
      reasoningEffort: state.thread.reasoningEffort || null,
      serviceTier: state.thread.serviceTier ?? null,
    };
    emitNotification(state.threadId, {
      method: "thread/runConfig/updated",
      params: { threadId: state.threadId, runConfig },
    });
    return runConfig;
  }

  async function applyConfigOptionValue(state, category, value) {
    if (typeof value !== "string" || !value) return false;
    const options = state.projector.configOptions ?? [];
    const option = configOptionFor(options, category);
    if (!option || !Array.isArray(option.options)) return false;
    if (!option.options.some((entry) => entry && entry.value === value)) {
      return false;
    }
    if (option.currentValue === value) return false;
    const result = await state.client.request(
      "session/set_config_option",
      { sessionId: state.sessionId, configId: option.id, value },
      {
        timeoutMs: state.client.limits.resumeMs,
        phase: "session/set_config_option",
      },
    );
    if (Array.isArray(result?.configOptions)) {
      state.projector.setConfigOptions(result.configOptions);
    } else {
      state.projector.setConfigOptions(
        options.map((entry) =>
          entry && entry.id === option.id
            ? { ...entry, currentValue: value }
            : entry,
        ),
      );
    }
    return true;
  }

  // The model picker reads the last known adapter catalog. A live session
  // answers from its projector; a cached thread answers from the configOptions
  // saved with it (resuming just to open the picker would spawn an adapter on
  // every thread selection). A cache entry written before configOptions were
  // persisted has no catalog at all, so that one legacy case resumes once.
  async function listModelsForThread(threadId) {
    let state = stateFor(threadId);
    const entry = cacheEntry(threadId);
    const legacyCache = Boolean(entry) && !Array.isArray(entry.configOptions);
    if (legacyCache && (!state || !state.client || state.client.exited)) {
      try {
        state = await ensureState(threadId, { resume: true });
      } catch (error) {
        warn(
          "[acp] model/list could not resume a legacy thread",
          error?.message ?? error,
        );
      }
    }
    const configOptions = state
      ? state.projector.configOptions ?? []
      : entry?.configOptions ?? [];
    const providerId = state?.providerId ?? entry?.providerId ?? "";
    return acpModelsFromConfigOptions(configOptions, providerId);
  }

  function saveThreadCache(state) {
    const tokenUsage = state.projector.usage
      ? tokenUsageFromAcpUsage(state.projector.usage)
      : state.thread.tokenUsage ?? null;
    const contextUsage = state.projector.usage
      ? contextUsageFromAcpUsage(state.projector.usage)
      : state.thread.contextUsage ?? null;
    upsertCacheEntry({
      threadId: state.threadId,
      sessionId: state.sessionId,
      providerId: state.providerId,
      cwd: state.cwd,
      name: state.projector.title ?? state.thread.name ?? null,
      createdAt: state.thread.createdAt,
      updatedAt: nowSeconds(now),
      preview: state.thread.preview ?? "",
      turns: state.thread.turns ?? [],
      model: state.thread.model ?? null,
      reasoningEffort: state.thread.reasoningEffort ?? null,
      serviceTier: state.thread.serviceTier ?? null,
      configOptions: state.projector.configOptions ?? [],
      tokenUsage,
      contextUsage,
    });
  }

  function permissionApprovalRequest(state, params) {
    const requestId = `acp:${state.threadId}:${++permissionSequence}`;
    const toolCall = enrichToolCallForApproval(
      readObject(params.toolCall),
      state.projector,
    );
    const options = Array.isArray(params.options) ? params.options : [];
    const formatted = formatToolCallForApproval(toolCall);
    const turnId =
      state.activeTurnId ??
      state.projector.currentTurn?.id ??
      `acp-pending-${state.threadId}`;
    const itemId =
      typeof toolCall.toolCallId === "string" && toolCall.toolCallId
        ? toolCall.toolCallId
        : `acp-permission-${permissionSequence}`;
    const base = {
      threadId: state.threadId,
      turnId,
      itemId,
      reason:
        typeof toolCall.title === "string"
          ? toolCall.title.slice(0, MAX_PERMISSION_TEXT)
          : null,
      startedAtMs: nowMs(now),
    };
    let request;
    if (
      toolCall.kind === "edit" ||
      toolCall.kind === "delete" ||
      toolCall.kind === "move" ||
      /file|edit|write|patch/i.test(String(toolCall.title ?? ""))
    ) {
      request = {
        id: requestId,
        method: "item/fileChange/requestApproval",
        params: {
          ...base,
          grantRoot: state.cwd,
        },
      };
    } else {
      request = {
        id: requestId,
        method: "item/commandExecution/requestApproval",
        params: {
          ...base,
          command: formatted.command.slice(0, MAX_PERMISSION_TEXT),
          cwd: state.cwd,
          availableDecisions: ["accept", "acceptForSession", "decline", "cancel"],
        },
      };
    }
    const pending = {
      requestId,
      threadId: state.threadId,
      options,
      createdAt: nowMs(now),
    };
    pendingPermissions.set(requestId, pending);
    return request;
  }

  function handlePermissionRequest(state, params) {
    return new Promise((resolve) => {
      if (!hasLiveWindow()) {
        resolve({ outcome: { outcome: "cancelled" } });
        return;
      }
      const request = permissionApprovalRequest(state, params);
      const pending = pendingPermissions.get(request.id);
      pending.resolve = resolve;
      emitRequest(state.threadId, request);
      idleTouch(state.threadId);
    });
  }

  function settlePermission(requestId, result, { rejectMessage = null } = {}) {
    const pending = pendingPermissions.get(requestId);
    if (!pending) {
      throw acpError(
        "acp_permission_not_pending",
        "the ACP permission request is no longer pending",
      );
    }
    pendingPermissions.delete(requestId);
    const outcome = rejectMessage
      ? { outcome: { outcome: "cancelled" } }
      : (() => {
          const decision =
            typeof result?.decision === "string" ? result.decision : "cancel";
          const option = choosePermissionOption(pending.options, decision);
          return option
            ? {
                outcome: {
                  outcome: "selected",
                  optionId: option.optionId,
                },
              }
            : { outcome: { outcome: "cancelled" } };
        })();
    emitNotification(pending.threadId, {
      method: "serverRequest/resolved",
      params: { threadId: pending.threadId, requestId },
    });
    pending.resolve(outcome);
    return { ok: true };
  }

  async function initializeClient(state) {
    if (!state.client) throw acpError("acp_not_connected", "ACP adapter is not running");
    if (!state.initialized) {
      const initialized = await state.client.initialize();
      state.initializeResult = initialized;
      state.initialized = true;
    }
    return state.initializeResult;
  }

  async function createSession(state, { resumed = false, load = false } = {}) {
    await initializeClient(state);
    const mcp = mcpServersFor(state.threadId);
    state.client.rememberSecret?.(mcp.token);
    const sessionId = state.sessionId ?? randomUUID();
    const params = buildSessionParams({
      cwd: state.cwd,
      mcpServers: mcp.servers,
      provider: state.provider,
      sessionId: resumed || load ? sessionId : null,
    });
    const method = resumed
      ? "session/resume"
      : load
        ? "session/load"
        : "session/new";
    let result;
    const loadingReplay = Boolean(load);
    const requestedSessionId = sessionId;
    try {
      if (loadingReplay) {
        state.projector.beginReplay({ existingThread: state.thread });
      }
      result = await state.client.request(method, params, {
        timeoutMs: resumed || load ? state.client.limits.resumeMs : state.client.limits.newSessionMs,
        phase: method,
      });
      if (loadingReplay) {
        state.projector.endReplay({ finalize: false });
        state.thread.turns = state.projector.turnsSnapshot();
      }
    } catch (error) {
      if (loadingReplay) {
        state.projector.endReplay({ finalize: false });
      }
      if (resumed) {
        // `session/resume` is not supported by every adapter. Keep the
        // requested session id and fall back to `session/load`, which
        // replays history and must therefore be deduplicated.
        state.sessionId = requestedSessionId;
        state.projector.sessionId = requestedSessionId;
        state.initialized = true;
        return createSession(state, { resumed: false, load: true });
      }
      throw error;
    }
    state.sessionId =
      typeof result?.sessionId === "string" && result.sessionId
        ? result.sessionId
        : sessionId;
    state.projector.sessionId = state.sessionId;
    state.thread.sessionId = state.sessionId;
    state.thread.runtimeSessionId = state.sessionId;
    if (result?.modes) {
      state.projector.handleUpdate({
        sessionId: state.sessionId,
        update: {
          sessionUpdate: "current_mode_update",
          ...result.modes,
        },
      });
    }
    if (Array.isArray(result?.configOptions)) {
      state.projector.setConfigOptions(result.configOptions);
    }
    const defaultMode =
      state.provider.adapter.defaultMode ??
      (state.providerId === "claude-acp" ? "default" : null);
    const currentMode = state.projector.modeId;
    const modeToSet =
      state.providerId === "claude-acp"
        ? currentMode !== "default" && currentMode !== "plan"
          ? "default"
          : null
        : state.providerId === "traex-acp"
          ? currentMode !== "plan"
            ? "plan"
            : null
          : defaultMode && currentMode !== defaultMode
            ? defaultMode
            : null;
    if (modeToSet && (state.providerId !== "traex-acp" || state.provider.adapter.allowedModes?.includes(modeToSet))) {
      try {
        await state.client.request(
          "session/set_mode",
          { sessionId: state.sessionId, modeId: modeToSet },
          { timeoutMs: state.client.limits.resumeMs, phase: "session/set_mode" },
        );
        state.projector.handleUpdate({
          sessionId: state.sessionId,
          update: { sessionUpdate: "current_mode_update", currentModeId: modeToSet },
        });
      } catch (error) {
        if (state.providerId === "claude-acp" || state.providerId === "traex-acp") {
          throw acpError(
            "acp_mode_required",
            `Unable to enforce the safe ACP mode ${modeToSet}: ${error?.message ?? error}`,
            { phase: "session/set_mode" },
          );
        }
      }
    }
    registerSession(state);
    // A freshly created/resumed session is idle until a prompt starts. Pin
    // the projector status so later metadata updates cannot revert the
    // thread from completed back to initializing.
    state.projector.lifecycleStatus = {
      type: "final",
      result: { type: "completed" },
    };
    syncThreadFromProjector(state);
    saveThreadCache(state);
    return result;
  }

  async function disposeFailedState(state) {
    if (!state) return;
    if (state.client) {
      try {
        await state.client.close({ sendSessionClose: false });
      } catch {}
      state.client = null;
    }
    try {
      browserMcpServer?.revokeThreadToken?.(state.threadId);
    } catch {}
  }

  function startPrompt(state, prompt) {
    const started = state.projector.beginPrompt({
      userText: textFromPrompt(prompt),
      resumed: false,
    });
    const turn = state.projector.currentTurn;
    state.activeTurnId = started.turnId;
    const promptPromise = state.client.request(
      "session/prompt",
      { sessionId: state.sessionId, prompt },
      {
        timeoutMs: promptIdleMs,
        phase: "session/prompt",
        onActivity: () => {
          state.thread.updatedAt = nowSeconds(now);
        },
      },
    );
    // Identity token for this in-flight prompt: the map only needs to tell
    // "is this still the active prompt for the thread?" so the promise chain
    // does not re-enter after a newer prompt took over.
    const active = { threadId: state.threadId };
    activePrompts.set(state.threadId, active);
    idleTouch(state.threadId);
    void promptPromise
      .then((result) => {
        if (activePrompts.get(state.threadId) !== active) return;
        state.projector.endPrompt({
          stopReason: result?.stopReason ?? "end_turn",
        });
        syncThreadFromProjector(state);
        state.activeTurnId = null;
        saveThreadCache(state);
      })
      .catch((error) => {
        if (activePrompts.get(state.threadId) !== active) return;
        state.projector.endPrompt({ stopReason: "error", error });
        syncThreadFromProjector(state);
        state.activeTurnId = null;
        saveThreadCache(state);
      })
      .finally(() => {
        if (activePrompts.get(state.threadId) === active) {
          activePrompts.delete(state.threadId);
          flushQueuedPrompt(state.threadId);
        }
        idleTouch(state.threadId);
      });
    return turn;
  }

  function flushQueuedPrompt(threadId) {
    const queue = queuedPrompts.get(threadId);
    if (!queue || queue.length === 0) return;
    const next = queue.shift();
    if (queue.length === 0) queuedPrompts.delete(threadId);
    const state = stateFor(threadId);
    if (state && state.client && !state.client.exited && !state.closing) {
      startPrompt(state, next);
      return;
    }
    void ensureState(threadId, { resume: true })
      .then((resumed) => {
        if (stateFor(threadId) !== resumed || activePrompts.has(threadId)) {
          // Another prompt took over; put the queued input back at the front.
          const pending = queuedPrompts.get(threadId) ?? [];
          pending.unshift(next);
          queuedPrompts.set(threadId, pending);
          return;
        }
        startPrompt(resumed, next);
      })
      .catch((error) => {
        warn("[acp] queued prompt could not resume the adapter", error?.message ?? error);
      });
  }

  async function ensureState(threadId, { resume = false } = {}) {
    const existing = stateFor(threadId);
    if (existing) {
      if (!existing.client || existing.client.exited) {
        throw acpError("acp_not_connected", "ACP adapter is not running");
      }
      if (!existing.sessionId) {
        const entry = cacheEntry(threadId);
        if (entry) existing.sessionId = entry.sessionId;
      }
      if (!existing.initialized || (!existing.sessionId && resume)) {
        await createSession(existing, { resumed: Boolean(existing.sessionId) });
      }
      return existing;
    }
    const cached = cacheEntry(threadId);
    if (!cached) {
      throw acpError("acp_unknown_thread", "unknown ACP thread");
    }
    const provider = providers.get(cached.providerId);
    if (!provider) {
      throw acpError("acp_unknown_provider", "unknown ACP provider");
    }
    if (provider.available === false) {
      throw acpError(
        provider.unavailableCode || "acp_provider_unavailable",
        provider.unavailableReason || "ACP provider is unavailable",
      );
    }
    const state = createAdapterState({
      threadId,
      provider,
      cwd: cached.cwd,
      sessionId: cached.sessionId,
    });
    state.thread.createdAt = cached.createdAt ?? state.thread.createdAt;
    state.thread.name = cached.name ?? null;
    state.thread.model = cached.model ?? null;
    state.thread.reasoningEffort = cached.reasoningEffort ?? null;
    state.thread.serviceTier = cached.serviceTier ?? null;
    state.thread.turns = Array.isArray(cached.turns) ? cached.turns : [];
    state.thread.tokenUsage = cached.tokenUsage ?? null;
    state.thread.contextUsage = cached.contextUsage ?? null;
    state.thread.threadUsage = {
      tokenUsage: state.thread.tokenUsage,
      contextUsage: state.thread.contextUsage,
    };
    state.thread.lifecycleStatus = { type: "final", result: { type: "completed" } };
    state.projector.setExistingTurns(state.thread.turns);
    try {
      await createSession(state, { resumed: true });
    } catch (error) {
      await disposeFailedState(state);
      throw error;
    }
    return state;
  }

  async function createThread(payload = {}) {
    const providerId =
      typeof payload.threadProvider === "string" ? payload.threadProvider : "";
    const provider = providers.get(providerId);
    if (!provider) {
      throw acpError("acp_unknown_provider", `unknown ACP provider: ${providerId}`);
    }
    if (provider.available === false) {
      throw acpError(
        provider.unavailableCode || "acp_provider_unavailable",
        provider.unavailableReason || `${provider.displayName} is unavailable`,
      );
    }
    const cwd =
      typeof payload.cwd === "string" && payload.cwd.trim()
        ? payload.cwd.trim()
        : process.cwd();
    const threadId = `acp-${randomUUID()}`;
    const requestedName =
      typeof payload.name === "string" && payload.name.trim()
        ? payload.name.trim()
        : null;
    const state = createAdapterState({
      threadId,
      provider,
      cwd,
    });
    state.thread.name = requestedName;
    try {
      await createSession(state, { resumed: false });
    } catch (error) {
      await disposeFailedState(state);
      throw error;
    }
    if (requestedName) {
      try {
        await state.client.request(
          "session/set_title",
          { sessionId: state.sessionId, title: requestedName },
          { timeoutMs: state.client.limits.resumeMs, phase: "session/set_title" },
        );
      } catch {
        // Older adapters may not expose session/set_title.
      }
    }
    state.thread.name = requestedName || state.projector.title || null;
    state.thread.lifecycleStatus = {
      type: "final",
      result: { type: "completed" },
    };
    saveThreadCache(state);
    emitNotification(threadId, {
      method: "thread/started",
      params: { thread: state.thread },
    });
    return { thread: state.thread, providerId: provider.id };
  }

  async function readThread(threadId, { includeTurns = true } = {}) {
    const state = stateFor(threadId);
    if (state) {
      idleTouch(threadId);
      return {
        thread: {
          ...state.thread,
          turns: includeTurns ? state.thread.turns : [],
        },
      };
    }
    const cached = cachedThread(threadId);
    if (!cached) {
      throw acpError("acp_unknown_thread", "unknown ACP thread");
    }
    return {
      thread: {
        ...cached,
        turns: includeTurns ? cached.turns : [],
      },
    };
  }

  async function sendInput(payload = {}) {
    const threadId = payload.threadId;
    if (typeof threadId !== "string" || !threadId) {
      throw acpError("acp_invalid_arguments", "sendInput requires threadId");
    }
    const prompt = extractPromptInputs(payload);
    if (prompt.length === 0) {
      throw acpError("acp_invalid_arguments", "sendInput requires non-empty input");
    }
    if (activePrompts.has(threadId)) {
      // Native thread/input accepts input while a turn is running; ACP has no
      // in-turn steer, so queue it and start the next prompt when this turn
      // settles instead of failing the followup.
      const queue = queuedPrompts.get(threadId) ?? [];
      queue.push(prompt);
      queuedPrompts.set(threadId, queue);
      return { queued: true };
    }
    const state = await ensureState(threadId, { resume: true });
    const turn = startPrompt(state, prompt);
    return {
      turn: {
        ...turn,
        items: Array.isArray(turn?.items)
          ? turn.items.map((item) => ({ ...item }))
          : [],
      },
    };
  }

  async function interruptTurn(threadId) {
    const state = stateFor(threadId);
    if (!state) return { ok: true };
    for (const pending of [...pendingPermissions.values()]) {
      if (pending.threadId !== threadId) continue;
      pendingPermissions.delete(pending.requestId);
      try {
        pending.resolve({ outcome: { outcome: "cancelled" } });
      } catch {
        // Ignore a permission already settled.
      }
      emitNotification(threadId, {
        method: "serverRequest/resolved",
        params: { threadId, requestId: pending.requestId },
      });
    }
    if (state.client && state.sessionId) {
      try {
        state.client.notify("session/cancel", { sessionId: state.sessionId });
      } catch {
        // The adapter may have exited already.
      }
    }
    return { ok: true };
  }

  async function setRunConfig(payload = {}) {
    const threadId = payload.threadId;
    if (!isAcpThread(threadId)) {
      throw acpError("acp_unknown_thread", "unknown ACP thread");
    }
    let state = stateFor(threadId);
    const entry = cacheEntry(threadId);
    const runConfig = {
      model: payload.runConfig?.model ?? "",
      modelProvider:
        payload.runConfig?.modelProvider ??
        state?.providerId ??
        entry?.providerId,
      reasoningEffort: payload.runConfig?.reasoningEffort || null,
      serviceTier: payload.runConfig?.serviceTier ?? null,
    };
    // ACP adapters expose model selection through `session/set_config_option`;
    // a cached-only thread must resume its session first so the adapter owns
    // the new model. Resuming also refreshes the config option catalog.
    if (entry && (!state || !state.client || state.client.exited)) {
      state = await ensureState(threadId, { resume: true });
    }
    if (state) {
      const options = state.projector.configOptions ?? [];
      const hasModelOption = Boolean(configOptionFor(options, "model"));
      const hasEffortOption = Boolean(
        configOptionFor(options, "thought_level"),
      );
      // ACP adapters without configOptions (older adapters, traex) keep the
      // previous local-only run-config bookkeeping.
      if (hasModelOption) {
        await applyConfigOptionValue(state, "model", runConfig.model);
      } else if (runConfig.model) {
        state.thread.model = runConfig.model;
      }
      if (hasEffortOption) {
        await applyConfigOptionValue(
          state,
          "thought_level",
          runConfig.reasoningEffort,
        );
      } else if (runConfig.reasoningEffort) {
        state.thread.reasoningEffort = runConfig.reasoningEffort;
      }
      // The adapter's response (or a `config_option_update`) is the source of
      // truth for the live model/effort values: a rejected value must not be
      // reported as applied.
      const currentModel = configOptionCurrentValue(
        state.projector.configOptions ?? [],
        "model",
      );
      const currentEffort = configOptionCurrentValue(
        state.projector.configOptions ?? [],
        "thought_level",
      );
      if (currentModel) state.thread.model = currentModel;
      if (currentEffort) state.thread.reasoningEffort = currentEffort;
      state.thread.modelProvider = runConfig.modelProvider;
      state.thread.serviceTier = runConfig.serviceTier;
      runConfig.model = state.thread.model ?? "";
      runConfig.reasoningEffort = state.thread.reasoningEffort || null;
      saveThreadCache(state);
    }
    if (!state && entry) {
      upsertCacheEntry({
        ...entry,
        model: runConfig.model || null,
        reasoningEffort: runConfig.reasoningEffort ?? null,
        updatedAt: nowSeconds(now),
      });
    }
    if (runConfig.model) {
      emitNotification(threadId, {
        method: "thread/runConfig/updated",
        params: { threadId, runConfig },
      });
    }
    return { runConfig };
  }

  async function closeThread(threadId, { reason = "close" } = {}) {
    // One teardown per thread: a concurrent close (idle timer + user action)
    // must not send `session/close` or rewrite the cache twice.
    const inFlight = closingThreads.get(threadId);
    if (inFlight) return inFlight;
    clearIdle(threadId);
    browserMcpServer?.revokeThreadToken?.(threadId);
    const state = stateFor(threadId);
    if (!state) return { ok: true };
    const closePromise = (async () => {
      state.closing = true;
      for (const pending of [...pendingPermissions.values()]) {
        if (pending.threadId !== threadId) continue;
        pendingPermissions.delete(pending.requestId);
        try {
          pending.resolve({ outcome: { outcome: "cancelled" } });
        } catch {
          // Ignore.
        }
        emitNotification(threadId, {
          method: "serverRequest/resolved",
          params: { threadId, requestId: pending.requestId },
        });
      }
      if (state.client) {
        try {
          if (state.sessionId) {
            await state.client.request(
              "session/close",
              { sessionId: state.sessionId },
              { timeoutMs: state.client.limits.closeMs, phase: "session/close" },
            );
          }
        } catch {
          // Best-effort.
        }
        await state.client.close({ sendSessionClose: false }).catch(() => {});
      }
      threads.delete(threadId);
      activePrompts.delete(threadId);
      queuedPrompts.delete(threadId);
      saveThreadCache(state);
      if (reason === "archive" || reason === "delete") {
        removeCacheEntry(threadId);
      }
      return { ok: true };
    })();
    closingThreads.set(threadId, closePromise);
    try {
      return await closePromise;
    } finally {
      closingThreads.delete(threadId);
    }
  }

  async function archiveThread(threadId) {
    browserMcpServer?.revokeThreadToken?.(threadId);
    await closeThread(threadId, { reason: "archive" });
    removeCacheEntry(threadId);
    browserMcpServer?.forgetThreadKind?.(threadId);
    emitNotification(threadId, {
      method: "thread/archived",
      params: { threadId },
    });
    return { ok: true };
  }

  async function deleteThread(threadId) {
    browserMcpServer?.revokeThreadToken?.(threadId);
    await closeThread(threadId, { reason: "delete" });
    removeCacheEntry(threadId);
    browserMcpServer?.forgetThreadKind?.(threadId);
    return { deletedThreadIds: [threadId] };
  }

  async function respondServerRequest(requestId, result) {
    return settlePermission(requestId, result);
  }

  async function rejectServerRequest(requestId, message) {
    return settlePermission(requestId, null, { rejectMessage: message || "rejected" });
  }

  async function unsubscribeThread(threadId) {
    return { status: "unsubscribed" };
  }

  async function request(method, params = {}) {
    const threadId = params?.threadId;
    switch (method) {
      case "thread/list":
        return { data: listCachedThreads(), nextCursor: null };
      case "thread/read":
        return readThread(threadId, { includeTurns: params.includeTurns !== false });
      case "thread/input":
        return sendInput(params);
      case "turn/interrupt":
        return interruptTurn(threadId);
      case "thread/unsubscribe":
        return unsubscribeThread(threadId);
      case "thread/archive":
        return archiveThread(threadId);
      case "agent/delete":
        return deleteThread(threadId);
      case "thread/runConfig/set":
        return setRunConfig(params);
      case "model/list":
        return { data: await listModelsForThread(threadId) };
      // ACP threads have no goal concept. The renderer calls `thread/goal/get`
      // on every thread selection, so it must answer "no goal" (a rejection
      // would paint an error strip on every ACP thread); `clear` is a no-op.
      // `set` is an explicit user action, so it fails loudly rather than
      // pretending a goal was stored.
      case "thread/goal/get":
        return { goal: null };
      case "thread/goal/clear":
        return { cleared: false };
      case "thread/goal/set":
        throw acpError(
          "acp_unsupported",
          `ACP threads do not support ${method}`,
          { method },
        );
      case "thread/compact/start":
        return { ok: true, skipped: true };
      default:
        throw acpError(
          "acp_unsupported",
          `ACP threads do not support ${method}`,
          { method },
        );
    }
  }

  async function closeAll(reason = "application exit") {
    const ids = [...threads.keys()];
    await Promise.all(ids.map((threadId) => closeThread(threadId, { reason }).catch(() => {})));
  }

  return {
    isAcpThread,
    listCachedThreads,
    providers,
    createThread,
    readThread,
    sendInput,
    interruptTurn,
    setRunConfig,
    closeThread,
    archiveThread,
    deleteThread,
    respondServerRequest,
    rejectServerRequest,
    request,
    closeAll,
    getThreadToken: (threadId) => browserMcpServer?.issueThreadToken?.(threadId, { kind: "acp" }),
    providerForThread,
    stateFor,
    pendingPermissions,
    _cache: cache,
  };
}

const INTERNAL_TOKEN_PATH_SUFFIX = "/internal/mcp-thread-token";

module.exports = {
  choosePermissionOption,
  createAcpThreadService,
  extractPromptInputs,
};
