"use strict";

const {
  appendCommandOutputCache,
  deleteCommandOutputCache,
  terminalTabNeedsLiveSessionRefresh,
} = require("./terminalPanel.cjs");

// Terminal shell values shared by the Electron main process and the browser
// terminal panel (`src/lib/webTerminalPanel.ts`). Both shells must agree on the
// notification queue bound, the cloud connection error copy and the small pure
// helpers below; keeping them in one module stops the two copies from drifting
// (T69-44 P2-7).

/// Notification queue bound while a `terminal/session/list` refresh is in
/// flight.
const MAX_PENDING_TERMINAL_NOTIFICATIONS = 4096;

/// Panel error shown when the cloud thread connection for a terminal closes.
const CLOSED_CONNECTION_ERROR =
  "Cloud thread connection closed; reconnect to continue using the terminal.";

/// Error for a terminal RPC addressed to a cloud thread with no open socket.
const REMOTE_NOT_CONNECTED_MESSAGE =
  "Cloud thread connection is not open; reconnect and retry.";

/// Clamps an untrusted terminal size to a sane rows/cols pair.
function normalizeTerminalSize(size) {
  return {
    rows: Math.max(1, Math.min(65535, Math.round(Number(size?.rows) || 24))),
    cols: Math.max(1, Math.min(65535, Math.round(Number(size?.cols) || 80))),
  };
}

/// A model terminal created from a command item starts with the item id as its
/// process id placeholder; the first real output delta replaces it.
function candidateProcessIdIsPlaceholder(processId, commandItemId) {
  return (
    typeof processId === "string" &&
    processId.length > 0 &&
    processId === commandItemId
  );
}

/// Thread whose app-server owns a tab's terminal RPCs. A model tab names its
/// thread; a user tab records the panel's thread at creation time. Older user
/// tabs without a thread id fall back to the panel's current thread.
function terminalControlThreadId(panel, tab) {
  if (typeof tab.threadId === "string" && tab.threadId.length > 0) {
    return tab.threadId;
  }
  return panel.threadId ?? null;
}

/// RPC target for a terminal tab: the thread, session and (for user shells)
/// resume token the app-server needs to address the running process.
function terminalControlTarget(panel, tab) {
  return {
    sessionId: tab.sessionId,
    generation: tab.generation,
    origin: tab.origin,
    threadId:
      tab.origin === "user"
        ? terminalControlThreadId(panel, tab)
        : tab.threadId,
    commandItemId: tab.commandItemId,
    processId: tab.processId,
    resumeToken:
      tab.origin === "user"
        ? (panel.userTerminalResumeTokens.get(tab.processId) ?? null)
        : null,
  };
}

/// Writes a command-execution notification into the shared output cache. Both
/// shells keep the cache outside the panel state, so the caller passes the
/// owner object (`{ commandOutputCache }`).
function cacheTerminalNotification(owner, notification) {
  const params = notification.params ?? {};
  if (notification.method === "item/commandExecution/outputDelta") {
    appendCommandOutputCache(
      owner,
      params.threadId,
      params.itemId,
      params.deltaBase64,
      params.sequence,
    );
    return;
  }
  if (
    notification.method === "item/completed" &&
    params.item?.type === "commandExecution"
  ) {
    deleteCommandOutputCache(owner, params.threadId, params.item.id);
  }
}

/// Whether a model terminal output delta should schedule a fallback session
/// refresh because the tab is waiting for a live session listing.
function terminalNotificationNeedsFallbackRefresh(panel, notification) {
  if (notification.method !== "item/commandExecution/outputDelta") {
    return false;
  }
  const params = notification.params ?? {};
  return panel.state.tabs.some(
    (tab) =>
      tab.origin === "model" &&
      tab.threadId === params.threadId &&
      tab.commandItemId === params.itemId &&
      terminalTabNeedsLiveSessionRefresh(tab),
  );
}

module.exports = {
  MAX_PENDING_TERMINAL_NOTIFICATIONS,
  CLOSED_CONNECTION_ERROR,
  REMOTE_NOT_CONNECTED_MESSAGE,
  normalizeTerminalSize,
  candidateProcessIdIsPlaceholder,
  terminalControlThreadId,
  terminalControlTarget,
  cacheTerminalNotification,
  terminalNotificationNeedsFallbackRefresh,
};
