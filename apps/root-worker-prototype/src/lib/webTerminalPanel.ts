// Browser-side terminal panel state machine.
//
// The web client has no Electron main process, so the terminal state machine
// that Electron main runs (`electron/main.cjs` terminal IPC handlers +
// `electron/terminalPanel.cjs`) is reused here and wired to the cloud thread
// WebSocket (`webCloudThreadClient`). The pure state transitions come from the
// shared CJS modules; this file only adds the RPC / notification plumbing.
//
// Behaviour mirrors Electron main for cloud threads:
// - one panel bucket per thread (`createTerminalPanelBuckets`);
// - `terminal/session/list` refresh, with notifications that arrive while a
//   refresh is in flight queued and replayed afterwards;
// - `command/exec/*` notifications for user shells and
//   `item/commandExecution/outputDelta` for model terminals;
// - a closed connection marks that thread's live tabs lost (never falls back
//   to a local app-server — the web client has none).

import {
  activeUserResumeTokens,
  addUserTerminal,
  appendCommandOutputCache,
  appendTerminalOutput,
  applyCommandOutputCacheToDescriptor,
  closeTerminalTab,
  commandFocusDescriptorForTerminalFocus,
  createTerminalPanelState,
  createTerminalRefreshScheduler,
  deleteCommandOutputCache,
  focusCommandTerminal,
  isTerminalRelevantNotification,
  isTerminalSessionDetached,
  liveCommandSessionForTerminalFocus,
  markTerminalExited,
  markTerminalTabsLostForThread,
  mergeTerminalSessions,
  pruneInactiveUserResumeTokens,
  pruneLostUserResumeTokens,
  selectTerminalTab,
  setTerminalTabSize,
  terminalPanelSnapshot,
  terminalSessionKey,
  terminalTabMetadata,
  terminalTabNeedsLiveSessionRefresh,
  terminalTabsNeedLiveSessionRefresh,
  terminalTabSupports,
  type TerminalFocusCommand,
  type TerminalPanelState,
  type TerminalPanelTab,
  type TerminalPanelTabState,
  type TerminalSessionDescriptor,
  type TerminalSize,
} from "../../electron/terminalPanel.cjs";
import {
  createTerminalPanelBuckets,
  type TerminalPanelBucket,
} from "../../electron/terminalPanelBuckets.cjs";

export type WebTerminalSnapshotEvent = {
  type: "snapshot";
  threadId: string | null;
  state: {
    activeTabId: string | null;
    tabs: TerminalPanelTabState[];
    detachedCount: number;
    error: string | null;
  };
};

export type WebTerminalDeltaEvent = {
  type: "delta";
  threadId: string | null;
  tabId: string;
  deltaBase64: string;
  tab: Omit<TerminalPanelTabState, "replayBase64">;
};

export type WebTerminalEvent = WebTerminalSnapshotEvent | WebTerminalDeltaEvent;

export type WebTerminalNotification = {
  method: string;
  params?: any;
};

export type WebTerminalThreadRpc = {
  request(threadId: string, method: string, params?: unknown): Promise<unknown>;
};

export type WebTerminalPanelOptions = {
  threadClient: WebTerminalThreadRpc;
  now?: () => number;
  setTimer?: typeof setTimeout;
  clearTimer?: typeof clearTimeout;
  /// Shell executed for a new user terminal. Cloud sandboxes are Linux images
  /// with bash; the Electron main process uses the local $SHELL instead.
  shell?: string;
  /// Fallback working directory when the caller does not pass one.
  defaultCwd?: string;
  /// Notification queue bound while a refresh is in flight.
  maxPendingNotifications?: number;
  /// Event sink for snapshot/delta events (webBridge broadcasts to its
  /// `subscribeTerminalState` listeners).
  onEvent?: (event: WebTerminalEvent) => void;
};

const DEFAULT_SHELL = "/bin/bash";
const MAX_PENDING_TERMINAL_NOTIFICATIONS = 4096;
const CLOSED_CONNECTION_ERROR =
  "Cloud thread connection closed; reconnect to continue using the terminal.";

