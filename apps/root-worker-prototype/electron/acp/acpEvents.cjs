"use strict";

const crypto = require("node:crypto");

function stableId(prefix, value) {
  const digest = crypto
    .createHash("sha1")
    .update(String(value ?? ""))
    .digest("hex")
    .slice(0, 16);
  return `${prefix}-${digest}`;
}

function nowMs(now = Date.now) {
  return typeof now === "function" ? now() : Date.now();
}

function nowSeconds(now = Date.now) {
  return Math.floor(nowMs(now) / 1000);
}

function contentText(content) {
  if (!content) return "";
  if (typeof content === "string") return content;
  if (Array.isArray(content)) {
    return content.map(contentText).join("");
  }
  if (typeof content === "object") {
    if (content.type === "text" || typeof content.text === "string") {
      return typeof content.text === "string" ? content.text : "";
    }
    if (content.content !== undefined) return contentText(content.content);
  }
  return "";
}

function normalizeToolStatus(status, fallback = "running") {
  if (typeof status !== "string") return fallback;
  const value = status.trim().toLowerCase();
  if (!value) return fallback;
  if (value === "pending" || value === "in_progress" || value === "running") {
    return value === "in_progress" ? "inProgress" : value;
  }
  if (value === "completed" || value === "success" || value === "succeeded") {
    return "completed";
  }
  if (value === "failed" || value === "error") return "failed";
  if (value === "cancelled" || value === "canceled") return "cancelled";
  return value;
}

function normalizeStopReason(stopReason) {
  if (stopReason === "cancelled" || stopReason === "canceled") {
    return "interrupted";
  }
  if (stopReason === "error" || stopReason === "failed") return "failed";
  return "completed";
}

function normalizeAcpUsage(update) {
  const used = Number(update?.used);
  const size = Number(update?.size);
  if (!Number.isFinite(used) || !Number.isFinite(size) || size <= 0) return null;
  return {
    used: Math.max(0, used),
    size,
    model: update?._meta?._claude?.model ?? update?._meta?.trae?.model ?? null,
  };
}

function tokenUsageFromAcpUsage(usage) {
  const breakdown = {
    totalTokens: usage.used,
    inputTokens: usage.used,
    cachedInputTokens: 0,
    outputTokens: 0,
    reasoningOutputTokens: 0,
  };
  return {
    total: { ...breakdown },
    last: { ...breakdown },
    modelContextWindow: usage.size,
  };
}

