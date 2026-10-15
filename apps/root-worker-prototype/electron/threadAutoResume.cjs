const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");
const {
  isDoneThreadLifecycleStatus,
} = require("./threadLifecycleStatus.cjs");

function createThreadAutoResumeCoordinator({
  readThread,
  subscribeThread,
  sendResumeInput,
  stateStore,
  logger = console,
} = {}) {
  const inFlightKeys = new Set();
  const completedKeys = new Set();

  return {
    async runAfterRuntimeRestartRecovery({
      hasDurableRestartRecovery = false,
      recoveryOccurrenceId = null,
      threads = [],
      expectedRestart,
    } = {}) {
      const occurrence = autoResumeOccurrence({
        expectedRestart,
        hasDurableRestartRecovery,
        recoveryOccurrenceId,
      });
      const occurrenceId = occurrence.id;
      if (
        !hasDurableRuntimeRestartRecovery({
          expectedRestart,
          hasDurableRestartRecovery,
          recoveryOccurrenceId: occurrenceId,
        })
      ) {
        return emptyAutoResumeResult();
      }
      return run(threads, occurrence);
    },
  };

  async function run(threads = [], occurrence = { id: null, source: "none" }) {
    const occurrenceId = occurrence.id;
    const resumedThreadIds = [];
    const skippedThreadIds = [];
    const failedThreadIds = [];
    const errors = [];

    for (const thread of pickAutoResumeCandidates(threads)) {
      const key = autoResumeFingerprint(thread, occurrenceId);
      if (!key || inFlightKeys.has(key)) {
        skippedThreadIds.push(thread.id);
        continue;
      }

      inFlightKeys.add(key);
      try {
        if (await hasCompletedAutoResume(stateStore, key)) {
          completedKeys.add(key);
          skippedThreadIds.push(thread.id);
          continue;
        }
        if (completedKeys.has(key)) {
          await markCompletedAutoResume(stateStore, key);
          skippedThreadIds.push(thread.id);
          continue;
        }
        const readResult = await readThread(thread.id, true);
        const restoredThread = readResult?.thread;
        if (!restoredThread?.id || restoredThread.id !== thread.id) {
          throw new Error(
            `thread/read returned an invalid recovery snapshot for ${thread.id}`,
          );
        }
        if (!isAutoResumeEligibleThread(restoredThread)) {
          skippedThreadIds.push(thread.id);
          continue;
        }
        await subscribeThread(thread.id);
        await sendResumeInput(
          restoredThread,
          autoResumePromptForOccurrence(occurrenceId),
        );
        completedKeys.add(key);
        await markCompletedAutoResume(stateStore, key);
        resumedThreadIds.push(thread.id);
      } catch (error) {
        failedThreadIds.push(thread.id);
        const message = error instanceof Error ? error.message : String(error);
        errors.push({ threadId: thread.id, message });
        logger.warn?.(
          "[prototype] failed to fan out restart recovery to thread",
          JSON.stringify({ threadId: thread.id, message }),
        );
      } finally {
        inFlightKeys.delete(key);
      }
    }

    return {
      resumedThreadIds,
      skippedThreadIds,
      failedThreadIds,
      errors,
      focusThreadId: resumedThreadIds[0] ?? null,
    };
  }
}

async function collectRuntimeRecoveryThreads({
  listedThreads = [],
  listLoadedThreadIds,
  logger = console,
} = {}) {
  const threadsById = new Map();
  for (const thread of listedThreads) {
    if (thread?.id) {
      threadsById.set(thread.id, thread);
    }
  }
  if (typeof listLoadedThreadIds !== "function") {
    return [...threadsById.values()];
  }

  let loadedThreadIds = [];
  try {
    loadedThreadIds = await listLoadedThreadIds();
  } catch (error) {
    throw new Error(
      `failed to list loaded threads for restart recovery: ${errorMessage(error)}`,
    );
  }

  for (const threadId of loadedThreadIds) {
    if (typeof threadId !== "string" || !threadId.trim()) {
      continue;
    }
    const id = threadId.trim();
    if (threadsById.has(id)) {
      continue;
    }
    threadsById.set(id, { id, updatedAt: 0 });
  }

  return [...threadsById.values()];
}

async function runRuntimeRecoveryFanout({
  autoResumeCoordinator,
  expectedRestart,
  hasDurableRestartRecovery = false,
  listedThreads = [],
  listLoadedThreadIds,
  readThread,
  recoveryOccurrenceId = null,
  logger = console,
} = {}) {
  const occurrenceId = autoResumeOccurrenceId({
    expectedRestart,
    hasDurableRestartRecovery,
    recoveryOccurrenceId,
  });
  if (
    !hasDurableRuntimeRestartRecovery({
      expectedRestart,
      hasDurableRestartRecovery,
      recoveryOccurrenceId: occurrenceId,
    })
  ) {
    return emptyAutoResumeResult();
  }
  const recoveryThreads = await collectRuntimeRecoveryThreads({
    listedThreads,
    listLoadedThreadIds,
    logger,
  });
  return autoResumeCoordinator.runAfterRuntimeRestartRecovery({
    hasDurableRestartRecovery,
    recoveryOccurrenceId,
    threads: recoveryThreads,
    expectedRestart,
  });
}

