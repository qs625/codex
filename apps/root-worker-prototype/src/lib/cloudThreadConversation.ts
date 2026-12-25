// Helpers for bringing a cloud thread into the shared conversation flow.
//
// The renderer keeps one `threads` array for every conversation (local and
// cloud). Cloud threads must not leak into the local sidebar tree, so the tree
// is built from a filtered copy while the shared conversation panel, composer,
// notifications and approvals all keep working by thread id.

import { normalizeThreadSnapshot } from "./thread";
import type { Thread } from "../types";

/// Client agent path for a cloud instance row: the control-service canonical
/// task path (e.g. `/qs_bot`) when it is an absolute path, otherwise `null`
/// (callers keep the existing `/root` fallback). Never derive a path from the
/// instance name here — the control service owns the canonical hierarchy.
export function cloudRowAgentPath(
  row: { path?: string | null } | null | undefined,
): string | null {
  const raw = typeof row?.path === "string" ? row.path.trim() : "";
  return raw.length > 1 && raw.startsWith("/") ? raw : null;
}

/// Builds the minimal Thread used to register a cloud conversation before its
/// authoritative `thread/read` snapshot arrives. It never fabricates turns or
/// a status; it only carries identity so the workspace tab can open.
export function buildCloudThreadPlaceholder({
  threadId,
  name,
  agentPath = null,
  now = Date.now(),
}: {
  threadId: string;
  name: string | null;
  /** Canonical control-service path (e.g. `/qs_bot`); used as the client
   *  agent path so the composer addresses the real instance. */
  agentPath?: string | null;
  now?: number;
}): Thread {
  const createdAtSeconds = Math.floor(now / 1000);
  return normalizeThreadSnapshot({
    id: threadId,
    threadId,
    sessionId: `cloud-${threadId}`,
    runtimeSessionId: `cloud-${threadId}`,
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: null,
    model: null,
    reasoningEffort: null,
    serviceTier: null,
    createdAt: createdAtSeconds,
    updatedAt: createdAtSeconds,
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    path: null,
    cwd: "",
    cliVersion: "",
    source: { custom: "cloud" },
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    agentPath: agentPath ?? null,
    agentParentThreadId: null,
    gitInfo: null,
    name: name ?? null,
    skills: [],
    turns: [],
  });
}
