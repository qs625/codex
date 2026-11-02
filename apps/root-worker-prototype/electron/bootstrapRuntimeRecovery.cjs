function createBootstrapRuntimeRecovery({
  listThreads,
  recoverPending,
  runRecoveryFanout,
  scheduleRecoveryRetries,
  shouldRunRecovery = () => true,
  mergeRecoveryResults,
  logger = console,
} = {}) {
  let recoveryTask = null;
  let retrySchedule = null;
  let disposed = false;

  return {
    async loadMetadata() {
      const listResult = await listThreads();
      startRecovery(listResult.threads);
      return listResult;
    },
    recoveryTask: () => recoveryTask,
    dispose() {
      disposed = true;
      retrySchedule?.cancel?.();
      retrySchedule = null;
    },
  };

  function startRecovery(listedThreads) {
    if (disposed || recoveryTask) {
      return recoveryTask;
    }
    recoveryTask = Promise.resolve()
      .then(async () => {
        retrySchedule?.cancel?.();
        retrySchedule = null;
        const expectedRestart = await recoverPending();
        if (disposed) {
          return null;
        }
        if (!shouldRunRecovery(expectedRestart)) {
          return {
            expectedRestart,
            autoResume: mergeRecoveryResults(),
          };
        }
        // Establish delayed attempts before the first fanout. A transient
        // loaded-list/read failure must not disable durable recovery.
        retrySchedule = scheduleRecoveryRetries({
          expectedRestart,
          runFanout: async () => {
            const retryExpectedRestart = await recoverPending();
            const retryList = await listThreads();
            const autoResume = await runRecoveryFanout({
              expectedRestart: retryExpectedRestart,
              listedThreads: retryList.threads,
            });
            return {
              expectedRestart: retryExpectedRestart,
              autoResume,
            };
          },
        });
        const initial = await runRecoveryFanout({
          expectedRestart,
          listedThreads,
        });
        const refreshedList = await listThreads();
        const late = await runRecoveryFanout({
          expectedRestart,
          listedThreads: refreshedList.threads,
        });
        const autoResume = mergeRecoveryResults(initial, late);
        if (
          restartRecoveryNeedsRetry(expectedRestart) ||
          (Array.isArray(autoResume?.failedThreadIds) &&
            autoResume.failedThreadIds.length > 0)
        ) {
          // Per-thread recovery failures are typed results rather than rejected
          // promises. Leave the occurrence re-enterable while delayed retries
          // continue; successful threads remain deduped by the coordinator.
          recoveryTask = null;
        }
        return {
          expectedRestart,
          autoResume,
        };
      })
      .catch((error) => {
        logger.warn?.(
          "[prototype] background runtime restart recovery failed",
          error,
        );
        // The occurrence-scoped coordinator owns dedupe, so a later bootstrap
        // can safely retry a failed orchestration task.
        recoveryTask = null;
        return null;
      });
    return recoveryTask;
  }
}

function restartRecoveryNeedsRetry(expectedRestart) {
  if (
    Array.isArray(expectedRestart?.failedThreadIds) &&
    expectedRestart.failedThreadIds.length > 0
  ) {
    return true;
  }
  return (expectedRestart?.recoveryOutcomes ?? []).some(
    (outcome) =>
      outcome?.kind === "in_progress" || outcome?.retryable === true,
  );
}

module.exports = {
  createBootstrapRuntimeRecovery,
  restartRecoveryNeedsRetry,
};
