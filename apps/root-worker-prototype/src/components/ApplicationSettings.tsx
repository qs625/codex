import { useEffect, useRef, useState } from "react";
import { localeStore } from "../i18n";
import { parseLocalePreference } from "../i18n/locale";
import { useI18n } from "../i18n/react";
import { configT } from "../i18n/catalogs/config";
import "../i18n/catalogs/terminal";
import {
  currentTerminalDisplayPreferences, subscribeTerminalDisplayPreferences,
  updateTerminalDisplayPreferences, storeTerminalDisplayPreferences,
  resetTerminalDisplayPreferences, TERMINAL_FONT_FAMILIES,
} from "../lib/terminalDisplayPreferences";
import { RefreshIcon } from "./icons";

export function ApplicationSettings() {
  const { t, preference, unsaved } = useI18n("common");
  const { t: terminalT } = useI18n("terminal");
  const language = useRef<HTMLSelectElement>(null);
  const [terminal, setTerminal] = useState(currentTerminalDisplayPreferences);
  useEffect(() => { document.getElementById("config-application-heading")?.focus(); }, []);
  useEffect(() => subscribeTerminalDisplayPreferences(setTerminal), []);
  function update(patch: Parameters<typeof updateTerminalDisplayPreferences>[1]) {
    storeTerminalDisplayPreferences(updateTerminalDisplayPreferences(terminal, patch));
  }
  return <>
    <h2 tabIndex={-1} id="config-application-heading">{configT("application")}</h2>
    <label className="config-application-field">{t("language")}
      <select ref={language} aria-label={t("language")} value={preference} onChange={(event) => localeStore.setPreference(parseLocalePreference(event.target.value))}>
        <option value="system">{t("system")}</option><option value="en">English</option><option value="zh-CN">简体中文</option>
      </select>
    </label>
    {unsaved && <div role="status">{t("unsaved")} <button className="config-open-file" type="button" title={configT("retryLanguage")} aria-label={configT("retryLanguage")} onClick={() => { if (localeStore.retry()) language.current?.focus(); }}><RefreshIcon /></button></div>}
    <div className="config-section-heading"><h3>{terminalT("display")}</h3>
      <button className="config-open-file" type="button" title={configT("resetTerminalDisplay")} aria-label={configT("resetTerminalDisplay")} onClick={() => resetTerminalDisplayPreferences()}><RefreshIcon /></button>
    </div>
    <label className="config-application-field">{terminalT("fontFamily")}<select aria-label={terminalT("fontFamily")} value={terminal.fontFamily} onChange={(event) => update({ fontFamily: event.target.value as typeof terminal.fontFamily })}>
      {TERMINAL_FONT_FAMILIES.map((font) => <option key={font.id} value={font.id}>{font.id === "system" ? terminalT("systemMonospace") : font.label}</option>)}
    </select></label>
    <label className="config-application-field">{terminalT("fontSize")}<input type="number" min={10} max={22} step={1} value={terminal.fontSize} onChange={(event) => update({ fontSize: Number(event.target.value) })} /></label>
    <label className="config-application-field">{terminalT("lineHeight")}<input type="number" min={1} max={2} step={0.05} value={terminal.lineHeight} onChange={(event) => update({ lineHeight: Number(event.target.value) })} /></label>
  </>;
}
