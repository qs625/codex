"use strict";

const fs = require("node:fs/promises");

async function runMainEntry({
  loadMain = () => require("./main.cjs"),
  writeFailureEvidence = ({ reason }) =>
    require("./runtimeLaunchState.cjs").writePayloadFailureEvidence({
      fs,
      reason,
    }),
  logError = (...args) => console.error(...args),
  exit = (code) => process.exit(code),
} = {}) {
  try {
    loadMain();
    return { ok: true };
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    logError("[prototype] failed to load Electron Main entry", error);
    try {
      await writeFailureEvidence({ reason });
    } catch (evidenceError) {
      logError(
        "[prototype] failed to write Electron Main entry failure evidence",
        evidenceError,
      );
    }
    exit(1);
    return { ok: false };
  }
}

module.exports = {
  runMainEntry,
};
