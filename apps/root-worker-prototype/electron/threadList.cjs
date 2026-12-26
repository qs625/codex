const { buildThreadListParams } = require("./threadConfig.cjs");

async function listThreads(appServerClient, normalizeThread, { includeRestartRecovery = false, requestOptions = null } = {}) {
  const threads = [];
  const seenCursors = new Set();
  let cursor = null;
  do {
    const response = await appServerClient.request(
      "thread/list",
      {
        ...buildThreadListParams(cursor),
        ...(includeRestartRecovery ? { includeRestartRecovery: true } : {}),
      },
      requestOptions ?? undefined,
    );
    const recoveryIds = includeRestartRecovery && Array.isArray(response.restartRecoveryThreadIds)
      ? new Set(response.restartRecoveryThreadIds)
      : null;
    const page = response.data;
    const pageLength = page.length;
    for (let index = 0; index < pageLength; index += 1) {
      if (index in page) {
        const thread = normalizeThread(page[index], index, page);
        threads.push(recoveryIds && thread
          ? { ...thread, restartRecoveryEligible: recoveryIds.has(thread.id) }
          : thread);
      } else {
        threads.push(undefined);
      }
    }
    cursor = response.nextCursor ?? null;
    if (cursor && seenCursors.has(cursor)) {
      throw new Error(`thread/list returned a repeated cursor: ${cursor}`);
    }
    if (cursor) {
      seenCursors.add(cursor);
    }
  } while (cursor);
  return threads;
}

module.exports = {
  listThreads,
};
