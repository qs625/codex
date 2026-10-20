type TerminalReplayState = {
  id: string;
  lastSequence: number | null;
  replayThroughSequence: number;
  hasSequenceGap: boolean;
};

export const MAX_PENDING_TERMINAL_REPLAY_BYTES = 1024 * 1024;

export type RenderedTerminalReplay = {
  tabId: string;
  lastSequence: number | null;
  hasSequenceGap: boolean;
};

export type PendingTerminalReplay<T> = {
  tabId: string | null;
  chunks: Array<{ bytes: Uint8Array; tab: T }>;
  totalBytes: number;
  truncated: boolean;
};

export function createPendingTerminalReplay<T>(): PendingTerminalReplay<T> {
  return {
    tabId: null,
    chunks: [],
    totalBytes: 0,
    truncated: false,
  };
}

export function appendPendingTerminalDelta<T>(
  pending: PendingTerminalReplay<T>,
  tabId: string,
  bytes: Uint8Array,
  tab: T,
  maxBytes = MAX_PENDING_TERMINAL_REPLAY_BYTES,
) {
  if (pending.tabId !== tabId) {
    clearPendingTerminalReplay(pending);
    pending.tabId = tabId;
  }
  if (bytes.byteLength === 0) {
    return;
  }
  pending.chunks.push({ bytes, tab });
  pending.totalBytes += bytes.byteLength;
  while (pending.totalBytes > maxBytes && pending.chunks.length > 0) {
    const excess = pending.totalBytes - maxBytes;
    const first = pending.chunks[0];
    if (first.bytes.byteLength <= excess) {
      pending.chunks.shift();
      pending.totalBytes -= first.bytes.byteLength;
    } else {
      first.bytes = first.bytes.subarray(excess);
      pending.totalBytes -= excess;
    }
    pending.truncated = true;
  }
}

export function clearPendingTerminalReplay<T>(
  pending: PendingTerminalReplay<T>,
  tabId: string | null = null,
) {
  if (tabId != null && pending.tabId !== tabId) {
    return;
  }
  pending.tabId = null;
  pending.chunks = [];
  pending.totalBytes = 0;
  pending.truncated = false;
}

export function terminalReplayForMount<T extends { id: string }>(
  mountedTabId: string,
  initialTab: T,
  latestTab: T | null,
) {
  return latestTab?.id === mountedTabId ? latestTab : initialTab;
}

export function terminalReplaySequence(
  tab: Pick<TerminalReplayState, "lastSequence" | "replayThroughSequence">,
) {
  if (Number.isSafeInteger(tab.lastSequence) && tab.lastSequence! >= 0) {
    return tab.lastSequence;
  }
  return Number.isSafeInteger(tab.replayThroughSequence) &&
    tab.replayThroughSequence >= 0
    ? tab.replayThroughSequence
    : null;
}

export function renderedTerminalReplay(
  tab: TerminalReplayState,
): RenderedTerminalReplay {
  return {
    tabId: tab.id,
    lastSequence: terminalReplaySequence(tab),
    hasSequenceGap: tab.hasSequenceGap,
  };
}

export function shouldWriteTerminalDelta(
  rendered: RenderedTerminalReplay | null,
  tab: TerminalReplayState,
) {
  if (!rendered || rendered.tabId !== tab.id) {
    return false;
  }
  const nextSequence =
    Number.isSafeInteger(tab.lastSequence) && tab.lastSequence! >= 0
      ? tab.lastSequence
      : null;
  return (
    nextSequence == null ||
    rendered.lastSequence == null ||
    nextSequence > rendered.lastSequence
  );
}

export function shouldReconcileTerminalSnapshot(
  rendered: RenderedTerminalReplay | null,
  tab: TerminalReplayState,
) {
  if (!rendered || rendered.tabId !== tab.id) {
    return false;
  }
  const nextSequence = terminalReplaySequence(tab);
  if (
    nextSequence != null &&
    (rendered.lastSequence == null || nextSequence > rendered.lastSequence)
  ) {
    return true;
  }
  return (
    rendered.hasSequenceGap &&
    !tab.hasSequenceGap &&
    (nextSequence == null ||
      rendered.lastSequence == null ||
      nextSequence >= rendered.lastSequence)
  );
}
