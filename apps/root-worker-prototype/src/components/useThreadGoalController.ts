import { useEffect, useLayoutEffect, useRef, useState } from "react";

import type { GoalComposerCommand } from "../lib/composerDraft";
import { displayUiError, toErrorMessage, UiError } from "../lib/shared";
import { goalText } from "../i18n/catalogs/goal";
import { useLocale } from "../i18n/react";
import type { ThreadGoal } from "../types";

type ThreadGoalActionKind = "set" | "pause" | "resume" | "clear";

function isRemoteThreadNotConnectedError(error: unknown) {
  if (error && typeof error === "object") {
    const code = (error as { code?: unknown }).code;
    if (code === "remote_not_connected") {
      return true;
    }
    const connectionCode = (error as { connectionCode?: unknown }).connectionCode;
    if (
      connectionCode === "not_connected" ||
      connectionCode === "connection_closed" ||
      connectionCode === "disconnected"
    ) {
      return true;
    }
  }
  const message = error instanceof Error ? error.message : String(error);
  return /the cloud thread is not connected|the cloud thread connection is closed|remote app-server disconnected/i.test(
    message,
  );
}

type ThreadGoalControllerDependencies = {
  applyGoal: (threadId: string, goal: ThreadGoal | null) => void;
  captureComposerDraftCleanup: (threadId: string) => () => void;
  clearGlobalError: () => void;
  clearThreadGoal: (threadId: string) => Promise<{ cleared: boolean }>;
  formatError: (error: unknown) => string;
  getGoal: (threadId: string) => ThreadGoal | null;
  getSelectedThreadId: () => string | null;
  getThreadGoal: (
    threadId: string,
  ) => Promise<{ goal: ThreadGoal | null }>;
  setAction: (
    threadId: string,
    action: ThreadGoalActionKind | null,
  ) => void;
  setActionError: (threadId: string, error: string | UiError | null) => void;
  setThreadGoal: (request: {
    threadId: string;
    objective?: string;
    status: ThreadGoal["status"];
  }) => Promise<{ goal: ThreadGoal }>;
};

export function createThreadGoalController({
  applyGoal,
  captureComposerDraftCleanup,
  clearGlobalError,
  clearThreadGoal,
  formatError,
  getGoal,
  getSelectedThreadId,
  getThreadGoal,
  setAction,
  setActionError,
  setThreadGoal,
}: ThreadGoalControllerDependencies) {
  const activeActionTokens = new Map<string, number>();
  let actionTokenSequence = 0;

  const clearActionIfCurrent = (threadId: string, token: number) => {
    if (activeActionTokens.get(threadId) !== token) {
      return;
    }
    activeActionTokens.delete(threadId);
    setAction(threadId, null);
  };

  const updateGoal = (
    threadId: string,
    goal: ThreadGoal | null,
    actionToken?: number,
  ) => {
    applyGoal(threadId, goal);
    setActionError(threadId, null);
    // An explicit action completion clears its own loading state in
    // runGoalAction's finally. Only a typed notification or a refresh with no
    // token may clear an action directly; otherwise a stale completion could
    // clear a newer action for the same thread.
    if (actionToken === undefined) {
      activeActionTokens.delete(threadId);
      setAction(threadId, null);
    }
  };

  const refresh = async (threadId: string) => {
    try {
      const response = await getThreadGoal(threadId);
      if (getSelectedThreadId() !== threadId) {
        return;
      }
      updateGoal(threadId, response.goal);
    } catch (error) {
      // A failed read is not evidence that the goal is gone: keep whatever the
      // thread already showed (a transient IPC failure used to blank the goal
      // strip). The authoritative "no goal" case is a successful `null`.
      if (getSelectedThreadId() !== threadId) {
        return;
      }
      // A disconnected cloud thread has no app-server to answer the goal read.
      // That is connection state, not a goal error: keep the current goal (or
      // the empty "No active goal." state) without surfacing a red diagnostic.
      if (isRemoteThreadNotConnectedError(error)) {
        return;
      }
      setActionError(threadId, formatError(error));
    }
  };

  const showError = (message: string | UiError) => {
    const threadId = getSelectedThreadId();
    if (threadId) {
      setActionError(threadId, message);
    }
  };

  const runGoalAction = async (
    threadId: string,
    action: ThreadGoalActionKind,
    consumeSubmittedDraft: () => void,
    execute: (actionToken: number) => Promise<void>,
  ) => {
    const actionToken = actionTokenSequence + 1;
    actionTokenSequence = actionToken;
    activeActionTokens.set(threadId, actionToken);
    setAction(threadId, action);
    setActionError(threadId, null);
    clearGlobalError();
    try {
      await execute(actionToken);
      consumeSubmittedDraft();
    } catch (error) {
      if (activeActionTokens.get(threadId) === actionToken) {
        setActionError(threadId, formatError(error));
      }
    } finally {
      clearActionIfCurrent(threadId, actionToken);
    }
  };

  const setCurrent = async ({
    action,
    objective,
    status,
  }: {
    action: Exclude<ThreadGoalActionKind, "clear">;
    objective?: string;
    status: ThreadGoal["status"];
  }) => {
    const threadId = getSelectedThreadId();
    if (!threadId) {
      return;
    }
    if (!objective && !getGoal(threadId)) {
      setActionError(threadId, new UiError(`No active goal to ${action}.`, () => goalText()(action)));
      captureComposerDraftCleanup(threadId)();
      return;
    }

    const consumeSubmittedDraft = captureComposerDraftCleanup(threadId);
    await runGoalAction(threadId, action, consumeSubmittedDraft, async (actionToken) => {
      const response = await setThreadGoal({
        threadId,
        objective,
        status,
      });
      updateGoal(threadId, response.goal, actionToken);
    });
  };

  const clear = async () => {
    const threadId = getSelectedThreadId();
    if (!threadId) {
      return;
    }

    const consumeSubmittedDraft = captureComposerDraftCleanup(threadId);
    await runGoalAction(threadId, "clear", consumeSubmittedDraft, async (actionToken) => {
      const response = await clearThreadGoal(threadId);
      updateGoal(threadId, null, actionToken);
      if (!response.cleared) {
        setActionError(threadId, new UiError("No active goal to cancel.", () => goalText()("cancel")));
      }
    });
  };

  const runCommand = async (command: GoalComposerCommand) => {
    switch (command.type) {
      case "set":
        await setCurrent({
          objective: command.objective,
          status: command.status,
          action: "set",
        });
        return;
      case "status":
        await setCurrent({
          status: command.status,
          action: command.status === "active" ? "resume" : "pause",
        });
        return;
      case "clear":
        await clear();
        return;
      case "invalid":
        showError(command.message);
    }
  };

  return {
    clear,
    handleCleared: (threadId: string) => updateGoal(threadId, null),
    handleUpdated: (threadId: string, goal: ThreadGoal) =>
      updateGoal(threadId, goal),
    pause: () =>
      void setCurrent({
        action: "pause",
        status: "paused",
      }),
    refresh,
    resume: () =>
      void setCurrent({
        action: "resume",
        status: "active",
      }),
    runCommand,
    showError,
  };
}

