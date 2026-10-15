import type { RunConfigSelection } from "./runConfig";
import type { ThreadRunConfigSelection } from "./sendMessagePayload";
import type { Thread } from "../types";

export class RunConfigUpdateGate {
  private readonly pendingThreadIds = new Set<string>();

  isPending(threadId: string) {
    return this.pendingThreadIds.has(threadId);
  }

  async run(threadId: string, operation: () => Promise<void>) {
    if (this.pendingThreadIds.has(threadId)) {
      return false;
    }
    this.pendingThreadIds.add(threadId);
    try {
      await operation();
      return true;
    } finally {
      this.pendingThreadIds.delete(threadId);
    }
  }
}

export function snapshotThreadRunConfig(
  thread: Thread,
): ThreadRunConfigSelection {
  return {
    model: thread.model,
    modelProvider: thread.modelProvider,
    reasoningEffort: thread.reasoningEffort,
    ...(Object.hasOwn(thread, "serviceTier")
      ? { serviceTier: thread.serviceTier ?? null }
      : {}),
  };
}

export async function applyRunConfigUpdate({
  persist,
  previousOverride,
  previousThreadSelection,
  selection,
  setOverride,
  setThreadSelection,
}: {
  persist: (selection: RunConfigSelection) => Promise<void>;
  previousOverride: RunConfigSelection | undefined;
  previousThreadSelection: ThreadRunConfigSelection | null;
  selection: RunConfigSelection;
  setOverride: (selection: RunConfigSelection | undefined) => void;
  setThreadSelection: (selection: ThreadRunConfigSelection) => void;
}) {
  setOverride(selection);
  setThreadSelection(selection);
  try {
    await persist(selection);
  } catch (error) {
    if (previousThreadSelection) {
      setThreadSelection(previousThreadSelection);
    }
    setOverride(previousOverride);
    throw error;
  }
}
