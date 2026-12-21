// Polling for an asynchronously created cloud instance.
//
// The control service accepts POST /api/instances with 202 and a `pending`
// row, then provisions the sandbox in the background. The client polls
// GET /api/instances/{id} until the row leaves `pending` (running or failed)
// or the budget is exhausted. Everything here is framework-free so the loop
// can be tested with an injected clock and sleep.

import type {
  CloudAgentApi,
  CloudAgentFailure,
  CloudAgentInstance,
} from "./cloudAgent";

export const PENDING_SPAWN_POLL_INTERVAL_MS = 2_000;
export const PENDING_SPAWN_POLL_MAX_MS = 5 * 60_000;

export type PendingSpawnPollResult =
  | { kind: "settled"; threadId: string; instance: CloudAgentInstance }
  | { kind: "timeout"; threadId: string }
  | { kind: "error"; threadId: string; failure: CloudAgentFailure }
  | { kind: "cancelled"; threadId: string };

export type PendingSpawnPollOptions = {
  intervalMs?: number;
  maxMs?: number;
  signal?: AbortSignal;
  now?: () => number;
  sleep?: (ms: number, signal?: AbortSignal) => Promise<void>;
};

function abortableSleep(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    if (signal?.aborted) {
      resolve();
      return;
    }
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    }, ms);
    const onAbort = () => {
      clearTimeout(timer);
      resolve();
    };
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

/// Polls one pending instance until it settles. The first poll happens after
/// one interval so a just-created row is not queried in the same tick.
export async function pollPendingSpawnInstance(
  api: Pick<CloudAgentApi, "getInstance">,
  threadId: string,
  options: PendingSpawnPollOptions = {},
): Promise<PendingSpawnPollResult> {
  const id = threadId.trim();
  if (!id) {
    return { kind: "cancelled", threadId: id };
  }
  const intervalMs = options.intervalMs ?? PENDING_SPAWN_POLL_INTERVAL_MS;
  const maxMs = options.maxMs ?? PENDING_SPAWN_POLL_MAX_MS;
  const now = options.now ?? Date.now;
  const sleep = options.sleep ?? abortableSleep;
  const signal = options.signal;
  const deadline = now() + maxMs;

  for (;;) {
    if (signal?.aborted) {
      return { kind: "cancelled", threadId: id };
    }
    const remaining = deadline - now();
    if (remaining <= 0) {
      return { kind: "timeout", threadId: id };
    }
    await sleep(Math.min(intervalMs, remaining), signal);
    if (signal?.aborted) {
      return { kind: "cancelled", threadId: id };
    }
    const result = await api.getInstance(id);
    if (signal?.aborted) {
      return { kind: "cancelled", threadId: id };
    }
    if (!result.ok) {
      return { kind: "error", threadId: id, failure: result };
    }
    if (result.data.status !== "pending") {
      return { kind: "settled", threadId: id, instance: result.data };
    }
    if (now() >= deadline) {
      return { kind: "timeout", threadId: id };
    }
  }
}
