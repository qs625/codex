"use strict";

const { errorMessage } = require("./errorMessage.cjs");

// Client-side inter-agent tools: spawn_agent / followup_task / list_agents /
// read_agent / close_agent.
//
// The tool specs are published by the in-process `morpheus_browser` MCP server
// (see `browserMcpTools.cjs`), so schema changes reach existing threads after
// an app-server restart. Execution lands here: agent identity (path tree,
// parent/child links, nickname/role) is owned by the client store, and thread
// lifecycle facts come from app-server (`thread/start`, `thread/list`,
// `thread/read`, `thread/archive`). No backend inter-agent service is involved.
//
// Thread identity of the caller comes from the MCP connection's `_meta.threadId`
// (resolved by the server), never from the model. Every path returns a typed
// tool result; nothing may throw into the MCP transport.

const { buildInterAgentInput } = require("./turnInput.cjs");
const { errorResult, okResult } = require("./mcpResult.cjs");

const SPAWN_AGENT_TOOL_NAME = "spawn_agent";
const FOLLOWUP_TASK_TOOL_NAME = "followup_task";
const LIST_AGENTS_TOOL_NAME = "list_agents";
const READ_AGENT_TOOL_NAME = "read_agent";
const CLOSE_AGENT_TOOL_NAME = "close_agent";

const INTER_AGENT_TOOL_NAMES = [
  SPAWN_AGENT_TOOL_NAME,
  FOLLOWUP_TASK_TOOL_NAME,
  LIST_AGENTS_TOOL_NAME,
  READ_AGENT_TOOL_NAME,
  CLOSE_AGENT_TOOL_NAME,
];

// Client-owned nesting limit. The server no longer enforces spawn depth, so
// the client caps the parent chain it maintains in `InterAgentStore`.
const MAX_AGENT_DEPTH = 8;

// Default nickname pool mirrors the protocol's `agent_names.txt` so a
// client-spawned agent looks the same as a backend-spawned one. Deterministic
// selection keeps tests stable.
const AGENT_NICKNAMES = [
  "Euclid", "Archimedes", "Ptolemy", "Hypatia", "Avicenna", "Averroes",
  "Aquinas", "Copernicus", "Kepler", "Galileo", "Bacon", "Descartes",
  "Pascal", "Fermat", "Huygens", "Leibniz", "Newton", "Halley", "Euler",
  "Lagrange", "Laplace", "Volta", "Gauss", "Ampere", "Faraday", "Darwin",
  "Lovelace", "Boole", "Pasteur", "Maxwell", "Mendel", "Curie", "Planck",
  "Tesla", "Poincare", "Noether", "Hilbert", "Einstein", "Raman", "Bohr",
  "Turing", "Hubble", "Feynman", "Franklin", "McClintock", "Meitner",
  "Herschel", "Linnaeus", "Wegener", "Chandrasekhar", "Sagan", "Goodall",
  "Carson", "Carver", "Socrates", "Plato", "Aristotle", "Epicurus",
  "Cicero", "Confucius", "Mencius", "Zeno", "Locke", "Hume", "Kant",
  "Hegel", "Kierkegaard", "Mill", "Nietzsche", "Peirce", "James", "Dewey",
  "Russell", "Popper", "Sartre", "Beauvoir", "Arendt", "Rawls", "Singer",
  "Anscombe", "Parfit", "Kuhn", "Boyle", "Hooke", "Harvey", "Dalton",
  "Ohm", "Helmholtz", "Gibbs", "Lorentz", "Schrodinger", "Heisenberg",
  "Pauli", "Dirac", "Bernoulli", "Godel", "Nash", "Banach", "Ramanujan",
  "Erdos", "Jason",
];

const objectSchema = (properties, required) => ({
  type: "object",
  properties,
  ...(required ? { required } : {}),
  additionalProperties: false,
});

