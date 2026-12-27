const terminalReplay = require("./terminalReplay.cjs");
const { isBytes, toBase64 } = require("./terminalBytes.cjs");

const {
  MAX_TERMINAL_REPLAY_BYTES,
  appendCommandOutputCache,
  appendTerminalOutput,
  applyCommandOutputCacheToDescriptor,
  createTerminalReplayState,
  deleteCommandOutputCache,
  materializeTerminalReplay,
  normalizeSequence,
  replayBufferFromDescriptor,
  terminalSafeTruncatedReplay,
} = terminalReplay;

const DEFAULT_TERMINAL_REFRESH_COOLDOWN_MS = 250;
const MAX_DETACHED_TERMINAL_SESSIONS = 512;

function createTerminalPanelState(commandOutputCache = new Map()) {
  return {
    activeTabId: null,
    tabs: [],
    detachedSessionKeys: new Set(),
    commandOutputCache,
  };
}

function terminalPanelSnapshot(state) {
  return {
    activeTabId: state.activeTabId,
    tabs: state.tabs.map(terminalTabSnapshot),
    detachedCount: state.detachedSessionKeys.size,
  };
}

function terminalTabSnapshot(tab) {
  const { replay, ...metadata } = tab;
  return {
    ...metadata,
    replayBase64: toBase64(materializeTerminalReplay(replay)),
  };
}

function terminalTabMetadata(tab) {
  const { replay, ...metadata } = tab;
  return metadata;
}

function terminalTabSupports(tab, control) {
  switch (control) {
    case "write":
      return tab.canWrite === true;
    case "resize":
      return tab.canResize === true;
    case "terminate":
      return tab.canTerminate === true;
    default:
      // Defensive fallback: callers only pass write, resize or terminate.
      return false;
  }
}

function terminalTabNeedsLiveSessionRefresh(tab) {
  return (
    tab &&
    tab.origin === "model" &&
    tab.readOnlyOutput === true &&
    (tab.status === "running" || tab.status === "starting")
  );
}

function terminalTabsNeedLiveSessionRefresh(tabs, threadId) {
  return tabs.some(
    (tab) =>
      tab.threadId === threadId && terminalTabNeedsLiveSessionRefresh(tab),
  );
}

function createTerminalRefreshScheduler({
  refresh,
  cooldownMs = DEFAULT_TERMINAL_REFRESH_COOLDOWN_MS,
  now = Date.now,
  setTimer = setTimeout,
  clearTimer = clearTimeout,
}) {
  const entries = new Map();
  let disposed = false;

  const entryFor = (threadId) => {
    let entry = entries.get(threadId);
    if (!entry) {
      entry = {
        lastStartedAt: Number.NEGATIVE_INFINITY,
        timer: null,
        inFlight: false,
        trailing: false,
      };
      entries.set(threadId, entry);
    }
    return entry;
  };

  const start = (threadId, entry) => {
    if (disposed) {
      return;
    }
    entry.timer = null;
    entry.inFlight = true;
    entry.trailing = false;
    entry.lastStartedAt = now();
    let refreshResult;
    try {
      refreshResult = refresh(threadId);
    } catch {
      refreshResult = false;
    }
    const finish = () => {
      entry.inFlight = false;
      if (disposed) {
        return;
      }
      if (entry.trailing) {
        request(threadId);
      }
    };
    void Promise.resolve(refreshResult).then(finish, finish);
  };

  const request = (threadId) => {
    if (disposed || !threadId) {
      return;
    }
    const entry = entryFor(threadId);
    if (entry.inFlight) {
      entry.trailing = true;
      return;
    }
    const remaining = cooldownMs - (now() - entry.lastStartedAt);
    if (remaining <= 0) {
      start(threadId, entry);
      return;
    }
    if (entry.timer == null) {
      entry.timer = setTimer(() => start(threadId, entry), remaining);
    }
  };

  return {
    request,
    cancel(threadId) {
      const entry = entries.get(threadId);
      if (!entry) {
        return;
      }
      entry.trailing = false;
      if (entry.timer != null) {
        clearTimer(entry.timer);
        entry.timer = null;
      }
      if (!entry.inFlight) {
        entries.delete(threadId);
      }
    },
    dispose() {
      disposed = true;
      for (const entry of entries.values()) {
        if (entry.timer != null) {
          clearTimer(entry.timer);
        }
      }
      entries.clear();
    },
  };
}

