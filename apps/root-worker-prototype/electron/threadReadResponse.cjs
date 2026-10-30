function normalizeThreadReadResponse(
  response,
  normalizeThread,
  applyPersistedRunConfig,
  runtime = null,
) {
  return {
    ...response,
    thread: applyPersistedRunConfig(
      normalizeThread(response.thread, runtime),
      response.runConfig,
    ),
  };
}

module.exports = {
  normalizeThreadReadResponse,
};