export function useThreadGoalController({
  captureComposerDraftCleanup,
  clearGlobalError,
  selectedThreadId,
}: {
  captureComposerDraftCleanup: (threadId: string) => () => void;
  clearGlobalError: () => void;
  selectedThreadId: string | null;
}) {
  useLocale();
  const [goalsByThreadId, setGoalsByThreadId] = useState<
    Record<string, ThreadGoal | null>
  >({});
  const [actionsByThreadId, setActionsByThreadId] = useState<
    Record<string, ThreadGoalActionKind | null>
  >({});
  const [errorsByThreadId, setErrorsByThreadId] = useState<
    Record<string, string | UiError | null>
  >({});
  const selectedThreadIdRef = useRef(selectedThreadId);
  const goalsByThreadIdRef = useRef(goalsByThreadId);
  const captureComposerDraftCleanupRef = useRef(captureComposerDraftCleanup);
  const clearGlobalErrorRef = useRef(clearGlobalError);

  useLayoutEffect(() => {
    selectedThreadIdRef.current = selectedThreadId;
    goalsByThreadIdRef.current = goalsByThreadId;
    captureComposerDraftCleanupRef.current = captureComposerDraftCleanup;
    clearGlobalErrorRef.current = clearGlobalError;
  }, [
    captureComposerDraftCleanup,
    clearGlobalError,
    goalsByThreadId,
    selectedThreadId,
  ]);

  const [controller] = useState(() =>
    createThreadGoalController({
      applyGoal: (threadId, goal) => {
        setGoalsByThreadId((current) => ({
          ...current,
          [threadId]: goal,
        }));
      },
      captureComposerDraftCleanup: (threadId) =>
        captureComposerDraftCleanupRef.current(threadId),
      clearGlobalError: () => clearGlobalErrorRef.current(),
      clearThreadGoal: (threadId) =>
        window.codexDesktop.clearThreadGoal(threadId),
      formatError: toErrorMessage,
      getGoal: (threadId) => goalsByThreadIdRef.current[threadId] ?? null,
      getSelectedThreadId: () => selectedThreadIdRef.current,
      getThreadGoal: async (threadId) => {
        const response = await window.codexDesktop.getThreadGoal(threadId);
        return { goal: response.goal as ThreadGoal | null };
      },
      setAction: (threadId, action) => {
        setActionsByThreadId((current) => ({
          ...current,
          [threadId]: action,
        }));
      },
      setActionError: (threadId, error) => {
        setErrorsByThreadId((current) => ({
          ...current,
          [threadId]: error,
        }));
      },
      setThreadGoal: async (request) => {
        const response = await window.codexDesktop.setThreadGoal(request);
        return { goal: response.goal as ThreadGoal };
      },
    }),
  );

  useEffect(() => {
    if (selectedThreadId) {
      void controller.refresh(selectedThreadId);
    }
  }, [controller, selectedThreadId]);

  return {
    action: selectedThreadId
      ? (actionsByThreadId[selectedThreadId] ?? null)
      : null,
    clear: controller.clear,
    error: selectedThreadId && errorsByThreadId[selectedThreadId] != null
      ? displayUiError(errorsByThreadId[selectedThreadId])
      : null,
    goal: selectedThreadId
      ? (goalsByThreadId[selectedThreadId] ?? null)
      : null,
    handleCleared: controller.handleCleared,
    handleUpdated: controller.handleUpdated,
    pause: controller.pause,
    resume: controller.resume,
    runCommand: controller.runCommand,
  };
}
