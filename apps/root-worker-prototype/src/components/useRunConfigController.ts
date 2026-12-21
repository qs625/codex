import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import {
  normalizeModelListResponse,
  resolveModelContextWindow,
  type RunConfigSelection,
} from "../lib/runConfig";
import {
  applyRunConfigUpdate,
  RunConfigUpdateGate,
} from "../lib/runConfigUpdate";
import {
  applyRunConfigOverride,
  type ThreadRunConfigSelection,
} from "../lib/sendMessagePayload";
import { toErrorMessage } from "../lib/shared";
import type {
  RunModel,
  RunModelListResponse,
  Thread,
} from "../types";

type RunConfigControllerDependencies = {
  applyThreadSelection: (
    threadId: string,
    selection: ThreadRunConfigSelection,
  ) => void;
  clearGlobalError: () => void;
  formatError: (error: unknown) => string;
  getSelectedThreadId: () => string | null;
  persist: (threadId: string, selection: RunConfigSelection) => Promise<void>;
  reportGlobalError: (message: string) => void;
  setApplying: (threadId: string, applying: boolean) => void;
};

export function createRunConfigController({
  applyThreadSelection,
  clearGlobalError,
  formatError,
  getSelectedThreadId,
  persist,
  reportGlobalError,
  setApplying,
}: RunConfigControllerDependencies) {
  const overridesByThreadId = new Map<string, RunConfigSelection>();
  const updateGate = new RunConfigUpdateGate();

  const updateSelected = async (selection: RunConfigSelection) => {
    const threadId = getSelectedThreadId();
    if (!threadId) {
      return;
    }
    await updateGate.run(threadId, async () => {
      setApplying(threadId, true);
      clearGlobalError();
      try {
        await applyRunConfigUpdate({
          persist: (nextSelection) => persist(threadId, nextSelection),
          selection,
          setOverride: (nextOverride) => {
            if (nextOverride) {
              overridesByThreadId.set(threadId, nextOverride);
            } else {
              overridesByThreadId.delete(threadId);
            }
          },
          setThreadSelection: (nextSelection) =>
            applyThreadSelection(threadId, nextSelection),
        });
      } catch (error) {
        reportGlobalError(formatError(error));
      } finally {
        setApplying(threadId, false);
      }
    });
  };

  return {
    contextWindowForThread: (threadId: string | null) =>
      threadId
        ? (overridesByThreadId.get(threadId)?.contextWindow ?? null)
        : null,
    isPending: (threadId: string) => updateGate.isPending(threadId),
    removeThreads: (threadIds: Iterable<string>) => {
      for (const threadId of threadIds) {
        overridesByThreadId.delete(threadId);
      }
    },
    threadForSubmit: (threadId: string, thread: Thread | null) =>
      applyRunConfigOverride(
        thread,
        overridesByThreadId.get(threadId) ?? null,
      ),
    updateSelected,
  };
}

export function createRunModelCatalogLoader({
  applyError,
  applyLoading,
  applyModels,
  hasModels = () => true,
  listModels,
  quiet = false,
}: {
  applyError: (error: string) => void;
  applyLoading: (loading: boolean) => void;
  applyModels: (models: RunModel[]) => void;
  hasModels?: () => boolean;
  listModels: () => Promise<RunModelListResponse>;
  quiet?: boolean;
}) {
  let cancelled = false;
  return {
    cancel: () => {
      cancelled = true;
    },
    load: async () => {
      try {
        const response = await listModels();
        if (!cancelled) {
          applyModels(normalizeModelListResponse(response));
          // A successful background refresh supersedes any earlier foreground
          // failure; otherwise the list would update while a stale error stays
          // visible.
          applyError("");
        }
      } catch (error) {
        // A quiet refresh normally keeps the current list on failure. If there
        // is no list yet (the foreground load was cancelled), silence would
        // leave an empty picker with no retry hint, so surface the error.
        if (!cancelled && (!quiet || !hasModels())) {
          applyError(toErrorMessage(error));
        }
      } finally {
        // Quiet refreshes keep the current list visible (no loading:true), but
        // they must still settle a cancelled foreground load's loading state.
        if (!cancelled) {
          applyLoading(false);
        }
      }
    },
  };
}

export function subscribeModelCacheRefresh({
  refreshModels,
  subscribe,
}: {
  refreshModels: (options?: { quiet?: boolean }) => void;
  subscribe:
    | ((listener: () => void) => () => void)
    | undefined;
}) {
  return subscribe?.(() => {
    // A local cache write only signals "re-read app-server"; keep the current
    // list visible while the quiet refresh is in flight.
    refreshModels({ quiet: true });
  });
}

export type ThreadScopedModelCatalog = {
  source: string | null | undefined;
  cancel: () => void;
  load: () => Promise<void>;
};

