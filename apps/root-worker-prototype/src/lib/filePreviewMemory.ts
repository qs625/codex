import type { FilePanelView, FilePreview, RightPanelView } from "../types";

export type FilePreviewMemoryByRootId = Record<string, FilePreview>;

export function rememberProjectFilePreview(
  memory: FilePreviewMemoryByRootId,
  rootId: string | null,
  preview: FilePreview,
): FilePreviewMemoryByRootId {
  if (!rootId) {
    return memory;
  }
  return {
    ...memory,
    [rootId]: preview,
  };
}

export function getProjectFilePreview(
  memory: FilePreviewMemoryByRootId,
  rootId: string | null,
) {
  return rootId ? (memory[rootId] ?? null) : null;
}

export function shouldRestoreProjectFilePreview(
  rightPanelView: RightPanelView,
  filePanelView: FilePanelView,
) {
  return rightPanelView === "preview" && filePanelView === "preview";
}

/// Guards the preview restore effect. A failed load reports its error and then
/// clears `loading`; reacting to that change would repaint a stale remembered
/// preview over the failure and drop the message. The root-change reset clears
/// the error first, so the new root's remembered preview still comes back.
export function canRestoreProjectFilePreview({
  restoreActive,
  loading,
  error,
}: {
  restoreActive: boolean;
  loading: boolean;
  error: string | null;
}) {
  return restoreActive && !loading && error === null;
}
