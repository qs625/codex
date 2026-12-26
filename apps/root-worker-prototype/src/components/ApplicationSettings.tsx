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
import {
  themeStore,
  type ThemePreference,
} from "../lib/themePreference";
import { RefreshIcon } from "./icons";
import { IconButton, Input, Select } from "./ui";

export function ApplicationSettings() {
  const { t, preference, unsaved } = useI18n("common");
  const { t: terminalT } = useI18n("terminal");
  const language = useRef<HTMLButtonElement>(null);
  const theme = useRef<HTMLButtonElement>(null);
  const [terminal, setTerminal] = useState(currentTerminalDisplayPreferences);
  const [themePreference, setThemePreference] = useState(themeStore.getSnapshot());
  const [themeSaved, setThemeSaved] = useState(true);
  useEffect(() => { document.getElementById("config-application-heading")?.focus(); }, []);
  useEffect(() => subscribeTerminalDisplayPreferences(setTerminal), []);
  useEffect(() => themeStore.subscribe(setThemePreference), []);
  function update(patch: Parameters<typeof updateTerminalDisplayPreferences>[1]) {
    storeTerminalDisplayPreferences(updateTerminalDisplayPreferences(terminal, patch));
  }
  return <>
    <h2 tabIndex={-1} id="config-application-heading">{configT("application")}</h2>
    <label className="config-application-field">{t("language")}
      <Select ref={language} ariaLabel={t("language")} value={preference} onChange={(value) => localeStore.setPreference(parseLocalePreference(value))}
        options={[{ value: "system", label: t("system") }, { value: "en", label: "English" }, { value: "zh-CN", label: "简体中文" }]} />
    </label>
    {unsaved && <div role="status">{t("unsaved")} <IconButton className="config-open-file" label={configT("retryLanguage")} title={configT("retryLanguage")} onClick={() => { if (localeStore.retry()) language.current?.focus(); }}><RefreshIcon /></IconButton></div>}
    <label className="config-application-field">{t("appearance")}
      <Select ref={theme} ariaLabel={t("appearance")} value={themePreference} onChange={(value) => setThemeSaved(themeStore.setPreference(value as ThemePreference))}
        options={[{ value: "system", label: t("themeSystem") }, { value: "light", label: t("themeLight") }, { value: "dark", label: t("themeDark") }]} />
    </label>
    {!themeSaved && <div role="status">{t("themeUnsaved")} <IconButton className="config-open-file" label={t("retryTheme")} title={t("retryTheme")} onClick={() => { if (themeStore.retry()) { setThemeSaved(true); theme.current?.focus(); } }}><RefreshIcon /></IconButton></div>}
    <div className="config-section-heading"><h3>{terminalT("display")}</h3>
      <IconButton className="config-open-file" label={configT("resetTerminalDisplay")} title={configT("resetTerminalDisplay")} onClick={() => resetTerminalDisplayPreferences()}><RefreshIcon /></IconButton>
    </div>
    <label className="config-application-field">{terminalT("fontFamily")}<Select ariaLabel={terminalT("fontFamily")} value={terminal.fontFamily} onChange={(value) => update({ fontFamily: value as typeof terminal.fontFamily })}
      options={TERMINAL_FONT_FAMILIES.map((font) => ({ value: font.id, label: font.id === "system" ? terminalT("systemMonospace") : font.label }))} /></label>
    <label className="config-application-field">{terminalT("fontSize")}<Input type="number" min={10} max={22} step={1} value={terminal.fontSize} onChange={(event) => update({ fontSize: Number(event.target.value) })} /></label>
    <label className="config-application-field">{terminalT("lineHeight")}<Input type="number" min={1} max={2} step={0.05} value={terminal.lineHeight} onChange={(event) => update({ lineHeight: Number(event.target.value) })} /></label>
  </>;
}
