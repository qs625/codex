const { buildTurnInput } = require("./turnInput.cjs");

function buildSteerRequest(payload) {
  if (!payload.expectedTurnId) {
    return null;
  }

  return {
    method: "turn/steer",
    params: {
      threadId: payload.threadId,
      expectedTurnId: payload.expectedTurnId,
      input: buildTurnInput(payload),
    },
  };
}

module.exports = {
  buildSteerRequest,
};
