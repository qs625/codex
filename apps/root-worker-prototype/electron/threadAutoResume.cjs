const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

function createThreadAutoResumeCoordinator({
  sendResumeInput,
  logger = console,
  diagnosticLogger = null,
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
  const status = thread.lifecycleStatus;
  if (thread.ephemeral) return false;
  if (thread.restartRecoveryEligible === undefined) {
    return isAutoResumeTargetLifecycleStatus(status);
  }
  return thread.restartRecoveryEligible === true
    && (status?.type === "waiting" || (status?.type === "final"
      && ["interrupted", "runtimeRestartInterrupted"].includes(status.result?.type)));
}

function isAutoResumeTargetLifecycleStatus(status) {
  return (
    status?.type === "final" &&
    status.result?.type === "runtimeRestartInterrupted"
  );
}

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}

module.exports = {
  createThreadAutoResumeCoordinator,
  isAutoResumeTargetLifecycleStatus,
  pickAutoResumeCandidates,
};