const SPAWN_AGENT_TOOL = {
  name: SPAWN_AGENT_TOOL_NAME,
  description:
    "Spawn a sub-agent to work on a task. The client assigns the agent path: with a current task path of `/root/task1` and task_name `task_3`, the new agent's canonical path is `/root/task1/task_3`, and it can be addressed as `task_3` or by the full path. The task_name is authoritative: if a live agent already uses it, the spawn fails with `name_taken` rather than renaming. Spawned agents inherit your provider, model, reasoning effort and service tier unless overridden (`provider` picks another runtime such as `codex-acp`); completion is delivered automatically, so do not poll just to wait.",
  inputSchema: objectSchema(
    {
      task_name: {
        type: "string",
        description:
          "Task name for the new agent. Use lowercase letters, digits, and underscores.",
      },
      message: {
        type: "string",
        description: "Initial plain-text task for the new agent.",
      },
      cwd: {
        type: "string",
        description:
          "Optional working directory for the spawned agent. Defaults to the parent turn cwd.",
      },
      provider: {
        type: "string",
        description:
          "Optional agent provider id from `threadProvider/list` (e.g. `native` for the Morpheus runtime, or an ACP provider id such as `codex-acp`). Leave unset to inherit the parent's provider.",
      },
      model: {
        type: "string",
        description:
          "Optional model override. Leave unset to inherit the parent's model, which is the preferred default.",
      },
      reasoning_effort: {
        type: "string",
        description:
          "Optional reasoning effort override. Replaces the inherited reasoning effort.",
      },
      service_tier: {
        type: "string",
        description: "Optional service tier override. Leave unset unless explicitly requested.",
      },
    },
    ["task_name", "message"],
  ),
};

const FOLLOWUP_TASK_TOOL = {
  name: FOLLOWUP_TASK_TOOL_NAME,
  description:
    "Send a follow-up message to an existing non-root target agent. Use this to send work, corrections, extra context, status requests, or decisions to another agent. If a parent or another agent asks you to report status, progress, interim findings, blockers, or decision needs, call this tool targeting that agent; do not answer only in your current thread. A normal assistant response only advances or completes your current thread and does not deliver a typed inter-agent update.",
  inputSchema: objectSchema(
    {
      target: {
        type: "string",
        description: "Agent id or canonical task name to receive follow-up (from spawn_agent).",
      },
      content: {
        type: "array",
        description:
          "Structured followup content. Use text parts for text and image_ref parts for images; image_ref requires an attachment_id that is visible in the parent thread. Do not put image placeholders inside text parts.",
        items: objectSchema(
          {
            type: {
              type: "string",
              description: "`text` for text parts or `image_ref` for image references.",
            },
            text: { type: "string", description: "Text for a `text` content part." },
            attachment_id: {
              type: "string",
              description:
                "Model-visible attachment id for an image visible in the parent thread, for example `image-1`.",
            },
          },
          ["type"],
        ),
      },
    },
    ["target", "content"],
  ),
};

const LIST_AGENTS_TOOL = {
  name: LIST_AGENTS_TOOL_NAME,
  description:
    "List registered agents in the current root thread tree whose live status is still available, including completed agents that are still known to the runtime. Optionally filter by task-path prefix.",
  inputSchema: objectSchema({
    path_prefix: {
      type: "string",
      description:
        "Optional task-path prefix (not ending with trailing slash). Accepts the same relative or absolute task-path syntax.",
    },
  }),
};

const READ_AGENT_TOOL = {
  name: READ_AGENT_TOOL_NAME,
  description:
    "Read details for one agent visible in the current root thread tree, including its last task message and final result text when available. Use after list_agents when you need more than lightweight directory metadata.",
  inputSchema: objectSchema(
    {
      target: {
        type: "string",
        description:
          "Agent id or canonical task name/path to inspect, usually chosen from list_agents.",
      },
    },
    ["target"],
  ),
};

