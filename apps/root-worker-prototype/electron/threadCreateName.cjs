const CHAT_PLACEHOLDER_NAME = "Chat";

function resolveInitialThreadName(payload) {
  const name = payload?.name?.trim();
  if (!name) {
    return null;
  }
  if (payload?.threadMode === "chat" && name === CHAT_PLACEHOLDER_NAME) {
    return null;
  }
  return name;
}

module.exports = {
  CHAT_PLACEHOLDER_NAME,
  resolveInitialThreadName,
};
