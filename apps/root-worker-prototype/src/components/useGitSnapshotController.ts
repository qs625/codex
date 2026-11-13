import { useLayoutEffect, useState } from "react";

import { isChatCompatCwd } from "../lib/chatCompat";
import type {
  GitChange,
  GitGraphCommit,
  GitGraphItem,
  GitSnapshot,
} from "../lib/gitPanelView";

export type {
  GitChange,
  GitGraphCommit,
  GitGraphItem,
  GitSnapshot,
} from "../lib/gitPanelView";

export type GitCommitFilesSnapshot = Awaited<
  ReturnType<Window["codexDesktop"]["readGitCommitFiles"]>
>;
export type GitCommitFile = GitCommitFilesSnapshot["files"][number];

export type GitSnapshotControllerState = {
  snapshot: GitSnapshot | null;
  loading: boolean;
  refreshToken: number;
  selectedGraphRef: string | null;
  selectedCommitHash: string | null;
  commitFilesByHash: Record<string, GitCommitFilesSnapshot | undefined>;
  commitFilesLoadingByHash: Record<string, boolean>;
};

export const INITIAL_GIT_SNAPSHOT_CONTROLLER_STATE: GitSnapshotControllerState =
  {
    snapshot: null,
    loading: false,
    refreshToken: 0,
    selectedGraphRef: null,
    selectedCommitHash: null,
    commitFilesByHash: {},
    commitFilesLoadingByHash: {},
  };

type GitSnapshotLifecycleConfiguration = {
  onPublish: (state: GitSnapshotControllerState) => void;
};

function unavailableGitSnapshot(error: unknown): GitSnapshot {
  return {
    available: false,
    root: null,
    treeRoot: null,
    branch: null,
    selectedRef: null,
    refs: [],
    graph: [],
    changes: [],
    error:
      error instanceof Error ? error.message : typeof error === "string" ? error : null,
  };
}

function unavailableCommitFiles(error: unknown): GitCommitFilesSnapshot {
  return {
    available: false,
    files: [],
    error:
      error instanceof Error ? error.message : typeof error === "string" ? error : null,
  };
}

