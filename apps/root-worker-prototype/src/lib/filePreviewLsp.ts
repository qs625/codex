import type { FilePreview } from "../types";

type FilePreviewLsp = FilePreview["lsp"];
type LspPhase = FilePreviewLsp["lspStatus"]["phase"];

const TERMINAL_LSP_PHASES: ReadonlySet<LspPhase> = new Set([
  "ready",
  "plain",
  "unavailable",
  "error",
]);

/// Only keep polling while the server is still starting or indexing. Once the
/// phase reaches a terminal state (or LSP is disabled / has no workspace) the
/// status cannot change on its own, so polling would just burn IPC and React
/// renders once per second.
export function shouldPollLspStatus(
  lsp: Pick<FilePreviewLsp, "enabled" | "workspaceRoot" | "lspStatus"> | null | undefined,
): boolean {
  if (!lsp || !lsp.workspaceRoot || !lsp.enabled) {
    return false;
  }
  return !TERMINAL_LSP_PHASES.has(lsp.lspStatus.phase);
}

export type FilePreviewLspStatus = {
  enabled: boolean;
  lspStatus: FilePreviewLsp["lspStatus"];
  reason: string | null;
  workspaceRoot: string | null;
};

/// Merge a polled status into the current preview, returning the same preview
/// object when nothing changed so React can bail out of the re-render.
export function applyLspStatusToPreview(
  current: FilePreview,
  status: FilePreviewLspStatus,
): FilePreview {
  const lsp = current.lsp;
  if (
    lsp.enabled === status.enabled &&
    lsp.reason === status.reason &&
    lsp.workspaceRoot === status.workspaceRoot &&
    lsp.lspStatus.phase === status.lspStatus.phase &&
    lsp.lspStatus.detail === status.lspStatus.detail
  ) {
    return current;
  }
  return {
    ...current,
    lsp: {
      ...lsp,
      enabled: status.enabled,
      lspStatus: status.lspStatus,
      reason: status.reason,
      workspaceRoot: status.workspaceRoot,
    },
  };
}