function scheduleRuntimeRecoveryFanoutRetries({
  delaysMs = [],
  logger = console,
  runFanout,
  setTimeoutFn = setTimeout,
} = {}) {
  if (typeof runFanout !== "function" || typeof setTimeoutFn !== "function") {
    return [];
  }
  return delaysMs
    .filter((delayMs) => Number.isFinite(delayMs) && delayMs >= 0)
    .map((delayMs) =>
      setTimeoutFn(() => {
        return Promise.resolve()
          .then(() => runFanout())
          .catch((error) => {
            logger.warn?.(
              "[prototype] delayed restart recovery fanout failed",
              JSON.stringify({ message: errorMessage(error) }),
            );
          });
      }, delayMs),
    );
}

function mergeAutoResumeResults(...results) {
  const resumedThreadIds = [];
  const skippedThreadIds = [];
  const failedThreadIds = [];
  const errors = [];
  let focusThreadId = null;
  for (const result of results) {
    if (!result) {
      continue;
    }
    appendUnique(resumedThreadIds, result.resumedThreadIds);
    appendUnique(skippedThreadIds, result.skippedThreadIds);
    appendUnique(failedThreadIds, result.failedThreadIds);
    errors.push(...(Array.isArray(result.errors) ? result.errors : []));
    focusThreadId = focusThreadId ?? result.focusThreadId ?? null;
  }
  removeAll(failedThreadIds, resumedThreadIds);
  removeAll(skippedThreadIds, resumedThreadIds);
  removeAll(skippedThreadIds, failedThreadIds);
  const finalFailedThreadIds = new Set(failedThreadIds);
  return {
    resumedThreadIds,
    skippedThreadIds,
    failedThreadIds,
    errors: errors.filter((error) => finalFailedThreadIds.has(error?.threadId)),
    focusThreadId,
  };
}

function hasDurableRuntimeRestartRecovery({
  expectedRestart,
  hasDurableRestartRecovery,
  recoveryOccurrenceId = null,
}) {
  return (
    hasDurableRestartRecovery === true ||
    Boolean(recoveryOccurrenceId) ||
    (Array.isArray(expectedRestart?.expectedThreadIds) &&
      expectedRestart.expectedThreadIds.length > 0)
  );
}

function emptyAutoResumeResult() {
  return {
    resumedThreadIds: [],
    skippedThreadIds: [],
    failedThreadIds: [],
    errors: [],
    focusThreadId: null,
  };
}

async function hasCompletedAutoResume(stateStore, key) {
  return Boolean(await stateStore?.has?.(key));
}

async function markCompletedAutoResume(stateStore, key) {
  await stateStore?.mark?.(key);
}

function appendUnique(target, values) {
  for (const value of Array.isArray(values) ? values : []) {
    if (!target.includes(value)) {
      target.push(value);
    }
  }
}

function removeAll(target, values) {
  for (const value of values) {
    const index = target.indexOf(value);
    if (index >= 0) {
      target.splice(index, 1);
    }
  }
}

function pickAutoResumeCandidates(threads = []) {
  const representatives = new Map();
  for (const thread of threads) {
    if (!thread?.id) {
      continue;
    }
    const current = representatives.get(thread.id);
    if (
      !current ||
      (thread.updatedAt ?? 0) > (current.updatedAt ?? 0)
    ) {
      representatives.set(thread.id, thread);
    }
  }
  return [...representatives.values()]
    .filter((thread) => {
      // Loaded/list discovery contributes an id-only placeholder. It still
      // needs one authoritative read. Listed metadata already carries the
      // backend-owned semantic lifecycle, so a Done thread needs no history
      // read during restart recovery.
      return (
        thread.lifecycleStatus == null ||
        isAutoResumeTargetLifecycleStatus(thread.lifecycleStatus)
      );
    })
    .sort(
      (left, right) => (right.updatedAt ?? 0) - (left.updatedAt ?? 0),
    );
}

function isAutoResumeEligibleThread(thread) {
  if (!thread?.id || !isAutoResumeTargetLifecycleStatus(thread.lifecycleStatus)) {
    return false;
  }
  // Restart recovery can only address threads that survived as durable records.
  if (thread.ephemeral) {
    return false;
  }
  return true;
}

function autoResumeFingerprint(thread, occurrenceId = null) {
  if (!thread?.id) {
    return null;
  }
  const occurrence = normalizeAutoResumeOccurrenceId(occurrenceId);
  if (occurrence) {
    return `restart-v2:${occurrence}:${thread.id}`;
  }
  return `${thread.id}:${thread.updatedAt ?? "unknown"}`;
}

