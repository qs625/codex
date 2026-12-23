const path = require("node:path");

// Directory watches are served by the app-server `fs/watch` protocol, which
// registers a non-recursive watch per absolute directory. The renderer only
// refreshes directories it has already listed, so we register one backend
// watch per listed directory and route every `fs/changed` notification back to
// the owning renderer.
function createBackendDirectoryWatchManager({ request }) {
  const watchByServerId = new Map();
  const watches = new Set();

  function serverWatchIdFor(watchId, directoryPath) {
    return `${watchId}::${directoryPath}`;
  }

  function createWatch({ rootPath, watchId, onChanged, onError = () => {} }) {
    let closed = false;
    let reconnectGeneration = 0;
    const resolvedRoot = path.resolve(rootPath);
    // Directories the renderer has listed. Entries stay here even when a
    // registration fails so the next reconnect retries them instead of
    // silently dropping live refresh for that subtree.
    const knownDirectories = new Set();
    const directories = new Map();
    const pending = new Map();

    async function unwatch(serverWatchId) {
      watchByServerId.delete(serverWatchId);
      try {
        await request("fs/unwatch", { watchId: serverWatchId });
      } catch {
        // The connection may already be gone; nothing else to release.
      }
    }

    function addDirectory(directoryPath) {
      const resolved = path.resolve(directoryPath);
      if (closed) {
        return Promise.resolve();
      }
      knownDirectories.add(resolved);
      return registerDirectory(resolved);
    }

    function registerDirectory(resolved, { reportError = true } = {}) {
      if (closed || directories.has(resolved)) {
        return Promise.resolve();
      }
      const inFlight = pending.get(resolved);
      if (inFlight) {
        return inFlight;
      }
      const serverWatchId = serverWatchIdFor(watchId, resolved);
      let settled = false;
      let registration;
      registration = (async () => {
        try {
          // A registration that straddles a reconnect would land on the old
          // connection, so retry on the new one instead of caching a stale id.
          for (;;) {
            const generation = reconnectGeneration;
            try {
              await request("fs/watch", {
                watchId: serverWatchId,
                path: resolved,
              });
            } catch (error) {
              if (generation !== reconnectGeneration) {
                continue;
              }
              if (isDuplicateWatchError(error)) {
                if (closed) {
                  return;
                }
                directories.set(resolved, serverWatchId);
                watchByServerId.set(serverWatchId, { onChanged });
                return;
              }
              // A failed root registration means the tree cannot be watched
              // at all. A failed nested registration (for example a directory
              // that was deleted between listing and watch) should not tear
              // down the rest of the tree.
              if (reportError && !closed && resolved === resolvedRoot) {
                onError(error);
              }
              return;
            }
            if (closed) {
              await unwatch(serverWatchId);
              return;
            }
            if (generation !== reconnectGeneration) {
              continue;
            }
            directories.set(resolved, serverWatchId);
            watchByServerId.set(serverWatchId, { onChanged });
            return;
          }
        } finally {
          settled = true;
          // Only clear our own entry: `close()` clears the map and a later
          // `addDirectory` for the same path may have installed a new one.
          if (registration && pending.get(resolved) === registration) {
            pending.delete(resolved);
          }
        }
      })();
      // If the body settled synchronously (e.g. a synchronous request throw),
      // do not leave an already-resolved promise in the map.
      if (!settled) {
        pending.set(resolved, registration);
      }
      return registration;
    }

    function close() {
      if (closed) {
        return Promise.resolve();
      }
      closed = true;
      watches.delete(watch);
      const serverWatchIds = [...directories.values()];
      knownDirectories.clear();
      directories.clear();
      pending.clear();
      return Promise.allSettled(serverWatchIds.map(unwatch));
    }

    // `fs/watch` is connection-scoped: an app-server restart drops every
    // registration. Re-register the directories the renderer already listed so
    // live refresh survives the automatic reconnect.
    async function reconnect() {
      if (closed) {
        return;
      }
      reconnectGeneration += 1;
      // Server watch ids are deterministic (`watchId::dir`), so stale mappings
      // from the dropped connection are harmlessly overwritten on success.
      // Keeping them avoids a routing gap while re-registration is in flight.
      const toRegister = [...knownDirectories];
      directories.clear();
      for (const directory of toRegister) {
        // A transient failure on the fresh connection must not tear the tree
        // down; keep the directory known so the next reconnect retries it.
        // Reconnect stays silent on persistent failures (for example a root
        // directory that was deleted) rather than spamming the renderer; the
        // next reconnect retries again.
        await registerDirectory(directory, { reportError: false });
      }
    }

    const watch = { addDirectory, close, reconnect, rootPath: resolvedRoot };
    watches.add(watch);
    void addDirectory(rootPath);
    return watch;
  }

  function handleNotification(params) {
    const watchId = params?.watchId;
    if (typeof watchId !== "string") {
      return false;
    }
    const watch = watchByServerId.get(watchId);
    if (!watch) {
      return false;
    }
    const changedPaths = Array.isArray(params?.changedPaths)
      ? params.changedPaths.filter((entry) => typeof entry === "string")
      : [];
    watch.onChanged(changedPaths);
    return true;
  }

  async function reconnect() {
    await Promise.allSettled([...watches].map((watch) => watch.reconnect()));
  }

  return { createWatch, handleNotification, reconnect };
}

// `fs/watch` is connection-scoped, so watches must be re-registered only on a
// real disconnected -> connected transition. `restart()` first emits a
// still-connected `restarting` status on the dying connection, which must not
// count as a recovery.
function shouldReconnectDirectoryWatches(wasConnected, status) {
  if (!status?.connected || status.restarting === true) {
    return false;
  }
  return !wasConnected;
}

function nextDirectoryWatchConnectedState(status) {
  return Boolean(status?.connected) && status.restarting !== true;
}

function isDuplicateWatchError(error) {
  // Depends on the app-server message `watchId already exists: <id>`
  // (fs_watch.rs). Same-connection duplicates only happen when a registration
  // actually succeeded on the previous generation, so treating them as success
  // is correct rather than defensive.
  return /watchId already exists/i.test(
    error instanceof Error ? error.message : String(error ?? ""),
  );
}

function createLocalDirectoryWatchCoordinator() {
  const activeByOwner = new Map();
  const generationByOwner = new Map();

  return {
    async start({ createWatch, ownerId, resolveRootPath, target }) {
      const generation = (generationByOwner.get(ownerId) ?? 0) + 1;
      generationByOwner.set(ownerId, generation);
      const rootPath = await resolveRootPath(target);
      if (generationByOwner.get(ownerId) !== generation) {
        return null;
      }
      this.stop(ownerId);
      const installed = createWatch(rootPath);
      activeByOwner.set(ownerId, installed);
      return { rootPath, watchId: installed.watchId };
    },
    isActive(ownerId, watchId) {
      return activeByOwner.get(ownerId)?.watchId === watchId;
    },
    stop(ownerId, watchId = null) {
      const active = activeByOwner.get(ownerId);
      if (!active || (watchId !== null && active.watchId !== watchId)) {
        return false;
      }
      activeByOwner.delete(ownerId);
      void active.watch.close();
      return true;
    },
    getActive(ownerId) {
      return activeByOwner.get(ownerId) ?? null;
    },
    dispose(ownerId) {
      generationByOwner.set(ownerId, (generationByOwner.get(ownerId) ?? 0) + 1);
      this.stop(ownerId);
    },
  };
}

module.exports = {
  createBackendDirectoryWatchManager,
  createLocalDirectoryWatchCoordinator,
  nextDirectoryWatchConnectedState,
  shouldReconnectDirectoryWatches,
};
