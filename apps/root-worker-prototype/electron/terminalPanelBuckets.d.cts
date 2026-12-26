// Type surface for the per-thread terminal panel buckets.

import type {
  TerminalPanelState,
  TerminalPanelTab,
  TerminalSessionDescriptor,
} from "./terminalPanel.d.cts";

export declare type TerminalPanelBucket = {
  threadId: string | null;
  state: TerminalPanelState;
  error: string | null;
  buckets?: TerminalPanelBuckets<any>;
  fallbackRefreshScheduler?: { dispose?: () => void };
  userTerminalResumeTokens?: Map<string, string>;
};

export declare type TerminalPanelBuckets<T extends TerminalPanelBucket> = {
  get(threadId: string | null | undefined): T;
  forTab(threadId: string | null | undefined, tabId: string): T;
  values(): T[];
  dispose(): void;
  sessionsFor(
    panel: T,
    sessions: TerminalSessionDescriptor[],
  ): TerminalSessionDescriptor[];
  recordUserShellOwner(
    processId: string,
    threadId: string | null | undefined,
  ): void;
  key(threadId: string | null | undefined): string;
};

export declare function terminalBucketKey(
  threadId: string | null | undefined,
): string;
export declare function createTerminalPanelBuckets<T extends TerminalPanelBucket>(options: {
  createPanel: (threadId: string | null) => T;
  sessionKey?: (value: TerminalPanelTab | TerminalSessionDescriptor) => string;
}): TerminalPanelBuckets<T>;
