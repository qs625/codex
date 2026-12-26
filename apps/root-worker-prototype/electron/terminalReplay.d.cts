// Type surface for the terminal replay buffer shared by Electron main and the
// browser terminal panel.

export declare const MAX_TERMINAL_REPLAY_BYTES: number;

export declare type BoundedTerminalReplay = {
  chunks: Uint8Array[];
  headIndex: number;
  byteLength: number;
};

export declare type TerminalReplayState = {
  replay: BoundedTerminalReplay;
  replayTruncated: boolean;
};

export declare type TerminalReplayTab = {
  replay: BoundedTerminalReplay;
  lastSequence: number | null;
  replayTruncated: boolean;
  hasSequenceGap: boolean;
  status: string;
  backgroundActivity: boolean;
};

export declare function createTerminalReplayState(
  initial?: Uint8Array,
): TerminalReplayState;
export declare function materializeTerminalReplay(
  replay: BoundedTerminalReplay | null | undefined,
): Uint8Array;
export declare function replayBufferFromDescriptor(descriptor: {
  replayBase64?: string | null;
  replayTruncated?: boolean;
}): Uint8Array;
export declare function terminalSafeTruncatedReplay(
  replay: Uint8Array,
): Uint8Array;
export declare function appendTerminalOutput(
  tab: TerminalReplayTab,
  deltaBase64: string,
  sequence?: number | null,
): boolean;
export declare function appendCommandOutputCache(
  state: { commandOutputCache: Map<string, unknown> },
  threadId: string,
  commandItemId: string,
  deltaBase64: string,
  sequence?: number | null,
): unknown;
export declare function applyCommandOutputCacheToDescriptor<T>(
  state: { commandOutputCache: Map<string, unknown> },
  descriptor: T,
): T;
export declare function deleteCommandOutputCache(
  state: { commandOutputCache: Map<string, unknown> },
  threadId: string,
  commandItemId: string,
): boolean;
export declare function normalizeSequence(value: unknown): number;
