import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import { clientUpdateView } from "../lib/clientUpdate";
import { useClientUpdateState } from "../lib/clientUpdateStore";
import { CheckIcon, RefreshIcon } from "./icons";
import { Button } from "./ui";

/// Compact update entry at the bottom of the Application page: current client
/// version, a check action, the available version with its install action and
/// the post-install restart notice.
export function ClientUpdateSection({
  currentVersion,
}: {
  currentVersion?: string | null;
}) {
  useI18n("config");
  const state = useClientUpdateState();

  const version = currentVersion?.trim() ?? "";
  const view = clientUpdateView({
    checkState: state.checkState,
    installState: state.installState,
    checking: state.checking,
    installing: state.installing,
  });
  const restartError = state.restartError;

  return (
    <section className="config-update" aria-label={configT("updates")}>
      <div className="config-update-row">
        <div className="config-update-copy">
          <h3>{configT("updates")}</h3>
          {version && <small>{configT("currentVersion", { version })}</small>}
        </div>
        <div className="config-update-actions">
          {view.availableVersion && (
            <span className="config-update-available">
              {configT("updateAvailable", { version: view.availableVersion })}
            </span>
          )}
          {view.status && (
            <span
              className={`config-update-status${view.status.tone === "muted" ? "" : ` ${view.status.tone}`}`}
              role={view.status.tone === "error" ? "alert" : "status"}
            >
              {view.status.tone === "ok" && <CheckIcon />}
              {view.status.text}
            </span>
          )}
          {restartError && (
            <span className="config-update-status error" role="alert">
              {restartError}
            </span>
          )}
          <Button
            variant="secondary"
            size="sm"
            leadingIcon={<RefreshIcon />}
            disabled={view.busy}
            onClick={() => void state.check()}
          >
            {configT(view.checkLabel)}
          </Button>
          {view.showInstall && (
            <Button
              variant="primary"
              size="sm"
              disabled={view.busy}
              onClick={() => void state.install()}
            >
              {configT(view.installLabel)}
            </Button>
          )}
          {view.showRestart && (
            <Button
              variant="primary"
              size="sm"
              disabled={state.restarting || view.busy}
              onClick={() => void state.restart()}
            >
              {configT("updateRestart")}
            </Button>
          )}
        </div>
      </div>
    </section>
  );
}
