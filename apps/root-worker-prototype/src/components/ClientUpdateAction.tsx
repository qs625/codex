import { useEffect, useRef, useState } from "react";
import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import {
  clientUpdateView,
  requestClientUpdateCheck,
  requestClientUpdateInstall,
  requestClientUpdateRelaunch,
  type ClientUpdateCheckState,
  type ClientUpdateInstallState,
} from "../lib/clientUpdate";
import { isWebRuntime } from "../lib/runtimeMode";
import { Button } from "./ui";

export const CLIENT_UPDATE_CHECK_INTERVAL_MS = 30 * 60 * 1000;
export const CLIENT_UPDATE_FOCUS_MIN_INTERVAL_MS = 5 * 60 * 1000;

export type ClientUpdateActionView = {
  mode: "hidden" | "install" | "installing" | "restart" | "restarting";
  label: string;
  actionLabel: string;
  disabled: boolean;
};

/// Pure presentation mapping for the compact update action. The action stays
/// hidden until a desktop check reports an available or installed update.
export function clientUpdateActionView({
  checkState,
  installState,
  installing,
  restarting,
  webRuntime,
}: {
  checkState: ClientUpdateCheckState | null;
  installState: ClientUpdateInstallState | null;
  installing: boolean;
  restarting: boolean;
  webRuntime: boolean;
}): ClientUpdateActionView {
  if (webRuntime) {
    return { mode: "hidden", label: "", actionLabel: "", disabled: true };
  }
  const base = clientUpdateView({
    checkState,
    installState,
    checking: false,
    installing,
  });
  if (base.showRestart) {
    return restarting
      ? {
          mode: "restarting",
          label: configT("updateRestarting"),
          actionLabel: configT("updateRestarting"),
          disabled: true,
        }
      : {
          mode: "restart",
          label: configT("updateRestart"),
          actionLabel: configT("updateRestart"),
          disabled: false,
        };
  }
  if (!base.showInstall) {
    return { mode: "hidden", label: "", actionLabel: "", disabled: true };
  }
  if (installing) {
    return {
      mode: "installing",
      label: configT(base.installLabel),
      actionLabel: configT(base.installLabel),
      disabled: true,
    };
  }
  return {
    mode: "install",
    label: configT("updateVersionAvailable", {
      version:
        base.availableVersion ??
        (checkState?.kind === "available" ? checkState.version : ""),
    }),
    actionLabel: configT("updateAction"),
    disabled: false,
  };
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

/// Compact update entry next to the sidebar settings action. Desktop builds
/// check silently on mount, every 30 minutes, and after focus/visibility
/// returns when at least 5 minutes have passed since the last completed check.
/// Web builds stay hidden and never call the desktop bridge.
export function ClientUpdateAction() {
  useI18n("config");
  const webRuntime = isWebRuntime();
  const [checkState, setCheckState] = useState<ClientUpdateCheckState | null>(null);
  const [installState, setInstallState] = useState<ClientUpdateInstallState | null>(null);
  const [installing, setInstalling] = useState(false);
  const [restarting, setRestarting] = useState(false);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (webRuntime) {
      return;
    }
    const scheduler = startClientUpdateCheckScheduler({
      check: requestClientUpdateCheck,
      onState: (next) => {
        if (mountedRef.current) {
          setCheckState(next);
        }
      },
    });
    return () => scheduler.dispose();
  }, [webRuntime]);

  async function install() {
    if (installing || checkState?.kind !== "available") {
      return;
    }
    setInstalling(true);
    const result = await requestClientUpdateInstall(checkState);
    setInstallState(result);
    setInstalling(false);
  }

  async function restart() {
    if (restarting) {
      return;
    }
    setRestarting(true);
    const result = await requestClientUpdateRelaunch();
    if (!result.ok) {
      setRestarting(false);
    }
  }

  const view = clientUpdateActionView({
    checkState,
    installState,
    installing,
    restarting,
    webRuntime,
  });
  if (view.mode === "hidden") {
    return null;
  }

  return (
    <div className="app-update-action">
      <Button
        variant="primary"
        size="sm"
        className="app-update-action-button"
        disabled={view.disabled}
        onClick={view.mode === "restart" || view.mode === "restarting" ? () => void restart() : () => void install()}
      >
        <span className="app-update-action-label">{view.label}</span>
        {view.mode === "install" ? (
          <>
            <span className="app-update-action-arrow" aria-hidden="true">→</span>
            <span className="app-update-action-cta">{view.actionLabel}</span>
          </>
        ) : null}
      </Button>
    </div>
  );
}
