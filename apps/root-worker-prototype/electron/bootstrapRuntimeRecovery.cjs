const {
  pickAutoResumeCandidates,
} = require("./threadAutoResume.cjs");
const fs = require("node:fs");
const path = require("node:path");

// Diagnostics only: a single process-start receipt, never a recovery authority.
function createBootstrapRecoveryLogger(home, io = fs) {
  const file = path.join(home, "diagnostics", "bootstrap-recovery.jsonl");
  let bytes = 0;
  let disabled = false;
  let fd = null;
  function disable() {
    disabled = true;
    if (fd !== null) {
      try { io.closeSync(fd); } catch {}
      fd = null;
    }
  }
  const stages = new Set([
    "startup", "bootstrap", "workspace", "list", "selfProject", "selection",
    "fanout", "attempt",
  ]);
  const outcomes = new Set([
    "begin", "end", "error", "zeroCandidates", "disposed", "alreadyStarted",
  ]);
  const counts = [
    "elapsed_ms", "row_count", "candidate_count", "attempt_index",
    "succeeded", "failed",
  ];
  try {
    io.mkdirSync(path.dirname(file), { recursive: true });
    fd = io.openSync(file, "w", 0o600);
    io.fchmodSync(fd, 0o600);
  } catch {
    disable();
  }
  const logger = {
    record(stage, outcome, facts = {}, error = null) {
      try {
        if (disabled || !stages.has(stage) || !outcomes.has(outcome)) return;
        const entry = { timestamp: new Date().toISOString(), stage, outcome };
        for (const key of counts) {
          if (Number.isSafeInteger(facts[key]) && facts[key] >= 0) entry[key] = facts[key];
        }
        for (const key of ["root_present", "root_candidate", "is_self"]) {
          if (typeof facts[key] === "boolean") entry[key] = facts[key];
        }
        if (outcome === "error") {
          entry.category = Number.isSafeInteger(error?.rpcCode) ? "rpc" : "exception";
          if (Number.isSafeInteger(error?.rpcCode)) entry.rpcCode = error.rpcCode;
        }
        const line = `${JSON.stringify(entry)}\n`;
        const length = Buffer.byteLength(line);
        if (bytes + length > 64 * 1024) {
          disable();
          return;
        }
        // Never append: independent startup writers must each stay inside
        // this same fixed extent, even if another instance truncates the file.
        if (io.writeSync(fd, line, bytes, "utf8") !== length) {
          disable();
          return;
        }
        bytes += length;
      } catch {
        disable();
      }
    },
    close: disable,
  };
  logger.record("startup", "begin");
  return logger;
}

function recordBootstrapRecovery(logger, ...args) {
  try { logger?.record?.(...args); } catch { /* diagnostics cannot affect recovery */ }
}

function createBootstrapRuntimeRecovery({
  listThreads,
  runRecoveryFanout,
  logger = console,
  diagnosticLogger = null,
  ensureWorkspace = async () => {},
} = {}) {
  let recoveryTask = null;
  let disposed = false;

  return {
    async loadMetadata() {
      const started = Date.now();
      let stage = "workspace";
      recordBootstrapRecovery(diagnosticLogger, "bootstrap", "begin");
      try {
        recordBootstrapRecovery(diagnosticLogger, stage, "begin");
        await ensureWorkspace();
        recordBootstrapRecovery(diagnosticLogger, stage, "end");
        stage = "list";
        recordBootstrapRecovery(diagnosticLogger, stage, "begin");
        const listResult = await listThreads();
        recordBootstrapRecovery(diagnosticLogger, stage, "end", { row_count: listResult.threads.length });
        stage = "selection";
        startRecovery(listResult.threads, listResult.selfProjectThreadId);
        recordBootstrapRecovery(diagnosticLogger, "bootstrap", "end", { elapsed_ms: Date.now() - started });
        return listResult;
      } catch (error) {
        recordBootstrapRecovery(diagnosticLogger, stage, "error", {}, error);
        throw error;
      }
    },
    recoveryTask: () => recoveryTask,
    dispose() {
      disposed = true;
    },
  };

  function startRecovery(listedThreads, rootId) {
    if (disposed || recoveryTask) {
      recordBootstrapRecovery(diagnosticLogger, "selection", disposed ? "disposed" : "alreadyStarted");
      return recoveryTask;
    }
    const candidates = pickAutoResumeCandidates(listedThreads);
    recordBootstrapRecovery(diagnosticLogger, "selection", candidates.length ? "end" : "zeroCandidates", {
      candidate_count: candidates.length,
      root_present: listedThreads.some((thread) => Boolean(rootId) && thread?.id === rootId),
      root_candidate: candidates.some((thread) => Boolean(rootId) && thread.id === rootId),
    });
    if (candidates.length === 0) return recoveryTask;
    recoveryTask = Promise.resolve()
      .then(async () => {
        if (disposed) {
          recordBootstrapRecovery(diagnosticLogger, "fanout", "disposed");
          return null;
        }
        recordBootstrapRecovery(diagnosticLogger, "fanout", "begin");
        const result = await runRecoveryFanout({ listedThreads });
        recordBootstrapRecovery(diagnosticLogger, "fanout", "end", {
          succeeded: result?.resumedThreadIds?.length,
          failed: result?.failedThreadIds?.length,
        });
        return result;
      })
      .catch((error) => {
        recordBootstrapRecovery(diagnosticLogger, "fanout", "error", {}, error);
        try {
          logger.warn?.(
            "[prototype] background interrupted-thread recovery failed",
            error,
          );
        } catch { /* logging must not reject the background recovery task */ }
        return null;
      });
    return recoveryTask;
  }
}

module.exports = {
  createBootstrapRuntimeRecovery,
  createBootstrapRecoveryLogger,
  recordBootstrapRecovery,
};
