import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { projectTasksText } from "../i18n/catalogs/projectTasks";
import {
  createProjectTaskRefreshGate,
  filterProjectTasksForThread,
  isProjectTaskSnapshotCurrent,
  projectTaskBoardStateFromSnapshot,
  type ProjectTaskBoardState,
} from "../lib/projectTaskBoard";

type ProjectTaskClient = {
  snapshot: (payload: { cwd: string }) => Promise<unknown>;
  create: (payload: {
    cwd: string;
    title: string;
    description: string;
    idempotencyKey: string;
    threadId?: string | null;
    agentPath?: string | null;
  }) => Promise<unknown>;
};

export function getProjectTaskClient(): ProjectTaskClient | null {
  const api = (window as unknown as {
    codexDesktop?: Partial<ProjectTaskClient>;
  }).codexDesktop;
  if (
    !api ||
    typeof api.snapshot !== "function" ||
    typeof api.create !== "function"
  ) {
    return null;
  }
  return api as ProjectTaskClient;
}

/**
 * Reads a project's task snapshot over IPC and keeps it live.
 *
 * Shared by the task board and the task list inside Thread analysis: both show
 * the same tasks, and a second copy of the fetch/gate/subscribe logic would
 * drift. `cwd` is the resolved project scope (null for chat threads); `active`
 * is false while the containing view is hidden, which parks the subscription.
 */
export function useProjectTaskSnapshot({
  cwd,
  threadId = null,
  isRootThread = true,
  active,
}: {
  cwd: string | null;
  /** Thread whose tasks are shown; the snapshot is filtered to its own tasks. */
  threadId?: string | null;
  /** True when this thread is the project root thread (agentPath === project). */
  isRootThread?: boolean;
  active: boolean;
}): {
  state: ProjectTaskBoardState;
  syncError: string | null;
  refresh: () => Promise<void>;
} {
  const [state, setState] = useState<ProjectTaskBoardState>({
    status: "loading",
  });
  const [syncError, setSyncError] = useState<string | null>(null);
  // Guards the refresh trigger against re-render storms (see the gate's docs).
  const refreshGateRef = useRef(createProjectTaskRefreshGate());
  // Tracks which project the current `state` belongs to, so switching projects
  // resets instead of briefly showing the previous project's tasks.
  const loadedProjectRef = useRef<string | null>(null);
  // The cwd currently in view, readable from an async callback after await.
  const currentCwdRef = useRef<string | null>(cwd);
  // Sync after commit, not during render: a discarded render must not leave a
  // stale "current" cwd that would let an old response through.
  useLayoutEffect(() => {
    currentCwdRef.current = cwd;
  }, [cwd]);

  // `useI18n` returns a fresh `t` on every render, so it must not appear in a
  // dependency array or refresh would loop. Read the translator inside the
  // callback instead; the language change is handled by the effect below.
  const refresh = useCallback(async () => {
    const requestCwd = cwd;
    if (!requestCwd) {
      return;
    }
    const client = getProjectTaskClient();
    if (!client) {
      return;
    }
    try {
      const result = (await client.snapshot({ cwd: requestCwd })) as Parameters<
        typeof projectTaskBoardStateFromSnapshot
      >[0];
      // Drop a response that arrived after the user switched projects: the
      // state has been reset, so the per-project version cannot catch this.
      if (!isProjectTaskSnapshotCurrent(requestCwd, currentCwdRef.current)) {
        return;
      }
      setState((previous) => projectTaskBoardStateFromSnapshot(result, previous));
      if (result?.ok === true) {
        setSyncError(null);
      } else {
        setSyncError(
          result?.error?.message ?? projectTasksText()("syncFailed"),
        );
      }
    } catch (error) {
      if (!isProjectTaskSnapshotCurrent(requestCwd, currentCwdRef.current)) {
        return;
      }
      setSyncError(
        error instanceof Error ? error.message : projectTasksText()("syncFailed"),
      );
    }
  }, [cwd]);

  // Refresh when the view becomes active or the project changes. The gate
  // makes this idempotent per (active, cwd) so a re-render (including a new
  // translator identity) cannot start an IPC loop.
  // Layout effect, not passive: resetting before paint avoids one frame of the
  // previous project's tasks when switching to a chat thread.
  useLayoutEffect(() => {
    // Local state reset is separate from fetching: when the thread has no
    // project (chat thread), clear the previous project's tasks unconditionally
    // and never call the gate/IPC.
    if (!cwd) {
      setSyncError(null);
      setState({ status: "loading" });
      loadedProjectRef.current = null;
      // Clear the gate too: otherwise returning to the same project would hit
      // the remembered key, skip the fetch, and leave the panel stuck on
      // "Loading" with no error affordance.
      refreshGateRef.current.invalidate();
      return;
    }
    if (loadedProjectRef.current !== null && loadedProjectRef.current !== cwd) {
      setSyncError(null);
      setState({ status: "loading" });
    }
    loadedProjectRef.current = cwd;
    if (refreshGateRef.current.shouldRefresh(active, cwd)) {
      void refresh();
    }
  }, [active, cwd, refresh]);

  // Live updates: the Host broadcasts after any task mutation, so a model
  // status/progress/decision write becomes visible without leaving the view.
  useEffect(() => {
    if (!active) {
      return;
    }
    const api = (
      window as unknown as {
        codexDesktop?: {
          subscribeProjectTasksChanged?: (
            listener: (event: { projectPath?: string }) => void,
          ) => () => void;
        };
      }
    ).codexDesktop;
    if (!api?.subscribeProjectTasksChanged) {
      return;
    }
    return api.subscribeProjectTasksChanged((event) => {
      // Ignore other projects' changes; only this view's project is relevant.
      if (event?.projectPath && event.projectPath !== cwd) {
        return;
      }
      // A live update is an explicit reason to re-read even if inputs match.
      refreshGateRef.current.invalidate();
      void refresh();
    });
  }, [active, cwd, refresh]);

  // The snapshot is project-wide; each thread sees only the tasks it created
  // (plus, for the project root thread, pre-scope history). Derived on render
  // so switching between threads of the same project re-filters immediately.
  const filteredState = useMemo<ProjectTaskBoardState>(() => {
    if (state.status === "loading") {
      return state;
    }
    return {
      ...state,
      tasks: filterProjectTasksForThread(state.tasks, { threadId, isRootThread }),
    };
  }, [isRootThread, state, threadId]);

  return { state: filteredState, syncError, refresh };
}
