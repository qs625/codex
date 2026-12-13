const { buildTurnInput } = require("./turnInput.cjs");

function buildSteerRequest(payload) {
  if (!payload.expectedTurnId && !payload.queueForNextTurn) {
    return null;
  }

  return {
    method: "turn/steer",
    params: {
      threadId: payload.threadId,
      expectedTurnId: payload.expectedTurnId ?? "",
      input: buildTurnInput(payload),
      ...(payload.queueForNextTurn ? { queueForNextTurn: true } : {}),
    },
  };
}

/// Turn-agnostic input submission for inter-agent follow-ups. `thread/input`
/// starts a turn when the thread is idle and queues for the next turn when it
/// is active, so the client never steers into a live turn.
///
/// `payload.input` may be a single `UserInput` item (the inter-agent envelope)
/// or an array; the legacy `payload.text` form still builds a plain text item.
function buildThreadInputRequest(payload) {
  const input = Array.isArray(payload.input)
    ? payload.input
    : payload.input
      ? [payload.input]
      : buildTurnInput(payload);
  return {
    method: "thread/input",
    params: {
      threadId: payload.threadId,
      input,
    },
  };
}

module.exports = {
  buildSteerRequest,
  buildThreadInputRequest,
};
