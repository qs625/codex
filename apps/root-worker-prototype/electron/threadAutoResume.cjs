const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

// Restart recovery used to submit every interrupted thread back-to-back: the
// app-server acks `turn/start` before the model produces anything, so 12
// threads entered generation within ~2s and the provider answered with a burst
// of `http_429 rate_limit_exceeded` (measured: 9 first-round 429s inside 1s,
// first-token median 212.9s vs a 13.4s baseline). Spacing submissions by the
// baseline first-token latency keeps at most one or two recovery turns waiting
// for their first token, well under the steady-state concurrency of 6.
const RESTART_RECOVERY_SUBMIT_INTERVAL_MS = 12_000;

const defaultSleep = (ms) =>
  new Promise((resolve) => setTimeout(resolve, ms));

function createThreadAutoResumeCoordinator({
  sendResumeInput,
  logger = console,
  diagnosticLogger = null,
  sleep = defaultSleep,
} = {}) {
  function record(...args) {
    try { diagnosticLogger?.record?.(...args); } catch {}
  }
  return {
    async resumeRestartInterruptedThreads(threads = []) {
      const resumedThreadIds = [];
      const failedThreadIds = [];
      const errors = [];
      let attemptIndex = 0;
      for (const thread of pickAutoResumeCandidates(threads)) {
        // Space submissions so recovery turns do not all enter generation at
        // once. The first submission is immediate; the wait belongs to the
        // interval *before* each later attempt, so `attempt` diagnostics keep
        // bracketing only the send itself.
        if (attemptIndex > 0) {
          await sleep(RESTART_RECOVERY_SUBMIT_INTERVAL_MS);
        }
        const facts = { attempt_index: attemptIndex++, is_self: thread.agentPath === "/self" };
        record("attempt", "begin", facts);
        try {
          await sendResumeInput(
            thread,
            RESTART_RECOVERY_PROMPTS.projectRootFanout,
          );
          resumedThreadIds.push(thread.id);
          record("attempt", "end", facts);
        } catch (error) {
          record("attempt", "error", facts, error);
          const message = errorMessage(error);
          failedThreadIds.push(thread.id);
          errors.push({ threadId: thread.id, message });
          try {
            logger.warn?.(
              "[prototype] failed to submit restart recovery input",
              JSON.stringify({ threadId: thread.id, message }),
            );
          } catch { /* continue with the remaining recovery candidates */ }
        }
      }
      return {
        resumedThreadIds,
        skippedThreadIds: [],
        failedThreadIds,
        errors,
        focusThreadId: resumedThreadIds[0] ?? null,
      };
    },
  };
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
  pickAutoResumeCandidates,
  RESTART_RECOVERY_SUBMIT_INTERVAL_MS,
};
