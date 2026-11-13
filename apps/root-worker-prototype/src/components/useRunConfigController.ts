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
  listModels,
}: {
  applyError: (error: string) => void;
  applyLoading: (loading: boolean) => void;
  applyModels: (models: RunModel[]) => void;
  listModels: () => Promise<RunModelListResponse>;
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
        }
      } catch (error) {
        if (!cancelled) {
          applyError(toErrorMessage(error));
        }
      } finally {
        if (!cancelled) {
          applyLoading(false);
        }
      }
    },
  };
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
  const refreshModels = useCallback(() => {
    catalogLoadRef.current?.cancel();
    setModelsLoading(true);
    setModelsError(null);
    const loader = createRunModelCatalogLoader({
      applyError: setModelsError,
      applyLoading: setModelsLoading,
      applyModels: setModels,
      listModels: () =>
        window.codexDesktop.listModels() as Promise<RunModelListResponse>,
    });
    catalogLoadRef.current = loader;
    void loader.load();
  }, []);

  useEffect(() => {
    refreshModels();
    return () => catalogLoadRef.current?.cancel();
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