function autoResumeOccurrenceId({
  expectedRestart,
  hasDurableRestartRecovery,
  recoveryOccurrenceId,
} = {}) {
  return autoResumeOccurrence({
    expectedRestart,
    hasDurableRestartRecovery,
    recoveryOccurrenceId,
  }).id;
}

function autoResumeOccurrence({
  expectedRestart,
  hasDurableRestartRecovery,
  recoveryOccurrenceId,
} = {}) {
  const explicit = normalizeAutoResumeOccurrenceId(recoveryOccurrenceId);
  const expected = normalizeAutoResumeOccurrenceId(
    expectedRestart?.recoveryOccurrenceId,
  );
  if (explicit) {
    return {
      id: explicit,
      source: expected && explicit === expected ? "expected" : "explicit",
    };
  }
  if (expected) {
    return { id: expected, source: "expected" };
  }
  if (hasDurableRestartRecovery === true) {
    return {
      id: normalizeAutoResumeOccurrenceId(expectedRestart?.payloadRecoveryId),
      source: "payload",
    };
  }
  return { id: null, source: "none" };
}

function normalizeAutoResumeOccurrenceId(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function isCompletedFinalLifecycleStatus(status) {
  return status?.type === "final" && status.result?.type === "completed";
}

function isActiveLifecycleStatus(status) {
  return status?.type === "active";
}

function isAutoResumeTargetLifecycleStatus(status) {
  switch (status?.type) {
    case "initializing":
    case "active":
    case "systemError":
      return true;
    case "waiting":
    case "final":
      return !isDoneThreadLifecycleStatus(status);
    default:
      return false;
  }
}

function autoResumePromptForOccurrence(occurrenceId = null) {
  const occurrence = normalizeAutoResumeOccurrenceId(occurrenceId);
  if (!occurrence) {
    return RESTART_RECOVERY_PROMPTS.projectRootFanout;
  }
  return `${RESTART_RECOVERY_PROMPTS.projectRootFanout}\n\n恢复标识：${occurrence}`;
}

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}

async function syncDirectoryBestEffort(directory, fs) {
  let handle = null;
  try {
    handle = await fs.open(directory, "r");
    await handle.sync();
  } catch {
    // Directory handles and directory fsync are not supported on every platform.
  } finally {
    await handle?.close().catch(() => {});
  }
}

function createJsonAutoResumeStateStore(filePath, fs) {
  let loaded = null;
  let writeQueue = Promise.resolve();

  async function load() {
    if (loaded) {
      return loaded;
    }
    try {
      const raw = await fs.readFile(filePath, "utf8");
      const parsed = JSON.parse(raw);
      loaded = new Set(
        Array.isArray(parsed?.completed) ? parsed.completed : [],
      );
    } catch (error) {
      if (error?.code !== "ENOENT") {
        throw error;
      }
      loaded = new Set();
    }
    return loaded;
  }

  return {
    async has(key) {
      return (await load()).has(key);
    },
    async mark(key) {
      const operation = writeQueue.then(async () => {
        const completed = await load();
        const nextCompleted = new Set(completed);
        nextCompleted.add(key);
        const directory = require("node:path").dirname(filePath);
        await fs.mkdir(directory, {
          recursive: true,
        });
        const tempPath = `${filePath}.${process.pid}.${Date.now()}.${Math.random()
          .toString(16)
          .slice(2)}.tmp`;
        let tempHandle = null;
        try {
          tempHandle = await fs.open(tempPath, "wx");
          await tempHandle.writeFile(
            `${JSON.stringify({ completed: [...nextCompleted].sort() }, null, 2)}\n`,
            "utf8",
          );
          await tempHandle.sync();
          await tempHandle.close();
          tempHandle = null;
          await fs.rename(tempPath, filePath);
          await syncDirectoryBestEffort(directory, fs);
        } catch (error) {
          if (tempHandle) {
            await tempHandle.close().catch(() => {});
          }
          await fs.unlink(tempPath).catch((unlinkError) => {
            if (unlinkError?.code !== "ENOENT") {
              throw unlinkError;
            }
          });
          throw error;
        }
        loaded = nextCompleted;
      });
      writeQueue = operation.catch(() => {});
      return operation;
    },
  };
}

module.exports = {
  autoResumePromptForOccurrence,
  autoResumeFingerprint,
  autoResumeOccurrenceId,
  collectRuntimeRecoveryThreads,
  createJsonAutoResumeStateStore,
  createThreadAutoResumeCoordinator,
  hasDurableRuntimeRestartRecovery,
  isAutoResumeTargetLifecycleStatus,
  isCompletedFinalLifecycleStatus,
  isActiveLifecycleStatus,
  isAutoResumeEligibleThread,
  mergeAutoResumeResults,
  pickAutoResumeCandidates,
  runRuntimeRecoveryFanout,
  scheduleRuntimeRecoveryFanoutRetries,
};
