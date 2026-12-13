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

export function useRunConfigController({
  applyThreadSelection,
  clearGlobalError,
  reportGlobalError,
  selectedThread,
  selectedThreadId,
}: {
  applyThreadSelection: (
    threadId: string,
    selection: ThreadRunConfigSelection,
  ) => void;
  clearGlobalError: () => void;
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

  const catalogLoadRef = useRef<ReturnType<typeof createRunModelCatalogLoader> | null>(null);
  const refreshModels = useCallback((options?: { quiet?: boolean }) => {
    const quiet = options?.quiet === true;
    catalogLoadRef.current?.cancel();
    if (!quiet) {
      setModelsLoading(true);
      setModelsError(null);
    }
    const loader = createRunModelCatalogLoader({
      applyError: setModelsError,
      applyLoading: setModelsLoading,
      applyModels: setModels,
      hasModels: () => modelsRef.current.length > 0,
      quiet,
      listModels: () =>
        window.codexDesktop.listModels() as Promise<RunModelListResponse>,
    });
    catalogLoadRef.current = loader;
    void loader.load();
  }, []);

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
