// Coordinates the two real needs a thread open has:
//   1. hydration: `thread/read` with turns, which also establishes the
//      conversation listener for a live thread;
//   2. subscription: a metadata-only `thread/read` used by paths that only
//      need the thread to be subscribed (browser-related threads, annotation
//      sending, idle re-subscribe).
//
// Opening a thread used to send both reads for the same id. The subscription
// read then queued behind the hydration read on the server's per-thread
// startup_resume_lock (measured p50 637ms, max 1683ms of queue wait).
//
// The gate lets a pending hydration announce itself synchronously (before
// React runs the child panel effects that request a subscription), so the
// subscription path can wait for that read instead of issuing a second one.
//
// It is per-renderer, in-memory, and holds no durable state: it only mirrors
// in-flight `loadThread` reads, and is reference counted because the same
// thread can legitimately have overlapping reads (retry button, interrupt
// mismatch).

type PendingHydration = {
  count: number;
  // A selection can announce a hydration before `loadThread` runs. The next
  // `begin` takes that reservation over instead of adding a second reference,
  // otherwise the count never drains and waiters hang.
  reserved: boolean;
  promise: Promise<void>;
  resolve: () => void;
};

type ThreadHydrationGate = {
  /** Announce a hydration that has not reached `loadThread` yet. */
  reserve(threadId: string): void;
  /** Announce a hydration read for `threadId` (or add a concurrent one). */
  begin(threadId: string): void;
  /** Release one hydration read; waiters resume when the last one finishes. */
  release(threadId: string): void;
  /**
   * Settle `threadId` unconditionally, ignoring its reference count. Used when
   * a selection is abandoned or a thread is removed: the read may still be in
   * flight, but nothing should keep waiting on it.
   */
  cancel(threadId: string): void;
  /** Release every hydration read except `threadId` (selection moved on). */
  releaseAllExcept(threadId: string | null): void;
  /** Release every hydration read (unmount / thread removal). */
  releaseAll(): void;
  /** Resolves when every hydration read for `threadId` finishes, or null. */
  waitFor(threadId: string): Promise<void> | null;
};

export function createThreadHydrationGate(): ThreadHydrationGate {
  const pending = new Map<string, PendingHydration>();
  const createEntry = (reserved: boolean): PendingHydration => {
    let resolve!: () => void;
    const promise = new Promise<void>((settle) => {
      resolve = settle;
    });
    return { count: 0, reserved, promise, resolve };
  };
  const settle = (threadId: string) => {
    const entry = pending.get(threadId);
    if (!entry) {
      return;
    }
    pending.delete(threadId);
    entry.resolve();
  };
  const release = (threadId: string) => {
    const entry = pending.get(threadId);
    if (!entry) {
      return;
    }
    // A reservation that never became a read must still be able to settle, so
    // a waiting subscriber falls back instead of hanging.
    if (entry.reserved) {
      settle(threadId);
      return;
    }
    entry.count -= 1;
    if (entry.count > 0) {
      return;
    }
    settle(threadId);
  };
  const releaseAllExcept = (threadId: string | null) => {
    for (const pendingThreadId of [...pending.keys()]) {
      if (pendingThreadId !== threadId) {
        settle(pendingThreadId);
      }
    }
  };
  return {
    reserve(threadId) {
      if (!pending.has(threadId)) {
        pending.set(threadId, createEntry(true));
      }
    },
    begin(threadId) {
      const entry = pending.get(threadId);
      if (entry) {
        if (entry.reserved) {
          entry.reserved = false;
          entry.count = 1;
          return;
        }
        entry.count += 1;
        return;
      }
      pending.set(threadId, { ...createEntry(false), count: 1 });
    },
    release,
    cancel: settle,
    releaseAllExcept,
    releaseAll() {
      releaseAllExcept(null);
    },
    waitFor(threadId) {
      return pending.get(threadId)?.promise ?? null;
    },
  };
}
type ThreadSubscriptionDeps = {
  isSubscribed(threadId: string): boolean;
  subscribeThread(threadId: string): Promise<{ thread?: unknown }>;
  /**
   * Called once a real subscribe succeeds. `lifecycleAtStart` is captured
   * before the RPC so the caller can avoid overwriting a lifecycle status that
   * changed while the subscribe was in flight.
   */
  onSubscribed(
    threadId: string,
    thread: unknown,
    lifecycleAtStart: unknown,
  ): void;
  onError(error: unknown): void;
  /** Lifecycle status snapshot used for the `onSubscribed` guard. */
  lifecycleStatus(threadId: string): unknown;
};

