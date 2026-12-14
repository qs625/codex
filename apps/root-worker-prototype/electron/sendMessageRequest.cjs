const { buildTurnInput } = require("./turnInput.cjs");

/// The single "send this input" request for both the composer and inter-agent
/// follow-ups. `thread/input` injects into the running turn and starts a new
/// turn when the thread is idle; `queueForNextTurn` parks it on the idle
/// next-turn queue instead (the composer's "send in order" affordance).
///
/// This is the only send entry point: turn-scoped overrides (model/effort/
/// serviceTier/cwd) travel on the same `thread/input` params, so a plain send
/// no longer needs a separate `turn/start` call.
///
/// Returns `null` when there is neither plain input nor a queue request.
///
/// `payload.input` may be a single `UserInput` item (the inter-agent envelope)
/// or an array; the legacy `payload.text` form still builds a plain text item.
function buildThreadInputRequest(payload) {
  const input = Array.isArray(payload.input)
    ? payload.input
    : payload.input
      ? [payload.input]
      : buildTurnInput(payload);
  const queueForNextTurn = payload.queueForNextTurn === true;
  if (input.length === 0 && !queueForNextTurn) {
    return null;
  }
  return {
    method: "thread/input",
    params: {
      threadId: payload.threadId,
      input,
      ...(queueForNextTurn ? { queueForNextTurn: true } : {}),
      ...(payload.expectedTurnId ? { expectedTurnId: payload.expectedTurnId } : {}),
      ...(payload.model != null ? { model: payload.model } : {}),
      ...(payload.modelProvider != null ? { modelProvider: payload.modelProvider } : {}),
      ...(payload.effort != null ? { effort: payload.effort } : {}),
      ...(Object.prototype.hasOwnProperty.call(payload, "serviceTier")
        ? { serviceTier: payload.serviceTier }
        : {}),
      ...(payload.cwd != null ? { cwd: payload.cwd } : {}),
    },
  };
}

module.exports = {
  buildThreadInputRequest,
};
