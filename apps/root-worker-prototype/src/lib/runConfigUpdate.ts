import type { RunConfigSelection } from "./runConfig";
import type { ThreadRunConfigSelection } from "./sendMessagePayload";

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

export async function applyRunConfigUpdate({
  persist,
  selection,
  setOverride,
  setThreadSelection,
}: {
  persist: (selection: RunConfigSelection) => Promise<void>;
  selection: RunConfigSelection;
  setOverride: (selection: RunConfigSelection | undefined) => void;
  setThreadSelection: (selection: ThreadRunConfigSelection) => void;
}) {
  await persist(selection);
  setOverride(selection);
  setThreadSelection(selection);
}