function isTerminalRelevantNotification(notification) {
  switch (notification?.method) {
    case "command/exec/started":
    case "command/exec/outputDelta":
    case "command/exec/exited":
    case "item/commandExecution/outputDelta":
      return true;
    case "item/started":
    case "item/completed":
      return notification.params?.item?.type === "commandExecution";
    default:
      return false;
  }
}

function mergeTerminalSessions(state, sessions, threadId = null) {
  const activeKeys = new Set();
  const retainedDetachedKeys = new Set();
  const tabIndex = indexTerminalTabsForSessionMerge(state.tabs);
  for (const descriptor of sessions) {
    const key = terminalSessionKey(descriptor);
    const commandItemKey = terminalCommandItemKey(descriptor);
    if (state.detachedSessionKeys.has(key)) {
      retainedDetachedKeys.add(key);
    }
    if (commandItemKey && state.detachedSessionKeys.has(commandItemKey)) {
      retainedDetachedKeys.add(commandItemKey);
    }
    activeKeys.add(key);
    if (isTerminalSessionDetached(state, descriptor)) {
      continue;
    }
    const existing = findTerminalSessionMergeTarget(tabIndex, descriptor);
    if (existing) {
      removeTerminalTabFromSessionMergeIndex(tabIndex, existing);
      mergeFocusedCommandDescriptor(existing, descriptor);
      existing.status = "running";
      delete existing.readOnlyOutput;
      addTerminalTabToSessionMergeIndex(tabIndex, existing);
      continue;
    }
    const tab = createTerminalTab(descriptor, {
      status: "running",
      lastSequence: normalizeSequence(descriptor.replayThroughSequence),
    });
    state.tabs.push(tab);
    addTerminalTabToSessionMergeIndex(tabIndex, tab, state.tabs.length - 1);
  }
  for (const tab of state.tabs) {
    const wasInListedScope =
      tab.origin === "user" ||
      (!tab.readOnlyOutput && threadId && tab.threadId === threadId);
    if (
      wasInListedScope &&
      tab.status === "running" &&
      !activeKeys.has(terminalSessionKey(tab))
    ) {
      tab.status = "lost";
    }
  }
  for (const key of [...state.detachedSessionKeys]) {
    if (retainedDetachedKeys.has(key)) {
      continue;
    }
    if (detachedKeyBelongsToListingScope(key, threadId)) {
      state.detachedSessionKeys.delete(key);
    }
  }
  if (
    !state.activeTabId ||
    !state.tabs.some((tab) => tab.id === state.activeTabId)
  ) {
    state.activeTabId = state.tabs[0]?.id ?? null;
  }
  return state;
}

function indexTerminalTabsForSessionMerge(tabs) {
  const index = {
    bySessionKey: new Map(),
    readOnlyModelByCommandKey: new Map(),
    startingUserByProcessId: new Map(),
    orderByTab: new Map(),
  };
  for (const [order, tab] of tabs.entries()) {
    addTerminalTabToSessionMergeIndex(index, tab, order);
  }
  return index;
}

function addTerminalTabToSessionMergeIndex(
  index,
  tab,
  order = index.orderByTab.get(tab),
) {
  const tabOrder = Number.isInteger(order) ? order : index.orderByTab.size;
  index.orderByTab.set(tab, tabOrder);
  setTerminalTabIndexValue(
    index.bySessionKey,
    terminalSessionKey(tab),
    tab,
    tabOrder,
  );
  if (tab.origin === "model" && tab.readOnlyOutput === true) {
    const commandKey = terminalCommandLookupKey(
      tab.threadId,
      tab.commandItemId,
    );
    if (commandKey) {
      setTerminalTabIndexValue(
        index.readOnlyModelByCommandKey,
        commandKey,
        tab,
        tabOrder,
      );
    }
  }
  if (tab.origin === "user" && tab.status === "starting") {
    setTerminalTabIndexValue(
      index.startingUserByProcessId,
      tab.processId,
      tab,
      tabOrder,
    );
  }
}

