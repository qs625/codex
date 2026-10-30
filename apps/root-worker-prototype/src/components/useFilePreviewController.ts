import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { isHtmlFilePreview } from "../lib/filePreviewBrowser";
import {
  getProjectFilePreview,
  rememberProjectFilePreview,
  rememberSavedProjectFilePreview,
  type FilePreviewMemoryByRootId,
} from "../lib/filePreviewMemory";
import { toErrorMessage } from "../lib/shared";
import type { FileLocation, FilePreview } from "../types";

export type FilePreviewBrowserResult =
  | { type: "ignored" }
  | { type: "unavailable"; message: string }
  | { type: "url"; url: string };

export function formatFilePreviewTarget(location: FileLocation) {
  if (location.line == null) {
    return location.path;
  }

  if (location.column == null) {
    return `${location.path}:${location.line}`;
  }

  return `${location.path}:${location.line}:${location.column}`;
}

export function normalizeFilePreviewLocation(
  location: FileLocation | FilePreview | null,
) {
  if (!location || location.line == null) {
    return null;
  }

  return {
    path: location.path,
    line: location.line,
    column: location.column ?? 1,
  };
}

export function resolveFilePreviewBrowserResult(
  preview: FilePreview | null,
): FilePreviewBrowserResult {
  if (!preview || !isHtmlFilePreview(preview)) {
    return { type: "ignored" };
  }
  if (!preview.localDocument?.url) {
    return {
      type: "unavailable",
      message: "A safe browser preview is unavailable for this HTML file.",
    };
  }
  return { type: "url", url: preview.localDocument.url };
}