type ThreadSubscriptionCoordinator = {
  reserveHydration(threadId: string): void;
  beginHydration(threadId: string): void;
  finishHydration(threadId: string): void;
  dropHydration(threadId: string): void;
  dropOtherHydrations(threadId: string | null): void;
  dropAllHydrations(): void;
  ensureSubscribed(threadId: string): Promise<boolean>;
  forget(threadId: string): void;
};

/**
 * The subscribe/hydration merge, injectable so the orchestration (one read on
 * open, fallback to a real subscribe, no hanging waiters, removal safety) is
 * covered by executing tests instead of only source-shape assertions.
 */
export function createThreadSubscriptionCoordinator(
  deps: ThreadSubscriptionDeps,
): ThreadSubscriptionCoordinator {
  const gate = createThreadHydrationGate();
  const inFlight = new Map<string, Promise<boolean>>();
  const removed = new Set<string>();

  async function subscribeNow(threadId: string) {
    if (removed.has(threadId)) {
      return false;
    }
    if (deps.isSubscribed(threadId)) {
      return true;
    }
    const lifecycleAtStart = deps.lifecycleStatus(threadId);
    try {
      const response = await deps.subscribeThread(threadId);
      if (removed.has(threadId)) {
        return false;
      }
      deps.onSubscribed(threadId, response?.thread ?? null, lifecycleAtStart);
      return true;
    } catch (error) {
      if (!removed.has(threadId)) {
        deps.onError(error);
      }
      return false;
    }
  }

  return {
    reserveHydration(threadId) {
      removed.delete(threadId);
      gate.reserve(threadId);
    },
    beginHydration(threadId) {
      removed.delete(threadId);
      gate.begin(threadId);
    },
    finishHydration(threadId) {
      gate.release(threadId);
    },
    dropHydration(threadId) {
      gate.cancel(threadId);
    },
    dropOtherHydrations(threadId) {
      // Selection change: hydrations for other threads can no longer be reused.
      // Every current hydration entry targets the selected thread, so cancelling
      // them wholesale is safe; a background prefetch would need per-read tokens.
      gate.releaseAllExcept(threadId);
    },
    dropAllHydrations() {
      gate.releaseAll();
    },
    forget(threadId) {
      // The removed marker only has to survive until a thread with that id is
      // gone for good; cap the set so a long session cannot grow it without
      // bound. Evict the oldest marker (Set keeps insertion order), never the
      // whole set, so a fresh removal is always honored.
      if (!removed.has(threadId) && removed.size >= 512) {
        const oldest = removed.values().next().value;
        if (oldest !== undefined) removed.delete(oldest);
      }
      removed.add(threadId);
      gate.cancel(threadId);
      inFlight.delete(threadId);
    },
    ensureSubscribed(threadId) {
      // Check the real subscription first: a thread that came back through
      // `thread/started` is subscribed even if it still carries the removal
      // marker, and must not be treated as removed.
      if (deps.isSubscribed(threadId)) {
        removed.delete(threadId);
        return Promise.resolve(true);
      }
      if (removed.has(threadId)) {
        return Promise.resolve(false);
      }
      const existing = inFlight.get(threadId);
      if (existing) {
        return existing;
      }
      const pendingHydration = gate.waitFor(threadId);
      const promise = (
        pendingHydration
          ? pendingHydration.then(() => deps.isSubscribed(threadId))
          : Promise.resolve(false)
      )
        .then((alreadySubscribed) =>
          alreadySubscribed ? true : subscribeNow(threadId),
        )
        .finally(() => {
          if (inFlight.get(threadId) === promise) {
            inFlight.delete(threadId);
          }
        });
      inFlight.set(threadId, promise);
      return promise;
    },
  };
}
