const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

function createThreadAutoResumeCoordinator({
  readThread,
  subscribeThread,
  sendResumeInput,
  sendRequesterInput = sendResumeInput,
  stateStore,
  logger = console,
} = {}) {
  const inFlightKeys = new Set();
  const completedKeys = new Set();

  return {
    async resumeRestartInterruptedThreads(threads = []) {
      const resumedThreadIds = [];
      const failedThreadIds = [];
      const errors = [];
      for (const thread of pickAutoResumeCandidates(threads)) {
        try {
          await sendResumeInput(
            thread,
            RESTART_RECOVERY_PROMPTS.projectRootFanout,
          );
          resumedThreadIds.push(thread.id);
        } catch (error) {
          const message = errorMessage(error);
          failedThreadIds.push(thread.id);
          errors.push({ threadId: thread.id, message });
          logger.warn?.(
            "[prototype] failed to submit restart recovery input",
            JSON.stringify({ threadId: thread.id, message }),
          );
        }
      }
      return {
        resumedThreadIds,
        skippedThreadIds: [],
        failedThreadIds,
        errors,
        focusThreadId: resumedThreadIds[0] ?? null,
      };
    },
    async deliverRestartRequesterResult({
      threadId,
      recoveryOccurrenceId,
      text,
    } = {}) {
      const occurrenceId =
        normalizeAutoResumeOccurrenceId(recoveryOccurrenceId);
      const key = requesterRecoveryFingerprint(threadId, occurrenceId);
      if (!key || typeof text !== "string" || !text.trim()) {
        throw new Error("restart requester recovery requires a target and prompt");
      }
      if (inFlightKeys.has(key)) {
        throw new Error(
          `restart requester recovery is already in flight for ${threadId}`,
        );
      }
      inFlightKeys.add(key);
      try {
        if (await hasCompletedAutoResume(stateStore, key)) {
          completedKeys.add(key);
          return { delivered: false, alreadyDelivered: true, threadId };
        }
        if (completedKeys.has(key)) {
          await markCompletedAutoResume(stateStore, key);
          return { delivered: false, alreadyDelivered: true, threadId };
        }
        const readResult = await readThread(threadId, true);
        const thread = readResult?.thread;
        if (!thread?.id || thread.id !== threadId) {
          throw new Error(
            `thread/read returned an invalid requester recovery snapshot for ${threadId}`,
          );
        }
        if (threadContainsUserInput(thread, text)) {
          completedKeys.add(key);
          await markCompletedAutoResume(stateStore, key);
          return { delivered: false, alreadyDelivered: true, threadId };
        }
        await subscribeThread(threadId);
        const proof = await sendRequesterInput(thread, text);
        if (proof?.durable !== true) {
          throw new Error(
            `restart requester recovery lacks durable typed user input proof for ${threadId}`,
          );
        }
        completedKeys.add(key);
        await markCompletedAutoResume(stateStore, key);
        return { delivered: true, alreadyDelivered: false, threadId };
      } finally {
        inFlightKeys.delete(key);
      }
    },
  };
}

async function hasCompletedAutoResume(stateStore, key) {
  return Boolean(await stateStore?.has?.(key));
}

async function markCompletedAutoResume(stateStore, key) {
  await stateStore?.mark?.(key);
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
      return (
        !thread.ephemeral &&
        isAutoResumeTargetLifecycleStatus(thread.lifecycleStatus)
      );
    })
    .sort(
      (left, right) => (right.updatedAt ?? 0) - (left.updatedAt ?? 0),
    );
}

function requesterRecoveryFingerprint(threadId, occurrenceId = null) {
  const thread = normalizeAutoResumeOccurrenceId(threadId);
  const occurrence = normalizeAutoResumeOccurrenceId(occurrenceId);
  if (!thread || !occurrence) {
    return null;
  }
  return `restart-requester-v1:${occurrence}:${thread}`;
}

function createDurableRequesterInputSender({
  notificationSource,
  sendInput,
  readThread,
  timeoutMs = 15_000,
  setTimeoutFn = setTimeout,
  clearTimeoutFn = clearTimeout,
} = {}) {
  return async function sendDurableRequesterInput(thread, text) {
    const observed = [];
    let observedTurnId = null;
    let resolveObserved;
    const observedPromise = new Promise((resolve) => {
      resolveObserved = resolve;
    });
    const onNotification = (notification) => {
      observed.push(notification);
      const turnId = requesterUserInputTurnId(
        notification,
        thread.id,
        text,
      );
      if (turnId) {
        observedTurnId = turnId;
        resolveObserved(turnId);
      }
    };
    notificationSource.on("notification", onNotification);
    let timeoutHandle;
    try {
      await sendInput(thread, text);
      if (!observedTurnId) {
        observedTurnId =
          observed
            .map((notification) =>
              requesterUserInputTurnId(notification, thread.id, text),
            )
            .find(Boolean) ?? null;
      }
      if (observedTurnId) {
        resolveObserved(observedTurnId);
      }
      const turnId = await Promise.race([
        observedPromise,
        new Promise((_, reject) => {
          timeoutHandle = setTimeoutFn(
            () =>
              reject(
                new Error(
                  `timed out waiting for typed requester recovery input on ${thread.id}`,
                ),
              ),
            timeoutMs,
          );
        }),
      ]);
      const readResult = await readThread(thread.id, true);
      if (!threadReadContainsUserInput(readResult?.thread, turnId, text)) {
        throw new Error(
          `thread/read did not confirm durable requester recovery input for ${thread.id}`,
        );
      }
      return { durable: true, turnId };
    } finally {
      if (timeoutHandle != null) {
        clearTimeoutFn(timeoutHandle);
      }
      notificationSource.off("notification", onNotification);
    }
  };
}

function requesterUserInputTurnId(notification, threadId, text) {
  if (
    notification?.method === "item/completed" &&
    notification?.params?.threadId === threadId &&
    userMessageContainsText(notification?.params?.item, text)
  ) {
    return normalizeAutoResumeOccurrenceId(notification?.params?.turnId);
  }
  return null;
}

function threadReadContainsUserInput(thread, turnId, text) {
  return Boolean(
    thread?.turns
      ?.find((turn) => turn?.id === turnId)
      ?.items?.some((item) => userMessageContainsText(item, text)),
  );
}

function threadContainsUserInput(thread, text) {
  return Boolean(
    thread?.turns?.some((turn) =>
      turn?.items?.some((item) => userMessageContainsText(item, text)),
    ),
  );
}

function userMessageContainsText(item, text) {
  return (
    item?.type === "userMessage" &&
    Array.isArray(item.content) &&
    item.content.some(
      (content) => content?.type === "text" && content.text === text,
    )
  );
}

function normalizeAutoResumeOccurrenceId(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function isAutoResumeTargetLifecycleStatus(status) {
  return (
    status?.type === "final" &&
    status.result?.type === "runtimeRestartInterrupted"
  );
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
  requesterRecoveryFingerprint,
  createDurableRequesterInputSender,
  createJsonAutoResumeStateStore,
  createThreadAutoResumeCoordinator,
  isAutoResumeTargetLifecycleStatus,
  pickAutoResumeCandidates,
};
