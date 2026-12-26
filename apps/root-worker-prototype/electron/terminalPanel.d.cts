// Type surface for the terminal panel state machine shared by Electron main and
// the browser terminal panel (web bridge).

import type {
  BoundedTerminalReplay,
  TerminalReplayState,
} from "./terminalReplay.d.cts";

export declare const MAX_TERMINAL_REPLAY_BYTES: number;
export declare const MAX_DETACHED_TERMINAL_SESSIONS: number;

export declare type TerminalOrigin = "user" | "model";
export declare type TerminalTabStatus = "starting" | "running" | "exited" | "lost";
export declare type TerminalSize = { rows: number; cols: number };

export declare type TerminalPanelTabState = {
  id: string;
  sessionId: string;
  generation: string;
  origin: TerminalOrigin;
  threadId: string | null;
  commandItemId: string | null;
  processId: string;
  title: string;
  cwd: string;
  status: TerminalTabStatus;
  replayBase64: string;
  replayTruncated: boolean;
  replayThroughSequence: number;
  size: TerminalSize | null;
  lastSequence: number | null;
  hasSequenceGap: boolean;
  backgroundActivity: boolean;
  canResize: boolean;
  canWrite: boolean;
  canTerminate: boolean;
  readOnlyOutput?: boolean;
  exitCode: number | null;
  error?: string | null;
};

export declare type TerminalPanelSnapshot = {
  activeTabId: string | null;
  tabs: TerminalPanelTabState[];
  detachedCount: number;
};

export declare type TerminalPanelTab = Omit<
  TerminalPanelTabState,
  "replayBase64"
> & {
  replay: BoundedTerminalReplay;
};

export declare type TerminalPanelState = {
  activeTabId: string | null;
  tabs: TerminalPanelTab[];
  detachedSessionKeys: Set<string>;
  commandOutputCache: Map<string, unknown>;
};

export declare type TerminalSessionDescriptor = {
  sessionId: string;
  generation: string;
  origin: TerminalOrigin;
  threadId?: string | null;
  commandItemId?: string | null;
  processId: string;
  title?: string;
  cwd?: string;
  replayBase64?: string | null;
  replayTruncated?: boolean;
  replayThroughSequence?: number;
  size?: TerminalSize | null;
  canResize?: boolean;
  canWrite?: boolean;
  canTerminate?: boolean;
};

export declare type TerminalFocusCommand = {
  threadId: string;
  commandItemId: string;
  processId?: string | null;
  command?: string | null;
  cwd?: string | null;
  status?: string | null;
};

