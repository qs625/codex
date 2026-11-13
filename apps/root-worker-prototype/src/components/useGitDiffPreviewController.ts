import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { isChatCompatCwd } from "../lib/chatCompat";
import type { FilePanelView, FilePreview } from "../types";
import { UiError } from "../lib/shared";
import { filesText } from "../i18n/catalogs/files";
import { patchFileKind, recordedPatchHunks, type RecordedFileChange } from "../lib/recordedFileChange";
import type { PatchHunk } from "../lib/unifiedPatch";

type GitFileDiffSnapshot = Awaited<
  ReturnType<Window["codexDesktop"]["readGitFileDiff"]>
>;
type GitCommitFileDiffSnapshot = Awaited<
  ReturnType<Window["codexDesktop"]["readGitCommitFileDiff"]>
>;

export type GitDiffPreviewSnapshot =
  (GitFileDiffSnapshot | GitCommitFileDiffSnapshot) & {
    recordedPatch?: { threadId: string; itemId: string; index: number; path: string; hunks: PatchHunk[] };
  };

export type GitDiffPreviewState = {
  activate?: boolean;
  loading: boolean;
  diff: GitDiffPreviewSnapshot | null;
  error: string | UiError | null;
  targetId?: string | null;
  title?: string | null;
  subtitle?: string | null;
};

/** A recorded patch never calls Git or reads the current filesystem. */
export function recordedFileChangePreview(threadId: string, item: RecordedFileChange, index: number): GitDiffPreviewState | null {
  const file = item.changes[index];
  if (!threadId || !file || !["completed", "failed", "declined"].includes(item.status)) return null;
  const hunks = recordedPatchHunks(file);
  if (!hunks) return null;
  const path = file.move_path ?? file.path;
  const modeLabel = item.status === "completed" ? "Recorded patch · Completed" : item.status === "failed" ? "Recorded proposal · Failed" : "Proposed changes · Declined";
  return {
    activate: true,
    loading: false,
    error: null,
    targetId: `fileChange:${JSON.stringify([threadId, item.id])}`,
    title: `${path.split("/").at(-1)} · Patch`,
    subtitle: `${modeLabel} · ${path}`,
    diff: {
      available: false, binary: false, root: null, path,
      originalPath: file.move_path != null ? file.path : null,
      staged: false, status: patchFileKind(file), language: "diff",
      oldLabel: null, newLabel: null, oldContent: "", newContent: "",
      // Recorded previews display supplied hunks, never the Git text fallback.
      unifiedDiff: "", error: null, modeLabel,
      recordedPatch: { threadId, itemId: item.id, index, path: file.path, hunks },
    },
  };
}

type GitWorktreeChange = {
  originalPath?: string | null;
  path: string;
};

type GitCommitTarget = {
  hash: string;
};

type GitCommitFileTarget = {
  originalPath?: string | null;
  path: string;
  status: string;
};

type GitDiffPreviewConfiguration = {
  cwd: string | null;
  onPublish: (state: GitDiffPreviewState) => void;
  onRouteManagerPreview: () => void;
  previewIdentity: string | null;
  workspaceTabsEnabled: boolean;
};

export function filePreviewIdentity(
  preview: FilePreview | null,
  rootId: string | null,
) {
  if (!preview) {
    return null;
  }
  return [
    rootId ?? "",
    preview.path,
    preview.line ?? "",
    preview.column ?? "",
  ].join(":");
}

export function shouldClearGitDiffPreviewForFilePreviewChange({
  active,
  basePreviewKey,
  currentPreviewKey,
}: {
  active: boolean;
  basePreviewKey: string | null;
  currentPreviewKey: string | null;
}) {
  return active && currentPreviewKey !== basePreviewKey;
}

