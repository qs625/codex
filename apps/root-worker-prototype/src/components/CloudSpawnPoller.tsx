// Invisible poller for one asynchronously created cloud instance.
//
// Mounting starts polling GET /api/instances/{id} until the row leaves
// `pending` (or the budget runs out); unmounting cancels the loop. It renders
// nothing, so the shell can keep polling after the wizard or console closes.

import { useEffect, useRef } from "react";

import type { CloudAgentApi } from "../lib/cloudAgent";
import { pollPendingSpawnInstance } from "../lib/cloudAgentSpawnPoll";

export function CloudSpawnPoller({
  api,
  threadId,
  onDone,
}: {
  api: CloudAgentApi;
  threadId: string;
  /// Called once when polling ends (settled, timed out, or failed) so the
  /// shell can drop the id and reload the list. Not called on unmount.
  onDone: (threadId: string) => void;
}) {
  const onDoneRef = useRef(onDone);
  onDoneRef.current = onDone;
  useEffect(() => {
    const controller = new AbortController();
    void pollPendingSpawnInstance(api, threadId, {
      signal: controller.signal,
    }).then((result) => {
      if (result.kind === "cancelled") {
        return;
      }
      onDoneRef.current(threadId);
    });
    return () => controller.abort();
  }, [api, threadId]);
  return null;
}
