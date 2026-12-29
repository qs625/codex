import { useEffect, useSyncExternalStore } from "react";
import {
  requestClientUpdateCheck,
  requestClientUpdateInstall,
  requestClientUpdateRelaunch,
  type ClientUpdateCheckState,
  type ClientUpdateInstallState,
  type ClientUpdateRelaunchResult,
} from "./clientUpdate";
import { isWebRuntime } from "./runtimeMode";

export const CLIENT_UPDATE_CHECK_INTERVAL_MS = 30 * 60 * 1000;
export const CLIENT_UPDATE_FOCUS_MIN_INTERVAL_MS = 5 * 60 * 1000;

export type ClientUpdateActionState = {
  checkState: ClientUpdateCheckState | null;
  installState: ClientUpdateInstallState | null;
  checking: boolean;
  installing: boolean;
  restarting: boolean;
  restartError: string | null;
};

export const INITIAL_CLIENT_UPDATE_ACTION_STATE: ClientUpdateActionState = {
  checkState: null,
  installState: null,
  checking: false,
  installing: false,
  restarting: false,
  restartError: null,
};

export type ClientUpdateActionAction =
  | { type: "checkStarted" }
  | { type: "check"; state: ClientUpdateCheckState }
  | { type: "installStarted" }
  | { type: "installSettled"; state: ClientUpdateInstallState }
  | { type: "restartStarted" }
  | { type: "restartFailed"; message?: string };

export function reduceClientUpdateActionState(
  state: ClientUpdateActionState,
  action: ClientUpdateActionAction,
): ClientUpdateActionState {
  switch (action.type) {
    case "checkStarted":
      return {
        ...state,
        checking: true,
        installState: state.installState?.kind === "error" ? null : state.installState,
        restartError: null,
      };
    case "check":
      return { ...state, checkState: action.state, checking: false };
    case "installStarted":
      return {
        ...state,
        installState: state.installState?.kind === "error" ? null : state.installState,
        installing: true,
        restartError: null,
      };
    case "installSettled":
      return {
        ...state,
        installState: action.state,
        installing: false,
        restartError: null,
      };
    case "restartStarted":
      return { ...state, restarting: true, restartError: null };
    case "restartFailed":
      return {
        ...state,
        restarting: false,
        restartError: action.message ?? null,
      };
  }
}

export async function runClientUpdateActionInstall({
  state,
  dispatch,
  install = requestClientUpdateInstall,
}: {
  state: ClientUpdateActionState;
  dispatch: (action: ClientUpdateActionAction) => void;
  install?: typeof requestClientUpdateInstall;
}) {
  const checkState = state.checkState;
  if (
    state.installing ||
    state.checking ||
    checkState?.kind !== "available"
  ) {
    return undefined;
  }
  dispatch({ type: "installStarted" });
  const result = await install(checkState);
  dispatch({ type: "installSettled", state: result });
  return result;
}

export async function runClientUpdateActionRestart({
  state,
  dispatch,
  relaunch = requestClientUpdateRelaunch,
}: {
  state: ClientUpdateActionState;
  dispatch: (action: ClientUpdateActionAction) => void;
  relaunch?: typeof requestClientUpdateRelaunch;
}) {
  if (state.restarting || state.checking || state.installing) {
    return undefined;
  }
  dispatch({ type: "restartStarted" });
  const result = await relaunch();
  if (!result.ok) {
    dispatch({ type: "restartFailed", message: result.message });
  }
  return result;
}

type UpdateCheckSchedulerOptions = {
  check: () => Promise<ClientUpdateCheckState>;
  onState: (state: ClientUpdateCheckState) => void;
  scheduleInterval?: (callback: () => void, ms: number) => unknown;
  cancelInterval?: (handle: unknown) => void;
  now?: () => number;
  intervalMs?: number;
  focusMinIntervalMs?: number;
};

/// Drives silent update checks: once on start, on a fixed interval, and on
/// focus/visibility returns only when at least five minutes have elapsed since
/// the last completed check. Concurrent requests are deduplicated and cleanup
/// cancels the interval and removes the visibility listener.
export function startClientUpdateCheckScheduler({
  check,
  onState,
  scheduleInterval = (callback, ms) => window.setInterval(callback, ms),
  cancelInterval = (handle) => window.clearInterval(handle as number),
  now = () => Date.now(),
  intervalMs = CLIENT_UPDATE_CHECK_INTERVAL_MS,
  focusMinIntervalMs = CLIENT_UPDATE_FOCUS_MIN_INTERVAL_MS,
}: UpdateCheckSchedulerOptions) {
  let inFlight = false;
  let lastCheckedAt: number | null = null;
  let disposed = false;

  const run = async (force = false) => {
    if (disposed || inFlight) {
      return;
    }
    const current = now();
    if (
      !force &&
      lastCheckedAt !== null &&
      current - lastCheckedAt < focusMinIntervalMs
    ) {
      return;
    }
    inFlight = true;
    try {
      const next = await check();
      if (!disposed) {
        onState(next);
      }
    } catch {
      // Silent by design: update checks never interrupt the user.
    } finally {
      inFlight = false;
      lastCheckedAt = now();
    }
  };

  void run(true);
  const interval = scheduleInterval(() => {
    void run(true);
  }, intervalMs);
  const onFocus = () => {
    void run();
  };
  const onVisibilityChange = () => {
    if (document.visibilityState === "visible") {
      void run();
    }
  };
  window.addEventListener("focus", onFocus);
  document.addEventListener("visibilitychange", onVisibilityChange);

  return {
    run,
    dispose() {
      disposed = true;
      cancelInterval(interval);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    },
  };
}

