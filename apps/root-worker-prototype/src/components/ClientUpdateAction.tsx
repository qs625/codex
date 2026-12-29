import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import {
  clientUpdateView,
  type ClientUpdateCheckState,
  type ClientUpdateInstallState,
} from "../lib/clientUpdate";
import {
  CLIENT_UPDATE_CHECK_INTERVAL_MS,
  CLIENT_UPDATE_FOCUS_MIN_INTERVAL_MS,
  INITIAL_CLIENT_UPDATE_ACTION_STATE,
  reduceClientUpdateActionState,
  runClientUpdateActionInstall,
  runClientUpdateActionRestart,
  startClientUpdateCheckScheduler,
  useClientUpdateState,
  type ClientUpdateActionState,
} from "../lib/clientUpdateStore";
import { Button } from "./ui";

export {
  CLIENT_UPDATE_CHECK_INTERVAL_MS,
  CLIENT_UPDATE_FOCUS_MIN_INTERVAL_MS,
  INITIAL_CLIENT_UPDATE_ACTION_STATE,
  reduceClientUpdateActionState,
  runClientUpdateActionInstall,
  runClientUpdateActionRestart,
  startClientUpdateCheckScheduler,
};
export type { ClientUpdateActionState };

export type ClientUpdateActionView = {
  mode: "hidden" | "install" | "installing" | "restart" | "restarting";
  label: string;
  actionLabel: string;
  disabled: boolean;
  error: string | null;
};

/// Pure presentation mapping for the compact update action. The action stays
/// hidden until a desktop check reports an available or installed update.
export function clientUpdateActionView({
  checkState,
  installState,
  checking = false,
  installing,
  restarting,
  restartError = null,
  webRuntime,
}: {
  checkState: ClientUpdateCheckState | null;
  installState: ClientUpdateInstallState | null;
  checking?: boolean;
  installing: boolean;
  restarting: boolean;
  restartError?: string | null;
  webRuntime: boolean;
}): ClientUpdateActionView {
  if (webRuntime) {
    return { mode: "hidden", label: "", actionLabel: "", disabled: true, error: null };
  }
  const base = clientUpdateView({
    checkState,
    installState,
    checking,
    installing,
  });
  if (base.showRestart) {
    return restarting
      ? {
          mode: "restarting",
          label: configT("updateRestarting"),
          actionLabel: configT("updateRestarting"),
          disabled: true,
          error: null,
        }
      : {
          mode: "restart",
          label: configT("updateRestart"),
          actionLabel: configT("updateRestart"),
          disabled: false,
          error: restartError,
        };
  }
  if (!base.showInstall) {
    return { mode: "hidden", label: "", actionLabel: "", disabled: true, error: null };
  }
  if (installing) {
    return {
      mode: "installing",
      label: configT(base.installLabel),
      actionLabel: configT(base.installLabel),
      disabled: true,
      error: null,
    };
  }
  const error = installState?.kind === "error" ? installState.message : null;
  return {
    mode: "install",
    label: configT("updateVersionAvailable", {
      version:
        base.availableVersion ??
        (checkState?.kind === "available" ? checkState.version : ""),
    }),
    actionLabel: configT(error ? "updateRetry" : "updateAction"),
    disabled: checking,
    error,
  };
}

export function ClientUpdateActionContent({
  view,
  onInstall,
  onRestart,
}: {
  view: ClientUpdateActionView;
  onInstall: () => void;
  onRestart: () => void;
}) {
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
        onClick={view.mode === "restart" || view.mode === "restarting" ? onRestart : onInstall}
      >
        <span className="app-update-action-label">{view.label}</span>
        {view.mode === "install" ? (
          <>
            <span className="app-update-action-arrow" aria-hidden="true">→</span>
            <span className="app-update-action-cta">{view.actionLabel}</span>
          </>
        ) : null}
      </Button>
      {view.error ? (
        <span className="app-update-action-error" role="alert" title={view.error}>
          {view.error}
        </span>
      ) : null}
    </div>
  );
}

/// Compact update entry next to the sidebar settings action. Desktop builds
/// share one update state (and one silent check scheduler) with the
/// Application page section. Web builds stay hidden and never call the
/// desktop bridge.
export function ClientUpdateAction() {
  useI18n("config");
  const state = useClientUpdateState();

  const view = clientUpdateActionView({
    checkState: state.checkState,
    installState: state.installState,
    checking: state.checking,
    installing: state.installing,
    restarting: state.restarting,
    restartError: state.restartError,
    webRuntime: state.webRuntime,
  });

  return (
    <ClientUpdateActionContent
      view={view}
      onInstall={() => void state.install()}
      onRestart={() => void state.restart()}
    />
  );
}
