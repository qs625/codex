import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import {
  beginFileTreeDirectoryLoad,
  createFileTreeLoadTracker,
  fileTreeDirectoriesToRefresh,
  fileTreeDescendantPathsToRemove,
  finishFileTreeDirectoryLoad,
  invalidateFileTreeDirectoryLoads,
  pruneFileTreeDescendants,
  reconcileFileTreeDirectory,
  requestFileTreeDirectoryRefresh,
  resetFileTreeLoadTracker,
} from "../lib/fileTreeLiveRefresh";
import type { FileTreeEntry } from "../types";

export function useFileTreeController({
  collapsed,
  cwd,
  formatError,
  previewActive,
  threadId,
}: {
  collapsed: boolean;
  cwd: string | null;
  formatError: (error: unknown) => string;
  previewActive: boolean;
  threadId: string | null;
}) {
  const [entriesByPath, setEntriesByPath] = useState<
    Record<string, FileTreeEntry[]>
  >({});
  const [loadingPath, setLoadingPath] = useState<string | null>(null);
  const [errorsByPath, setErrorsByPath] = useState<Record<string, string>>({});
  const [expandedDirectories, setExpandedDirectories] = useState<string[]>([]);
  const sessionTokenRef = useRef(0);
  const entriesByPathRef = useRef<Record<string, FileTreeEntry[]>>({});
  const loadTrackerRef = useRef(createFileTreeLoadTracker());
  const threadIdRef = useRef<string | null>(threadId);
  const cwdRef = useRef<string | null>(cwd);
  const previousPreviewActiveRef = useRef(previewActive);

  entriesByPathRef.current = entriesByPath;

  useLayoutEffect(() => {
    threadIdRef.current = threadId;
    cwdRef.current = cwd;
  }, [cwd, threadId]);

  const loadDirectory = useCallback(
    async (target: string) => {
      const requestGeneration = beginFileTreeDirectoryLoad(
        loadTrackerRef.current,
        target,
      );
      if (requestGeneration === null) {
        return;
      }
      const requestThreadId = threadIdRef.current;
      const requestCwd = cwdRef.current;
      const sessionToken = sessionTokenRef.current;
      setLoadingPath(target);
      setErrorsByPath((current) => {
        if (!(target in current)) {
          return current;
        }
        const next = { ...current };
        delete next[target];
        return next;
      });

      try {
        const payload = await window.codexDesktop.listLocalDirectory(target);
        if (
          sessionTokenRef.current !== sessionToken ||
          loadTrackerRef.current.generations.get(target) !==
            requestGeneration ||
          threadIdRef.current !== requestThreadId ||
          cwdRef.current !== requestCwd
        ) {
          return;
        }
        setEntriesByPath((current) => {
          const removedPaths = fileTreeDescendantPathsToRemove(
            Object.keys(current),
            payload.path,
            payload.entries,
          );
          invalidateFileTreeDirectoryLoads(
            loadTrackerRef.current,
            removedPaths,
          );
          const reconciled = reconcileFileTreeDirectory(
            current,
            payload.path,
            payload.entries,
          );
          return target === payload.path
            ? reconciled
            : { ...reconciled, [target]: payload.entries };
        });
        setErrorsByPath((current) =>
          pruneFileTreeDescendants(current, payload.path, payload.entries),
        );
      } catch (treeLoadError) {
        if (
          sessionTokenRef.current !== sessionToken ||
          loadTrackerRef.current.generations.get(target) !==
            requestGeneration ||
          threadIdRef.current !== requestThreadId ||
          cwdRef.current !== requestCwd
        ) {
          return;
        }
        setErrorsByPath((current) => ({
          ...current,
          [target]: formatError(treeLoadError),
        }));
      } finally {
        const completion = finishFileTreeDirectoryLoad(
          loadTrackerRef.current,
          target,
          requestGeneration,
        );
        if (
          completion.ownsLoad &&
          sessionTokenRef.current === sessionToken &&
          threadIdRef.current === requestThreadId &&
          cwdRef.current === requestCwd
        ) {
          setLoadingPath((current) => (current === target ? null : current));
          if (completion.refreshPending) {
            void loadDirectory(target);
          }
        }
      }
    },
    [formatError],
  );

  const refreshDirectory = useCallback(
    (target: string) => {
      if (requestFileTreeDirectoryRefresh(loadTrackerRef.current, target)) {
        void loadDirectory(target);
      }
    },
    [loadDirectory],
  );

  const ensureDirectoryLoaded = useCallback(
    (target: string) => {
      if (
        entriesByPathRef.current[target] ||
        loadTrackerRef.current.loading.has(target)
      ) {
        return;
      }
      void loadDirectory(target);
    },
    [loadDirectory],
  );

  const toggleDirectory = useCallback(
    (target: string) => {
      const isExpanded = expandedDirectories.includes(target);
      setExpandedDirectories((current) =>
        isExpanded
          ? current.filter((entry) => entry !== target)
          : [...current, target],
      );
      if (!isExpanded) {
        ensureDirectoryLoaded(target);
      }
    },
    [ensureDirectoryLoaded, expandedDirectories],
  );

  useEffect(() => {
    setEntriesByPath({});
    entriesByPathRef.current = {};
    setLoadingPath(null);
    resetFileTreeLoadTracker(loadTrackerRef.current);
    setErrorsByPath({});
    setExpandedDirectories([]);
    sessionTokenRef.current += 1;
    if (previewActive && cwd) {
      void loadDirectory(cwd);
    }
  }, [cwd, threadId]);

  useEffect(() => {
    if (!previewActive || collapsed || !cwd) {
      return undefined;
    }
    const sessionToken = sessionTokenRef.current;
    let disposed = false;
    let watchId: string | null = null;
    const unsubscribe = window.codexDesktop.subscribeLocalDirectoryChanges(
      (event) => {
        if (
          disposed ||
          event.watchId !== watchId ||
          sessionTokenRef.current !== sessionToken ||
          cwdRef.current !== cwd
        ) {
          return;
        }
        for (const directory of fileTreeDirectoriesToRefresh({
          changedPaths: event.changedPaths,
          loadedDirectories: Object.keys(entriesByPathRef.current),
          root: event.rootPath,
        })) {
          refreshDirectory(directory);
        }
      },
    );

    void window.codexDesktop
      .startLocalDirectoryWatch(cwd)
      .then((watch) => {
        if (disposed) {
          void window.codexDesktop.stopLocalDirectoryWatch(watch.watchId);
          return;
        }
        watchId = watch.watchId;
        const loadedDirectories = Object.keys(entriesByPathRef.current);
        for (const directory of loadedDirectories.length
          ? loadedDirectories
          : [cwd]) {
          refreshDirectory(directory);
        }
      })
      .catch((watchError) => {
        if (
          !disposed &&
          sessionTokenRef.current === sessionToken &&
          cwdRef.current === cwd
        ) {
          setErrorsByPath((current) => ({
            ...current,
            [cwd]: formatError(watchError),
          }));
        }
      });

    return () => {
      disposed = true;
      unsubscribe();
      if (watchId) {
        void window.codexDesktop.stopLocalDirectoryWatch(watchId);
      }
    };
  }, [
    collapsed,
    cwd,
    formatError,
    previewActive,
    refreshDirectory,
    threadId,
  ]);

  useEffect(() => {
    const wasPreviewActive = previousPreviewActiveRef.current;
    previousPreviewActiveRef.current = previewActive;
    if (!wasPreviewActive && previewActive && cwd) {
      ensureDirectoryLoaded(cwd);
    }
  }, [cwd, ensureDirectoryLoaded, previewActive, threadId]);

  return {
    entriesByPath,
    errorsByPath,
    expandedDirectories,
    loadingPath,
    ensureDirectoryLoaded,
    toggleDirectory,
  };
}
