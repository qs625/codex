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

const PENDING_SPAWN_POLL_INTERVAL_MS = 2_000;
const PENDING_SPAWN_POLL_MAX_MS = 5 * 60_000;

type PendingSpawnPollResult =
  | { kind: "settled"; instance: CloudAgentInstance }
  | { kind: "timeout" }
  | { kind: "error"; failure: CloudAgentFailure }
  | { kind: "cancelled" };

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
    return { kind: "cancelled" };
  }
  const intervalMs = options.intervalMs ?? PENDING_SPAWN_POLL_INTERVAL_MS;
  const maxMs = options.maxMs ?? PENDING_SPAWN_POLL_MAX_MS;
  const now = options.now ?? Date.now;
  const sleep = options.sleep ?? abortableSleep;
  const signal = options.signal;
  const deadline = now() + maxMs;

  for (;;) {
    if (signal?.aborted) {
      return { kind: "cancelled" };
    }
    const remaining = deadline - now();
    if (remaining <= 0) {
      return { kind: "timeout" };
    }
    await sleep(Math.min(intervalMs, remaining), signal);
    if (signal?.aborted) {
      return { kind: "cancelled" };
    }
    const result = await api.getInstance(id);
    if (signal?.aborted) {
      return { kind: "cancelled" };
    }
    if (!result.ok) {
      return { kind: "error", failure: result };
    }
    if (result.data.status !== "pending") {
      return { kind: "settled", instance: result.data };
    }
    if (now() >= deadline) {
      return { kind: "timeout" };
    }
  }
}