const CLOSE_AGENT_TOOL = {
  name: CLOSE_AGENT_TOOL_NAME,
  description:
    "Close an agent and any open descendants when they are no longer needed, and return the target agent's previous status before shutdown was requested. Don't keep agents open for too long if they are not needed anymore.",
  inputSchema: objectSchema(
    {
      target: {
        type: "string",
        description: "Agent id or canonical task name to close (from spawn_agent).",
      },
    },
    ["target"],
  ),
};

const INTER_AGENT_TOOL_SPECS = [
  SPAWN_AGENT_TOOL,
  FOLLOWUP_TASK_TOOL,
  LIST_AGENTS_TOOL,
  READ_AGENT_TOOL,
  CLOSE_AGENT_TOOL,
];

function isInterAgentToolName(name) {
  return INTER_AGENT_TOOL_NAMES.includes(name);
}

function textParts(content) {
  if (!Array.isArray(content)) {
    return "";
  }
  return content
    .filter((part) => part?.type === "text" && typeof part.text === "string")
    .map((part) => part.text)
    .join("\n\n")
    .trim();
}

function pickNickname(seed) {
  let hash = 0;
  for (const char of seed) {
    hash = (hash * 31 + char.charCodeAt(0)) % 1_000_003;
  }
  return AGENT_NICKNAMES[hash % AGENT_NICKNAMES.length];
}

function ordinal(value) {
  if (value % 100 >= 11 && value % 100 <= 13) {
    return "th";
  }
  switch (value % 10) {
    case 1:
      return "st";
    case 2:
      return "nd";
    case 3:
      return "rd";
    default:
      return "th";
  }
}

/// Mirrors the protocol's `format_agent_nickname`: reuse a name until it is
/// taken, then add an ordinal (`Plato the 2nd`) instead of colliding.
function uniqueNickname(base, taken) {
  let nickname = base;
  let resetCount = 0;
  while (taken.has(nickname)) {
    resetCount += 1;
    const value = resetCount + 1;
    nickname = `${base} the ${value}${ordinal(value)}`;
  }
  return nickname;
}

/// Lifecycle status in the tool's output shape (protocol `AgentStatus`).
function toolLifecycleStatus(thread) {
  // A thread that no longer exists (or a reserved row without one yet) cannot
  // be running; report shutdown instead of falling through to "running".
  if (!thread) {
    return "shutdown";
  }
  const status = thread?.lifecycleStatus ?? thread?.status;
  const type = typeof status === "string" ? status : status?.type;
  if (type === "active" || type === "initializing") {
    return "running";
  }
  if (type === "waiting") {
    return "running";
  }
  if (type === "systemError") {
    return { errored: status?.message ?? "agent failed" };
  }
  if (type === "final") {
    const result = status?.result ?? {};
    if (result.type === "errored") {
      return { errored: result.message ?? "agent failed" };
    }
    if (result.type === "cancelled") {
      return "interrupted";
    }
    if (result.type === "interrupted") {
      return "interrupted";
    }
    return { completed: result.lastAgentMessage ?? null };
  }
  if (type === "notLoaded") {
    return "shutdown";
  }
  return "running";
}

function threadAgentName(record) {
  return record.agentPath || record.threadId;
}

function findThread(threads, threadId) {
  return (threads ?? []).find((thread) => thread?.id === threadId || thread?.threadId === threadId) ?? null;
}

// The role description comes from the thread's role.md (projected as
// `roleDescription` from thread/list and thread/read). Older threads that
// predate the field fall back to the legacy stored role name so the agent list
// still tells callers something; new threads never record an agent type.
function agentRoleDescription(thread, record) {
  const description = typeof thread?.roleDescription === "string" ? thread.roleDescription.trim() : "";
  if (description) {
    return description;
  }
  const role = record?.agentRole ?? null;
  return typeof role === "string" && role.trim() ? role.trim() : null;
}

