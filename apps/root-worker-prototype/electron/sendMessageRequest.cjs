const { buildTurnInput } = require("./turnInput.cjs");

/// The single "send this input" request for both the composer and inter-agent
/// follow-ups. `thread/input` injects into the running turn and starts a new
/// turn when the thread is idle; `queueForNextTurn` parks it on the idle
/// next-turn queue instead (the composer's "send in order" affordance).
///
/// Returns `null` when there is neither plain input nor a queue request, so the
/// caller falls through to starting a turn explicitly.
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
    },
  };
}

module.exports = {
  buildThreadInputRequest,
};
