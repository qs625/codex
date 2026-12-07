const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

// Restart recovery fanout submits every interrupted thread. The app-server acks
// `turn/start` before the model produces anything, so a plain back-to-back loop
// put ~12 turns into generation within ~2s and the provider answered with a
// burst of `http_429 rate_limit_exceeded`.
//
// A fixed 12s gap was shipped first and did not work: spacing only offsets the
// moment of submission. Every resumed turn stays in flight through its own
// 28-64s 429 backoff, so by t~192s all 16 turns were in flight at once and the
// provider kept rate limiting for 20+ minutes (TTFT 39-105s against a ~13s
// baseline, 10 turns with no output after 13 minutes).
//
// The fanout is therefore bounded by concurrency, not by time: at most K turns
// may be submitted but not yet producing output. A slot is released when the
// turn emits its first assistant item, or when the turn settles (completed /
// interrupted / failed). `turn/started` deliberately does NOT release a slot:
// it arrives with the send acknowledgement, before generation, so releasing
// there reproduces the exact unbounded fanout this replaces.
//
// Releasing a slot does NOT stop that turn's retries: `stream_max_retries = 0`
// means a turn that hits a 429 keeps retrying with a backoff that reaches 600s
// (observed retry_ordinal 11). A short "first output" deadline would therefore
// only resume submitting while the abandoned turn keeps occupying provider
// concurrency - the same mistake as the fixed gap. The watchdog below is only
// a stall guard so a lost notification cannot wedge the queue forever; it must
// stay far above any normal turn duration. Serialising 16 candidates through
// K=3 is expected to take many minutes and is acceptable: recovery is
// background work, and a 429 tail slows the threads the user is actually using.
const DEFAULT_RESTART_RECOVERY_MAX_CONCURRENT = 3;
const DEFAULT_RESTART_RECOVERY_SLOT_WATCHDOG_TIMEOUT_MS = 600_000;

const defaultSleep = (ms) =>
  new Promise((resolve) => {
    const timer = setTimeout(resolve, ms);
    // A pending slot timeout must not keep the Electron main process alive
    // during quit.
    timer.unref?.();
  });

function createThreadAutoResumeCoordinator({
  sendResumeInput,
  logger = console,
  diagnosticLogger = null,
  sleep = defaultSleep,
  maxConcurrent = DEFAULT_RESTART_RECOVERY_MAX_CONCURRENT,
  slotWatchdogTimeoutMs = DEFAULT_RESTART_RECOVERY_SLOT_WATCHDOG_TIMEOUT_MS,
} = {}) {
  function record(...args) {
    try { diagnosticLogger?.record?.(...args); } catch {}
  }

  // threadId -> { slotReleased, releaseSlot, turnId }. Present only while a
  // submitted turn holds a concurrency slot.
  const awaiting = new Map();
  let disposed = false;
  let activeRun = null;

  function release(threadId, reason) {
    const entry = awaiting.get(threadId);
    if (!entry) {
      return false;
    }
    awaiting.delete(threadId);
    entry.releaseSlot(reason);
    return true;
  }

  function turnMatches(entry, turnId) {
    if (turnId == null) {
      return true;
    }
    if (entry.turnId == null) {
      entry.turnId = turnId;
      return true;
    }
    return entry.turnId === turnId;
  }

  return {
    async resumeRestartInterruptedThreads(threads = []) {
      // Slots are keyed by thread id, so a second concurrent fanout would
      // overwrite a live slot. Startup recovery only ever runs one fanout;
      // a duplicate call joins it instead of corrupting the map.
      if (activeRun) {
        return activeRun;
      }
      activeRun = runFanout(threads).finally(() => { activeRun = null; });
      return activeRun;
    },
    noteTurnProgress(threadId, turnId = null) {
      const entry = awaiting.get(threadId);
      if (entry && turnMatches(entry, turnId)) {
        release(threadId, "first_output");
      }
    },
    // Binds the slot to the turn the send created so a later turn's items
    // cannot release it. It deliberately does not release: `turn/started`
    // arrives with the send acknowledgement, before any generation.
    noteTurnStarted(threadId, turnId = null) {
      const entry = awaiting.get(threadId);
      if (entry && turnId != null && entry.turnId == null) {
        entry.turnId = turnId;
      }
    },
    noteTurnSettled(threadId, turnId = null) {
      const entry = awaiting.get(threadId);
      if (!entry) {
        return;
      }
      // A settle we cannot attribute to the resumed turn may belong to an
      // older turn on the same thread; the timeout is the safe fallback.
      if (turnId != null && entry.turnId == null) {
        return;
      }
      if (turnId == null || entry.turnId === turnId) {
        release(threadId, "settled");
      }
    },
    dispose() {
      disposed = true;
      for (const threadId of [...awaiting.keys()]) {
        release(threadId, "disposed");
      }
    },
  };

  async function runFanout(threads) {
    const candidates = pickAutoResumeCandidates(threads);
    const outcomes = new Array(candidates.length).fill(null);
    const requestedLimit = Math.floor(maxConcurrent);
    const limit = Number.isNaN(requestedLimit) || requestedLimit < 1
      ? 1
      : requestedLimit;
    let attemptIndex = 0;
    let cursor = 0;
    const tasks = new Set();

    const startAttempt = (thread, index) => {
      let task;
      task = (async () => {
        const released = waitForSlot(thread.id);
        if (released === null) {
          // Disposed before the send: the candidate is dropped, not failed.
          return;
        }
        const facts = { attempt_index: attemptIndex++, is_self: thread.agentPath === "/self" };
        record("attempt", "begin", facts);
        try {
          await sendResumeInput(
            thread,
            RESTART_RECOVERY_PROMPTS.projectRootFanout,
          );
        } catch (error) {
          // A failed send never entered generation, so it holds no slot.
          release(thread.id, "send_failed");
          record("attempt", "error", facts, error);
          const message = errorMessage(error);
          outcomes[index] = { ok: false, message };
          try {
            logger.warn?.(
              "[prototype] failed to submit restart recovery input",
              JSON.stringify({ threadId: thread.id, message }),
            );
          } catch { /* continue with the remaining recovery candidates */ }
          return;
        }
        outcomes[index] = { ok: true };
        record("attempt", "end", facts);
        await released;
      })().finally(() => {
        tasks.delete(task);
      });
      tasks.add(task);
    };

    function waitForSlot(threadId) {
      if (disposed) {
        return null;
      }
      return new Promise((resolve) => {
        let releaseSlot;
        const slotReleased = new Promise((slotResolve) => {
          releaseSlot = slotResolve;
        });
        const entry = { slotReleased, releaseSlot, turnId: null };
        awaiting.set(threadId, entry);
        slotReleased.then(resolve);
        Promise.resolve(sleep(slotWatchdogTimeoutMs)).then(() => {
          if (awaiting.get(threadId) === entry) {
            release(threadId, "timeout");
          }
        });
      });
    }

    // Concurrency is bounded by live slots, not by tasks: a turn whose send
    // is slow or whose notification never arrives stops holding the slot at
    // the timeout, and the next candidate goes out regardless.
    while (!disposed) {
      while (!disposed && awaiting.size < limit && cursor < candidates.length) {
        const index = cursor++;
        startAttempt(candidates[index], index);
      }
      if (awaiting.size === 0) {
        break;
      }
      // Wait for any slot to free, then top up.
      await Promise.race([...awaiting.values()].map((entry) => entry.slotReleased));
    }

    // Every candidate's send is awaited even if its slot was released early,
    // so resumed/failed accounting stays complete. On dispose the send itself
    // is not cancellable, so return the known outcome instead of hanging quit.
    if (!disposed) {
      await Promise.allSettled([...tasks]);
    }

    const resumedThreadIds = [];
    const failedThreadIds = [];
    const errors = [];
    outcomes.forEach((outcome, index) => {
      if (!outcome) {
        return;
      }
      const threadId = candidates[index].id;
      if (outcome.ok) {
        resumedThreadIds.push(threadId);
        return;
      }
      failedThreadIds.push(threadId);
      errors.push({ threadId, message: outcome.message });
    });
    return {
      resumedThreadIds,
      skippedThreadIds: [],
      failedThreadIds,
      errors,
      focusThreadId: resumedThreadIds[0] ?? null,
    };
  }
}

