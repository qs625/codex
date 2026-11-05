function createBootstrapRuntimeRecovery({
  listThreads,
  recoverPending,
  runRecoveryFanout,
  logger = console,
} = {}) {
  let recoveryTask = null;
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
    },
  };

  function startRecovery(listedThreads) {
    if (disposed || recoveryTask) {
      return recoveryTask;
    }
    recoveryTask = Promise.resolve()
      .then(async () => {
        let expectedRestart;
        try {
          expectedRestart = await recoverPending();
        } catch (error) {
          logger.warn?.(
            "[prototype] requester runtime restart recovery failed",
            error,
          );
          if (error?.requesterTargetsUnknown === true) {
            throw error;
          }
          expectedRestart = {
            expectedThreadIds: Array.isArray(error?.expectedThreadIds)
              ? error.expectedThreadIds
              : [],
            requesterRecoveryError: error,
          };
        }
        if (disposed) {
          return null;
        }
        const requesterThreadIds = new Set(
          expectedRestart?.expectedThreadIds ?? [],
        );
        const autoResume = await runRecoveryFanout({
          expectedRestart,
          listedThreads: listedThreads.filter(
            (thread) => !requesterThreadIds.has(thread?.id),
          ),
        });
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
