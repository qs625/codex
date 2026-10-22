import type { ComposerDraft } from "./composerDraft";
import type { RunConfigSelection } from "./runConfig";
import type { Thread } from "../types";

export type RunConfigOverride = RunConfigSelection;
export type ThreadRunConfigSelection = {
  model: string | null;
  modelProvider: string | null;
  reasoningEffort: string | null;
  serviceTier?: string | null;
};

export function applyRunConfigSelectionToThread(
  thread: Thread,
  selection: ThreadRunConfigSelection,
): Thread {
  const nextThread = {
    ...thread,
    model: selection.model,
    modelProvider: selection.modelProvider,
    reasoningEffort: selection.reasoningEffort,
  };
  if (Object.hasOwn(selection, "serviceTier")) {
    nextThread.serviceTier = selection.serviceTier ?? null;
  } else {
    delete nextThread.serviceTier;
  }
  return nextThread;
}

export function applyRunConfigOverride(
  thread: Thread | null,
  override: RunConfigOverride | null,
) {
  if (!thread || !override) {
    return thread;
  }
  return applyRunConfigSelectionToThread(thread, override);
}

export function buildSendMessagePayload({
  draft,
  thread,
  threadId,
}: {
  draft: ComposerDraft;
  thread: Thread | null;
  threadId: string;
}) {
  return {
    threadId,
    model: thread?.model ?? null,
    modelProvider: thread?.modelProvider ?? null,
    effort: thread?.reasoningEffort ?? null,
    ...(thread && Object.hasOwn(thread, "serviceTier")
      ? { serviceTier: thread.serviceTier ?? null }
      : {}),
    text: draft.text.trim(),
    skills: draft.skills,
    images: draft.images.map(({ name, mimeType, bytes }) => ({
      name,
      mimeType,
      bytes,
    })),
    ...(draft.browserAnnotations?.length
      ? { browserAnnotations: draft.browserAnnotations }
      : {}),
  };
}