const REMOTE_NOT_CONNECTED_MESSAGE =
  "Cloud thread connection is not open; reconnect and retry.";

type WebTerminalPanel = TerminalPanelBucket & {
  threadId: string | null;
  state: TerminalPanelState;
  error: string | null;
  refreshPromise: Promise<boolean> | null;
  refreshThreadId: string | null;
  refreshToken: object | null;
  pendingNotifications: WebTerminalNotification[];
  userTerminalResumeTokens: Map<string, string>;
  fallbackRefreshScheduler: ReturnType<typeof createTerminalRefreshScheduler>;
  connected: boolean;
};

function errorText(error: unknown): string {
  if (error instanceof Error && error.message) {
    return error.message;
  }
  const message = String(error ?? "");
  return message || "terminal request failed";
}

function normalizeSize(size: unknown): TerminalSize {
  const record = (size ?? {}) as { rows?: unknown; cols?: unknown };
  return {
    rows: Math.max(1, Math.min(65535, Math.round(Number(record.rows) || 24))),
    cols: Math.max(1, Math.min(65535, Math.round(Number(record.cols) || 80))),
  };
}

function newProcessId(): string {
  const cryptoObj = (globalThis as { crypto?: Crypto }).crypto;
  if (cryptoObj && typeof cryptoObj.randomUUID === "function") {
    return cryptoObj.randomUUID();
  }
  return `web-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

function candidateProcessIdIsPlaceholder(
  processId: string,
  commandItemId: string,
): boolean {
  return processId.length > 0 && processId === commandItemId;
}

export function createWebTerminalPanel(options: WebTerminalPanelOptions) {
  const threadClient = options.threadClient;
  const shell = options.shell ?? DEFAULT_SHELL;
  const defaultCwd = options.defaultCwd ?? "";
  const maxPendingNotifications =
    options.maxPendingNotifications ?? MAX_PENDING_TERMINAL_NOTIFICATIONS;
  const commandOutputCache = new Map<string, unknown>();

  function emit(event: WebTerminalEvent) {
    try {
      options.onEvent?.(event);
    } catch {
      // A listener must not break the transport.
    }
  }

  function panelState(panel: WebTerminalPanel) {
    return {
      ...terminalPanelSnapshot(panel.state),
      error: panel.error,
    };
  }

  function sendSnapshot(panel: WebTerminalPanel) {
    emit({
      type: "snapshot",
      threadId: panel.threadId ?? null,
      state: panelState(panel),
    });
  }

  function sendDelta(
    panel: WebTerminalPanel,
    event: {
      tabId: string;
      deltaBase64: string;
      tab: Omit<TerminalPanelTabState, "replayBase64">;
    },
  ) {
    emit({ ...event, type: "delta", threadId: panel.threadId ?? null });
  }

  const buckets = createTerminalPanelBuckets<WebTerminalPanel>({
    sessionKey: terminalSessionKey,
    createPanel: (threadId) => {
      const panel = {
        threadId,
        buckets,
        state: createTerminalPanelState(commandOutputCache),
        error: null,
        refreshPromise: null,
        refreshThreadId: null,
        refreshToken: null,
        pendingNotifications: [] as WebTerminalNotification[],
        userTerminalResumeTokens: new Map<string, string>(),
        connected: false,
      } as unknown as WebTerminalPanel;
      panel.fallbackRefreshScheduler = createTerminalRefreshScheduler({
        refresh: (targetThreadId) => refreshSessions(panel, targetThreadId),
        now: options.now,
        setTimer: options.setTimer,
        clearTimer: options.clearTimer,
      });
      return panel;
    },
  });

  function requestForThread(threadId: string | null, method: string, params: unknown) {
    if (!threadId) {
      return Promise.reject(new Error(REMOTE_NOT_CONNECTED_MESSAGE));
    }
    return threadClient.request(threadId, method, params);
  }

  function cacheNotification(notification: WebTerminalNotification) {
    const params = notification.params ?? {};
    if (notification.method === "item/commandExecution/outputDelta") {
      appendCommandOutputCache(
        { commandOutputCache },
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
      deleteCommandOutputCache(
        { commandOutputCache },
        params.threadId,
        params.item.id,
      );
    }
  }

  function notificationNeedsFallbackRefresh(
    panel: WebTerminalPanel,
    notification: WebTerminalNotification,
  ) {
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

  function applyNotification(
    panel: WebTerminalPanel,
    notification: WebTerminalNotification,
    allowRefresh: boolean,
  ) {
    const params = notification.params ?? {};
    if (notification.method === "command/exec/started") {
      const tab = panel.state.tabs.find(
        (candidate) =>
          candidate.origin === "user" &&
          candidate.processId === params.processId &&
          candidate.status === "starting",
      );
      if (tab) {
        tab.generation = params.generation;
        tab.status = "running";
        if (typeof params.resumeToken === "string" && params.resumeToken) {
          panel.userTerminalResumeTokens.set(tab.processId, params.resumeToken);
        }
        sendSnapshot(panel);
      }
      return;
    }
    if (
      notification.method === "item/started" &&
      params.item?.type === "commandExecution" &&
      panel.threadId === params.threadId &&
      allowRefresh
    ) {
      // A PTY is interactive as soon as the process starts, even before it
      // writes output. Listing is the runtime fact that makes the tab available.
      void refreshSessions(panel, panel.threadId);
      return;
    }
    if (notification.method === "command/exec/outputDelta") {
      const tab = panel.state.tabs.find(
        (candidate) =>
          candidate.origin === "user" &&
          candidate.processId === params.processId &&
          candidate.generation === params.generation,
      );
      if (tab && appendTerminalOutput(tab, params.deltaBase64, params.sequence)) {
        tab.backgroundActivity = panel.state.activeTabId !== tab.id;
        sendDelta(panel, {
          tabId: tab.id,
          deltaBase64: params.deltaBase64,
          tab: terminalTabMetadata(tab),
        });
        if (tab.hasSequenceGap && allowRefresh) {
          void refreshSessions(panel, panel.threadId);
        }
      } else if (
        !tab &&
        allowRefresh &&
        !isTerminalSessionDetached(panel.state, {
          origin: "user",
          threadId: null,
          processId: params.processId,
          generation: params.generation,
        })
      ) {
        void refreshSessions(panel, panel.threadId);
      }
      return;
    }
    if (notification.method === "command/exec/exited") {
      const tab = panel.state.tabs.find(
        (candidate) =>
          candidate.origin === "user" &&
          candidate.processId === params.processId &&
          candidate.generation === params.generation,
      );
      if (tab) {
        markTerminalExited(tab, params.exitCode);
        panel.userTerminalResumeTokens.delete(tab.processId);
        sendSnapshot(panel);
      }
      return;
    }
    if (notification.method === "item/commandExecution/outputDelta") {
      const tab = panel.state.tabs.find(
        (candidate) =>
          candidate.origin === "model" &&
          candidate.threadId === params.threadId &&
          candidate.commandItemId === params.itemId &&
          (candidate.processId === params.processId ||
            candidate.processId === params.itemId),
      );
      if (
        tab &&
        candidateProcessIdIsPlaceholder(tab.processId, params.itemId) &&
        typeof params.processId === "string" &&
        params.processId.length > 0
      ) {
        tab.processId = params.processId;
      }
      if (
        tab &&
        params.deltaBase64 &&
        appendTerminalOutput(tab, params.deltaBase64, params.sequence)
      ) {
        const needsLiveRefresh = terminalTabNeedsLiveSessionRefresh(tab);
        tab.backgroundActivity = panel.state.activeTabId !== tab.id;
        sendDelta(panel, {
          tabId: tab.id,
          deltaBase64: params.deltaBase64,
          tab: terminalTabMetadata(tab),
        });
        if (allowRefresh && (tab.hasSequenceGap || needsLiveRefresh)) {
          if (tab.hasSequenceGap) {
            void refreshSessions(panel, params.threadId);
          } else {
            panel.fallbackRefreshScheduler.request(params.threadId);
          }
        }
      } else if (
        !tab &&
        allowRefresh &&
        panel.threadId === params.threadId &&
        !isTerminalSessionDetached(panel.state, {
          origin: "model",
          threadId: params.threadId,
          processId: params.processId,
          generation: params.itemId,
        })
      ) {
        void refreshSessions(panel, panel.threadId);
      }
      return;
    }
    if (
      notification.method === "item/completed" &&
      params.item?.type === "commandExecution"
    ) {
      deleteCommandOutputCache(
        { commandOutputCache },
        params.threadId,
        params.item.id,
      );
      const tab = panel.state.tabs.find(
        (candidate) =>
          candidate.origin === "model" &&
          candidate.threadId === params.threadId &&
          candidate.commandItemId === params.item.id,
      );
      if (tab) {
        markTerminalExited(tab, params.item.exitCode);
        sendSnapshot(panel);
      }
      if (
        !terminalTabsNeedLiveSessionRefresh(panel.state.tabs, params.threadId)
      ) {
        panel.fallbackRefreshScheduler.cancel(params.threadId);
      }
    }
  }

  async function refreshSessions(
    panel: WebTerminalPanel,
    threadId: string | null = panel.threadId,
  ): Promise<boolean> {
    if (panel.refreshPromise && panel.refreshThreadId === threadId) {
      return panel.refreshPromise;
    }
    const refreshToken = {};
    panel.refreshThreadId = threadId;
    panel.refreshToken = refreshToken;
    const refreshPromise = Promise.resolve().then(async () => {
      try {
        const response = (await requestForThread(threadId, "terminal/session/list", {
          threadId,
          userResumeTokens: activeUserResumeTokens(
            panel.state.tabs,
            panel.userTerminalResumeTokens,
          ),
        })) as { data?: TerminalSessionDescriptor[] } | null;
        if (panel.threadId !== threadId) {
          return false;
        }
        const sessions = panel.buckets?.sessionsFor
          ? (panel.buckets.sessionsFor(panel, response?.data ?? []) as TerminalSessionDescriptor[])
          : (response?.data ?? []);
        pruneInactiveUserResumeTokens(panel.state.tabs, panel.userTerminalResumeTokens);
        mergeTerminalSessions(panel.state, sessions, threadId);
        pruneLostUserResumeTokens(
          panel.state.tabs,
          panel.userTerminalResumeTokens,
          sessions,
        );
        const pending = panel.pendingNotifications.splice(0);
        for (const notification of pending) {
          applyNotification(panel, notification, false);
        }
        panel.error = null;
        return true;
      } catch (error) {
        if (panel.threadId === threadId) {
          panel.error = errorText(error);
        }
        return false;
      } finally {
        if (panel.refreshToken === refreshToken) {
          panel.refreshPromise = null;
          panel.refreshThreadId = null;
          panel.refreshToken = null;
        }
        if (panel.threadId === threadId) {
          sendSnapshot(panel);
        }
      }
    });
    panel.refreshPromise = refreshPromise;
    return refreshPromise;
  }

  function requireTab(panel: WebTerminalPanel, tabId: string): TerminalPanelTab {
    const tab = panel.state.tabs.find((candidate) => candidate.id === tabId);
    if (!tab) {
      throw new Error("Terminal tab not found");
    }
    if (tab.status !== "running" && tab.status !== "starting") {
      throw new Error("Terminal session is no longer running");
    }
    return tab;
  }

  function controlThreadId(panel: WebTerminalPanel, tab: TerminalPanelTab) {
    if (typeof tab.threadId === "string" && tab.threadId.length > 0) {
      return tab.threadId;
    }
    return panel.threadId ?? null;
  }

  function controlTarget(panel: WebTerminalPanel, tab: TerminalPanelTab) {
    return {
      sessionId: tab.sessionId,
      generation: tab.generation,
      origin: tab.origin,
      threadId:
        tab.origin === "user" ? controlThreadId(panel, tab) : tab.threadId,
      commandItemId: tab.commandItemId,
      processId: tab.processId,
      resumeToken:
        tab.origin === "user"
          ? (panel.userTerminalResumeTokens.get(tab.processId) ?? null)
          : null,
    };
  }

  function panelForThread(threadId: string | null | undefined) {
    return buckets.get(threadId ?? null);
  }

  function panelForTab(threadId: string | null | undefined, tabId: string) {
    return buckets.forTab(threadId ?? null, tabId);
  }

  function getState(threadId?: string | null) {
    const panel = panelForThread(threadId ?? null);
    return refreshSessions(panel, panel.threadId).then(() => panelState(panel));
  }

  function create(payload: {
    cwd?: string | null;
    size?: { rows: number; cols: number };
    threadId?: string | null;
  } = {}) {
    const panel = panelForThread(payload.threadId ?? null);
    const processId = newProcessId();
    const size = normalizeSize(payload.size);
    const cwd = payload.cwd || defaultCwd;
    const descriptor: TerminalSessionDescriptor = {
      sessionId: `user:${processId}`,
      generation: processId,
      origin: "user",
      threadId: panel.threadId ?? null,
      commandItemId: null,
      processId,
      title: "",
      cwd,
      replayBase64: null,
      replayTruncated: false,
      replayThroughSequence: 0,
      size,
      canResize: true,
      canWrite: true,
      canTerminate: true,
    };
    const tab = addUserTerminal(panel.state, descriptor);
    panel.buckets?.recordUserShellOwner?.(processId, panel.threadId);
    panel.error = null;
    sendSnapshot(panel);
    const params: Record<string, unknown> = {
      command: [shell],
      processId,
      tty: true,
      disableTimeout: true,
      disableOutputCap: true,
      size,
    };
    if (cwd) {
      params.cwd = cwd;
    }
    void requestForThread(panel.threadId, "command/exec", params).catch(
      (error) => {
        tab.status = "lost";
        tab.error = errorText(error);
        sendSnapshot(panel);
      },
    );
    return Promise.resolve(panelState(panel));
  }

  function select(tabId: string, threadId?: string | null) {
    const panel = panelForTab(threadId, tabId);
    if (!selectTerminalTab(panel.state, tabId)) {
      return Promise.reject(new Error("Terminal tab not found"));
    }
    sendSnapshot(panel);
    return Promise.resolve(panelState(panel));
  }

  async function focusCommand(command: TerminalFocusCommand) {
    if (
      !command ||
      typeof command.threadId !== "string" ||
      typeof command.commandItemId !== "string" ||
      (command.processId !== undefined &&
        command.processId !== null &&
        typeof command.processId !== "string")
    ) {
      throw new Error("Live command is no longer available");
    }
    const panel = panelForThread(command.threadId);
    const refreshed = await refreshSessions(panel, command.threadId);
    const liveSession = refreshed
      ? liveCommandSessionForTerminalFocus(panel.state, command)
      : null;
    const focusDescriptor = commandFocusDescriptorForTerminalFocus(
      command,
      liveSession,
      { liveSessionRefreshed: refreshed },
    );
    if (!focusDescriptor) {
      throw new Error("Live command is no longer available");
    }
    const tab = focusCommandTerminal(
      panel.state,
      applyCommandOutputCacheToDescriptor(panel.state, focusDescriptor),
    );
    panel.error = null;
    sendSnapshot(panel);
    return { state: panelState(panel), tabId: tab.id };
  }

  function close(tabId: string, threadId?: string | null) {
    const panel = panelForTab(threadId, tabId);
    const closingTab = panel.state.tabs.find((tab) => tab.id === tabId) ?? null;
    if (!closeTerminalTab(panel.state, tabId)) {
      return Promise.reject(new Error("Terminal tab not found"));
    }
    if (closingTab?.origin === "user") {
      panel.userTerminalResumeTokens.delete(closingTab.processId);
    }
    pruneInactiveUserResumeTokens(panel.state.tabs, panel.userTerminalResumeTokens);
    sendSnapshot(panel);
    return Promise.resolve(panelState(panel));
  }

  async function write(payload: {
    tabId: string;
    deltaBase64: string;
    threadId?: string | null;
  }) {
    const panel = panelForTab(payload.threadId, payload.tabId);
    const tab = requireTab(panel, payload.tabId);
    if (!terminalTabSupports(tab, "write")) {
      throw new Error(
        "Terminal input is not supported by this execution environment",
      );
    }
    await requestForThread(controlThreadId(panel, tab), "terminal/session/write", {
      ...controlTarget(panel, tab),
      deltaBase64: payload.deltaBase64,
    });
    return { ok: true as const };
  }

  async function resize(payload: {
    tabId: string;
    size: { rows: number; cols: number };
    threadId?: string | null;
  }) {
    const panel = panelForTab(payload.threadId, payload.tabId);
    const tab = requireTab(panel, payload.tabId);
    if (!terminalTabSupports(tab, "resize")) {
      throw new Error(
        "Terminal resize is not supported by this execution environment",
      );
    }
    const size = normalizeSize(payload.size);
    await requestForThread(controlThreadId(panel, tab), "terminal/session/resize", {
      ...controlTarget(panel, tab),
      size,
    });
    if (setTerminalTabSize(tab, size)) {
      sendSnapshot(panel);
    }
    return { ok: true as const };
  }

  async function updatePreferredSize(payload: {
    threadId: string;
    size: { rows: number; cols: number };
  }) {
    const threadId =
      typeof payload?.threadId === "string" ? payload.threadId : "";
    if (!threadId) {
      throw new Error("Thread id is required to update terminal size");
    }
    await requestForThread(threadId, "terminal/preferredSize/update", {
      threadId,
      size: normalizeSize(payload.size),
    });
    return { ok: true as const };
  }

  /// Routes one notification envelope from the cloud thread WebSocket. The
  /// envelope carries the connection's thread id (command/exec notifications
  /// have no threadId in params), so the panel that owns that thread applies
  /// it and no other thread's panel can see it.
  function handleNotification(envelope: {
    threadId?: string | null;
    remote?: boolean;
    notification?: WebTerminalNotification;
    method?: string;
    params?: unknown;
  }) {
    const notification = envelope?.notification ?? {
      method: envelope?.method ?? "",
      params: envelope?.params,
    };
    if (!isTerminalRelevantNotification(notification)) {
      return false;
    }
    const attributed: WebTerminalNotification = {
      ...notification,
      threadId: envelope?.threadId ?? null,
      remote: true,
    } as WebTerminalNotification;
    cacheNotification(attributed);
    const panel = panelForThread(envelope?.threadId ?? null);
    if (panel.refreshPromise) {
      if (notificationNeedsFallbackRefresh(panel, attributed)) {
        panel.fallbackRefreshScheduler.request(
          attributed.params?.threadId ?? null,
        );
      }
      panel.pendingNotifications.push(attributed);
      if (panel.pendingNotifications.length > maxPendingNotifications) {
        panel.pendingNotifications.splice(
          0,
          panel.pendingNotifications.length - maxPendingNotifications,
        );
      }
      return true;
    }
    applyNotification(panel, attributed, true);
    return true;
  }

  /// Mirrors Electron main's `handleRemoteTerminalConnectionChange`: a closed
  /// connection marks the thread's live tabs lost (no local fallback exists in
  /// the browser), and a reopened connection refreshes the session list.
  function connectionChange(threadId: string | null | undefined, connected: boolean) {
    if (typeof threadId !== "string" || !threadId) {
      return;
    }
    const panel = panelForThread(threadId);
    panel.connected = connected;
    if (connected) {
      void refreshSessions(panel, threadId);
      return;
    }
    markTerminalTabsLostForThread(panel.state, threadId);
    panel.error = CLOSED_CONNECTION_ERROR;
    sendSnapshot(panel);
  }

  function dispose() {
    buckets.dispose();
  }

  return {
    getState,
    create,
    select,
    focusCommand,
    close,
    write,
    resize,
    updatePreferredSize,
    handleNotification,
    connectionChange,
    dispose,
    panelForThread,
  };
}

export type WebTerminalPanelController = ReturnType<typeof createWebTerminalPanel>;