function removeTerminalTabFromSessionMergeIndex(index, tab) {
  deleteTerminalTabIndexValue(index.bySessionKey, terminalSessionKey(tab), tab);
  const commandKey = terminalCommandLookupKey(tab.threadId, tab.commandItemId);
  if (commandKey) {
    deleteTerminalTabIndexValue(
      index.readOnlyModelByCommandKey,
      commandKey,
      tab,
    );
  }
  deleteTerminalTabIndexValue(
    index.startingUserByProcessId,
    tab.processId,
    tab,
  );
}

function setTerminalTabIndexValue(index, key, tab, order) {
  const existing = key ? index.get(key) : null;
  if (key && (!existing || order < existing.order)) {
    index.set(key, { tab, order });
  }
}

function deleteTerminalTabIndexValue(index, key, tab) {
  if (key && index.get(key)?.tab === tab) {
    index.delete(key);
  }
}

function findTerminalSessionMergeTarget(index, descriptor) {
  let match = index.bySessionKey.get(terminalSessionKey(descriptor)) ?? null;
  if (descriptor.origin === "model") {
    const commandMatch = index.readOnlyModelByCommandKey.get(
      terminalCommandLookupKey(descriptor.threadId, descriptor.commandItemId),
    );
    if (commandMatch) {
      match = earlierTerminalTabIndexEntry(match, commandMatch);
    }
  }
  if (descriptor.origin === "user") {
    match = earlierTerminalTabIndexEntry(
      match,
      index.startingUserByProcessId.get(descriptor.processId) ?? null,
    );
  }
  return match?.tab ?? null;
}

function earlierTerminalTabIndexEntry(left, right) {
  if (!left) {
    return right;
  }
  if (!right) {
    return left;
  }
  return right.order < left.order ? right : left;
}

function addUserTerminal(state, descriptor) {
  const tab = createTerminalTab(descriptor, {
    status: "starting",
    lastSequence: null,
  });
  state.tabs.push(tab);
  state.activeTabId = tab.id;
  return tab;
}

function focusCommandTerminal(state, descriptor) {
  const existing = state.tabs.find(
    (tab) =>
      tab.origin === "model" &&
      tab.threadId === descriptor.threadId &&
      ((tab.commandItemId === descriptor.commandItemId &&
        (tab.readOnlyOutput === true || isLivePtyTerminalTab(tab))) ||
        (tab.commandItemId == null &&
          isLivePtyTerminalTab(tab) &&
          tab.processId === descriptor.processId)),
  );
  if (existing) {
    state.activeTabId = existing.id;
    mergeFocusedCommandDescriptor(existing, descriptor);
    return existing;
  }
  const tab = createTerminalTab(descriptor, {
    status: "running",
    lastSequence: normalizeSequence(descriptor.replayThroughSequence),
    readOnlyOutput: true,
  });
  state.tabs.push(tab);
  state.activeTabId = tab.id;
  return tab;
}

function createTerminalTab(
  descriptor,
  { status, lastSequence, readOnlyOutput = false },
) {
  const normalized = normalizeDescriptor(descriptor);
  const initialReplay = replayBufferFromDescriptor(descriptor);
  const replayState = createTerminalReplayState(initialReplay);
  return {
    ...normalized,
    id: descriptor.sessionId,
    status,
    replay: replayState.replay,
    replayTruncated:
      normalized.replayTruncated || replayState.replayTruncated,
    lastSequence,
    hasSequenceGap: false,
    backgroundActivity: false,
    ...(readOnlyOutput ? { readOnlyOutput: true } : {}),
  };
}

function mergeFocusedCommandDescriptor(tab, descriptor) {
  const normalized = normalizeDescriptor(descriptor);
  const previousThreadId = tab.threadId ?? null;
  const currentSequence = normalizeSequence(tab.lastSequence);
  const descriptorSequence = normalizeSequence(
    descriptor.replayThroughSequence,
  );
  Object.assign(tab, normalized, {
    canResize: tab.canResize === true || normalized.canResize === true,
    canWrite: tab.canWrite === true || normalized.canWrite === true,
    canTerminate: tab.canTerminate === true || normalized.canTerminate === true,
  });
  // The app-server lists user terminals with `threadId: null`, but a tab
  // created on a thread recorded that thread id; keep it so terminal RPCs and
  // notifications stay routed to the thread's app-server.
  if (
    tab.origin === "user" &&
    normalized.threadId == null &&
    previousThreadId != null
  ) {
    tab.threadId = previousThreadId;
  }
  if (descriptor.replayBase64 && descriptorSequence >= currentSequence) {
    const replay = replayBufferFromDescriptor(descriptor);
    const replayState = createTerminalReplayState(replay);
    tab.replay = replayState.replay;
    tab.replayTruncated =
      Boolean(descriptor.replayTruncated) || replayState.replayTruncated;
    tab.lastSequence = descriptorSequence;
    tab.hasSequenceGap = false;
  }
}

