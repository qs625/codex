const path = require("node:path");

function createLocalDirectoryWatch({
  debounceMs = 75,
  onChange,
  onError = () => {},
  rootPath,
  watchDirectory,
}) {
  let closed = false;
  let timer = null;
  const changedPaths = new Set();
  const watcher = watchDirectory(
    rootPath,
    { persistent: false, recursive: true },
    (_eventType, filename) => {
      if (closed) {
        return;
      }
      const relativePath =
        typeof filename === "string"
          ? filename
          : Buffer.isBuffer(filename)
            ? filename.toString("utf8")
            : "";
      changedPaths.add(
        relativePath ? path.resolve(rootPath, relativePath) : rootPath,
      );
      if (timer !== null) {
        clearTimeout(timer);
      }
      timer = setTimeout(() => {
        timer = null;
        const paths = [...changedPaths];
        changedPaths.clear();
        onChange(paths);
      }, debounceMs);
    },
  );
  watcher.on?.("error", onError);

  return {
    close() {
      if (closed) {
        return;
      }
      closed = true;
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
      changedPaths.clear();
      watcher.close();
    },
  };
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
      active.watch.close();
      return true;
    },
    dispose(ownerId) {
      generationByOwner.set(ownerId, (generationByOwner.get(ownerId) ?? 0) + 1);
      this.stop(ownerId);
    },
  };
}

module.exports = {
  createLocalDirectoryWatch,
  createLocalDirectoryWatchCoordinator,
};