export function createGitDiffPreviewLifecycle({
  readGitCommitFileDiff,
  readGitFileDiff,
}: {
  readGitCommitFileDiff: Window["codexDesktop"]["readGitCommitFileDiff"];
  readGitFileDiff: Window["codexDesktop"]["readGitFileDiff"];
}) {
  let configuration: GitDiffPreviewConfiguration | null = null;
  let requestSequence = 0;
  const requestScopeByTarget = new Map<string, number>();
  let basePreviewKey: string | null = null;

  function configure(nextConfiguration: GitDiffPreviewConfiguration) {
    configuration = nextConfiguration;
  }

  function beginRequest(targetId: string, exclusive: boolean) {
    const scope = requestSequence + 1;
    requestSequence = scope;
    if (exclusive) {
      requestScopeByTarget.clear();
    }
    requestScopeByTarget.set(targetId, scope);
    return scope;
  }

  function isCurrentRequest(targetId: string, scope: number) {
    return requestScopeByTarget.get(targetId) === scope;
  }

  function clear() {
    if (!configuration) {
      return;
    }
    requestSequence += 1;
    if (!configuration.workspaceTabsEnabled) {
      requestScopeByTarget.clear();
    }
    basePreviewKey = null;
    configuration.onPublish({ loading: false, diff: null, error: null });
  }

  function invalidatePreview(
    active: boolean,
    currentPreviewIdentity: string | null,
  ) {
    if (
      shouldClearGitDiffPreviewForFilePreviewChange({
        active,
        basePreviewKey,
        currentPreviewKey: currentPreviewIdentity,
      })
    ) {
      clear();
    }
  }

  async function openWorktreeDiff(
    change: GitWorktreeChange,
    mode: "staged" | "unstaged",
  ) {
    const requestConfiguration = configuration;
    if (
      !requestConfiguration?.cwd ||
      isChatCompatCwd(requestConfiguration.cwd)
    ) {
      return;
    }
    const { cwd, onPublish, onRouteManagerPreview, workspaceTabsEnabled } =
      requestConfiguration;
    const targetId = `worktree:${cwd}:${mode}:${change.originalPath ?? ""}:${change.path}`;
    const title = change.path.split("/").filter(Boolean).at(-1) ?? change.path;
    const subtitle = `${mode} diff · ${change.path}`;
    const scope = beginRequest(targetId, !workspaceTabsEnabled);
    basePreviewKey = requestConfiguration.previewIdentity;
    onPublish({
      loading: true,
      diff: null,
      error: null,
      targetId,
      title,
      subtitle,
    });
    if (!workspaceTabsEnabled) {
      onRouteManagerPreview();
    }

    try {
      const diff = await readGitFileDiff(cwd, {
        path: change.path,
        originalPath: change.originalPath,
        staged: mode === "staged",
      });
      if (isCurrentRequest(targetId, scope)) {
        onPublish({
          loading: false,
          diff,
          error: diff.error,
          targetId,
          title,
          subtitle,
        });
      }
    } catch (error) {
      if (isCurrentRequest(targetId, scope)) {
        onPublish({
          loading: false,
          diff: null,
          error:
            error instanceof Error ? error.message : typeof error === "string" ? error
              : new UiError("Failed to read Git diff.", () => filesText()("gitDiffFailed")),
          targetId,
          title,
          subtitle,
        });
      }
    }
  }

  async function openCommitFileDiff(
    commit: GitCommitTarget,
    file: GitCommitFileTarget,
  ) {
    const requestConfiguration = configuration;
    if (
      !requestConfiguration?.cwd ||
      isChatCompatCwd(requestConfiguration.cwd)
    ) {
      return;
    }
    const { cwd, onPublish, onRouteManagerPreview, workspaceTabsEnabled } =
      requestConfiguration;
    const targetId = `commit:${cwd}:${commit.hash}:${file.originalPath ?? ""}:${file.path}`;
    const fileName = file.path.split("/").filter(Boolean).at(-1) ?? file.path;
    const shortHash = commit.hash.slice(0, 7);
    const title = `${fileName} diff`;
    const subtitle = `${shortHash} · ${file.path}`;
    const scope = beginRequest(targetId, !workspaceTabsEnabled);
    basePreviewKey = requestConfiguration.previewIdentity;
    onPublish({
      loading: true,
      diff: null,
      error: null,
      targetId,
      title,
      subtitle,
    });
    if (!workspaceTabsEnabled) {
      onRouteManagerPreview();
    }

    try {
      const diff = await readGitCommitFileDiff(cwd, {
        hash: commit.hash,
        path: file.path,
        originalPath: file.originalPath,
        status: file.status,
      });
      if (isCurrentRequest(targetId, scope)) {
        onPublish({
          loading: false,
          diff,
          error: diff.error,
          targetId,
          title,
          subtitle,
        });
      }
    } catch (error) {
      if (isCurrentRequest(targetId, scope)) {
        onPublish({
          loading: false,
          diff: null,
          error:
            error instanceof Error ? error.message : typeof error === "string" ? error
              : new UiError("Failed to read Git commit diff.", () => filesText()("commitDiffFailed")),
          targetId,
          title,
          subtitle,
        });
      }
    }
  }

  function dispose() {
    requestSequence += 1;
    requestScopeByTarget.clear();
    basePreviewKey = null;
  }

  return {
    clear,
    configure,
    dispose,
    invalidatePreview,
    openCommitFileDiff,
    openWorktreeDiff,
  };
}

