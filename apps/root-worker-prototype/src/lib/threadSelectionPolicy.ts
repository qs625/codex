type ThreadSelectionAction = "none" | "readAndSubscribe";

type ThreadSelectionPolicyInput = {
  selectedThreadId: string | null;
  hasLocalThread: boolean;
  isLoaded: boolean;
  isSubscribed: boolean;
  isLoading: boolean;
  hasLiveCache: boolean;
  isHydrationStale?: boolean;
  selectionChanged?: boolean;
};

export function decideThreadSelectionAction({
  selectedThreadId,
  hasLocalThread,
  isLoaded,
  isSubscribed,
  isLoading,
  hasLiveCache,
  isHydrationStale = false,
  selectionChanged = false,
}: ThreadSelectionPolicyInput): ThreadSelectionAction {
  if (!selectedThreadId) {
    return "none";
  }

  if (selectionChanged && isLoading) {
    return "readAndSubscribe";
  }

  if (isLoading) {
    return "none";
  }

  if (
    isHydrationStale ||
    !hasLocalThread ||
    !isLoaded ||
    !isSubscribed ||
    !hasLiveCache
  ) {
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
};

type ThreadReadSnapshotDecision = "apply" | "staleSelection" | "superseded";

/// A read applies as long as it still owns the selection and request. Live
/// updates arriving while the read was in flight are NOT a rejection: the
/// snapshot is merged monotonically with the live state (`mergeThreadSnapshot`
/// keeps newer live items and statuses), so the read always converges instead
/// of retrying and failing with a refresh conflict on a running thread.
export function resolveThreadReadSnapshotDecision({
  threadId,
  selectedThreadId,
  requestId,
  latestRequestId,
  selectionGeneration,
  currentSelectionGeneration,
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
  return "apply";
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

export function isSelectedThreadLoading(
  selectedThreadId: string | null,
  loadingThreadIds: ReadonlySet<string>,
) {
  return selectedThreadId !== null && loadingThreadIds.has(selectedThreadId);
}

type CompactCompletionConvergenceAction =
  | "none"
  | "markStale"
  | "hydrate";

export function compactCompletionConvergenceAction({
  selectedThreadId,
  threadId,
  method,
  itemType,
  itemId,
  seenCompactionIds,
}: {
  selectedThreadId: string | null;
  threadId: string;
  method: "item/started" | "item/completed";
  itemType: string;
  itemId: string;
  seenCompactionIds: ReadonlySet<string> | undefined;
}): CompactCompletionConvergenceAction {
  if (
    method !== "item/completed" ||
    itemType !== "contextCompaction" ||
    seenCompactionIds?.has(itemId)
  ) {
    return "none";
  }
  return selectedThreadId === threadId ? "hydrate" : "markStale";
}