function isLivePtyTerminalTab(tab) {
  return (
    tab.readOnlyOutput !== true &&
    (tab.status === "running" || tab.status === "starting")
  );
}

function liveCommandSessionForTerminalFocus(state, command) {
  if (!state || !Array.isArray(state.tabs)) {
    return null;
  }
  const requestedProcessId =
    typeof command.processId === "string" && command.processId.length > 0
      ? command.processId
      : null;
  return (
    state.tabs.find(
      (tab) =>
        tab &&
        tab.origin === "model" &&
        tab.threadId === command.threadId &&
        isLivePtyTerminalTab(tab) &&
        (tab.commandItemId === command.commandItemId ||
          (tab.commandItemId == null &&
            requestedProcessId !== null &&
            tab.processId === requestedProcessId)),
    ) ?? null
  );
}

function commandFocusDescriptorForTerminalFocus(
  command,
  liveSession,
  options = {},
) {
  if (options.liveSessionRefreshed === true && liveSession) {
    return commandFocusDescriptorFromLiveSession(command, liveSession);
  }
  return commandFocusDescriptorFromRequest(command);
}

function commandFocusDescriptorFromRequest(command) {
  if (
    typeof command.command !== "string" ||
    command.command.length === 0 ||
    typeof command.cwd !== "string" ||
    typeof command.status !== "string" ||
    !isRunningCommandStatus(command.status)
  ) {
    return null;
  }
  return {
    sessionId: `command:${command.threadId}:${command.commandItemId}`,
    generation: command.commandItemId,
    origin: "model",
    threadId: command.threadId,
    commandItemId: command.commandItemId,
    processId: command.processId || command.commandItemId,
    title: command.command,
    cwd: command.cwd,
    replayBase64: null,
    replayTruncated: false,
    replayThroughSequence: 0,
    size: null,
    canResize: false,
    canWrite: false,
    canTerminate: false,
  };
}

function commandFocusDescriptorFromLiveSession(command, session) {
  return {
    sessionId: session.sessionId || session.id,
    generation: session.generation || command.commandItemId,
    origin: "model",
    threadId: command.threadId,
    commandItemId: command.commandItemId,
    processId: session.processId || command.processId || command.commandItemId,
    title: session.title || command.commandItemId,
    cwd: session.cwd || "",
    replayBase64: isBytes(session.replay)
      ? toBase64(session.replay)
      : session.replay?.chunks
        ? toBase64(materializeTerminalReplay(session.replay))
        : null,
    replayTruncated: Boolean(session.replayTruncated),
    replayThroughSequence:
      session.lastSequence ?? session.replayThroughSequence ?? 0,
    size: normalizeTerminalSizeDescriptor(session.size),
    canResize: session.canResize !== false,
    canWrite: session.canWrite !== false,
    canTerminate: session.canTerminate !== false,
  };
}

function selectTerminalTab(state, tabId) {
  const tab = state.tabs.find((candidate) => candidate.id === tabId);
  if (!tab) {
    return false;
  }
  state.activeTabId = tab.id;
  tab.backgroundActivity = false;
  return true;
}

function closeTerminalTab(state, tabId) {
  const index = state.tabs.findIndex((tab) => tab.id === tabId);
  if (index === -1) {
    return false;
  }
  const wasActive = state.activeTabId === tabId;
  recordDetachedTerminalSession(state, state.tabs[index]);
  state.tabs.splice(index, 1);
  if (wasActive) {
    state.activeTabId =
      state.tabs[Math.min(index, state.tabs.length - 1)]?.id ?? null;
  }
  return true;
}