export function createGitSnapshotLifecycle({
  readGitCommitFiles,
  readGitSnapshot,
}: {
  readGitCommitFiles: Window["codexDesktop"]["readGitCommitFiles"];
  readGitSnapshot: Window["codexDesktop"]["readGitSnapshot"];
}) {
  let configuration: GitSnapshotLifecycleConfiguration | null = null;
  let state = INITIAL_GIT_SNAPSHOT_CONTROLLER_STATE;
  let lastCwd: string | null = null;
  let requestScope = 0;

  function configure(nextConfiguration: GitSnapshotLifecycleConfiguration) {
    configuration = nextConfiguration;
  }

  function publish(
    update:
      | Partial<GitSnapshotControllerState>
      | ((
          current: GitSnapshotControllerState,
        ) => Partial<GitSnapshotControllerState>),
  ) {
    const patch = typeof update === "function" ? update(state) : update;
    state = { ...state, ...patch };
    configuration?.onPublish(state);
  }

  function fenceRequests() {
    requestScope += 1;
  }

  function selectGraphRef(ref: string | null) {
    publish({ selectedGraphRef: ref });
  }

  function refresh() {
    publish((current) => ({ refreshToken: current.refreshToken + 1 }));
  }

  function synchronizeIdentity(
    cwd: string | null,
    selectedGraphRef: string | null,
  ) {
    if (lastCwd !== cwd) {
      lastCwd = cwd;
      if (selectedGraphRef) {
        publish({
          snapshot: null,
          selectedCommitHash: null,
          commitFilesByHash: {},
          commitFilesLoadingByHash: {},
          selectedGraphRef: null,
        });
        return;
      }
    }

    const scope = requestScope;
    publish({
      snapshot: null,
      selectedCommitHash: null,
      commitFilesByHash: {},
      commitFilesLoadingByHash: {},
    });

    if (!cwd || isChatCompatCwd(cwd)) {
      publish({ loading: false });
      return;
    }

    publish({ loading: true });
    readGitSnapshot(
      cwd,
      selectedGraphRef ? { ref: selectedGraphRef } : undefined,
    )
      .then((snapshot) => {
        if (requestScope !== scope) {
          return;
        }
        publish({
          snapshot,
          selectedGraphRef:
            selectedGraphRef && !snapshot.selectedRef
              ? null
              : state.selectedGraphRef,
        });
      })
      .catch((error) => {
        if (requestScope === scope) {
          publish({ snapshot: unavailableGitSnapshot(error) });
        }
      })
      .finally(() => {
        if (requestScope === scope) {
          publish({ loading: false });
        }
      });
  }

  function loadCommitFiles(cwd: string | null, hash: string) {
    if (
      !cwd ||
      isChatCompatCwd(cwd) ||
      state.commitFilesByHash[hash] ||
      state.commitFilesLoadingByHash[hash]
    ) {
      return;
    }

    const scope = requestScope;
    publish((current) => ({
      commitFilesLoadingByHash: {
        ...current.commitFilesLoadingByHash,
        [hash]: true,
      },
    }));
    readGitCommitFiles(cwd, hash)
      .then((filesSnapshot) => {
        if (requestScope === scope) {
          publish((current) => ({
            commitFilesByHash: {
              ...current.commitFilesByHash,
              [hash]: filesSnapshot,
            },
          }));
        }
      })
      .catch((error) => {
        if (requestScope === scope) {
          publish((current) => ({
            commitFilesByHash: {
              ...current.commitFilesByHash,
              [hash]: unavailableCommitFiles(error),
            },
          }));
        }
      })
      .finally(() => {
        if (requestScope === scope) {
          publish((current) => ({
            commitFilesLoadingByHash: {
              ...current.commitFilesLoadingByHash,
              [hash]: false,
            },
          }));
        }
      });
  }

  function toggleSelectedCommit(cwd: string | null, commit: GitGraphCommit) {
    if (state.selectedCommitHash === commit.hash) {
      publish({ selectedCommitHash: null });
      return;
    }
    loadCommitFiles(cwd, commit.hash);
    publish({ selectedCommitHash: commit.hash });
  }

  return {
    configure,
    fenceRequests,
    refresh,
    selectGraphRef,
    synchronizeIdentity,
    toggleSelectedCommit,
  };
}

export function useGitSnapshotController({ cwd }: { cwd: string | null }) {
  const [state, setState] = useState(INITIAL_GIT_SNAPSHOT_CONTROLLER_STATE);
  const [lifecycle] = useState(() =>
    createGitSnapshotLifecycle({
      readGitCommitFiles: (...args) =>
        window.codexDesktop.readGitCommitFiles(...args),
      readGitSnapshot: (...args) =>
        window.codexDesktop.readGitSnapshot(...args),
    }),
  );

  useLayoutEffect(() => {
    lifecycle.configure({ onPublish: setState });
  }, [lifecycle]);

  useLayoutEffect(() => {
    lifecycle.fenceRequests();
    return lifecycle.fenceRequests;
  }, [cwd, lifecycle, state.refreshToken, state.selectedGraphRef]);

  // Clear the previous repository's snapshot before the rail can paint its badge.
  useLayoutEffect(() => {
    lifecycle.synchronizeIdentity(cwd, state.selectedGraphRef);
  }, [cwd, lifecycle, state.refreshToken, state.selectedGraphRef]);

  return {
    ...state,
    hasProjectCwd: Boolean(cwd && !isChatCompatCwd(cwd)),
    refresh: lifecycle.refresh,
    setSelectedGraphRef: lifecycle.selectGraphRef,
    toggleSelectedCommit: (commit: GitGraphCommit) =>
      lifecycle.toggleSelectedCommit(cwd, commit),
  };
}
