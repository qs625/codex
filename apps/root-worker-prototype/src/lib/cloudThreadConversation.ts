// Helpers for bringing a cloud thread into the shared conversation flow.
//
// The renderer keeps one `threads` array for every conversation (local and
// cloud). Cloud threads must not leak into the local sidebar tree, so the tree
// is built from a filtered copy while the shared conversation panel, composer,
// notifications and approvals all keep working by thread id.

import { normalizeThreadSnapshot } from "./thread";
import type { Thread } from "../types";

/// The `thread/read` response from the main process is `{ thread, ... }`.
/// Cloud reads may also arrive wrapped as `{ data: { thread } }` or as a bare
/// thread; accept every shape so the conversation never blanks on a transport
/// shape difference.
export function extractThreadFromReadPayload(payload: unknown): Thread | null {
  const value = payload as
    | { thread?: Thread | null; data?: unknown }
    | Thread
    | null
    | undefined;
  if (!value || typeof value !== "object") {
    return null;
  }
  const direct = (value as { thread?: Thread | null }).thread;
  if (direct && typeof direct === "object" && typeof direct.id === "string") {
    return direct;
  }
  const data = (value as { data?: unknown }).data;
  if (data && typeof data === "object") {
    return extractThreadFromReadPayload(data);
  }
  if (typeof (value as Thread).id === "string") {
    return value as Thread;
  }
  return null;
}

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

/// True when a thread belongs to a cloud instance. Used by the sidebar filter
/// and by components that should not treat the cloud cwd as a local project.
export function isCloudThread(
  thread: Pick<Thread, "id" | "source"> | null | undefined,
  cloudThreadIds?: ReadonlySet<string>,
): boolean {
  if (!thread) {
    return false;
  }
  if (cloudThreadIds?.has(thread.id)) {
    return true;
  }
  const source = thread.source as unknown;
  return (
    typeof source === "object" &&
    source !== null &&
    "custom" in source &&
    (source as { custom?: string }).custom === "cloud"
  );
}