/// Provider + model the agent runs on, so callers can pick a provider for
/// `spawn_agent`. A thread without an explicit provider is the native runtime;
/// a thread that is not loaded yet reports null.
function agentProviderFields(thread) {
  if (!thread) {
    return { provider: null, model: null };
  }
  const provider =
    typeof thread.threadProviderId === "string" && thread.threadProviderId
      ? thread.threadProviderId
      : NATIVE_AGENT_PROVIDER_ID;
  const model = typeof thread.model === "string" && thread.model ? thread.model : null;
  return { provider, model };
}

function rootPathOf(agentPath) {
  if (typeof agentPath !== "string" || !agentPath.startsWith("/")) {
    return null;
  }
  const segment = agentPath.slice(1).split("/")[0];
  return segment ? `/${segment}` : null;
}

/// Resolves a model-supplied list prefix the way the protocol does: absolute
/// prefixes are global, relative ones resolve against the caller's path.
function resolvePrefix(prefix, callerAgentPath) {
  if (!prefix) {
    return null;
  }
  const trimmed = prefix.replace(/\/+$/, "");
  if (trimmed.startsWith("/")) {
    return trimmed;
  }
  if (!callerAgentPath) {
    return null;
  }
  return `${callerAgentPath}/${trimmed}`;
}

/// Segment-aware prefix match: `/self/worker` matches `/self/worker_2` but
/// `/self/work` does not.
function pathMatchesPrefix(agentPath, prefix) {
  return (
    agentPath === prefix ||
    (agentPath.startsWith(prefix) && agentPath.charAt(prefix.length) === "/")
  );
}

/// An agent may only address agents in its own root tree.
function isInCallerTree(record, callerAgentPath) {
  const rootPath = rootPathOf(callerAgentPath);
  return Boolean(rootPath) && pathMatchesPrefix(record.agentPath, rootPath);
}

/// Executes one inter-agent tool call.
///
/// `deps` is provided by the main process:
/// - `store`: InterAgentStore
/// - `threads`: () => Promise<Array<thread>> (thread/list, normalized)
/// - `callerThreadId`: the MCP caller's thread id
/// - `callerAgentPath`: that thread's agent path (or null)
/// - `startThread(payload)`: `thread/start` via app-server; returns `{ thread }`
/// - `sendInput(threadId, envelope)`: delivers follow-up input via the
///   turn-agnostic `thread/input` RPC (`{ threadId, input }`): it queues while
///   the target is active and starts a turn when idle, matching the backend's
///   queue-then-start semantics. `envelope` is an inter-agent `UserInput`
///   (`{ type:"inter_agent", author, recipient, operation, content }`) built by
///   `buildInterAgentInput`, so the server persists the @envelope instead of a
///   bare text message.
/// - `archiveThread(threadId)`: closes via app-server
async function executeInterAgentTool(name, args, deps) {
  if (!isInterAgentToolName(name)) {
    return errorResult("unknown_tool", "Unknown inter-agent tool.");
  }
  try {
    switch (name) {
      case SPAWN_AGENT_TOOL_NAME:
        return await spawnAgent(args, deps);
      case FOLLOWUP_TASK_TOOL_NAME:
        return await followupTask(args, deps);
      case LIST_AGENTS_TOOL_NAME:
        return await listAgents(args, deps);
      case READ_AGENT_TOOL_NAME:
        return await readAgent(args, deps);
      case CLOSE_AGENT_TOOL_NAME:
        return await closeAgent(args, deps);
      default:
        return errorResult("unknown_tool", "Unknown inter-agent tool.");
    }
  } catch (error) {
    return errorResult(
      isTimeoutError(error) ? "timeout" : "internal_error",
      errorMessage(error),
    );
  }
}

function isTimeoutError(error) {
  return (
    Boolean(error) &&
    (error.code === "timeout" ||
      error.code === "acp_timeout" ||
      error.timedOut === true)
  );
}

const NATIVE_AGENT_PROVIDER_ID = "native";