export type ClientUpdateStoreOptions = {
  check?: () => Promise<ClientUpdateCheckState>;
  install?: typeof requestClientUpdateInstall;
  relaunch?: typeof requestClientUpdateRelaunch;
  scheduleInterval?: (callback: () => void, ms: number) => unknown;
  cancelInterval?: (handle: unknown) => void;
  now?: () => number;
  intervalMs?: number;
  focusMinIntervalMs?: number;
};

export type ClientUpdateStore = {
  getSnapshot: () => ClientUpdateActionState;
  subscribe: (listener: () => void) => () => void;
  check: () => Promise<ClientUpdateCheckState | undefined>;
  install: () => Promise<ClientUpdateInstallState | undefined>;
  restart: () => Promise<ClientUpdateRelaunchResult | undefined>;
  retainScheduler: () => () => void;
  disposeScheduler: () => void;
};

/// One shared update state for every renderer entry (sidebar action and
/// Application page section). The scheduler is retained by mounted consumers
/// and runs at most once regardless of how many entries are visible.
export function createClientUpdateStore({
  check = requestClientUpdateCheck,
  install = requestClientUpdateInstall,
  relaunch = requestClientUpdateRelaunch,
  scheduleInterval,
  cancelInterval,
  now,
  intervalMs,
  focusMinIntervalMs,
}: ClientUpdateStoreOptions = {}): ClientUpdateStore {
  let state = INITIAL_CLIENT_UPDATE_ACTION_STATE;
  const listeners = new Set<() => void>();
  let scheduler: ReturnType<typeof startClientUpdateCheckScheduler> | null = null;
  let schedulerRetainers = 0;
  let inFlightCheck: Promise<ClientUpdateCheckState> | null = null;

  // Both the scheduler and the explicit "Check for updates" button go through
  // one deduplicated request so a manual click cannot overlap a silent check.
  const performCheck = () => {
    if (!inFlightCheck) {
      inFlightCheck = check().finally(() => {
        inFlightCheck = null;
      });
    }
    return inFlightCheck;
  };

  const dispatch = (action: ClientUpdateActionAction) => {
    const next = reduceClientUpdateActionState(state, action);
    state = next;
    for (const listener of listeners) {
      listener();
    }
  };

  const ensureScheduler = () => {
    if (scheduler) {
      return;
    }
    scheduler = startClientUpdateCheckScheduler({
      check: performCheck,
      onState: (next) => dispatch({ type: "check", state: next }),
      scheduleInterval,
      cancelInterval,
      now,
      intervalMs,
      focusMinIntervalMs,
    });
  };

  const disposeScheduler = () => {
    scheduler?.dispose();
    scheduler = null;
  };

  return {
    getSnapshot: () => state,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    check: async () => {
      if (state.checking || state.installing) {
        return undefined;
      }
      dispatch({ type: "checkStarted" });
      const next = await performCheck();
      dispatch({ type: "check", state: next });
      return next;
    },
    install: () =>
      runClientUpdateActionInstall({ state, dispatch, install }),
    restart: () =>
      runClientUpdateActionRestart({ state, dispatch, relaunch }),
    retainScheduler: () => {
      schedulerRetainers += 1;
      ensureScheduler();
      let released = false;
      return () => {
        if (released) {
          return;
        }
        released = true;
        schedulerRetainers -= 1;
        if (schedulerRetainers <= 0) {
          disposeScheduler();
        }
      };
    },
    disposeScheduler,
  };
}

export const clientUpdateStore = createClientUpdateStore();

/// Shared update state for the sidebar action and the Application page
/// section. Both entries read the same snapshot, so installing in one makes
/// the other show the restart action immediately.
export function useClientUpdateState() {
  const state = useSyncExternalStore(
    clientUpdateStore.subscribe,
    clientUpdateStore.getSnapshot,
    clientUpdateStore.getSnapshot,
  );
  const webRuntime = isWebRuntime();
  useEffect(() => {
    if (webRuntime) {
      return;
    }
    return clientUpdateStore.retainScheduler();
  }, [webRuntime]);
  return {
    ...state,
    webRuntime,
    check: clientUpdateStore.check,
    install: clientUpdateStore.install,
    restart: clientUpdateStore.restart,
  };
}
