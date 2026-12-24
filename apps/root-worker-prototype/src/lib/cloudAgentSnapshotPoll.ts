// Periodic refresh for the cloud agent list.
//
// Instances are also created outside this window (for example a Lark message
// spawning a cloud Agent), so the sidebar re-reads the list while it can be
// seen instead of only once at mount. Framework-free so the loop can be
// tested with an injected interval.

export const CLOUD_AGENT_SNAPSHOT_POLL_INTERVAL_MS = 12_000;

export type CloudAgentSnapshotActivity = {
  sidebarVisible: boolean;
  documentVisible: boolean;
  windowFocused: boolean;
};

/// Polls only while the cloud list can be seen: the cloud sidebar is open, or
/// the window is focused and visible. A hidden window pauses polling.
export function shouldPollCloudAgentSnapshot(
  activity: CloudAgentSnapshotActivity,
): boolean {
  if (!activity.documentVisible) {
    return false;
  }
  return activity.sidebarVisible || activity.windowFocused;
}

export type CloudAgentSnapshotPollOptions = {
  refresh: () => void | Promise<unknown>;
  intervalMs?: number;
  /// Guard so a poll tick never overlaps an in-flight manual reload.
  canRefresh?: () => boolean;
  setIntervalFn?: (handler: () => void, ms: number) => unknown;
  clearIntervalFn?: (handle: unknown) => void;
};

/// Starts a periodic silent refresh and returns its stop function. A tick is
/// skipped while the previous one is still in flight so a slow control service
/// cannot pile up requests.
export function startCloudAgentSnapshotPoll({
  refresh,
  intervalMs = CLOUD_AGENT_SNAPSHOT_POLL_INTERVAL_MS,
  canRefresh,
  setIntervalFn = (handler, ms) => globalThis.setInterval(handler, ms),
  clearIntervalFn = (handle) => {
    globalThis.clearInterval(
      handle as Parameters<typeof globalThis.clearInterval>[0],
    );
  },
}: CloudAgentSnapshotPollOptions): () => void {
  let stopped = false;
  let inFlight = false;
  const handle = setIntervalFn(() => {
    if (stopped || inFlight || (canRefresh && !canRefresh())) {
      return;
    }
    inFlight = true;
    void Promise.resolve()
      .then(refresh)
      .catch(() => undefined)
      .finally(() => {
        inFlight = false;
      });
  }, intervalMs);
  return () => {
    stopped = true;
    clearIntervalFn(handle);
  };
}