// Maps app-server notifications onto coordinator slot signals. Kept out of
// main.cjs so the mapping is unit-testable without Electron.
function observeThreadAutoResumeNotification(coordinator, notification) {
  if (!coordinator) {
    return;
  }
  const method = notification?.method;
  const params = notification?.params ?? {};
  const threadId = params.threadId;
  if (!threadId) {
    return;
  }
  if (method === "turn/started") {
    coordinator.noteTurnStarted?.(threadId, params.turn?.id ?? null);
    return;
  }
  if (method === "turn/completed") {
    coordinator.noteTurnSettled?.(threadId, params.turn?.id ?? null);
    return;
  }
  if (
    (method === "item/started" || method === "item/completed") &&
    params.item?.type === "agentMessage"
  ) {
    coordinator.noteTurnProgress?.(threadId, params.turnId ?? null);
    return;
  }
  // The first streamed assistant token is the earliest proof the provider
  // accepted the turn, and it can precede `item/started` reconciliation.
  if (method === "item/agentMessage/delta") {
    coordinator.noteTurnProgress?.(threadId, params.turnId ?? null);
  }
}

function pickAutoResumeCandidates(threads = []) {
  const representatives = new Map();
  for (const thread of threads) {
    if (!thread?.id) {
      continue;
    }
    const current = representatives.get(thread.id);
    const timestamp = thread.updatedAt ?? 0;
    const currentTimestamp = current?.updatedAt ?? 0;
    if (!current || timestamp > currentTimestamp ||
        (timestamp === currentTimestamp && !isRecoveryCandidate(thread))) {
      representatives.set(thread.id, thread);
    }
  }
  return [...representatives.values()]
    .filter(isRecoveryCandidate)
    .sort(
      (left, right) => (right.updatedAt ?? 0) - (left.updatedAt ?? 0),
    );
}

function isRecoveryCandidate(thread) {
  if (thread.restartRecoveryEligible !== undefined) {
    return thread.restartRecoveryEligible === true;
  }
  return !thread.ephemeral && isAutoResumeTargetLifecycleStatus(thread.lifecycleStatus);
}

function isAutoResumeTargetLifecycleStatus(status) {
  // A shutdown (quit/restart) persists the active turn as `interrupted`; only
  // those are auto-resumed. A user Stop persists `cancelled` and is not.
  return status?.type === "final" && status.result?.type === "interrupted";
}

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}

module.exports = {
  createThreadAutoResumeCoordinator,
  isAutoResumeTargetLifecycleStatus,
  observeThreadAutoResumeNotification,
  pickAutoResumeCandidates,
  DEFAULT_RESTART_RECOVERY_MAX_CONCURRENT,
  DEFAULT_RESTART_RECOVERY_SLOT_WATCHDOG_TIMEOUT_MS,
};
