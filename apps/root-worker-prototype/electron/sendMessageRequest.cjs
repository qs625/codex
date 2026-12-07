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

module.exports = {
  buildSteerRequest,
};