/// Loads the model catalog for the selected thread's app-server:
/// - `undefined`: no thread context → the local app-server (no thread id);
/// - a string: that thread's app-server (a connected cloud thread reads its
///   remote sandbox's catalog);
/// - `null`: the thread cannot read a catalog right now (cloud thread still
///   connecting / stopped / pending) → clear the list and do not request.
///
/// Changing `listModelsThreadId` (local → cloud → unavailable) re-creates the
/// catalog with a fresh loading state, cancelling any in-flight request for the
/// previous source.
export function createThreadScopedModelCatalog({
  applyError,
  applyLoading,
  applyModels,
  hasModels = () => true,
  listModels,
  listModelsThreadId,
  quiet = false,
  previous = null,
}: {
  applyError: (error: string) => void;
  applyLoading: (loading: boolean) => void;
  applyModels: (models: RunModel[]) => void;
  hasModels?: () => boolean;
  listModels: (threadId?: string) => Promise<RunModelListResponse>;
  listModelsThreadId: string | null | undefined;
  quiet?: boolean;
  previous?: ThreadScopedModelCatalog | null;
}): ThreadScopedModelCatalog {
  // A background refresh only makes sense for the same source; a different
  // source (another thread or the local catalog) is a foreground load.
  const sameSource = previous != null && previous.source === listModelsThreadId;
  const effectiveQuiet = quiet && sameSource;
  previous?.cancel();
  if (!effectiveQuiet) {
    applyLoading(true);
    applyError("");
  }
  if (listModelsThreadId === null) {
    return {
      source: listModelsThreadId,
      cancel: () => {},
      load: async () => {
        applyModels([]);
        applyError("");
        applyLoading(false);
      },
    };
  }
  const loader = createRunModelCatalogLoader({
    applyError,
    applyLoading,
    applyModels,
    hasModels,
    listModels: () => listModels(listModelsThreadId ?? undefined),
    quiet: effectiveQuiet,
  });
  return { ...loader, source: listModelsThreadId };
}

export function useRunConfigController({
  applyThreadSelection,
  clearGlobalError,
  listModelsThreadId,
  reportGlobalError,
  selectedThread,
  selectedThreadId,
}: {
  applyThreadSelection: (
    threadId: string,
    selection: ThreadRunConfigSelection,
  ) => void;
  clearGlobalError: () => void;
  /// Which app-server serves the model catalog for the selected thread.
  /// `undefined` = local default, string = that thread (e.g. a connected
  /// cloud thread), `null` = unavailable (clear the list, do not request).
  listModelsThreadId?: string | null;
  reportGlobalError: (message: string) => void;
  selectedThread: Thread | null;
  selectedThreadId: string | null;
}) {
  const [models, setModels] = useState<RunModel[]>([]);
  const [modelsLoading, setModelsLoading] = useState(true);
  const [modelsError, setModelsError] = useState<string | null>(null);
  const modelsRef = useRef<RunModel[]>([]);
  const [applyingThreadIds, setApplyingThreadIds] = useState<Set<string>>(
    () => new Set(),
  );
  const selectedThreadIdRef = useRef(selectedThreadId);
  const applyThreadSelectionRef = useRef(applyThreadSelection);
  const clearGlobalErrorRef = useRef(clearGlobalError);
  const reportGlobalErrorRef = useRef(reportGlobalError);

  useLayoutEffect(() => {
    selectedThreadIdRef.current = selectedThreadId;
    applyThreadSelectionRef.current = applyThreadSelection;
    clearGlobalErrorRef.current = clearGlobalError;
    reportGlobalErrorRef.current = reportGlobalError;
  }, [
    applyThreadSelection,
    clearGlobalError,
    reportGlobalError,
    selectedThreadId,
  ]);

  useLayoutEffect(() => {
    modelsRef.current = models;
  }, [models]);

  const [controller] = useState(() =>
    createRunConfigController({
      applyThreadSelection: (threadId, selection) =>
        applyThreadSelectionRef.current(threadId, selection),
      clearGlobalError: () => clearGlobalErrorRef.current(),
      formatError: toErrorMessage,
      getSelectedThreadId: () => selectedThreadIdRef.current,
      persist: async (threadId, selection) => {
        await window.codexDesktop.setThreadRunConfig({
          threadId,
          model: selection.model,
          modelProvider: selection.modelProvider,
          reasoningEffort: selection.reasoningEffort,
          serviceTier: selection.serviceTier,
        });
      },
      reportGlobalError: (message) =>
        reportGlobalErrorRef.current(message),
      setApplying: (threadId, applying) => {
        setApplyingThreadIds((current) => {
          const next = new Set(current);
          if (applying) {
            next.add(threadId);
          } else {
            next.delete(threadId);
          }
          return next;
        });
      },
    }),
  );

  const catalogLoadRef = useRef<ThreadScopedModelCatalog | null>(null);
  const refreshModels = useCallback((options?: { quiet?: boolean }) => {
    const quiet = options?.quiet === true;
    const loader = createThreadScopedModelCatalog({
      applyError: setModelsError,
      applyLoading: setModelsLoading,
      applyModels: setModels,
      hasModels: () => modelsRef.current.length > 0,
      listModelsThreadId,
      previous: catalogLoadRef.current,
      quiet,
      listModels: (threadId) =>
        window.codexDesktop.listModels(threadId) as Promise<RunModelListResponse>,
    });
    catalogLoadRef.current = loader;
    void loader.load();
  }, [listModelsThreadId]);

  useEffect(() => {
    refreshModels();
    const unsubscribe = subscribeModelCacheRefresh({
      refreshModels,
      subscribe: window.codexDesktop.subscribeModelsChanged,
    });
    return () => {
      unsubscribe?.();
      catalogLoadRef.current?.cancel();
    };
  }, [refreshModels]);

  return {
    isPending: controller.isPending,
    isSelectedApplying:
      selectedThreadId != null && applyingThreadIds.has(selectedThreadId),
    models,
    modelsError,
    modelsLoading,
    refreshModels,
    removeThreads: controller.removeThreads,
    selectedModelContextWindow: resolveModelContextWindow(
      selectedThread,
      models,
      controller.contextWindowForThread(selectedThreadId),
    ),
    threadForSubmit: controller.threadForSubmit,
    updateSelected: controller.updateSelected,
  };
}
