// Pure decision for what clicking a cloud row should do.
//
// Pending rows are addressed by a creation-time placeholder id; the user must
// be able to open them (to see the creating status) while the sandbox is still
// provisioning, and the connection starts only once the row is promoted to a
// running instance. Kept framework-free so the shell's click path and its
// tests share one decision table.

import type { CloudAgentRow } from "./cloudAgent";
import {
  isCloudThreadInactive,
  type CloudThreadConnectionStatus,
} from "./cloudThreadConnection";

export type CloudThreadOpenPlan = {
  /// Track the placeholder spawn id so its promotion to a real thread id is
  /// polled even when the row was created outside this window.
  trackPendingSpawn: boolean;
  /// Start connecting the sandbox app-server for this thread.
  connect: boolean;
};

export function findCloudRowByIdOrSpawnId(
  threadId: string,
  byId: ReadonlyMap<string, CloudAgentRow>,
  bySpawnId: ReadonlyMap<string, CloudAgentRow>,
): CloudAgentRow | null {
  if (!threadId) {
    return null;
  }
  return byId.get(threadId) ?? bySpawnId.get(threadId) ?? null;
}

export function resolveCloudThreadOpenPlan({
  row,
  loggedIn,
  connectionStatus,
  loaded,
}: {
  row: CloudAgentRow | null;
  loggedIn: boolean;
  connectionStatus?: CloudThreadConnectionStatus;
  loaded: boolean;
}): CloudThreadOpenPlan {
  if (row?.status === "pending") {
    // Provisioning: show the creating state and keep polling; never connect.
    return { trackPendingSpawn: true, connect: false };
  }
  if (!loggedIn) {
    return { trackPendingSpawn: false, connect: false };
  }
  if (isCloudThreadInactive(row)) {
    // Stopped/failed instance: read-only history, explicit rebuild only.
    return { trackPendingSpawn: false, connect: false };
  }
  if (connectionStatus === "connecting") {
    return { trackPendingSpawn: false, connect: false };
  }
  if (connectionStatus === "connected" && loaded) {
    return { trackPendingSpawn: false, connect: false };
  }
  return { trackPendingSpawn: false, connect: true };
}
