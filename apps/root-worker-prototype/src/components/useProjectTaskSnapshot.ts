import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { projectTasksText } from "../i18n/catalogs/projectTasks";
import {
  cloudProjectTaskCreateResult,
  cloudProjectTaskSnapshotResult,
} from "../lib/cloudProjectTasks";
import {
  createProjectTaskRefreshGate,
  filterProjectTasksForThread,
  isProjectTaskSnapshotCurrent,
  projectTaskBoardStateFromSnapshot,
  type ProjectTaskBoardState,
} from "../lib/projectTaskBoard";
import type { ProjectTaskSnapshotResult } from "../types";

export type ProjectTaskClient = {
  snapshot: (payload: {
    cwd: string;
    threadId?: string | null;
  }) => Promise<unknown>;
  create: (payload: {
    cwd: string;
    title: string;
    description: string;
    idempotencyKey: string;
    threadId?: string | null;
    agentPath?: string | null;
  }) => Promise<unknown>;
};

type CloudProjectTaskApi = {
  projectTasksSnapshot?: (threadId: string) => Promise<unknown>;
  projectTasksCreate?: (
    threadId: string,
    payload: {
      title: string;
      description: string;
      idempotencyKey: string;
    },
  ) => Promise<unknown>;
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

/// Cloud threads read and write their project board through the control service
/// (`/api/instances/{id}/project-tasks`). The IPC/web bridge returns the same
/// typed envelope shape as the local store, so this adapter maps it to the
/// local snapshot/create result shapes the board already consumes.
export function getCloudProjectTaskClient(): ProjectTaskClient | null {
  const api = (window as unknown as { codexDesktop?: CloudProjectTaskApi })
    .codexDesktop;
  if (
    !api ||
    typeof api.projectTasksSnapshot !== "function" ||
    typeof api.projectTasksCreate !== "function"
  ) {
    return null;
  }
  const snapshot = api.projectTasksSnapshot.bind(api);
  const create = api.projectTasksCreate.bind(api);
  return {
    snapshot: async ({ threadId }) =>
      cloudProjectTaskSnapshotResult(await snapshot(threadId ?? "")),
    create: async (payload) =>
      cloudProjectTaskCreateResult(await create(payload.threadId ?? "", payload)),
  };
}

/// Picks the task-board transport for the selected thread: cloud threads talk
/// to the control service, local threads keep the local IPC store.
export function resolveProjectTaskClient(cloud: boolean): ProjectTaskClient | null {
  return cloud ? getCloudProjectTaskClient() : getProjectTaskClient();
}

/**
 * Reads a project's task snapshot and keeps it live.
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
  cloud = false,
}: {
  cwd: string | null;
  /** Thread whose tasks are shown; the snapshot is filtered to its own tasks. */
  threadId?: string | null;
  /** True when this thread is the project root thread (agentPath === project). */
  isRootThread?: boolean;
  active: boolean;
  /** True for cloud threads: the snapshot comes from the control service. */
  cloud?: boolean;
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
  // Cloud snapshots are per-thread (the control service filters them to the
  // calling instance), so the scope key includes the thread id; local
  // snapshots are project-wide and keyed by cwd alone.
  const scopeKey = cloud && threadId ? `${cwd}|${threadId}` : cwd;
  // Tracks which project the current `state` belongs to, so switching projects
  // resets instead of briefly showing the previous project's tasks.
  const loadedProjectRef = useRef<string | null>(null);
  // The cwd currently in view, readable from an async callback after await.
  const currentCwdRef = useRef<string | null>(scopeKey);
  // Sync after commit, not during render: a discarded render must not leave a
  // stale "current" cwd that would let an old response through.
  useLayoutEffect(() => {
    currentCwdRef.current = scopeKey;
  }, [scopeKey]);

  // `useI18n` returns a fresh `t` on every render, so it must not appear in a
  // dependency array or refresh would loop. Read the translator inside the
  // callback instead; the language change is handled by the effect below.
  const refresh = useCallback(async () => {
    const requestCwd = scopeKey;
    if (!cwd || !requestCwd) {
      return;
    }
    const client = resolveProjectTaskClient(cloud);
    if (!client) {
      return;
    }
    try {
      const result = (await client.snapshot({
        cwd,
        threadId,
      })) as ProjectTaskSnapshotResult;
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
  }, [cloud, cwd, scopeKey, threadId]);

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
    if (loadedProjectRef.current !== null && loadedProjectRef.current !== scopeKey) {
      setSyncError(null);
      setState({ status: "loading" });
    }
    loadedProjectRef.current = scopeKey;
    if (refreshGateRef.current.shouldRefresh(active, scopeKey)) {
      void refresh();
    }
  }, [active, cwd, refresh, scopeKey]);

  // Live updates: the Host broadcasts after any task mutation, so a model
  // status/progress/decision write becomes visible without leaving the view.
  // Cloud boards have no local broadcast; the view re-reads on activation.
  useEffect(() => {
    if (!active || cloud) {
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
  }, [active, cloud, cwd, refresh]);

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
