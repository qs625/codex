// Orchestrates one explicit cloud-instance rebuild.
//
// The control service answers `POST /api/instances/{id}/resume` either
// synchronously (legacy `running`) or asynchronously (202 `pending`). Pending
// resumes reuse the same single-instance poller as pending spawns, then reload
// the list and connect once the row is running.

import type {
  CloudAgentApi,
  CloudAgentFailure,
  CloudAgentInstance,
  CloudAgentRow,
} from "./cloudAgent";
import {
  pollPendingSpawnInstance,
  type PendingSpawnPollOptions,
} from "./cloudAgentSpawnPoll";

export type CloudResumeFlowResult =
  | { kind: "connected" }
  | { kind: "request_failed"; failure: CloudAgentFailure }
  | { kind: "resume_failed"; threadId: string; errorMessage: string }
  | { kind: "timeout"; threadId: string }
  | { kind: "poll_failed"; threadId: string; failure: CloudAgentFailure }
  | { kind: "connect_failed"; threadId: string; code: string };

export type CloudResumeFlowOptions = {
  api: Pick<CloudAgentApi, "resumeInstance" | "getInstance">;
  threadId: string;
  reloadRows: () => Promise<CloudAgentRow[] | null>;
  beforeConnect?: (threadId: string) => void;
  connect: (threadId: string) => Promise<{ ok: boolean; code?: string }>;
  pollOptions?: PendingSpawnPollOptions;
};

/// Runs the full resume handshake: request, optional pending poll, list
/// refresh, and connection. Returns typed facts so the shell can map them to
/// localized copy without duplicating the control-flow branches.
export async function resumeCloudThreadFlow({
  api,
  threadId,
  reloadRows,
  beforeConnect,
  connect,
  pollOptions,
}: CloudResumeFlowOptions): Promise<CloudResumeFlowResult> {
  const id = threadId.trim();
  if (!id) {
    return { kind: "resume_failed", threadId: id, errorMessage: "" };
  }

  let result;
  try {
    result = await api.resumeInstance(id);
  } catch {
    return {
      kind: "request_failed",
      failure: { ok: false, code: "resume_failed", message: "" },
    };
  }
  if (!result.ok) {
    return { kind: "request_failed", failure: result };
  }

  let polled: CloudAgentInstance | null = null;
  if (result.data.status === "pending") {
    const poll = await pollPendingSpawnInstance(api, id, pollOptions);
    if (poll.kind === "timeout") {
      return { kind: "timeout", threadId: id };
    }
    if (poll.kind === "cancelled") {
      return { kind: "resume_failed", threadId: id, errorMessage: "" };
    }
    if (poll.kind === "error") {
      return { kind: "poll_failed", threadId: id, failure: poll.failure };
    }
    polled = poll.instance;
  }

  const freshRows = await reloadRows();
  const freshRow = freshRows?.find((row) => row.threadId === id) ?? null;
  const status = polled?.status ?? result.data.status;
  const resumedRunning =
    status === "running" || freshRow?.status === "running";
  if (!resumedRunning) {
    return {
      kind: "resume_failed",
      threadId: id,
      errorMessage: polled?.errorMessage || freshRow?.errorMessage || "",
    };
  }

  beforeConnect?.(id);
  const outcome = await connect(id);
  if (!outcome.ok) {
    return {
      kind: "connect_failed",
      threadId: id,
      code: outcome.code ?? "connect_failed",
    };
  }
  return { kind: "connected" };
}
