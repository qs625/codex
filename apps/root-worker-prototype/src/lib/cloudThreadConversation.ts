// Helpers for bringing a cloud thread into the shared conversation flow.
//
// The renderer keeps one `threads` array for every conversation (local and
// cloud). Cloud threads must not leak into the local sidebar tree, so the tree
// is built from a filtered copy while the shared conversation panel, composer,
// notifications and approvals all keep working by thread id.

import { normalizeThreadSnapshot } from "./thread";
import type { Thread } from "../types";

/// Builds the minimal Thread used to register a cloud conversation before its
/// authoritative `thread/read` snapshot arrives. It never fabricates turns or
/// a status; it only carries identity so the workspace tab can open.
export function buildCloudThreadPlaceholder({
  threadId,
  name,
  now = Date.now(),
}: {
  threadId: string;
  name: string | null;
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
    agentPath: null,
    agentParentThreadId: null,
    gitInfo: null,
    name: name ?? null,
    skills: [],
    turns: [],
  });
}
