const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

// Restart recovery submits one ordinary input per interrupted thread.
//
// There is deliberately no concurrency gate or rate-limit handling here: the
// client must not know about provider throttling. A 429 is retried by the
// transport layer's own per-request exponential backoff, so the client simply
// submits and reports the outcome.
//
// The only pacing left is a small stagger between submissions so a burst of
// resumed turns does not open all connections in the same millisecond. It is
// not a limit: every candidate is still sent, and the stagger does not wait
// for anything to finish.
const SUBMIT_STAGGER_MS = 200;

const defaultSleep = (ms) =>
  new Promise((resolve) => {
    const timer = setTimeout(resolve, ms);
    // A pending stagger must not keep the Electron main process alive during
    // quit.
    timer.unref?.();
  });

function createThreadAutoResumeCoordinator({
  sendResumeInput,
  logger = console,
  diagnosticLogger = null,
  sleep = defaultSleep,
  submitStaggerMs = SUBMIT_STAGGER_MS,
} = {}) {
  function record(...args) {
    try { diagnosticLogger?.record?.(...args); } catch {}
  }

  let disposed = false;
  let activeRun = null;
  let resolveDisposed;
  const disposedSignal = new Promise((resolve) => {
    resolveDisposed = resolve;
  });

  return {
    async resumeRestartInterruptedThreads(threads = []) {
      // Startup recovery only ever runs one fanout; a duplicate call joins it
      // instead of racing the same threads.
      if (activeRun) {
        return activeRun;
      }
      activeRun = runFanout(threads).finally(() => { activeRun = null; });
      return activeRun;
    },
    dispose() {
      disposed = true;
      resolveDisposed?.();
    },
  };

  async function runFanout(threads) {
    const candidates = pickAutoResumeCandidates(threads);
    const outcomes = new Array(candidates.length).fill(null);
    const staggerMs = Number.isFinite(submitStaggerMs) && submitStaggerMs > 0
      ? submitStaggerMs
      : 0;

    // Every candidate is submitted; only the moment of submission is spaced
    // out. Sends run concurrently, so one slow send never holds back the rest.
    const tasks = candidates.map(async (thread, index) => {
      const facts = {
        attempt_index: index,
        is_self: thread.agentPath === "/self",
      };
      if (index > 0 && staggerMs > 0) {
        try {
          await Promise.race([
            Promise.resolve(sleep(staggerMs * index)),
            disposedSignal,
          ]);
        } catch (error) {
          // A broken stagger clock must not silently drop a candidate.
          outcomes[index] = { ok: false, message: errorMessage(error) };
          record("attempt", "error", facts, error);
          return;
        }
      }
      if (disposed) {
        return;
      }
      record("attempt", "begin", facts);
      try {
        // A hung send must not block shutdown: quit stops waiting for it.
        const sent = await Promise.race([
          Promise.resolve().then(() =>
            sendResumeInput(thread, RESTART_RECOVERY_PROMPTS.projectRootFanout),
          ),
          disposedSignal.then(() => null),
        ]);
        if (sent === null && disposed) {
          record("attempt", "end", facts);
          return;
        }
        outcomes[index] = { ok: true };
      } catch (error) {
        const message = errorMessage(error);
        outcomes[index] = { ok: false, message };
        record("attempt", "error", facts, error);
        try {
          logger.warn?.(
            "[prototype] failed to submit restart recovery input",
            JSON.stringify({ threadId: thread.id, message }),
          );
        } catch { /* continue with the remaining recovery candidates */ }
      }
      record("attempt", "end", facts);
    });
    await Promise.allSettled(tasks);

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

// Deduplicate the startup snapshot by thread id, keep only interrupted threads,
// and put the self thread first so the current conversation resumes before the
// background ones.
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
    .sort((left, right) => {
      const leftSelf = left.agentPath === "/self" ? 1 : 0;
      const rightSelf = right.agentPath === "/self" ? 1 : 0;
      if (leftSelf !== rightSelf) {
        return rightSelf - leftSelf;
      }
      return (right.updatedAt ?? 0) - (left.updatedAt ?? 0);
    });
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
  pickAutoResumeCandidates,
  SUBMIT_STAGGER_MS,
};
