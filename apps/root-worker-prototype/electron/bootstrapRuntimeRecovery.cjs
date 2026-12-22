const {
  pickAutoResumeCandidates,
} = require("./threadAutoResume.cjs");
const fs = require("node:fs");
const path = require("node:path");

const rootStates = new Set([
  "notLoaded", "initializing", "active", "waiting", "final", "systemError",
  "unknown", "mixed", "absent",
]);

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
    "fanout", "attempt", "rootDecision",
  ]);
  const outcomes = new Set([
    "begin", "end", "error", "zeroCandidates", "disposed", "alreadyStarted",
  ]);
  const counts = [
    "elapsed_ms", "row_count", "candidate_count", "attempt_index",
    "succeeded", "failed", "root_duplicate_count",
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
        for (const key of ["root_present", "root_candidate",
          "root_explicit_available", "root_backend_eligible"]) {
          if (typeof facts[key] === "boolean") entry[key] = facts[key];
        }
        if (stage === "rootDecision" && rootStates.has(facts.root_state)) {
          entry.root_state = facts.root_state;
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
    // Test seam: production only awaits loadMetadata(); tests await the
    // background fanout to assert its result and cleanup.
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
    try {
      if (diagnosticLogger && Array.isArray(listedThreads)) {
        const rootRows = listedThreads.filter((thread) => Boolean(rootId) && thread?.id === rootId);
        const states = new Set(rootRows.map((row) =>
          rootStates.has(row.lifecycleStatus?.type) ? row.lifecycleStatus.type : "unknown"));
        recordBootstrapRecovery(diagnosticLogger, "rootDecision", "end", {
          root_duplicate_count: Math.max(0, rootRows.length - 1),
          root_explicit_available: rootRows.some((row) => typeof row.restartRecoveryEligible === "boolean"),
          root_backend_eligible: rootRows.some((row) => row.restartRecoveryEligible === true),
          root_state: states.size > 1 ? "mixed" : (states.values().next().value ?? "absent"),
        });
      }
    } catch { /* diagnostics cannot affect recovery */ }
    try {
      recordBootstrapRecovery(diagnosticLogger, "selection", candidates.length ? "end" : "zeroCandidates", {
        candidate_count: candidates.length,
        root_present: listedThreads.some((thread) => Boolean(rootId) && thread?.id === rootId),
        root_candidate: candidates.some((thread) => Boolean(rootId) && thread.id === rootId),
      });
    } catch { /* diagnostics cannot affect recovery */ }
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