export declare function createTerminalPanelState(
  commandOutputCache?: Map<string, unknown>,
): TerminalPanelState;
export declare function terminalPanelSnapshot(
  state: TerminalPanelState,
): TerminalPanelSnapshot;
export declare function terminalTabMetadata(
  tab: TerminalPanelTab,
): Omit<TerminalPanelTabState, "replayBase64">;
export declare function terminalTabSupports(
  tab: TerminalPanelTab,
  control: "write" | "resize" | "terminate",
): boolean;
export declare function terminalTabNeedsLiveSessionRefresh(
  tab: TerminalPanelTab,
): boolean;
export declare function terminalTabsNeedLiveSessionRefresh(
  tabs: TerminalPanelTab[],
  threadId: string | null,
): boolean;
export declare function createTerminalRefreshScheduler(options: {
  refresh: (threadId: string) => unknown;
  cooldownMs?: number;
  now?: () => number;
  setTimer?: typeof setTimeout;
  clearTimer?: typeof clearTimeout;
}): {
  request(threadId: string | null | undefined): void;
  cancel(threadId: string | null | undefined): void;
  dispose(): void;
};
export declare function isTerminalRelevantNotification(
  notification: { method?: string; params?: unknown } | null | undefined,
): boolean;
export declare function mergeTerminalSessions(
  state: TerminalPanelState,
  sessions: TerminalSessionDescriptor[],
  threadId?: string | null,
): TerminalPanelState;
export declare function activeUserResumeTokens(
  tabs: TerminalPanelTab[],
  resumeTokens: Map<string, string>,
): string[];
export declare function pruneInactiveUserResumeTokens(
  tabs: TerminalPanelTab[],
  resumeTokens: Map<string, string>,
): void;
export declare function pruneLostUserResumeTokens(
  tabs: TerminalPanelTab[],
  resumeTokens: Map<string, string>,
  sessions: TerminalSessionDescriptor[],
): void;
export declare function addUserTerminal(
  state: TerminalPanelState,
  descriptor: TerminalSessionDescriptor,
): TerminalPanelTab;
export declare function focusCommandTerminal(
  state: TerminalPanelState,
  descriptor: TerminalSessionDescriptor,
): TerminalPanelTab;
export declare function selectTerminalTab(
  state: TerminalPanelState,
  tabId: string,
): boolean;
export declare function closeTerminalTab(
  state: TerminalPanelState,
  tabId: string,
): boolean;
export declare function setTerminalTabSize(
  tab: TerminalPanelTab,
  size: TerminalSize,
): boolean;
export declare function markTerminalExited(
  tab: TerminalPanelTab,
  exitCode: number | null,
): void;
export declare function markRunningTerminalsLost(state: TerminalPanelState): void;
export declare function markTerminalTabsLostForThread(
  state: TerminalPanelState,
  threadId: string,
): void;
export declare function terminalSessionKey(value: {
  origin: TerminalOrigin;
  threadId?: string | null;
  processId: string;
  generation: string;
}): string;
export declare function terminalCommandItemKey(value: {
  origin: TerminalOrigin;
  threadId?: string | null;
  commandItemId?: string | null;
}): string | null;
export declare function detachedKeyMatchesUserProcessId(
  key: string,
  processId: string,
): boolean;
export declare function isTerminalSessionDetached(
  state: TerminalPanelState,
  value: {
    origin: TerminalOrigin;
    threadId?: string | null;
    processId: string;
    generation: string;
  },
): boolean;
export declare function liveCommandSessionForTerminalFocus(
  state: TerminalPanelState,
  command: TerminalFocusCommand,
): TerminalPanelTab | null;
export declare function commandFocusDescriptorForTerminalFocus(
  command: TerminalFocusCommand,
  liveSession: TerminalPanelTab | null,
  options?: { liveSessionRefreshed?: boolean },
): TerminalSessionDescriptor | null;
export declare function commandFocusDescriptorFromRequest(
  command: TerminalFocusCommand,
): TerminalSessionDescriptor | null;
export declare function commandFocusDescriptorFromLiveSession(
  command: TerminalFocusCommand,
  session: TerminalPanelTab,
): TerminalSessionDescriptor;
export declare function replayBufferFromDescriptor(descriptor: {
  replayBase64?: string | null;
  replayTruncated?: boolean;
}): Uint8Array;
export declare function appendCommandOutputCache(
  state: { commandOutputCache: Map<string, unknown> },
  threadId: string,
  commandItemId: string,
  deltaBase64: string,
  sequence?: number | null,
): unknown;
export declare function appendTerminalOutput(
  tab: TerminalPanelTab,
  deltaBase64: string,
  sequence?: number | null,
): boolean;
export declare function applyCommandOutputCacheToDescriptor<T>(
  state: { commandOutputCache: Map<string, unknown> },
  descriptor: T,
): T;
export declare function deleteCommandOutputCache(
  state: { commandOutputCache: Map<string, unknown> },
  threadId: string,
  commandItemId: string,
): boolean;
export declare function terminalSafeTruncatedReplay(
  replay: Uint8Array,
): Uint8Array;
export declare function createTerminalReplayState(
  initial?: Uint8Array,
): TerminalReplayState;