function contextUsageFromAcpUsage(usage) {
  return {
    totalBytes: 0,
    budgetUsedPercent: Math.min(
      100,
      Math.max(0, Math.floor((usage.used * 100) / usage.size)),
    ),
    categories: {
      compact: 0,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 0,
      toolCalls: 0,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
    loadedSkills: {
      loadedCount: 0,
      totalCount: null,
      skills: [],
    },
  };
}

function normalizeCodexThreadStatus(status) {
  if (!status || typeof status !== "object") return null;
  switch (status.type) {
    case "active": {
      const activeFlags = Array.isArray(status.activeFlags)
        ? status.activeFlags.filter(
            (flag) => flag === "running" || flag === "waitingOnApproval",
          )
        : [];
      return { type: "active", activeFlags };
    }
    case "waiting": {
      const reason = status.reason;
      if (reason === "child" || reason === "command" || reason === "eventSubscription" || reason === "retrying") {
        return { type: "waiting", reason };
      }
      if (reason === "approval") {
        return { type: "active", activeFlags: ["waitingOnApproval"] };
      }
      return { type: "waiting", reason: "unknown" };
    }
    case "final": {
      const result = status.result && typeof status.result === "object"
        ? status.result
        : { type: "completed" };
      return { type: "final", result };
    }
    case "systemError":
      return { type: "systemError", message: status.message ?? null };
    case "initializing":
      return { type: "initializing" };
    case "notLoaded":
      return { type: "final", result: { type: "completed" } };
    case "idle":
      return { type: "final", result: { type: "completed" } };
    default:
      return null;
  }
}

function isTerminalStatus(status) {
  return (
    status === "completed" ||
    status === "failed" ||
    status === "cancelled" ||
    status === "interrupted"
  );
}

function createAcpEventProjector({
  threadId,
  providerId,
  cwd,
  now = Date.now,
  emit = () => {},
} = {}) {
  if (typeof threadId !== "string" || !threadId) {
    throw new Error("createAcpEventProjector requires threadId");
  }

  const startedAt = nowSeconds(now);
  const toolStates = new Map();
  const messageStates = new Map();
  const planStates = new Map();
  const replay = {
    active: false,
    mode: null,
    skipToolIds: new Set(),
    // Tool ids that already exist in the cached history: their replayed
    // `tool_call`/`tool_call_update` events are skipped entirely.
    existingToolIds: new Set(),
    // Tool ids for which this replay already applied a `tool_call`: a
    // duplicated `tool_call` for the same id is skipped, but later
    // `tool_call_update` events for a replayed-new tool must still apply.
    replayToolCallIds: new Set(),
    skipMessageIds: new Set(),
    skipReasoningIds: new Set(),
    userTextCandidates: [],
    userReplayMessageId: null,
    userReplayBuffer: "",
  };
  let sessionId = null;
  let title = null;
  let modeId = null;
  let availableModes = [];
  // ACP session config options (adapter-provided select lists). The model
  // picker reads the `category: "model"` option and `thought_level` option;
  // other categories (mode, speed, ...) are kept intact for round-tripping.
  let configOptions = [];
  let currentTurn = null;
  let completedTurns = [];
  let currentUsage = null;
  let turnSequence = 0;
  let threadStatus = { type: "initializing" };
  let livePromptUserItem = false;

  function cloneTurn(turn) {
    if (!turn) return null;
    return {
      ...turn,
      items: Array.isArray(turn.items)
        ? turn.items.map((item) => (item && typeof item === "object" ? { ...item } : item))
        : [],
    };
  }

  function setExistingTurns(turns) {
    completedTurns = Array.isArray(turns)
      ? turns.map(cloneTurn).filter(Boolean)
      : [];
    let maxSequence = 0;
    for (const turn of completedTurns) {
      const match = /^acp-turn-(\d+)$/.exec(String(turn?.id ?? ""));
      if (match) maxSequence = Math.max(maxSequence, Number(match[1]));
    }
    turnSequence = Math.max(maxSequence, completedTurns.length);
  }

  function turnsSnapshot() {
    const turns = completedTurns.map(cloneTurn);
    if (currentTurn && !turns.some((turn) => turn.id === currentTurn.id)) {
      turns.push(cloneTurn(currentTurn));
    }
    return turns;
  }

  function upsertTurnItem(turn, item) {
    if (!turn || !item || typeof item.id !== "string" || !item.id) return;
    const index = turn.items.findIndex((candidate) => candidate.id === item.id);
    if (index >= 0) {
      turn.items[index] = { ...item };
    } else {
      turn.items.push({ ...item });
    }
  }

  function makeThread(overrides = {}) {
    return {
      id: threadId,
      threadId,
      sessionId: sessionId ?? threadId,
      runtimeSessionId: sessionId ?? threadId,
      forkedFromId: null,
      preview: "",
      ephemeral: false,
      modelProvider: providerId,
      model: null,
      reasoningEffort: null,
      serviceTier: null,
      createdAt: startedAt,
      updatedAt: nowSeconds(now),
      lifecycleStatus: threadStatus,
      path: null,
      cwd,
      cliVersion: "",
      source: "appServer",
      threadSource: "user",
      agentNickname: null,
      agentRole: null,
      threadProviderId: providerId,
      threadProviderKind: "acp",
      roleDescription: null,
      gitInfo: null,
      name: title,
      skills: [],
      threadUsage: null,
      tokenUsage: null,
      contextUsage: null,
      cacheUsage: null,
      stats: null,
      turns: [],
      activeSubscriptionItems: [],
      activeCommandItems: [],
      effectiveInitContext: null,
      ...overrides,
    };
  }

  function emitNotification(method, params) {
    emit({ method, params });
  }

  function emitThreadStatus(lifecycleStatus) {
    threadStatus = lifecycleStatus;
    emitNotification("thread/status/changed", {
      threadId,
      lifecycleStatus,
    });
  }

  function ensureTurn() {
    if (currentTurn) return currentTurn;
    const id = `acp-turn-${++turnSequence}`;
    const turn = {
      id,
      items: [],
      itemsView: "default",
      status: "running",
      error: null,
      startedAt: nowSeconds(now),
      completedAt: null,
      durationMs: null,
    };
    currentTurn = turn;
    emitNotification("turn/started", { threadId, turn: { ...turn } });
    emitThreadStatus({ type: "active", activeFlags: ["running"] });
    return turn;
  }

  function ensureMessage(itemId, kind = "agent") {
    const key = `${kind}:${itemId}`;
    let state = messageStates.get(key);
    if (state) return state;
    const id = itemId || stableId(kind === "user" ? "acp-user" : "acp-msg", `${threadId}:${nowMs(now)}:${Math.random()}`);
    const item =
      kind === "user"
        ? {
            type: "userMessage",
            id,
            content: [{ type: "text", text: "" }],
            startedAtMs: nowMs(now),
          }
        : {
            type: "agentMessage",
            id,
            text: "",
            phase: null,
            memoryCitation: null,
            startedAtMs: nowMs(now),
          };
    state = { id, kind, item, text: "", started: false, completed: false };
    messageStates.set(key, state);
    return state;
  }

  function emitMessageDelta(state, delta) {
    if (!delta) return;
    const turn = ensureTurn();
    if (!state.started) {
      state.started = true;
      upsertTurnItem(turn, state.item);
      emitNotification("item/started", {
        threadId,
        turnId: turn.id,
        item: { ...state.item },
      });
    }
    state.text += delta;
    if (state.kind === "user") {
      state.item.content = [{ type: "text", text: state.text }];
      upsertTurnItem(turn, state.item);
      return;
    }
    state.item.text = state.text;
    upsertTurnItem(turn, state.item);
    emitNotification("item/agentMessage/delta", {
      threadId,
      turnId: turn.id,
      itemId: state.id,
      delta,
    });
  }

  function completeMessage(state) {
    if (!state || state.completed) return;
    const turn = ensureTurn();
    state.completed = true;
    state.item.completedAtMs = nowMs(now);
    if (state.kind === "user") {
      state.item.content = [{ type: "text", text: state.text }];
    } else {
      state.item.text = state.text;
    }
    upsertTurnItem(turn, state.item);
    emitNotification("item/completed", {
      threadId,
      turnId: turn.id,
      item: { ...state.item },
    });
  }

  function flushReplayedUserMessage() {
    const messageId = replay.userReplayMessageId;
    const text = replay.userReplayBuffer;
    replay.userReplayMessageId = null;
    replay.userReplayBuffer = "";
    if (!messageId || !text) return;
    // Cached user items use client-generated ids while `session/load` replays
    // with adapter message ids, so ids alone cannot dedupe. Compare the full
    // replayed text against cached user messages instead of prefixes.
    if (replay.userTextCandidates.includes(text.trim())) {
      return;
    }
    const state = ensureMessage(messageId, "user");
    emitMessageDelta(state, text);
    completeMessage(state);
  }

  function handleChunk(update, kind) {
    const messageId =
      typeof update.messageId === "string" && update.messageId
        ? update.messageId
        : null;
    const text = contentText(update.content);
    if (!text) return;
    if (kind === "thought") {
      if (replay.active && messageId && replay.skipReasoningIds.has(messageId)) {
        return;
      }
      const turn = ensureTurn();
      const id = messageId
        ? `acp-reasoning-${messageId}`
        : stableId("acp-reasoning", `${threadId}:${turn.id}:${text}`);
      if (!planStates.has(id)) {
        const item = {
          type: "reasoning",
          id,
          summary: [],
          content: [],
          startedAtMs: nowMs(now),
        };
        planStates.set(id, { item, text: "", started: false });
        emitNotification("item/started", {
          threadId,
          turnId: turn.id,
          item: { ...item },
        });
      }
      const state = planStates.get(id);
      state.text += text;
      state.item.content = [state.text];
      upsertTurnItem(turn, state.item);
      return;
    }
    if (kind === "user") {
      if (replay.active) {
        if (messageId && replay.skipMessageIds.has(`user:${messageId}`)) {
          return;
        }
        if (!messageId) {
          const state = ensureMessage(null, "user");
          emitMessageDelta(state, text);
          return;
        }
        if (replay.userReplayMessageId !== messageId) {
          flushReplayedUserMessage();
          replay.userReplayMessageId = messageId;
          replay.userReplayBuffer = "";
        }
        replay.userReplayBuffer += text;
        return;
      }
      if (!replay.active && livePromptUserItem) {
        return;
      }
      const state = ensureMessage(messageId, "user");
      emitMessageDelta(state, text);
      if (!replay.active) completeMessage(state);
      return;
    }
    if (replay.active && messageId && replay.skipMessageIds.has(`agent:${messageId}`)) {
      return;
    }
    const state = ensureMessage(messageId, "agent");
    emitMessageDelta(state, text);
  }

  function toolItemFromUpdate(update) {
    const id =
      typeof update.toolCallId === "string" && update.toolCallId
        ? update.toolCallId
        : stableId("acp-tool", `${threadId}:${update.title ?? update.name ?? nowMs(now)}`);
    const existing = toolStates.get(id);
    if (existing) return existing;
    const rawInput = update.rawInput ?? update.arguments ?? null;
    const title = update.title ?? update.name ?? "Tool call";
    const kind = update.kind ?? "other";
    const server = rawInput?.server ?? update._meta?.claudeCode?.server ?? null;
    const tool =
      rawInput?.tool ??
      update.name ??
      update._meta?.claudeCode?.toolName ??
      title;
    const isMcp =
      update._meta?.is_mcp_tool_call === true ||
      (typeof tool === "string" && tool.startsWith("mcp__")) ||
      (typeof server === "string" && Boolean(server));
    const item = isMcp
      ? {
          type: "mcpToolCall",
          id,
          server: typeof server === "string" ? server : "acp",
          tool: typeof tool === "string" ? tool : title,
          status: normalizeToolStatus(update.status, "running"),
          arguments: rawInput,
          result: update.rawOutput ?? null,
          error: null,
          durationMs: null,
          startedAtMs: nowMs(now),
          completedAtMs: null,
        }
      : kind === "execute"
        ? {
            type: "commandExecution",
            id,
            command:
              typeof rawInput?.command === "string"
                ? rawInput.command
                : typeof title === "string"
                  ? title
                  : "command",
            cwd: cwd ?? "",
            processId: null,
            source: "acp",
            status: normalizeToolStatus(update.status, "running"),
            notifyOn: "output",
            aggregatedOutput: contentText(update.content) || null,
            exitCode: null,
            durationMs: null,
            startedAtMs: nowMs(now),
            completedAtMs: null,
          }
        : {
            type: "dynamicToolCall",
            id,
            namespace: typeof server === "string" ? server : null,
            tool: typeof tool === "string" ? tool : title,
            arguments: rawInput,
            status: normalizeToolStatus(update.status, "running"),
            contentItems: Array.isArray(update.content) ? update.content : null,
            success: null,
            durationMs: null,
            startedAtMs: nowMs(now),
            completedAtMs: null,
          };
    toolStates.set(id, item);
    return item;
  }

  function applyToolUpdate(update, isNew) {
    const item = toolItemFromUpdate(update);
    const turn = ensureTurn();
    const rawOutput = update.rawOutput;
    const outputText = contentText(update.content) || contentText(rawOutput);
    const previousOutput = item.aggregatedOutput ?? "";
    const outputDelta =
      outputText && outputText.startsWith(previousOutput)
        ? outputText.slice(previousOutput.length)
        : outputText;
    item.status = normalizeToolStatus(update.status, item.status);
    if (rawOutput !== undefined) {
      if (item.type === "mcpToolCall") item.result = rawOutput;
      else if (item.type === "dynamicToolCall") item.contentItems = Array.isArray(update.content) ? update.content : item.contentItems;
      else if (item.type === "commandExecution") {
        item.aggregatedOutput =
          outputText || previousOutput || null;
      }
    } else if (outputText && item.type === "commandExecution") {
      item.aggregatedOutput = outputText;
    }
    if (item.type === "mcpToolCall") {
      if (item.status === "failed" && outputText) item.error = outputText;
      if (update.rawInput !== undefined) item.arguments = update.rawInput;
      if (outputText && item.result == null) item.result = outputText;
    }
    if (item.type === "dynamicToolCall") {
      if (Array.isArray(update.content)) item.contentItems = update.content;
      item.success =
        item.status === "completed"
          ? true
          : item.status === "failed"
            ? false
            : item.success;
    }
    if (item.type === "commandExecution") {
      if (outputText) item.aggregatedOutput = outputText;
      item.exitCode =
        item.status === "completed" ? 0 : item.status === "failed" ? 1 : null;
    }
    if (isTerminalStatus(item.status)) {
      item.completedAtMs = nowMs(now);
      item.durationMs =
        typeof item.startedAtMs === "number"
          ? Math.max(0, item.completedAtMs - item.startedAtMs)
          : null;
    }
    upsertTurnItem(turn, item);
    if (isNew) {
      emitNotification("item/started", {
        threadId,
        turnId: turn.id,
        item: { ...item },
      });
    }
    if (outputDelta && item.type === "commandExecution" && !isNew) {
      emitNotification("item/commandExecution/outputDelta", {
        threadId,
        turnId: turn.id,
        itemId: item.id,
        delta: outputDelta,
      });
    }
    if (isTerminalStatus(item.status)) {
      emitNotification("item/completed", {
        threadId,
        turnId: turn.id,
        item: { ...item },
      });
    }
  }

  function handlePlan(update) {
    const turn = ensureTurn();
    const entries = Array.isArray(update.entries)
      ? update.entries
      : Array.isArray(update.plan)
        ? update.plan
        : null;
    if (!entries) return;
    const text = entries
      .map((entry) => {
        if (typeof entry === "string") return entry;
        const content = entry?.content ?? entry?.text ?? entry?.title ?? "";
        const status = entry?.status ? ` [${entry.status}]` : "";
        return `${content}${status}`;
      })
      .filter(Boolean)
      .join("\n");
    if (!text) return;
    const id = stableId("acp-plan", `${threadId}:${turn.id}`);
    const item = {
      type: "plan",
      id,
      text,
      startedAtMs: nowMs(now),
      completedAtMs: nowMs(now),
    };
    if (!planStates.has(id)) {
      planStates.set(id, { item, text });
      upsertTurnItem(turn, item);
      emitNotification("item/started", { threadId, turnId: turn.id, item });
    }
    upsertTurnItem(turn, item);
    emitNotification("item/completed", { threadId, turnId: turn.id, item });
  }

  function handleUsage(update) {
    const usage = normalizeAcpUsage(update);
    if (!usage) return;
    currentUsage = usage;
    const tokenUsage = tokenUsageFromAcpUsage(usage);
    const contextUsage = contextUsageFromAcpUsage(usage);
    emitNotification("thread/tokenUsage/updated", { threadId, tokenUsage });
    emitNotification("thread/contextUsage/updated", {
      threadId,
      tokenUsage,
      contextUsage,
    });
  }

  function handleSessionInfo(update) {
    const nextTitle =
      typeof update.title === "string" && update.title.trim()
        ? update.title.trim()
        : null;
    if (nextTitle && nextTitle !== title) {
      title = nextTitle;
      emitNotification("thread/name/updated", {
        threadId,
        threadName: title,
      });
    }
    const codexStatus = update._meta?.codex?.threadStatus;
    if (codexStatus && typeof codexStatus === "object") {
      const nextStatus = normalizeCodexThreadStatus(codexStatus);
      if (nextStatus) emitThreadStatus(nextStatus);
    }
  }

  function handleModeUpdate(update) {
    if (typeof update.currentModeId === "string") {
      modeId = update.currentModeId;
    }
    if (Array.isArray(update.availableModes)) {
      availableModes = update.availableModes;
    }
  }

  function setConfigOptions(value) {
    if (!Array.isArray(value)) return;
    configOptions = value
      .filter((option) => option && typeof option === "object")
      .map((option) => ({
        ...option,
        options: Array.isArray(option.options)
          ? option.options
              .filter((entry) => entry && typeof entry === "object")
              .map((entry) => ({ ...entry }))
          : [],
      }));
  }

  function handleAuthStatusUpdate(params = {}) {
    const authStatus = params.authStatus && typeof params.authStatus === "object"
      ? params.authStatus
      : null;
    if (authStatus) {
      if (authStatus.kind === "none") {
        emitThreadStatus({
          type: "systemError",
          message: "Authentication required",
        });
      }
      return;
    }
    if (params.state === "unauthenticated") {
      emitThreadStatus({
        type: "systemError",
        message: "Authentication required",
      });
    }
  }

  function handleNotification(method, params = {}) {
    if (method === "auth/status_update" || method === "_auth/status_update") {
      handleAuthStatusUpdate(params);
    }
  }

  function handleUpdate(params = {}) {
    if (params.sessionId) sessionId = params.sessionId;
    const update = params.update && typeof params.update === "object"
      ? params.update
      : {};
    const kind = update.sessionUpdate;
    if (!kind) return;

    switch (kind) {
      case "agent_message_chunk":
        handleChunk(update, "agent");
        break;
      case "agent_thought_chunk":
        handleChunk(update, "thought");
        break;
      case "user_message_chunk":
        handleChunk(update, "user");
        break;
      case "tool_call": {
        const id =
          typeof update.toolCallId === "string" && update.toolCallId
            ? update.toolCallId
            : null;
        if (id && replay.active) {
          // Only tools that already exist in the cached history are skipped
          // wholesale. A tool that first appears during this replay must be
          // projected (and its later `tool_call_update` events applied), or it
          // would stay stuck at `inProgress` forever.
          if (replay.skipToolIds.has(id) || replay.existingToolIds.has(id)) {
            replay.skipToolIds.add(id);
            break;
          }
          if (replay.replayToolCallIds.has(id)) break;
          replay.replayToolCallIds.add(id);
        }
        applyToolUpdate(update, true);
        break;
      }
      case "tool_call_update": {
        const id =
          typeof update.toolCallId === "string" && update.toolCallId
            ? update.toolCallId
            : null;
        if (!id) break;
        if (replay.active) {
          if (replay.skipToolIds.has(id)) break;
          applyToolUpdate(update, !toolStates.has(id));
          break;
        }
        applyToolUpdate(update, !toolStates.has(id));
        break;
      }
      case "plan":
        handlePlan(update);
        break;
      case "session_info_update":
        handleSessionInfo(update);
        break;
      case "usage_update":
        handleUsage(update);
        break;
      case "current_mode_update":
        handleModeUpdate(update);
        break;
      case "config_option_update":
        setConfigOptions(update.configOptions);
        break;
      case "available_commands_update":
      case "notice":
      case "compaction_update":
      case "compaction_summary_chunk":
      default:
        break;
    }
  }

  function beginReplay({ mode = null, existingThread = null } = {}) {
    replay.active = true;
    replay.mode = mode;
    replay.skipToolIds.clear();
    replay.existingToolIds.clear();
    replay.replayToolCallIds.clear();
    replay.skipMessageIds.clear();
    replay.skipReasoningIds.clear();
    replay.userTextCandidates = [];
    replay.userReplayMessageId = null;
    replay.userReplayBuffer = "";
    toolStates.clear();
    messageStates.clear();
    planStates.clear();
    const existingTurns = Array.isArray(existingThread?.turns)
      ? existingThread.turns
      : completedTurns;
    for (const turn of existingTurns) {
      for (const item of turn?.items ?? []) {
        if (!item || typeof item.id !== "string" || !item.id) continue;
        if (item.type === "userMessage") {
          replay.skipMessageIds.add(`user:${item.id}`);
          const text = contentText(item.content).trim();
          if (text) replay.userTextCandidates.push(text);
        } else if (item.type === "agentMessage") {
          replay.skipMessageIds.add(`agent:${item.id}`);
        } else if (item.type === "reasoning") {
          if (item.id.startsWith("acp-reasoning-")) {
            replay.skipReasoningIds.add(item.id.slice("acp-reasoning-".length));
          }
        } else {
          replay.skipToolIds.add(item.id);
          replay.existingToolIds.add(item.id);
        }
      }
    }
  }

  function endReplay({ finalize = false, error = null } = {}) {
    replay.active = false;
    replay.mode = null;
    flushReplayedUserMessage();
    replay.userTextCandidates = [];
    replay.userReplayMessageId = null;
    replay.userReplayBuffer = "";
    replay.replayToolCallIds.clear();
    for (const state of messageStates.values()) {
      if (state.kind === "user" && state.started && !state.completed) {
        completeMessage(state);
      }
    }
    if (finalize && currentTurn) {
      endPrompt({ stopReason: error ? "error" : "end_turn", error });
    }
  }

  function beginPrompt({ userText = "", resumed = false, mode = null } = {}) {
    replay.active = false;
    replay.mode = mode;
    replay.skipToolIds.clear();
    replay.existingToolIds.clear();
    replay.replayToolCallIds.clear();
    replay.skipMessageIds.clear();
    replay.skipReasoningIds.clear();
    toolStates.clear();
    messageStates.clear();
    planStates.clear();
    currentTurn = null;
    livePromptUserItem = false;
    const turn = ensureTurn();
    if (typeof userText === "string" && userText) {
      const state = ensureMessage(
        stableId("acp-user", `${threadId}:${turn.id}`),
        "user",
      );
      state.text = userText;
      state.item.content = [{ type: "text", text: userText }];
      state.started = true;
      livePromptUserItem = true;
      upsertTurnItem(turn, state.item);
      emitNotification("item/started", {
        threadId,
        turnId: turn.id,
        item: { ...state.item },
      });
      emitNotification("item/completed", {
        threadId,
        turnId: turn.id,
        item: { ...state.item },
      });
    }
    return { turnId: turn.id };
  }

  function endPrompt({ stopReason = "end_turn", error = null } = {}) {
    if (!currentTurn) return null;
    const turn = ensureTurn();
    for (const state of messageStates.values()) {
      if (state.kind === "agent" && state.started && !state.completed) {
        completeMessage(state);
      }
    }
    for (const state of planStates.values()) {
      if (!state.item.completedAtMs) {
        state.item.completedAtMs = nowMs(now);
        state.item.content = [state.text];
        emitNotification("item/completed", {
          threadId,
          turnId: turn.id,
          item: { ...state.item },
        });
      }
    }
    for (const item of toolStates.values()) {
      if (!isTerminalStatus(item.status)) {
        item.status = error ? "failed" : "completed";
        item.completedAtMs = nowMs(now);
        item.durationMs =
          typeof item.startedAtMs === "number"
            ? Math.max(0, item.completedAtMs - item.startedAtMs)
            : null;
        emitNotification("item/completed", {
          threadId,
          turnId: turn.id,
          item: { ...item },
        });
      }
    }
    const status = error ? "failed" : normalizeStopReason(stopReason);
    turn.status = status;
    turn.error = error ? { message: String(error.message ?? error) } : null;
    turn.completedAt = nowSeconds(now);
    turn.durationMs =
      typeof turn.startedAt === "number"
        ? Math.max(0, (turn.completedAt - turn.startedAt) * 1000)
        : null;
    emitNotification("turn/completed", { threadId, turn: { ...turn } });
    emitThreadStatus(
      error
        ? { type: "systemError", message: turn.error.message }
        : status === "interrupted"
          ? { type: "final", result: { type: "interrupted" } }
          : { type: "final", result: { type: "completed" } },
    );
    const completedTurn = turn;
    const snapshot = cloneTurn(turn);
    const existingIndex = completedTurns.findIndex(
      (candidate) => candidate.id === snapshot.id,
    );
    if (existingIndex >= 0) completedTurns[existingIndex] = snapshot;
    else completedTurns.push(snapshot);
    currentTurn = null;
    livePromptUserItem = false;
    return completedTurn;
  }

  function threadSnapshot(overrides = {}) {
    return makeThread(overrides);
  }

  /// Current projected tool item for `toolCallId`, if any. The ACP
  /// `session/request_permission` params often carry only the id, so the
  /// approval strip reads the title/tool name/command from the tool call the
  /// adapter already announced via `session/update`.
  function toolItemFor(toolCallId) {
    if (typeof toolCallId !== "string" || !toolCallId) return null;
    const item = toolStates.get(toolCallId);
    return item ? { ...item } : null;
  }

  return {
    beginReplay,
    endReplay,
    beginPrompt,
    endPrompt,
    handleUpdate,
    handleNotification,
    threadSnapshot,
    toolItemFor,
    setExistingTurns,
    turnsSnapshot,
    get sessionId() {
      return sessionId;
    },
    set sessionId(value) {
      sessionId = value ?? null;
    },
    set lifecycleStatus(value) {
      threadStatus = value ?? { type: "final", result: { type: "completed" } };
    },
    get title() {
      return title;
    },
    get modeId() {
      return modeId;
    },
    get availableModes() {
      return availableModes;
    },
    get configOptions() {
      return configOptions;
    },
    setConfigOptions,
    get currentTurn() {
      return currentTurn;
    },
    get usage() {
      return currentUsage;
    },
    get lifecycleStatus() {
      return threadStatus;
    },
  };
}

module.exports = {
  contentText,
  contextUsageFromAcpUsage,
  createAcpEventProjector,
  normalizeAcpUsage,
  normalizeStopReason,
  normalizeToolStatus,
  stableId,
  tokenUsageFromAcpUsage,
};
