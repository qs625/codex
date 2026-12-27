// Type surface for the terminal shell helpers shared by Electron main and the
// browser terminal panel (`src/lib/webTerminalPanel.ts`).

import type { TerminalPanelTab, TerminalSize } from "./terminalPanel.d.cts";

export declare const MAX_PENDING_TERMINAL_NOTIFICATIONS: number;
export declare const CLOSED_CONNECTION_ERROR: string;
export declare const REMOTE_NOT_CONNECTED_MESSAGE: string;

export declare function normalizeTerminalSize(size: unknown): TerminalSize;
export declare function candidateProcessIdIsPlaceholder(
  processId: string,
  commandItemId: string,
): boolean;
export declare function terminalControlThreadId(
  panel: { threadId: string | null },
  tab: TerminalPanelTab,
): string | null;
export declare function cacheTerminalNotification(
  owner: { commandOutputCache: Map<string, unknown> },
  notification: {
    method: string;
    params?: Record<string, any> | null;
  },
): void;
export declare function terminalNotificationNeedsFallbackRefresh(
  panel: { state: { tabs: TerminalPanelTab[] } },
  notification: {
    method: string;
    params?: Record<string, any> | null;
  },
): boolean;
export declare function terminalControlTarget(
  panel: {
    threadId: string | null;
    userTerminalResumeTokens: Map<string, string>;
  },
  tab: TerminalPanelTab,
): {
  sessionId: string;
  generation: string;
  origin: TerminalPanelTab["origin"];
  threadId: string | null;
  commandItemId: string | null;
  processId: string;
  resumeToken: string | null;
};
