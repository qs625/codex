"use strict";

const WORLD_NAME = "morpheus-browser-evaluate";
const error = (code, message) => Object.assign(new Error(message), { code });

// This source runs only inside the owned webpage's dedicated isolated world.
// Caller code is passed as a string literal, never evaluated by Node or main.
async function evaluateInWorld(code, maxChars) {
  const slice = Function.call.bind(String.prototype.slice);
  const stringify = JSON.stringify.bind(JSON);
  const run = eval;
  const message = (value) => slice(String(value?.message ?? value), 0, maxChars);
  let fn, value;
  try {
    fn = (0, run)(`(${code}\n)`);
    if (typeof fn !== "function") return { error: { code: "invalid_code", message: "code must be a function expression." } };
    value = await fn();
  } catch (failure) {
    return { error: { code: "script_error", message: message(failure) } };
  }
  if (value === undefined) return { resultText: "undefined", resultType: "undefined", truncated: false };
  try {
    const text = stringify(value);
    if (typeof text !== "string") throw new Error("Result is not JSON serializable.");
    return { resultText: slice(text, 0, maxChars), resultType: "json", truncated: text.length > maxChars };
  } catch (failure) {
    return { error: { code: "serialization_error", message: message(failure) } };
  }
}

async function evaluateBrowserPage(
  contents,
  { code, maxChars = 4000 },
  {
    signal,
    checkReady,
    timeoutMs = 1500,
    retainBusy = () => {},
    // A host that cannot be closed (the App window) needs different guidance.
    recoveryHint = "Close this owned tab to recover",
  },
) {
  checkReady();
  const api = contents.debugger;
  if (api.isAttached() || contents.isDevToolsOpened()) {
    throw error("debugger_busy", "Close this tab's DevTools/debugger before evaluating code.");
  }
  let ownSession = false;
  let running = false;
  let navigationChanged = false;
  let frameId;
  let executionContext;
  let failure;
  let termination;
  let timer;
  let lossTimer;
  let rejectBoundary;
  let executionUnknown = false;
  let settleExecution;
  const executionSettled = new Promise(resolve => { settleExecution = resolve; });
  // For a host that cannot be destroyed (the App window), an explicit release
  // must also tear down this debugger session; otherwise a later evaluate/press
  // would hit `debugger_busy` forever.
  let forceCleanup = null;
  const unknown = () => {
    if (!executionUnknown) {
      executionUnknown = true;
      retainBusy(executionSettled, () => {
        if (forceCleanup) forceCleanup();
        settleExecution();
      });
    }
    return error("execution_state_unknown", `Execution state is unknown. ${recoveryHint}, or wait for document replacement. Do not retry code automatically.`.slice(0, maxChars));
  };
  const boundary = new Promise((_, reject) => { rejectBoundary = reject; });
  const stop = (reason, terminate) => {
    if (failure) return;
    if (terminate && running && !ownSession && !contents.isDestroyed()) reason = unknown();
    reason.message = reason.message.slice(0, maxChars);
    failure = reason;
    termination = (async () => {
      if (terminate && running && ownSession && !navigationChanged &&
          !contents.isDestroyed() && api.isAttached()) {
        let deadline;
        try {
          await Promise.race([
            api.sendCommand("Runtime.terminateExecution"),
            new Promise((_, reject) => { deadline = setTimeout(() => reject(new Error("Termination was not acknowledged.")), 250); }),
          ]);
          settleExecution();
        } catch {
          failure = unknown();
        } finally { clearTimeout(deadline); }
      }
      rejectBoundary(failure);
    })();
  };
  const abort = () => stop(error("cancelled", "Evaluation cancelled. DOM effects may already have occurred."), true);
  const navigation = (details) => {
    if (details.isMainFrame && !details.isSameDocument) {
      navigationChanged = true;
      stop(error("navigation_changed", "The document changed during evaluation; observe before retrying."), false);
    }
  };
  const destroyed = () => {
    settleExecution();
    stop(error("tab_closed", "The evaluated Browser tab was closed."), false);
  };
  // did-navigate is main-frame commit; navigation start may fail or download.
  const committed = () => settleExecution();
  const detached = () => {
    if (!ownSession) return;
    ownSession = false;
    if (contents.isDestroyed()) {
      destroyed();
      return;
    }
    if (running) {
      unknown(); // Retain the lock immediately; only classification is delayed.
      // Electron also reports "target closed" for a live debugger detach.
      // Allow the contents destruction event to establish actual tab closure.
      lossTimer = setTimeout(() => {
        if (contents.isDestroyed()) destroyed();
        else if (!failure) stop(unknown(), false);
      }, 25);
      return;
    }
    try { checkReady(); }
    catch (caught) { stop(caught, false); return; }
    stop(error("debugger_detached", "Evaluation debugger was detached; page effects may already have occurred."), false);
  };
  const message = (_event, method, params, sessionId) => {
    const context = params?.context;
    if (!sessionId && method === "Runtime.executionContextCreated" &&
        context?.name === WORLD_NAME && context.auxData?.frameId === frameId) executionContext = context;
  };
  const check = () => {
    checkReady();
    if (failure) throw failure;
    if (navigationChanged) throw error("navigation_changed", "The evaluated document changed.");
    if (!ownSession || !api.isAttached()) throw error("debugger_detached", "Evaluation debugger is no longer attached.");
  };
  contents.on("did-start-navigation", navigation);
  contents.on("destroyed", destroyed);
  contents.on("did-navigate", committed);
  api.on("detach", detached);
  api.on("message", message);
  signal.addEventListener("abort", abort, { once: true });
  try {
    checkReady();
    try { api.attach("1.3"); ownSession = true; }
    catch { throw error("debugger_busy", "Browser evaluation transport is unavailable; close DevTools and retry."); }
    timer = setTimeout(() => stop(error("script_timeout", "Evaluation exceeded its time limit. DOM effects may already have occurred."), true), timeoutMs);
    const operation = async () => {
      check();
      const tree = await api.sendCommand("Page.getFrameTree");
      check();
      frameId = tree.frameTree?.frame?.id;
      if (!frameId) throw error("page_loading", "Browser document is not ready for evaluation.");
      await api.sendCommand("Runtime.enable");
      check();
      const world = await api.sendCommand("Page.createIsolatedWorld", { frameId, worldName: WORLD_NAME });
      check();
      if (!Number.isInteger(world.executionContextId) ||
          world.executionContextId !== executionContext?.id || typeof executionContext?.uniqueId !== "string") {
        throw error("page_loading", "Browser isolated world identity is unavailable.");
      }
      running = true;
      let response;
      response = await api.sendCommand("Runtime.evaluate", {
        uniqueContextId: executionContext.uniqueId,
        expression: `(${evaluateInWorld.toString()})(${JSON.stringify(code)},${maxChars})`,
        // One owned deadline governs both sync execution and pending promises.
        // A competing CDP timeout can reject before our termination boundary.
        awaitPromise: true, returnByValue: true,
      });
      // A transport rejection/detach does not prove renderer execution ended.
      if (ownSession && api.isAttached()) settleExecution();
      running = false;
      check();
      if (response.exceptionDetails) {
        const description = String(response.exceptionDetails.exception?.description ?? response.exceptionDetails.text ?? "Evaluation failed.");
        throw error("script_error", description.slice(0, maxChars));
      }
      const result = response.result?.value;
      if (result?.error) {
        const allowed = ["invalid_code", "script_error", "serialization_error"];
        throw error(allowed.includes(result.error.code) ? result.error.code : "script_error",
          String(result.error.message ?? "Evaluation failed.").slice(0, maxChars));
      }
      if (!result || typeof result.resultText !== "string" ||
          !["json", "undefined"].includes(result.resultType) || typeof result.truncated !== "boolean") {
        throw error("serialization_error", "Evaluation did not return a serializable result.");
      }
      return { resultText: result.resultText.slice(0, maxChars), resultType: result.resultType,
        truncated: result.truncated || result.resultText.length > maxChars };
    };
    try {
      return await Promise.race([operation(), boundary]);
    } catch (caught) {
      if (termination) await termination;
      if (failure) throw failure;
      if (running || executionUnknown) {
        if (!contents.isDestroyed()) await new Promise(resolve => setTimeout(resolve, 25));
        if (failure) throw failure;
        if (contents.isDestroyed()) {
          settleExecution();
          throw error("tab_closed", "The evaluated Browser tab was closed.");
        }
        throw unknown();
      }
      checkReady();
      if (caught.code) throw caught;
      const description = String(caught.message ?? caught);
      throw error("script_error", description.slice(0, maxChars));
    }
  } finally {
    clearTimeout(timer);
    clearTimeout(lossTimer);
    signal.removeEventListener("abort", abort);
    const cleanup = () => {
      contents.off("did-start-navigation", navigation);
      contents.off("destroyed", destroyed);
      contents.off("did-navigate", committed);
      api.off("detach", detached);
      api.off("message", message);
      try {
        if (ownSession && !contents.isDestroyed() && api.isAttached()) api.detach();
      } catch { /* Only our session is released; preserve the original error. */ }
    };
    // A forced release (App window, which cannot be destroyed) must drop the
    // debugger attachment even if `ownSession` was already cleared by a
    // detach event; otherwise the next evaluate/press is stuck on
    // `debugger_busy` with no recovery.
    forceCleanup = () => {
      cleanup();
      try {
        if (!contents.isDestroyed() && api.isAttached()) api.detach();
      } catch { /* Best-effort release. */ }
    };
    if (executionUnknown) void executionSettled.then(cleanup);
    else cleanup();
  }
}

module.exports = { evaluateBrowserPage };
