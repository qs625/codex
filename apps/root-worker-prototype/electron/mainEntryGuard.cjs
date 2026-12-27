"use strict";

const fs = require("node:fs/promises");
const { writeMainDiagnostic } = require("./payloadStderrCapture.cjs");
let activeGuard = null;

// Called by main only after its child owners exist. The entry listeners are
// installed before main is required, so partial initialization is covered too.
function setMainFatalShutdown(shutdown) {
  activeGuard?.setShutdown(shutdown);
}

function createMainFatalGuard({
  events = process,
  writeFailureEvidence = ({ reason }) => {
    const evidencePath = process.env.RUNTIME_CAPSULE_FAILURE_EVIDENCE_PATH;
    return require("./runtimeLaunchState.cjs").writePayloadFailureEvidence({
      fs,
      // Launcher owns and overwrites its diagnostic path on child exit.
      evidencePath: evidencePath ? `${evidencePath}.main-fatal.json` : null,
      reason,
      // One bounded latest file and one reusable atomic-write scratch file.
      createId: () => "main-fatal",
    });
  },
  logError = (...args) => {
    writeMainDiagnostic(...args);
    console.error(...args);
  },
  exit = (code) => process.exit(code),
  deadlineMs = 2000,
} = {}) {
  let shutdown = null;
  let fatal = null;
  let exited = false;
  const terminate = () => {
    if (exited) return;
    exited = true;
    exit(1);
  };
  const safeLog = (...args) => { try { logError(...args); } catch {} };
  function fail(error, source = "uncaughtException") {
    if (fatal) return fatal;
    // Latch before calling logging, evidence or cleanup: none may recurse.
    let resolveFatal;
    fatal = new Promise(resolve => { resolveFatal = resolve; });
    const timer = setTimeout(terminate, deadlineMs);
    let reason;
    try {
      const raw = error?.stack || String(error);
      reason = `${source}\n${String(raw).slice(0, 16384)}`;
    } catch { reason = `${source}\n<unreadable thrown value>`; }
    safeLog("[prototype] fatal Electron Main error", reason);
    // Dispatch shutdown synchronously to stop admitting user work. Both tasks
    // are bounded by the same hard deadline, including a hung evidence write.
    let stopping;
    try { stopping = shutdown?.(); } catch (failure) { safeLog("fatal shutdown failed", failure); }
    let writing;
    try { writing = writeFailureEvidence({ reason }); } catch (failure) { safeLog("fatal evidence failed", failure); }
    void Promise.allSettled([writing, stopping]).then(() => {
      clearTimeout(timer);
      terminate();
      resolveFatal();
    });
    return fatal;
  }
  const onException = error => { void fail(error); };
  const onRejection = error => { void fail(error, "unhandledRejection"); };
  events.on("uncaughtException", onException);
  events.on("unhandledRejection", onRejection);
  return {
    fail,
    setShutdown(callback) { shutdown = callback; },
    dispose() {
      events.removeListener("uncaughtException", onException);
      events.removeListener("unhandledRejection", onRejection);
    },
  };
}

async function runMainEntry({ loadMain = () => require("./main.cjs"), ...options } = {}) {
  const guard = createMainFatalGuard(options);
  activeGuard = guard;
  try {
    loadMain();
  } catch (error) {
    await guard.fail(error, "main-entry");
  }
  return guard;
}

module.exports = { runMainEntry, createMainFatalGuard, setMainFatalShutdown };
