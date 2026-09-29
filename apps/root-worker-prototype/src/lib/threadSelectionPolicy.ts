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

  if (isLoading) {
    return "none";
  }

  if (hasLocalThread && isLoaded && isSubscribed) {
    return "none";
  }

  if (!hasLocalThread) {
    return "readAndSubscribe";
  }

  if (selectionChanged) {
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
  wasLoadedAtRequestStart: boolean;
  conversationEpochAtRequestStart: number;
  currentConversationEpoch: number;
};

export function shouldApplyThreadReadSnapshot({
  threadId,
  selectedThreadId,
  requestId,
  latestRequestId,
  wasLoadedAtRequestStart,
  conversationEpochAtRequestStart,
  currentConversationEpoch,
}: ThreadReadSnapshotPolicyInput) {
  return (
    selectedThreadId === threadId &&
    requestId === latestRequestId &&
    (!wasLoadedAtRequestStart ||
      conversationEpochAtRequestStart === currentConversationEpoch)
  );
}

export function nextThreadReadRequestId(
  requestIdsByThreadId: ReadonlyMap<string, number>,
  threadId: string,
) {
  return (requestIdsByThreadId.get(threadId) ?? 0) + 1;
}

export function isSelectedThreadLoading(
  selectedThreadId: string | null,
  loadingThreadIds: ReadonlySet<string>,
) {
  return selectedThreadId !== null && loadingThreadIds.has(selectedThreadId);
}
