const { errorMessage } = require("./errorMessage.cjs");

const nodeFs = require("node:fs");
const path = require("node:path");

// Model catalogs are persisted by app-server as `models_cache.json` (OpenAI)
// or `models_cache.<provider>.json` (every other provider). The client only
// watches for writes and tells renderers to re-run `model/list`; it never
// reads or owns the cache contents.
const MODEL_CACHE_FILE = /^models_cache(?:\.[A-Za-z0-9_-]+)?\.json$/;

function isModelCacheFileName(name) {
  return typeof name === "string" && MODEL_CACHE_FILE.test(name);
}

function createModelCacheWatcher({
  directory,
  fs = nodeFs,
  debounceMs = 250,
  quietMs = 1_000,
  retryMs = 5_000,
  onChanged,
  logger = console,
  now = () => Date.now(),
  setTimeout: scheduleTimeout = setTimeout,
  clearTimeout: cancelTimeout = clearTimeout,
}) {
  let watcher = null;
  let debounceTimer = null;
  let deferredTimer = null;
  let retryTimer = null;
  let quietUntil = 0;
  let lastCacheSignature = null;
  let signatureSync = null;
  let namedWritePending = false;
  let closed = false;

  function clearDebounce() {
    if (debounceTimer) {
      cancelTimeout(debounceTimer);
      debounceTimer = null;
    }
  }

  function clearRetry() {
    if (retryTimer) {
      cancelTimeout(retryTimer);
      retryTimer = null;
    }
  }

  function clearDeferred() {
    if (deferredTimer) {
      cancelTimeout(deferredTimer);
      deferredTimer = null;
    }
  }

  function emitChanged() {
    debounceTimer = null;
    namedWritePending = false;
    if (closed) {
      return;
    }
    const currentTime = now();
    if (currentTime < quietUntil) {
      // Never discard a real external write just because it landed inside the
      // echo window. Defer it until the window closes; a refresh-triggered
      // write then re-lists once more and finds a fresh cache, so this settles
      // instead of looping.
      if (!deferredTimer) {
        deferredTimer = scheduleTimeout(() => {
          deferredTimer = null;
          emitChanged();
        }, quietUntil - currentTime);
        deferredTimer.unref?.();
      }
      return;
    }
    // A re-list can make app-server persist the cache again. Suppress the
    // immediate echo so that write cannot drive an unbounded refresh loop.
    quietUntil = currentTime + quietMs;
    try {
      onChanged();
    } catch (error) {
      logger.warn?.(
        "[prototype] model cache change handler failed",
        errorMessage(error),
      );
    }
  }

  function handleChange(_eventType, filename) {
    if (closed) {
      return;
    }
    // `filename` is null on some platforms. `~/.morpheus` is a high-churn
    // directory (logs, SQLite WAL), so a null event is not by itself proof of
    // a catalog write: verify the cache files actually changed first.
    if (filename != null && !isModelCacheFileName(String(filename))) {
      return;
    }
    if (filename != null) {
      namedWritePending = true;
      // Keep the null-filename baseline in sync with this named write so a
      // subsequent null event for the same write does not refresh twice.
      signatureSync = syncCacheSignature().finally(() => {
        signatureSync = null;
      });
    }
    if (debounceTimer) {
      cancelTimeout(debounceTimer);
    }
    debounceTimer = scheduleTimeout(
      filename == null
        ? () => {
            void verifyCacheChangedThenEmit();
          }
        : emitChanged,
      debounceMs,
    );
    debounceTimer.unref?.();
  }

  async function syncCacheSignature() {
    const signature = await readCacheSignature();
    if (!closed && signature !== null) {
      lastCacheSignature = signature;
    }
  }

  async function verifyCacheChangedThenEmit() {
    debounceTimer = null;
    if (closed) {
      return;
    }
    // A named event may still be reading the signature for the same write.
    // Waiting keeps the following null event from double-refreshing.
    await signatureSync;
    signatureSync = null;
    if (closed) {
      return;
    }
    // A named event for this same write may have been coalesced away by the
    // null event; the named event is already proof of a catalog write.
    if (namedWritePending) {
      emitChanged();
      return;
    }
    const signature = await readCacheSignature();
    if (signature === null) {
      // The filesystem API cannot enumerate/stat here; keep live refresh
      // working rather than silently dropping null-filename platforms.
      emitChanged();
      return;
    }
    if (signature === lastCacheSignature) {
      return;
    }
    lastCacheSignature = signature;
    emitChanged();
  }

  async function readCacheSignature() {
    const promises = fs.promises;
    if (!promises?.readdir || !promises.stat) {
      return null;
    }
    try {
      const names = (await promises.readdir(directory)).filter(
        isModelCacheFileName,
      );
      const entries = [];
      for (const name of names) {
        const stat = await promises.stat(path.join(directory, name));
        entries.push(`${name}:${stat.mtimeMs}:${stat.size}`);
      }
      return entries.sort().join("|");
    } catch {
      return null;
    }
  }

  function start() {
    if (closed || watcher) {
      return;
    }
    clearRetry();
    try {
      watcher = fs.watch(directory, { persistent: false }, handleChange);
      watcher.on?.("error", (error) => {
        logger.warn?.(
          "[prototype] model cache watch failed",
          errorMessage(error),
        );
        watcher?.close?.();
        watcher = null;
        scheduleRetry();
      });
    } catch (error) {
      watcher = null;
      // A missing home directory must degrade to the existing mount-time
      // fetch, not crash startup. Retry quietly in case it appears later.
      if (error?.code !== "ENOENT") {
        logger.warn?.(
          "[prototype] model cache watch unavailable",
          errorMessage(error),
        );
      }
      scheduleRetry();
    }
  }

  function scheduleRetry() {
    if (closed || retryTimer) {
      return;
    }
    retryTimer = scheduleTimeout(() => {
      retryTimer = null;
      start();
    }, retryMs);
    retryTimer.unref?.();
  }

  function close() {
    if (closed) {
      return;
    }
    closed = true;
    clearDebounce();
    clearDeferred();
    clearRetry();
    watcher?.close?.();
    watcher = null;
  }

  start();
  return {
    close,
    directory: path.resolve(directory),
    isActive: () => Boolean(watcher) && !closed,
  };
}

module.exports = {
  createModelCacheWatcher,
  isModelCacheFileName,
};
