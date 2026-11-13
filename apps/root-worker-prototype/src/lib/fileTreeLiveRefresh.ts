import type { FileTreeEntry } from "../types";

type FileTreeLoadTracker = {
  generations: Map<string, number>;
  loading: Set<string>;
  nextGeneration: number;
  refreshPending: Set<string>;
};

export function createFileTreeLoadTracker(): FileTreeLoadTracker {
  return {
    generations: new Map(),
    loading: new Set(),
    nextGeneration: 0,
    refreshPending: new Set(),
  };
}

export function beginFileTreeDirectoryLoad(
  tracker: FileTreeLoadTracker,
  path: string,
): number | null {
  if (tracker.loading.has(path)) {
    return null;
  }
  tracker.nextGeneration += 1;
  const generation = tracker.nextGeneration;
  tracker.generations.set(path, generation);
  tracker.loading.add(path);
  return generation;
}

export function requestFileTreeDirectoryRefresh(
  tracker: FileTreeLoadTracker,
  path: string,
): boolean {
  if (!tracker.loading.has(path)) {
    return true;
  }
  tracker.refreshPending.add(path);
  return false;
}

export function finishFileTreeDirectoryLoad(
  tracker: FileTreeLoadTracker,
  path: string,
  generation: number,
): { ownsLoad: boolean; refreshPending: boolean } {
  if (tracker.generations.get(path) !== generation) {
    return { ownsLoad: false, refreshPending: false };
  }
  tracker.loading.delete(path);
  return {
    ownsLoad: true,
    refreshPending: tracker.refreshPending.delete(path),
  };
}

export function invalidateFileTreeDirectoryLoads(
  tracker: FileTreeLoadTracker,
  paths: string[],
) {
  for (const path of paths) {
    tracker.nextGeneration += 1;
    tracker.generations.set(path, tracker.nextGeneration);
    tracker.loading.delete(path);
    tracker.refreshPending.delete(path);
  }
}

export function resetFileTreeLoadTracker(tracker: FileTreeLoadTracker) {
  tracker.generations.clear();
  tracker.loading.clear();
  tracker.refreshPending.clear();
}

function comparablePath(value: string): string {
  return value.replaceAll("\\", "/").replace(/\/+$/, "");
}

function isSameOrDescendant(parent: string, candidate: string): boolean {
  const comparableParent = comparablePath(parent);
  const comparableCandidate = comparablePath(candidate);
  return (
    comparableCandidate === comparableParent ||
    comparableCandidate.startsWith(`${comparableParent}/`)
  );
}

export function fileTreeDirectoriesToRefresh({
  changedPaths,
  loadedDirectories,
  root,
}: {
  changedPaths: string[];
  loadedDirectories: string[];
  root: string;
}): string[] {
  const loadedByComparablePath = new Map(
    loadedDirectories.map((directory) => [
      comparablePath(directory),
      directory,
    ]),
  );
  const refresh = new Set<string>();
  let sawChangeInsideRoot = false;
  for (const changedPath of changedPaths.length > 0 ? changedPaths : [root]) {
    if (!isSameOrDescendant(root, changedPath)) {
      continue;
    }
    sawChangeInsideRoot = true;
    const comparableChangedPath = comparablePath(changedPath);
    if (comparableChangedPath === comparablePath(root)) {
      for (const [
        comparableLoadedPath,
        loadedDirectory,
      ] of loadedByComparablePath) {
        if (isSameOrDescendant(root, comparableLoadedPath)) {
          refresh.add(loadedDirectory);
        }
      }
      continue;
    }
    const changedPathSeparator = comparableChangedPath.lastIndexOf("/");
    let candidate = comparableChangedPath.slice(0, changedPathSeparator);
    while (isSameOrDescendant(root, candidate)) {
      const loadedDirectory = loadedByComparablePath.get(candidate);
      if (loadedDirectory) {
        refresh.add(loadedDirectory);
        break;
      }
      const separator = candidate.lastIndexOf("/");
      if (separator < 0) {
        break;
      }
      candidate = candidate.slice(0, separator);
    }
  }
  const loadedRoot = loadedByComparablePath.get(comparablePath(root));
  if (refresh.size === 0 && sawChangeInsideRoot && loadedRoot) {
    refresh.add(loadedRoot);
  }
  return [...refresh];
}

export function reconcileFileTreeDirectory(
  current: Record<string, FileTreeEntry[]>,
  directory: string,
  entries: FileTreeEntry[],
): Record<string, FileTreeEntry[]> {
  const next = { ...current, [directory]: entries };
  for (const cachedPath of fileTreeDescendantPathsToRemove(
    Object.keys(current),
    directory,
    entries,
  )) {
    delete next[cachedPath];
  }
  return next;
}

export function pruneFileTreeDescendants<T>(
  current: Record<string, T>,
  directory: string,
  entries: FileTreeEntry[],
): Record<string, T> {
  const next = { ...current };
  for (const cachedPath of fileTreeDescendantPathsToRemove(
    Object.keys(current),
    directory,
    entries,
  )) {
    delete next[cachedPath];
  }
  return next;
}

export function fileTreeDescendantPathsToRemove(
  cachedPaths: string[],
  directory: string,
  entries: FileTreeEntry[],
): string[] {
  const comparableDirectory = comparablePath(directory);
  const childDirectories = new Set(
    entries
      .filter((entry) => entry.kind === "directory")
      .map((entry) => comparablePath(entry.path)),
  );
  const removedPaths = [];
  for (const cachedPath of cachedPaths) {
    const comparableCachedPath = comparablePath(cachedPath);
    if (
      comparableCachedPath === comparableDirectory ||
      !comparableCachedPath.startsWith(`${comparableDirectory}/`)
    ) {
      continue;
    }
    const relative = comparableCachedPath.slice(comparableDirectory.length + 1);
    const firstSegment = relative.split("/", 1)[0];
    if (!childDirectories.has(`${comparableDirectory}/${firstSegment}`)) {
      removedPaths.push(cachedPath);
    }
  }
  return removedPaths;
}
