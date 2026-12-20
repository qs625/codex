import { useSyncExternalStore } from "react";

export type CloudAuthStatus = {
  state: "loading" | "loggedIn" | "loggedOut";
  username: string | null;
};

const CLOUD_STATUS_CHANGED_EVENT = "morpheus:cloud-status-changed";

let snapshot: CloudAuthStatus = { state: "loading", username: null };
let requestSequence = 0;
let windowListenersAttached = false;
const listeners = new Set<() => void>();

function publish(next: CloudAuthStatus) {
  if (
    snapshot.state === next.state &&
    snapshot.username === next.username
  ) {
    return;
  }
  snapshot = next;
  for (const listener of listeners) {
    listener();
  }
}

export function refreshCloudAuthStatus(): Promise<void> {
  const bridge =
    typeof window === "undefined" ? undefined : window.codexDesktop;
  if (!bridge?.cloudStatus) {
    requestSequence += 1;
    publish({ state: "loggedOut", username: null });
    return Promise.resolve();
  }
  const sequence = ++requestSequence;
  return bridge
    .cloudStatus()
    .then((result) => {
      if (sequence !== requestSequence) {
        return;
      }
      publish(
        result?.loggedIn
          ? { state: "loggedIn", username: result.username ?? null }
          : { state: "loggedOut", username: null },
      );
    })
    .catch(() => {
      if (sequence === requestSequence) {
        publish({ state: "loggedOut", username: null });
      }
    })
    .finally(() => undefined);
}

export function broadcastCloudAuthChanged() {
  if (typeof window === "undefined") {
    void refreshCloudAuthStatus();
    return;
  }
  window.dispatchEvent(new Event(CLOUD_STATUS_CHANGED_EVENT));
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (listeners.size === 1) {
    void refreshCloudAuthStatus();
  }
  if (typeof window !== "undefined" && !windowListenersAttached) {
    windowListenersAttached = true;
    window.addEventListener("focus", onWindowFocus);
    window.addEventListener(CLOUD_STATUS_CHANGED_EVENT, onCloudStatusChanged);
  }
  return () => {
    listeners.delete(listener);
    if (
      listeners.size === 0 &&
      windowListenersAttached &&
      typeof window !== "undefined"
    ) {
      windowListenersAttached = false;
      window.removeEventListener("focus", onWindowFocus);
      window.removeEventListener(
        CLOUD_STATUS_CHANGED_EVENT,
        onCloudStatusChanged,
      );
    }
  };
}

function onWindowFocus() {
  void refreshCloudAuthStatus();
}

function onCloudStatusChanged() {
  void refreshCloudAuthStatus();
}

export function useCloudAuthStatus(): CloudAuthStatus {
  return useSyncExternalStore(
    subscribe,
    () => snapshot,
    () => snapshot,
  );
}

/// Directly publish a known auth result (login/logout responses) so both the
/// sidebar and the account page update without waiting for a round trip.
export function setCloudAuthStatus(next: CloudAuthStatus) {
  requestSequence += 1;
  snapshot = next;
  for (const listener of listeners) {
    listener();
  }
}

/// Test-only alias so unit tests can drive the shared snapshot without an
/// Electron bridge.
export const setCloudAuthStatusForTests = setCloudAuthStatus;
export const subscribeCloudAuthStatusForTests = subscribe;
