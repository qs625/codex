// Lightweight status strip above the shared conversation panel for cloud
// threads. It reuses the existing gray-scale shell styling and never exposes
// wsUrl / ticket / session: only typed connection state and actions.

import "../i18n/catalogs/cloudAgent";
import { useI18n } from "../i18n/react";
import type { CloudAgentRow } from "../lib/cloudAgent";
import {
  cloudConnectionReasonKey,
  resolveCloudThreadRowState,
  type CloudThreadConnectionState,
} from "../lib/cloudThreadConnection";

export type CloudThreadStatusBarProps = {
  row: CloudAgentRow | null;
  connection?: CloudThreadConnectionState;
  loggedIn: boolean;
  loginPending?: boolean;
  onLogin?: () => void;
  onRetryConnect?: () => void;
  onRefreshStatus?: () => void;
  /// Explicit user-triggered rebuild of a stopped instance's sandbox.
  onResumeInstance?: () => void;
  /// True while the resume request is in flight; the button is disabled.
  resuming?: boolean;
  /// Typed resume failure message; the button stays available for a retry.
  resumeError?: string | null;
};

export function CloudThreadStatusBar({
  row,
  connection,
  loggedIn,
  loginPending = false,
  onLogin,
  onRetryConnect,
  onRefreshStatus,
  onResumeInstance,
  resuming = false,
  resumeError = null,
}: CloudThreadStatusBarProps) {
  const { t } = useI18n("cloudAgent");
  const state = resolveCloudThreadRowState({ row, connection, loggedIn });
  const { readOnly, creating, connection: current, canRetry } = state;

  if (!loggedIn) {
    return (
      <div className="cloud-thread-status" role="status">
        <span className="cloud-thread-status-copy">
          <span className="cloud-thread-status-dot" aria-hidden="true" />
          <span className="cloud-thread-status-text">
            {t("cloudThreadLoginRequired")}
          </span>
        </span>
        <span className="cloud-thread-status-actions">
          {onLogin ? (
            <button
              type="button"
              className="cloud-thread-status-button"
              disabled={loginPending}
              onClick={onLogin}
            >
              {t("cloudThreadLogin")}
            </button>
          ) : null}
        </span>
      </div>
    );
  }

  // A rebuild in flight takes precedence over the row's current status. While
  // the control service rebuilds a stopped instance its row can briefly read
  // `pending`; keep showing the disabled rebuilding action instead of flashing
  // the creation strip.
  if (resuming) {
    return (
      <div className="cloud-thread-status" role="status" aria-busy="true">
        <span className="cloud-thread-status-copy">
          <span className="cloud-thread-status-dot connecting" aria-hidden="true" />
          <span className="cloud-thread-status-text">
            {t("cloudThreadResuming")}
          </span>
        </span>
        <span className="cloud-thread-status-actions">
          {onResumeInstance ? (
            <button
              type="button"
              className="cloud-thread-status-button primary"
              disabled
              aria-busy="true"
              onClick={onResumeInstance}
            >
              {t("cloudThreadResuming")}
            </button>
          ) : null}
          {onRefreshStatus ? (
            <button
              type="button"
              className="cloud-thread-status-button"
              disabled
              onClick={onRefreshStatus}
            >
              {t("cloudThreadRefreshStatus")}
            </button>
          ) : null}
        </span>
      </div>
    );
  }

  // The control service has a single non-running state (stopped); the client's
  // `failed` bucket renders identically: one "instance stopped" bar with the
  // explicit rebuild action (never auto-resumed to save sandbox quota).
  if (readOnly) {
    return (
      <div className="cloud-thread-status" role={resumeError ? "alert" : "status"}>
        <span className="cloud-thread-status-copy">
          <span className="cloud-thread-status-dot disconnected" aria-hidden="true" />
          <span className="cloud-thread-status-text">
            {t("cloudThreadStopped")}
            {resumeError
              ? ` · ${resumeError}`
              : row?.errorMessage
                ? ` · ${row.errorMessage}`
                : null}
          </span>
        </span>
        <span className="cloud-thread-status-actions">
          {onResumeInstance ? (
            <button
              type="button"
              className="cloud-thread-status-button primary"
              disabled={resuming}
              aria-busy={resuming || undefined}
              onClick={onResumeInstance}
            >
              {resuming ? t("cloudThreadResuming") : t("cloudThreadResume")}
            </button>
          ) : null}
          {onRefreshStatus ? (
            <button
              type="button"
              className="cloud-thread-status-button"
              disabled={resuming}
              onClick={onRefreshStatus}
            >
              {t("cloudThreadRefreshStatus")}
            </button>
          ) : null}
        </span>
      </div>
    );
  }

  // A pending spawn has no sandbox to connect to yet. Show a creating strip
  // (never the rebuild action, which only applies to stopped/failed rows).
  if (creating) {
    return (
      <div className="cloud-thread-status" role="status" aria-busy="true">
        <span className="cloud-thread-status-copy">
          <span className="cloud-thread-status-dot connecting" aria-hidden="true" />
          <span className="cloud-thread-status-text">
            {t("cloudThreadCreating")}
          </span>
        </span>
        <span className="cloud-thread-status-actions">
          {onRefreshStatus ? (
            <button
              type="button"
              className="cloud-thread-status-button"
              onClick={onRefreshStatus}
            >
              {t("cloudThreadRefreshStatus")}
            </button>
          ) : null}
        </span>
      </div>
    );
  }

  if (current.status === "connected") {
    return null;
  }

  if (current.status === "connecting") {
    return (
      <div className="cloud-thread-status" role="status" aria-busy="true">
        <span className="cloud-thread-status-copy">
          <span
            className="cloud-thread-status-dot connecting"
            aria-hidden="true"
          />
          <span className="cloud-thread-status-text">
            {t("cloudThreadConnecting")}
          </span>
        </span>
      </div>
    );
  }

  const isDisconnected = current.status === "disconnected";
  const reason = current.reason
    ? t(cloudConnectionReasonKey(current.reason))
    : "";
  return (
    <div
      className="cloud-thread-status"
      role={current.status === "failed" ? "alert" : "status"}
    >
      <span className="cloud-thread-status-copy">
        <span
          className={`cloud-thread-status-dot ${
            current.status === "failed" ? "failed" : "disconnected"
          }`}
          aria-hidden="true"
        />
        <span className="cloud-thread-status-text">
          {isDisconnected ? t("cloudThreadDisconnected") : t("cloudThreadFailed")}
          {reason ? ` · ${reason}` : ""}
        </span>
      </span>
      <span className="cloud-thread-status-actions">
        {canRetry && onRetryConnect ? (
          <button
            type="button"
            className="cloud-thread-status-button"
            onClick={onRetryConnect}
          >
            {t("cloudThreadRetryConnect")}
          </button>
        ) : null}
        {onRefreshStatus ? (
          <button
            type="button"
            className="cloud-thread-status-button"
            onClick={onRefreshStatus}
          >
            {t("cloudThreadRefreshStatus")}
          </button>
        ) : null}
      </span>
    </div>
  );
}
