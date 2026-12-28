import { useState } from "react";
import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import {
  clientUpdateView,
  requestClientUpdateCheck,
  requestClientUpdateInstall,
  type ClientUpdateCheckState,
  type ClientUpdateInstallState,
} from "../lib/clientUpdate";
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
  const [checkState, setCheckState] = useState<ClientUpdateCheckState | null>(null);
  const [checking, setChecking] = useState(false);
  const [installState, setInstallState] = useState<ClientUpdateInstallState | null>(null);
  const [installing, setInstalling] = useState(false);

  async function check() {
    if (checking || installing) return;
    setChecking(true);
    // Keep a completed install's restart notice; only a failed install clears.
    setInstallState((current) => (current?.kind === "installed" ? current : null));
    setCheckState(await requestClientUpdateCheck());
    setChecking(false);
  }

  async function install() {
    if (installing || checking || checkState?.kind !== "available") return;
    setInstalling(true);
    setInstallState(await requestClientUpdateInstall(checkState));
    setInstalling(false);
  }

  const version = currentVersion?.trim() ?? "";
  const view = clientUpdateView({ checkState, installState, checking, installing });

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
          <Button
            variant="secondary"
            size="sm"
            leadingIcon={<RefreshIcon />}
            disabled={view.busy}
            onClick={() => void check()}
          >
            {configT(view.checkLabel)}
          </Button>
          {view.showInstall && (
            <Button
              variant="primary"
              size="sm"
              disabled={view.busy}
              onClick={() => void install()}
            >
              {configT(view.installLabel)}
            </Button>
          )}
        </div>
      </div>
    </section>
  );
}
