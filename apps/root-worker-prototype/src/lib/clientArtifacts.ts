import type {
  ClientArtifact,
  ClientArtifactEvent,
  ConversationEntry,
} from "../types";

/**
 * Renderer-side store for artifacts produced by the client `publish_artifact`
 * dynamic tool.
 *
 * These are display-only: they are appended after the durable conversation
 * entries and never written to the rollout. A restart clears them, which is
 * the accepted trade-off for keeping artifact content out of conversation
 * history.
 */
export type ClientArtifactsByThread = Map<string, ClientArtifact[]>;

export function appendClientArtifact(
  store: ClientArtifactsByThread,
  event: ClientArtifactEvent,
): ClientArtifactsByThread {
  const threadId = event.threadId?.trim();
  if (!threadId || !event.artifact) {
    return store;
  }
  const next = new Map(store);
  const existing = next.get(threadId) ?? [];
  next.set(threadId, [...existing, event.artifact]);
  return next;
}

export function clientArtifactsForThread(
  store: ClientArtifactsByThread,
  threadId: string | null,
): ClientArtifact[] {
  if (!threadId) {
    return [];
  }
  return store.get(threadId) ?? [];
}

/**
 * Turn client artifacts into conversation entries. The entry id is derived
 * from the thread so repeated builds stay stable for virtualization.
 */
export function buildClientArtifactEntries(
  threadId: string | null,
  artifacts: ClientArtifact[],
): ConversationEntry[] {
  if (!threadId || artifacts.length === 0) {
    return [];
  }
  return artifacts.map((artifact, index) => ({
    id: `client-artifact:${threadId}:${index}`,
    kind: "artifact" as const,
    author: "Codex",
    role: "agent" as const,
    text: summarizeClientArtifact(artifact),
    timestamp: "",
    attachments: [],
    artifact: {
      title: artifact.title,
      source: artifact.source,
      mimeType: artifact.mimeType,
      content: artifact.content,
      ...(artifact.truncated ? { truncated: true } : {}),
    },
  }));
}

function summarizeClientArtifact(artifact: ClientArtifact): string {
  const title = artifact.title.trim();
  const mimeType = artifact.mimeType;
  const source = artifact.source;
  const summary =
    source.type === "url"
      ? `${title} • ${mimeType} • ${source.url}`
      : `${title} • ${mimeType}`;
  return summary.length > 96 ? summary.slice(0, 96) : summary;
}
