export type ThreadSelectionAction = "none" | "readAndSubscribe";

type ThreadSelectionPolicyInput = {
  selectedThreadId: string | null;
  hasLocalThread: boolean;
  isLoaded: boolean;
  isSubscribed: boolean;
  isLoading: boolean;
  hasLiveCache: boolean;
  selectionChanged?: boolean;
};

export function decideThreadSelectionAction({
  selectedThreadId,
  hasLocalThread,
  isLoaded,
  isSubscribed,
  isLoading,
  hasLiveCache,
  selectionChanged = false,
}: ThreadSelectionPolicyInput): ThreadSelectionAction {
  if (!selectedThreadId) {
    return "none";
  }

  if (selectionChanged) {
    return "readAndSubscribe";
  }

  if (isLoading && !selectionChanged) {
    return "none";
  }

  if (hasLocalThread && isLoaded && isSubscribed) {
    return "none";
  }

  if (!hasLocalThread) {
    return "readAndSubscribe";
  }

  if (!isLoaded && !isSubscribed) {
    return "readAndSubscribe";
  }

  if (!isLoaded) {
    return "readAndSubscribe";
  }

  if (hasLiveCache) {
    return isSubscribed ? "none" : "readAndSubscribe";
  }

  if (!isSubscribed) {
    return "readAndSubscribe";
  }

  return "none";
}

type ThreadReadSnapshotPolicyInput = {
  threadId: string;
  selectedThreadId: string | null;
  requestId: number;
  latestRequestId: number | null;
  selectionGeneration: number;
  currentSelectionGeneration: number;
  wasLoadedAtRequestStart: boolean;
  conversationEpochAtRequestStart: number;
  currentConversationEpoch: number;
};

export type ThreadReadSnapshotDecision =
  | "apply"
  | "conversationChanged"
  | "staleSelection"
  | "superseded";

export function resolveThreadReadSnapshotDecision({
  threadId,
  selectedThreadId,
  requestId,
  latestRequestId,
  selectionGeneration,
  currentSelectionGeneration,
  wasLoadedAtRequestStart,
  conversationEpochAtRequestStart,
  currentConversationEpoch,
}: ThreadReadSnapshotPolicyInput): ThreadReadSnapshotDecision {
  if (
    selectedThreadId !== threadId ||
    selectionGeneration !== currentSelectionGeneration
  ) {
    return "staleSelection";
  }
  if (requestId !== latestRequestId) {
    return "superseded";
  }
  if (
    wasLoadedAtRequestStart &&
    conversationEpochAtRequestStart !== currentConversationEpoch
  ) {
    return "conversationChanged";
  }
  return "apply";
}

export function shouldApplyThreadReadSnapshot(
  input: ThreadReadSnapshotPolicyInput,
) {
  return resolveThreadReadSnapshotDecision(input) === "apply";
}

export function nextThreadReadRequestId(
  requestIdsByThreadId: ReadonlyMap<string, number>,
  threadId: string,
) {
  return (requestIdsByThreadId.get(threadId) ?? 0) + 1;
}

export function shouldFinalizeThreadReadRequest({
  requestId,
  latestRequestId,
}: {
  requestId: number;
  latestRequestId: number | null;
}) {
  return requestId === latestRequestId;
}

export const MAX_THREAD_READ_EPOCH_RETRIES = 3;

export type ThreadReadEpochRetryState = {
  selectionGeneration: number;
  retryCount: number;
};

export function shouldRetryThreadReadAfterConversationChange({
  decision,
  retryCount,
  maxRetries,
}: {
  decision: ThreadReadSnapshotDecision;
  retryCount: number;
  maxRetries: number;
}) {
  return decision === "conversationChanged" && retryCount < maxRetries;
}

export function hasExhaustedThreadReadEpochRetries({
  retryState,
  selectionGeneration,
  maxRetries,
}: {
  retryState: ThreadReadEpochRetryState | undefined;
  selectionGeneration: number;
  maxRetries: number;
}) {
  return (
    retryState?.selectionGeneration === selectionGeneration &&
    retryState.retryCount >= maxRetries
  );
}

export function shouldStartScheduledThreadReadRetry({
  isMounted,
  threadId,
  selectedThreadId,
  requestId,
  latestRequestId,
  selectionGeneration,
  currentSelectionGeneration,
  scheduledRetryState,
  currentRetryState,
  isHydrationStale,
}: {
  isMounted: boolean;
  threadId: string;
  selectedThreadId: string | null;
  requestId: number;
  latestRequestId: number | null;
  selectionGeneration: number;
  currentSelectionGeneration: number;
  scheduledRetryState: ThreadReadEpochRetryState;
  currentRetryState: ThreadReadEpochRetryState | undefined;
  isHydrationStale: boolean;
}) {
  return (
    isMounted &&
    selectedThreadId === threadId &&
    requestId === latestRequestId &&
    selectionGeneration === currentSelectionGeneration &&
    currentRetryState?.selectionGeneration ===
      scheduledRetryState.selectionGeneration &&
    currentRetryState.retryCount === scheduledRetryState.retryCount &&
    isHydrationStale
  );
}

export function isThreadHydratedForSelection({
  isLoaded,
  isHydrationStale,
}: {
  isLoaded: boolean;
  isHydrationStale: boolean;
}) {
  return isLoaded && !isHydrationStale;
}

export function isSelectedThreadLoading(
  selectedThreadId: string | null,
  loadingThreadIds: ReadonlySet<string>,
) {
  return selectedThreadId !== null && loadingThreadIds.has(selectedThreadId);
}