function setTerminalTabSize(tab, size) {
  const normalized = normalizeTerminalSizeDescriptor(size);
  if (!normalized) {
    return false;
  }
  tab.size = normalized;
  return true;
}

function markTerminalExited(tab, exitCode) {
  tab.status = "exited";
  tab.exitCode = Number.isInteger(exitCode) ? exitCode : null;
}

function markRunningTerminalsLost(state) {
  for (const tab of state.tabs) {
    if (tab.status === "running" || tab.status === "starting") {
      tab.status = "lost";
    }
  }
}

/// Marks only the running/starting tabs attributed to `threadId` as lost (a
/// model tab names its thread; a user tab records its panel's thread).
function markTerminalTabsLostForThread(state, threadId) {
  if (typeof threadId !== "string" || !threadId) {
    return;
  }
  for (const tab of state.tabs) {
    if (
      tab.threadId === threadId &&
      (tab.status === "running" || tab.status === "starting")
    ) {
      tab.status = "lost";
    }
  }
}

function terminalSessionKey(value) {
  // User terminals are per-connection sessions identified by their random
  // processId; the app-server reports their threadId as null even when the
  // client recorded the thread they were opened on. Leaving threadId out keeps
  // a user tab created with a threadId match its own listing entry (and its
  // detached key). Model terminals stay scoped to their thread.
  return [
    value.origin,
    value.origin === "user" ? "" : (value.threadId ?? ""),
    value.processId,
    value.generation,
  ].join(":");
}

function terminalCommandItemKey(value) {
  if (value.origin !== "model" || !value.threadId || !value.commandItemId) {
    return null;
  }
  return terminalCommandLookupKey(value.threadId, value.commandItemId);
}

/// Whether a detached session key (`terminalSessionKey`) names a user shell
/// with this process id. Parses the key shape in one place so callers never
/// split on `:` themselves (thread ids may contain colons, model command keys
/// share the same set).
function detachedKeyMatchesUserProcessId(key, processId) {
  if (typeof key !== "string" || !key || typeof processId !== "string" || !processId) {
    return false;
  }
  return key.startsWith(`user::${processId}:`);
}

function terminalCommandLookupKey(threadId, commandItemId) {
  if (
    typeof threadId !== "string" ||
    threadId.length === 0 ||
    typeof commandItemId !== "string" ||
    commandItemId.length === 0
  ) {
    return null;
  }
  return ["model-command", threadId, commandItemId].join(":");
}

function recordDetachedTerminalSession(state, value) {
  rememberDetachedTerminalKey(state, terminalSessionKey(value));
  rememberDetachedTerminalKey(state, terminalCommandItemKey(value));
}

function rememberDetachedTerminalKey(state, key) {
  if (typeof key !== "string" || !key) {
    return;
  }
  state.detachedSessionKeys.delete(key);
  state.detachedSessionKeys.add(key);
  while (state.detachedSessionKeys.size > MAX_DETACHED_TERMINAL_SESSIONS) {
    const oldest = state.detachedSessionKeys.values().next().value;
    if (oldest === undefined) {
      break;
    }
    state.detachedSessionKeys.delete(oldest);
  }
}

function detachedKeyBelongsToListingScope(key, threadId) {
  if (typeof key !== "string" || !key) {
    return false;
  }
  if (key.startsWith("user:")) {
    return true;
  }
  if (typeof threadId !== "string" || !threadId) {
    return false;
  }
  return (
    key.startsWith(`model:${threadId}:`) ||
    key.startsWith(`model-command:${threadId}:`)
  );
}

function activeUserResumeTokens(tabs, resumeTokens) {
  if (!(resumeTokens instanceof Map)) {
    return [];
  }
  const activeProcessIds = new Set();
  for (const tab of Array.isArray(tabs) ? tabs : []) {
    if (tab?.origin === "user" && tab.status !== "exited") {
      activeProcessIds.add(tab.processId);
    }
  }
  const tokens = [];
  for (const [processId, token] of resumeTokens) {
    if (activeProcessIds.has(processId)) {
      tokens.push(token);
    }
  }
  return tokens;
}

