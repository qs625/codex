const {
  pickAutoResumeCandidates,
} = require("./threadAutoResume.cjs");

function createBootstrapRuntimeRecovery({
  listThreads,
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
    if (
      disposed ||
      recoveryTask ||
      pickAutoResumeCandidates(listedThreads).length === 0
    ) {
      return recoveryTask;
    }
    recoveryTask = Promise.resolve()
      .then(async () => {
        if (disposed) {
          return null;
        }
        return runRecoveryFanout({ listedThreads });
      })
      .catch((error) => {
        logger.warn?.(
          "[prototype] background interrupted-thread recovery failed",
          error,
        );
        return null;
      });
    return recoveryTask;
  }
}

module.exports = {
  createBootstrapRuntimeRecovery,
};
