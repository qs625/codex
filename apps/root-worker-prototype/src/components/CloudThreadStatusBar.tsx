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
  onCreateInstance?: () => void;
  onOpenCloudList?: () => void;
};

export function CloudThreadStatusBar({
  row,
  connection,
  loggedIn,
  loginPending = false,
  onLogin,
  onRetryConnect,
  onRefreshStatus,
  onCreateInstance,
  onOpenCloudList,
}: CloudThreadStatusBarProps) {
  const { t } = useI18n("cloudAgent");
  const state = resolveCloudThreadRowState({ row, connection, loggedIn });
  const { readOnlyReason, connection: current, canRetry } = state;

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
          {onOpenCloudList ? (
            <button
              type="button"
              className="cloud-thread-status-button"
              onClick={onOpenCloudList}
            >
              {t("cloudThreadOpenList")}
            </button>
          ) : null}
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

  if (readOnlyReason) {
    const reasonKey =
      readOnlyReason === "stopped"
        ? "cloudThreadStopped"
        : "cloudThreadFailedInstance";
    const detailKey =
      readOnlyReason === "stopped"
        ? "cloudThreadReadOnlyStopped"
        : "cloudThreadReadOnlyFailed";
    return (
      <div
        className="cloud-thread-status"
        role={readOnlyReason === "failed" ? "alert" : "status"}
        title={t(detailKey)}
      >
        <span className="cloud-thread-status-copy">
          <span
            className={`cloud-thread-status-dot ${
              readOnlyReason === "failed" ? "failed" : "disconnected"
            }`}
            aria-hidden="true"
          />
          <span className="cloud-thread-status-text">{t(reasonKey)}</span>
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
          {onCreateInstance ? (
            <button
              type="button"
              className="cloud-thread-status-button"
              onClick={onCreateInstance}
            >
              {t("cloudThreadNewInstance")}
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
    ? t(
        cloudConnectionReasonKey(current.reason) as Parameters<typeof t>[0],
        {} as never,
      )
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
