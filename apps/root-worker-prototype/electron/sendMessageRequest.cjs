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
function buildThreadInputRequest(payload) {
  return {
    method: "thread/input",
    params: {
      threadId: payload.threadId,
      input: buildTurnInput(payload),
    },
  };
}

module.exports = {
  buildSteerRequest,
  buildThreadInputRequest,
};