export function useFilePreviewController({
  restoreActive,
  rootId,
  threadId,
}: {
  restoreActive: boolean;
  rootId: string | null;
  threadId: string | null;
}) {
  const [preview, setPreview] = useState<FilePreview | null>(null);
  const [previewByRootId, setPreviewByRootId] =
    useState<FilePreviewMemoryByRootId>({});
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const previewRef = useRef<FilePreview | null>(null);
  const rootIdRef = useRef<string | null>(rootId);
  const threadIdRef = useRef<string | null>(threadId);
  const requestTokenRef = useRef(0);
  const backStackRef = useRef<FileLocation[]>([]);
  const forwardStackRef = useRef<FileLocation[]>([]);

  useLayoutEffect(() => {
    const rootChanged = rootIdRef.current !== rootId;
    rootIdRef.current = rootId;
    threadIdRef.current = threadId;
    if (!rootChanged) {
      return;
    }
    requestTokenRef.current += 1;
    backStackRef.current = [];
    forwardStackRef.current = [];
    setLoading(false);
  }, [rootId, threadId]);

  useLayoutEffect(() => {
    previewRef.current = preview;
  }, [preview]);

  useEffect(() => {
    if (!restoreActive || loading) {
      return;
    }
    setPreview(getProjectFilePreview(previewByRootId, rootId));
    setError(null);
    setLoading(false);
  }, [loading, previewByRootId, restoreActive, rootId]);

  useEffect(() => {
    if (!preview?.lsp.workspaceRoot) {
      return;
    }

    const previewPath = preview.path;
    let cancelled = false;

    async function refreshLspStatus() {
      try {
        const status = await window.codexDesktop.lspStatus(previewPath);
        if (cancelled) {
          return;
        }
        setPreview((current) =>
          current?.path === previewPath
            ? {
                ...current,
                lsp: {
                  ...current.lsp,
                  enabled: status.enabled,
                  lspStatus: status.lspStatus,
                  reason: status.reason,
                  workspaceRoot: status.workspaceRoot,
                },
              }
            : current,
        );
      } catch {
        // Keep the last known status if the poll fails.
      }
    }

    void refreshLspStatus();
    const intervalId = window.setInterval(() => {
      void refreshLspStatus();
    }, 1000);

    return () => {
      cancelled = true;
      window.clearInterval(intervalId);
    };
  }, [preview?.path, preview?.lsp.workspaceRoot]);

  const readWithThread = useCallback(
    async (target: string, requestThreadId: string | null) =>
      (await window.codexDesktop.readLocalFile(
        target,
        requestThreadId
          ? {
              preferLocalHtml: true,
              threadId: requestThreadId,
            }
          : undefined,
      )) as FilePreview,
    [],
  );

  const read = useCallback(
    (target: string) => readWithThread(target, threadIdRef.current),
    [readWithThread],
  );

  const load = useCallback(
    async (target: string) => {
      const requestRootId = rootIdRef.current;
      const requestThreadId = threadIdRef.current;
      const requestToken = requestTokenRef.current + 1;
      requestTokenRef.current = requestToken;
      setLoading(true);
      setError(null);

      try {
        const nextPreview = await readWithThread(target, requestThreadId);
        if (
          requestTokenRef.current !== requestToken ||
          rootIdRef.current !== requestRootId
        ) {
          return;
        }
        setPreview(nextPreview);
        setPreviewByRootId((current) =>
          rememberProjectFilePreview(current, requestRootId, nextPreview),
        );
        return { preview: nextPreview, rootId: requestRootId };
      } catch (loadError) {
        if (
          requestTokenRef.current !== requestToken ||
          rootIdRef.current !== requestRootId
        ) {
          return;
        }
        setPreview(null);
        setError(toErrorMessage(loadError));
        return null;
      } finally {
        if (
          requestTokenRef.current === requestToken &&
          rootIdRef.current === requestRootId
        ) {
          setLoading(false);
        }
      }
    },
    [readWithThread],
  );

  const navigateToLocation = useCallback(
    async (location: FileLocation) => {
      await load(formatFilePreviewTarget(location));
    },
    [load],
  );

  const navigateToSymbol = useCallback(
    async (destination: FileLocation, sourceLocation: FileLocation) => {
      const currentLocation = normalizeFilePreviewLocation(sourceLocation);
      const nextLocation = normalizeFilePreviewLocation(destination);
      if (!nextLocation) {
        return;
      }
      if (currentLocation) {
        backStackRef.current.push(currentLocation);
      }
      forwardStackRef.current = [];
      await navigateToLocation(nextLocation);
    },
    [navigateToLocation],
  );

  const navigateHistory = useCallback(
    async (direction: "back" | "forward") => {
      const currentLocation = normalizeFilePreviewLocation(previewRef.current);
      const sourceStack =
        direction === "back" ? backStackRef.current : forwardStackRef.current;
      const targetStack =
        direction === "back" ? forwardStackRef.current : backStackRef.current;
      const destination = sourceStack.pop();
      if (!destination) {
        return;
      }
      if (currentLocation) {
        targetStack.push(currentLocation);
      }
      await navigateToLocation(destination);
    },
    [navigateToLocation],
  );

  const openExternal = useCallback(async () => {
    const currentPreview = previewRef.current;
    if (!currentPreview) {
      return;
    }
    await window.codexDesktop.openLink(currentPreview.path);
  }, []);

  const updateAfterSave = useCallback(
    (savedPreview: FilePreview, saveRootId: string | null) => {
      const currentRootId = rootIdRef.current;
      const currentPreview = previewRef.current;
      if (
        currentRootId !== saveRootId ||
        currentPreview?.path !== savedPreview.path
      ) {
        return;
      }
      setPreview(savedPreview);
      setPreviewByRootId((current) =>
        rememberSavedProjectFilePreview(
          current,
          currentRootId,
          saveRootId,
          currentPreview,
          savedPreview,
        ),
      );
    },
    [],
  );

  const browserPreviewResult = useCallback(
    () => resolveFilePreviewBrowserResult(previewRef.current),
    [],
  );

  return {
    browserPreviewResult,
    error,
    load,
    loading,
    navigateHistory,
    navigateToSymbol,
    openExternal,
    preview,
    read,
    updateAfterSave,
  };
}