function trimmedString(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

/// Resolves the provider a spawned agent should run on. Omitted `provider`
/// inherits the caller's runtime; `native` is always available, ACP providers
/// are validated through the client catalog (`deps.resolveProvider`).
async function resolveSpawnProvider(requestedProvider, callerRuntime, deps) {
  const providerId = requestedProvider || callerRuntime?.providerId || NATIVE_AGENT_PROVIDER_ID;
  if (providerId === NATIVE_AGENT_PROVIDER_ID) {
    return { ok: true, descriptor: { id: providerId, kind: "native", available: true } };
  }
  const resolveProvider = deps.resolveProvider;
  if (typeof resolveProvider !== "function") {
    return {
      ok: false,
      error: errorResult(
        "provider_unavailable",
        `Agent provider ${providerId} is not available in this client.`,
      ),
    };
  }
  let descriptor = null;
  try {
    descriptor = await resolveProvider(providerId);
  } catch (error) {
    return {
      ok: false,
      error: errorResult("provider_unavailable", errorMessage(error)),
    };
  }
  if (!descriptor) {
    return {
      ok: false,
      error: errorResult("unknown_provider", `Unknown agent provider: ${providerId}.`),
    };
  }
  if (descriptor.available === false) {
    return {
      ok: false,
      error: errorResult(
        "provider_unavailable",
        descriptor.unavailableReason || `Agent provider ${providerId} is unavailable.`,
      ),
    };
  }
  return { ok: true, descriptor };
}

/// Computes the provider/model/effort/tier for a spawned agent: explicit
/// arguments win, everything else is inherited from the caller's runtime when
/// the spawn stays on the same provider (a model id from one provider is
/// meaningless on another).
function resolveSpawnModelConfig({ args, callerRuntime, descriptor }) {
  const callerProviderId =
    trimmedString(callerRuntime?.providerId) || NATIVE_AGENT_PROVIDER_ID;
  const providerId = descriptor.id;
  const inheritsCaller = providerId === callerProviderId;
  const model =
    trimmedString(args?.model) ?? (inheritsCaller ? trimmedString(callerRuntime?.model) : null);
  const reasoningEffort =
    trimmedString(args?.reasoning_effort) ??
    (inheritsCaller ? trimmedString(callerRuntime?.reasoningEffort) : null);
  const serviceTier =
    trimmedString(args?.service_tier) ??
    (inheritsCaller ? trimmedString(callerRuntime?.serviceTier) : null);
  const modelProvider =
    descriptor.kind === "acp"
      ? providerId
      : inheritsCaller
        ? trimmedString(callerRuntime?.modelProvider)
        : null;
  return {
    providerId,
    providerKind: descriptor.kind,
    threadProvider: descriptor.kind === "acp" ? providerId : null,
    model,
    modelProvider,
    reasoningEffort,
    serviceTier,
  };
}

async function spawnAgent(args, deps) {
  const { store, startThread, callerThreadId, callerAgentPath } = deps;
  if (!store) {
    return errorResult("store_unavailable", "Client agent store is unavailable.");
  }
  const message = typeof args?.message === "string" ? args.message.trim() : "";
  if (!message) {
    return errorResult("invalid_arguments", "spawn_agent requires a non-empty message.");
  }
  const parentPath = callerAgentPath ?? null;
  if (!parentPath) {
    return errorResult(
      "unknown_caller",
      "Cannot resolve this thread's agent path; spawn_agent needs the caller's canonical path.",
    );
  }
  // The parent's depth comes from the client store (server depth is gone).
  // A child would sit one level deeper; reject once that exceeds the cap.
  const parentDepth = store.depthOf(parentPath);
  if (parentDepth + 1 > MAX_AGENT_DEPTH) {
    return errorResult(
      "max_depth_exceeded",
      `spawn_agent depth limit reached (${MAX_AGENT_DEPTH}); ${parentPath} is at depth ${parentDepth}.`,
    );
  }
  // Provider selection happens before reserving a path so an unavailable
  // provider leaves no trace in the store.
  const callerRuntime = deps.callerRuntime ?? null;
  const requestedProvider = trimmedString(args?.provider);
  const provider = await resolveSpawnProvider(requestedProvider, callerRuntime, deps);
  if (!provider.ok) {
    return provider.error;
  }
  const spawnConfig = resolveSpawnModelConfig({
    args,
    callerRuntime,
    descriptor: provider.descriptor,
  });
  const allocation = store.allocatePath({
    parentPath,
    taskName: args?.task_name,
  });
  if (!allocation.ok) {
    return errorResult(allocation.error.code, allocation.error.message);
  }
  const taken = new Set(store.list().map((record) => record.nickname).filter(Boolean));
  const nickname = uniqueNickname(pickNickname(allocation.agentPath), taken);
  let started;
  try {
    started = await startThread({
      // Default to the caller's cwd so a spawned agent works in the same
      // checkout instead of falling back to the app's default workspace.
      cwd:
        typeof args?.cwd === "string" && args.cwd.trim()
          ? args.cwd.trim()
          : (deps.callerCwd ?? undefined),
      threadMode: "project",
      ...(spawnConfig.threadProvider
        ? { threadProvider: spawnConfig.threadProvider }
        : {}),
      model: spawnConfig.model ?? undefined,
      modelProvider: spawnConfig.modelProvider ?? undefined,
      reasoningEffort: spawnConfig.reasoningEffort ?? undefined,
      ...(spawnConfig.serviceTier != null
        ? { serviceTier: spawnConfig.serviceTier }
        : {}),
    });
  } catch (error) {
    // The thread never existed: release the name so a retry can reuse it.
    store.releasePath(allocation.agentPath);
    return errorResult(
      isTimeoutError(error) ? "timeout" : "spawn_failed",
      errorMessage(error),
    );
  }
  const threadId = started?.thread?.id ?? started?.threadId;
  if (typeof threadId !== "string" || !threadId) {
    store.releasePath(allocation.agentPath);
    return errorResult("spawn_failed", "thread/start returned no thread id.");
  }
  const attached = store.attachThread({
    agentPath: allocation.agentPath,
    threadId,
    parentThreadId: callerThreadId ?? null,
    nickname,
  });
  if (!attached.ok) {
    // The thread already exists, so the name must stay taken; releasing it
    // would let a retry create a second thread at the same path. Still settle
    // the in-flight spawn so list backfill stops skipping this thread.
    try {
      deps.onThreadSettled?.(threadId);
    } catch {
      // Cleanup is best-effort.
    }
    return errorResult(
      attached.error.code,
      `${attached.error.message} (thread ${threadId} exists at ${allocation.agentPath})`,
    );
  }
  // Deliver the initial task as the first user turn.
  // Let the client surface the just-attached identity immediately (the server
  // no longer emits agent paths), then deliver the task.
  try {
    deps.onThreadAttached?.(threadId);
  } catch {
    // Identity broadcast is best-effort; the store row is already written.
  }
  try {
    // Send the inter-agent envelope (author/recipient/operation/content), not
    // bare text, so the model and UI keep the @agent identity.
    await deps.sendInput(
      threadId,
      buildInterAgentInput({
        authorPath: parentPath,
        recipientPath: allocation.agentPath,
        operation: "spawn_agent",
        content: message,
      }),
    );
  } catch (error) {
    // Deliberately do NOT auto-close: the agent thread exists and is attached,
    // so the caller can still recover by sending the task with followup_task
    // (the thread is live). Auto-closing would destroy a usable agent on a
    // transient input failure. The message tells the caller exactly how.
    return errorResult(
      isTimeoutError(error) ? "timeout" : "spawn_input_failed",
      `Agent ${allocation.agentPath} was created (thread ${threadId}) but its first message failed: ${
        errorMessage(error)
      }. Do not retry spawn_agent; send the task with followup_task targeting ${allocation.agentPath}.`,
    );
  }
  return okResult({
    threadId,
    taskName: allocation.taskName,
    agentPath: allocation.agentPath,
    nickname,
    provider: spawnConfig.providerId,
    model: spawnConfig.model,
  });
}

async function followupTask(args, deps) {
  const resolved = resolveCallerTarget(args, deps, "followup_task");
  if (resolved.error) {
    return resolved.error;
  }
  const { record } = resolved;
  if (record.threadId === deps.callerThreadId) {
    return errorResult("invalid_target", "followup_task cannot target the calling agent.");
  }
  const text = textParts(args?.content);
  if (!text) {
    return errorResult("invalid_arguments", "followup_task requires non-empty text content.");
  }
  try {
    await deps.sendInput(
      record.threadId,
      buildInterAgentInput({
        authorPath: deps.callerAgentPath,
        recipientPath: record.agentPath,
        operation: "followup_task",
        content: text,
      }),
    );
  } catch (error) {
    return errorResult(
      isTimeoutError(error) ? "timeout" : "followup_failed",
      errorMessage(error),
    );
  }
  return okResult({ target: record.agentPath, threadId: record.threadId });
}

function resolveCallerTarget(args, deps, toolName) {
  const { store } = deps;
  if (!store) {
    return {
      error: errorResult("store_unavailable", "Client agent store is unavailable."),
    };
  }
  const target = typeof args?.target === "string" ? args.target.trim() : "";
  if (!target) {
    return {
      error: errorResult("invalid_arguments", `${toolName} requires a target.`),
    };
  }
  // Thread ids win; an absolute path is used as-is; a bare name such as
  // `task_3` resolves relative to the caller's own path, matching
  // `list_agents`'s path_prefix handling.
  let record = store.resolveTarget(target);
  if (!record && !target.startsWith("/")) {
    const resolvedPath = resolvePrefix(target, deps.callerAgentPath);
    if (resolvedPath) {
      record = store.resolveTarget(resolvedPath);
    }
  }
  if (!record || !isInCallerTree(record, deps.callerAgentPath)) {
    return {
      error: errorResult("target_not_found", `No agent matches target ${target}.`),
    };
  }
  return { record };
}

async function listAgents(args, deps) {
  const { store, threads, callerAgentPath } = deps;
  if (!store) {
    return errorResult("store_unavailable", "Client agent store is unavailable.");
  }
  const requestedPrefix = resolvePrefix(
    typeof args?.path_prefix === "string" && args.path_prefix.trim()
      ? args.path_prefix.trim()
      : null,
    callerAgentPath,
  );
  // Scope to the caller's root tree: the store is global to the app, but an
  // agent must only see agents under the same root path. An absolute prefix is
  // an explicit global lookup, matching the protocol.
  const rootPath = rootPathOf(callerAgentPath);
  const absolutePrefix =
    typeof args?.path_prefix === "string" && args.path_prefix.trim().startsWith("/");
  if (!rootPath && !absolutePrefix) {
    return errorResult(
      "unknown_caller",
      "Cannot resolve this thread's agent path; list_agents needs a canonical caller path.",
    );
  }
  const records = store.list().filter(
    (record) =>
      (absolutePrefix || !rootPath || pathMatchesPrefix(record.agentPath, rootPath)) &&
      (!requestedPrefix || pathMatchesPrefix(record.agentPath, requestedPrefix)),
  );
  const live = await threads();
  const agents = [];
  const seen = new Set();
  // Mirror the protocol: the root agent of this tree is part of the directory
  // unless a narrower prefix excludes it.
  if (rootPath && (!requestedPrefix || pathMatchesPrefix(rootPath, requestedPrefix))) {
    const rootRecord =
      records.find((record) => record.agentPath === rootPath) ??
      store.getByPath(rootPath);
    const rootThread = rootRecord ? findThread(live, rootRecord.threadId) : null;
    agents.push({
      agentName: rootPath,
      agentNickname: rootRecord?.nickname ?? null,
      agentRole: rootRecord?.agentRole ?? null,
      description: agentRoleDescription(rootThread, rootRecord),
      lifecycleStatus: toolLifecycleStatus(rootThread),
      ...agentProviderFields(rootThread),
    });
    seen.add(rootPath);
  }
  for (const record of records) {
    // A record can also be the tree root (e.g. an absolute prefix naming it);
    // never list the same agent twice.
    if (seen.has(threadAgentName(record))) {
      continue;
    }
    const thread = findThread(live, record.threadId);
    agents.push({
      agentName: threadAgentName(record),
      agentNickname: record.nickname,
      agentRole: record.agentRole,
      description: agentRoleDescription(thread, record),
      lifecycleStatus: toolLifecycleStatus(thread),
      ...agentProviderFields(thread),
    });
  }
  return okResult({ agents });
}

async function readAgent(args, deps) {
  const { threads } = deps;
  const resolved = resolveCallerTarget(args, deps, "read_agent");
  if (resolved.error) {
    return resolved.error;
  }
  const { record } = resolved;
  const live = await threads();
  const thread = findThread(live, record.threadId);
  const status = toolLifecycleStatus(thread);
  const lastTaskMessage =
    typeof thread?.preview === "string" && thread.preview.trim() ? thread.preview.trim() : null;
  return okResult({
    agent: {
      agentName: threadAgentName(record),
      agentNickname: record.nickname,
      agentRole: record.agentRole,
      description: agentRoleDescription(thread, record),
      lifecycleStatus: status,
      lastTaskMessage,
      ...agentProviderFields(thread),
    },
  });
}

async function closeAgent(args, deps) {
  const { store, threads, archiveThread } = deps;
  const resolved = resolveCallerTarget(args, deps, "close_agent");
  if (resolved.error) {
    return resolved.error;
  }
  const { record } = resolved;
  const live = await threads();
  const thread = findThread(live, record.threadId);
  // A thread that no longer exists cannot be running; report shutdown instead
  // of the fallback "running".
  const previousStatus = thread ? toolLifecycleStatus(thread) : "shutdown";
  // Client-spawned threads are roots on the app-server side (no server-side
  // spawn edge), so `thread/archive` only archives the thread it is given.
  // The client owns the tree, so it archives the target and every descendant,
  // children first, and records each as closed.
  const descendants = [];
  const queue = [record.threadId];
  while (queue.length > 0) {
    const parentThreadId = queue.shift();
    for (const child of store.list()) {
      // The store is global: only walk children inside the caller's own tree,
      // so a stray/legacy parent link can never archive another tree's agent.
      if (
        child.parentThreadId === parentThreadId &&
        !descendants.includes(child) &&
        isInCallerTree(child, deps.callerAgentPath)
      ) {
        descendants.push(child);
        queue.push(child.threadId);
      }
    }
  }
  const alreadyClosed = [];
  const alreadyClosedSuffix = () =>
    alreadyClosed.length > 0
      ? ` (already closed before the failure: ${alreadyClosed.join(", ")})`
      : "";
  for (const target of [...descendants.reverse(), record]) {
    try {
      await archiveThread(target.threadId);
      const closed = store.close(target.agentPath);
      if (!closed || !closed.ok) {
        return errorResult(
          "close_failed",
          `Archived ${target.agentPath} but could not record it as closed${alreadyClosedSuffix()}: ${
            closed?.error?.message ?? "unknown store error"
          }`,
        );
      }
    } catch (error) {
      return errorResult(
        isTimeoutError(error) ? "timeout" : "close_failed",
        `Failed to close ${target.agentPath}${alreadyClosedSuffix()}: ${
          errorMessage(error)
        }`,
      );
    }
    alreadyClosed.push(target.agentPath);
  }
  return okResult({ previous_status: previousStatus });
}

module.exports = {
  INTER_AGENT_TOOL_NAMES,
  INTER_AGENT_TOOL_SPECS,
  executeInterAgentTool,
  isInterAgentToolName,
  toolLifecycleStatus,
};
