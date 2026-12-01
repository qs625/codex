// Coordinates the two real needs a thread open has:
//   1. hydration: `thread/read` with turns, which also establishes the
//      conversation listener for a live thread;
//   2. subscription: a metadata-only `thread/read` used by paths that only
//      need the thread to be subscribed (browser-related threads, annotation
//      sending, idle re-subscribe).
//
// When both fire for the same thread the client used to send two `thread/read`
// RPCs. The gate lets a pending hydration announce itself synchronously (before
// React runs the child panel effects), so the subscription path can wait for
// that read instead of issuing a second one.
//
// The gate is intentionally per-renderer, in-memory, and carries no durable
// state: it only mirrors an in-flight `loadThread`.

type PendingHydration = {
  promise: Promise<void>;
  resolve: () => void;
};

export type ThreadHydrationGate = {
  /** Announce that a hydration read for `threadId` is pending or in flight. */
  begin(threadId: string): void;
  /** Mark the hydration read finished; waiters resume. Idempotent. */
  release(threadId: string): void;
  /** Release every pending hydration except `threadId` (selection moved on). */
  releaseAllExcept(threadId: string | null): void;
  /** Release every pending hydration (unmount / thread removal). */
  releaseAll(): void;
  /** Resolves when the pending hydration finishes, or null if none is pending. */
  waitFor(threadId: string): Promise<void> | null;
  isPending(threadId: string): boolean;
};

export function createThreadHydrationGate(): ThreadHydrationGate {
  const pending = new Map<string, PendingHydration>();
  return {
    begin(threadId) {
      if (pending.has(threadId)) {
        return;
      }
      let resolve!: () => void;
      const promise = new Promise<void>((settle) => {
        resolve = settle;
      });
      pending.set(threadId, { promise, resolve });
    },
    release(threadId) {
      const entry = pending.get(threadId);
      if (!entry) {
        return;
      }
      pending.delete(threadId);
      entry.resolve();
    },
    releaseAllExcept(threadId) {
      for (const pendingThreadId of [...pending.keys()]) {
        if (pendingThreadId !== threadId) {
          this.release(pendingThreadId);
        }
      }
    },
    releaseAll() {
      for (const pendingThreadId of [...pending.keys()]) {
        this.release(pendingThreadId);
      }
    },
    waitFor(threadId) {
      return pending.get(threadId)?.promise ?? null;
    },
    isPending(threadId) {
      return pending.has(threadId);
    },
  };
}

/**
 * The subscription path must wait for an in-flight hydration only when it is
 * not already subscribed and a hydration read for the same thread is pending.
 * Waiting on an unrelated thread's read, or skipping a real subscription when
 * no hydration exists, would both be wrong.
 */
export function shouldDeferSubscribeToHydration({
  isSubscribed,
  isHydrationPending,
}: {
  isSubscribed: boolean;
  isHydrationPending: boolean;
}) {
  return !isSubscribed && isHydrationPending;
}