export function useGitDiffPreviewController({
  cwd,
  onGitDiffPreviewChange,
  onOpenWorkspaceFiles,
  onSetActiveView,
  onSetFilePanelView,
  preview,
  previewRootId,
  workspaceTabsEnabled,
}: {
  cwd: string | null;
  onGitDiffPreviewChange?: (state: GitDiffPreviewState) => void;
  onOpenWorkspaceFiles?: () => void;
  onSetActiveView: (value: "preview") => void;
  onSetFilePanelView: (value: "preview") => void;
  preview: FilePreview | null;
  previewRootId: string | null;
  workspaceTabsEnabled: boolean;
}) {
  const [gitDiffPreview, setGitDiffPreview] = useState<GitDiffPreviewState>({
    loading: false,
    diff: null,
    error: null,
  });
  const lifecycleRef = useRef<ReturnType<
    typeof createGitDiffPreviewLifecycle
  > | null>(null);
  if (!lifecycleRef.current) {
    lifecycleRef.current = createGitDiffPreviewLifecycle({
      readGitCommitFileDiff: window.codexDesktop.readGitCommitFileDiff,
      readGitFileDiff: window.codexDesktop.readGitFileDiff,
    });
  }
  const lifecycle = lifecycleRef.current;
  const currentPreviewIdentity = filePreviewIdentity(preview, previewRootId);

  useLayoutEffect(() => {
    lifecycle.configure({
      cwd,
      onPublish: (state) => {
        setGitDiffPreview(state);
        onGitDiffPreviewChange?.(state);
      },
      onRouteManagerPreview: () => {
        onSetFilePanelView("preview");
        onSetActiveView("preview");
        onOpenWorkspaceFiles?.();
      },
      previewIdentity: currentPreviewIdentity,
      workspaceTabsEnabled,
    });
  }, [
    currentPreviewIdentity,
    cwd,
    lifecycle,
    onGitDiffPreviewChange,
    onOpenWorkspaceFiles,
    onSetActiveView,
    onSetFilePanelView,
    workspaceTabsEnabled,
  ]);

  useEffect(() => {
    lifecycle.invalidatePreview(
      gitDiffPreview.loading ||
        Boolean(gitDiffPreview.diff) ||
        Boolean(gitDiffPreview.error),
      currentPreviewIdentity,
    );
  }, [
    currentPreviewIdentity,
    gitDiffPreview.diff,
    gitDiffPreview.error,
    gitDiffPreview.loading,
    lifecycle,
  ]);

  useLayoutEffect(() => () => lifecycle.dispose(), [lifecycle]);

  const fileSourcePanelView: FilePanelView =
    !workspaceTabsEnabled &&
    (gitDiffPreview.loading || gitDiffPreview.diff || gitDiffPreview.error)
      ? "preview"
      : "tree";

  return {
    clearGitDiffPreview: lifecycle.clear,
    fileSourcePanelView,
    gitDiffPreview,
    openGitCommitFileDiff: lifecycle.openCommitFileDiff,
    openGitFileDiff: lifecycle.openWorktreeDiff,
  };
}
