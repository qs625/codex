const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

function createThreadAutoResumeCoordinator({
  sendResumeInput,
  logger = console,
} = {}) {
  return {
    async resumeRestartInterruptedThreads(threads = []) {
      const resumedThreadIds = [];
      const failedThreadIds = [];
      const errors = [];
      for (const thread of pickAutoResumeCandidates(threads)) {
        try {
          await sendResumeInput(
            thread,
            RESTART_RECOVERY_PROMPTS.projectRootFanout,
          );
          resumedThreadIds.push(thread.id);
        } catch (error) {
          const message = errorMessage(error);
          failedThreadIds.push(thread.id);
          errors.push({ threadId: thread.id, message });
          logger.warn?.(
            "[prototype] failed to submit restart recovery input",
            JSON.stringify({ threadId: thread.id, message }),
          );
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
    if (!current || (thread.updatedAt ?? 0) > (current.updatedAt ?? 0)) {
      representatives.set(thread.id, thread);
    }
  }
  return [...representatives.values()]
    .filter(
      (thread) =>
        !thread.ephemeral &&
        isAutoResumeTargetLifecycleStatus(thread.lifecycleStatus),
    )
    .sort(
      (left, right) => (right.updatedAt ?? 0) - (left.updatedAt ?? 0),
    );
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
