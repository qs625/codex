/**
 * Terminal panels are per-thread: the main process keeps one bucket per
 * thread id ("none" for no thread selected) and tags every state event with
 * the bucket's thread. A panel mounted for thread X must ignore snapshots and
 * deltas that belong to any other thread.
 */
export function terminalEventMatchesThread(
  event: { threadId?: string | null },
  threadId: string | null,
): boolean {
  return (event.threadId ?? null) === (threadId ?? null);
}

// Test seam: production code derives the terminal bucket inline; kept exported
// for terminalPanelThreadBinding.test.ts.
export function terminalBucketKey(threadId: string | null | undefined): string {
  return typeof threadId === "string" && threadId.length > 0
    ? threadId
    : "none";
}