function pruneInactiveUserResumeTokens(tabs, resumeTokens) {
  if (!(resumeTokens instanceof Map)) {
    return;
  }
  const activeProcessIds = new Set();
  for (const tab of Array.isArray(tabs) ? tabs : []) {
    if (tab?.origin === "user" && tab.status !== "exited") {
      activeProcessIds.add(tab.processId);
    }
  }
  for (const processId of [...resumeTokens.keys()]) {
    if (!activeProcessIds.has(processId)) {
      resumeTokens.delete(processId);
    }
  }
}

function pruneLostUserResumeTokens(tabs, resumeTokens, sessions) {
  if (!(resumeTokens instanceof Map) || !Array.isArray(tabs)) {
    return;
  }
  const listedProcessIds = new Set();
  for (const descriptor of Array.isArray(sessions) ? sessions : []) {
    if (descriptor?.origin === "user" && typeof descriptor.processId === "string") {
      listedProcessIds.add(descriptor.processId);
    }
  }
  for (const tab of tabs) {
    if (
      tab?.origin === "user" &&
      tab.status === "lost" &&
      !listedProcessIds.has(tab.processId)
    ) {
      resumeTokens.delete(tab.processId);
    }
  }
}

function isTerminalSessionDetached(state, value) {
  if (state.detachedSessionKeys.has(terminalSessionKey(value))) {
    return true;
  }
  const commandItemKey = terminalCommandItemKey(value);
  return commandItemKey ? state.detachedSessionKeys.has(commandItemKey) : false;
}

function isRunningCommandStatus(status) {
  const normalized = String(status || "")
    .trim()
    .toLowerCase()
    .replace(/[_-]/g, "");
  return normalized === "running" || normalized === "inprogress";
}

function normalizeDescriptor(descriptor) {
  return {
    sessionId: descriptor.sessionId,
    generation: descriptor.generation,
    origin: descriptor.origin,
    threadId: descriptor.threadId ?? null,
    commandItemId: descriptor.commandItemId ?? null,
    processId: descriptor.processId,
    title: descriptor.title || (descriptor.origin === "user" ? "" : "Terminal"),
    cwd: descriptor.cwd || "",
    replayTruncated: Boolean(descriptor.replayTruncated),
    replayThroughSequence: normalizeSequence(descriptor.replayThroughSequence),
    size: normalizeTerminalSizeDescriptor(descriptor.size),
    canResize: descriptor.canResize !== false,
    canWrite: descriptor.canWrite !== false,
    canTerminate: descriptor.canTerminate !== false,
    exitCode: null,
  };
}

function normalizeTerminalSizeDescriptor(size) {
  if (!size || typeof size !== "object") {
    return null;
  }
  const rows = Math.round(Number(size.rows));
  const cols = Math.round(Number(size.cols));
  if (
    !Number.isSafeInteger(rows) ||
    !Number.isSafeInteger(cols) ||
    rows <= 0 ||
    cols <= 0
  ) {
    return null;
  }
  return { rows, cols };
}

module.exports = {
  MAX_DETACHED_TERMINAL_SESSIONS,
  MAX_TERMINAL_REPLAY_BYTES,
  activeUserResumeTokens,
  addUserTerminal,
  appendCommandOutputCache,
  appendTerminalOutput,
  applyCommandOutputCacheToDescriptor,
  commandFocusDescriptorForTerminalFocus,
  focusCommandTerminal,
  closeTerminalTab,
  createTerminalRefreshScheduler,
  createTerminalPanelState,
  deleteCommandOutputCache,
  markRunningTerminalsLost,
  markTerminalTabsLostForThread,
  markTerminalExited,
  mergeTerminalSessions,
  pruneInactiveUserResumeTokens,
  pruneLostUserResumeTokens,
  liveCommandSessionForTerminalFocus,
  replayBufferFromDescriptor,
  setTerminalTabSize,
  isTerminalSessionDetached,
  isTerminalRelevantNotification,
  selectTerminalTab,
  terminalPanelSnapshot,
  terminalSafeTruncatedReplay,
  terminalTabMetadata,
  terminalTabNeedsLiveSessionRefresh,
  terminalTabsNeedLiveSessionRefresh,
  terminalTabSupports,
  detachedKeyMatchesUserProcessId,
  terminalSessionKey,
};

module.exports.__test = {
  commandFocusDescriptorFromRequest,
  commandFocusDescriptorFromLiveSession,
  terminalCommandItemKey,
};
