import { useI18n } from "../i18n/react";
import { GearIcon } from "./icons";
import { ClientUpdateAction } from "./ClientUpdateAction";
import "./AppPreferences.css";

export function AppPreferences({ onOpenConfig }: {
  onOpenConfig: () => void;
}) {
  const { t } = useI18n("common");
  return <div className="app-preferences">
    <button type="button" className="sidebar-footer" aria-label={t("openSettings")} onClick={onOpenConfig}>
      <span className="sidebar-footer-left"><GearIcon /><span>{t("settings")}</span></span>
    </button>
    <ClientUpdateAction />
  </div>;
}
