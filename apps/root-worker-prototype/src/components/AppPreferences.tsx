import { useEffect, useId, useRef, useState } from "react";
import { localeStore } from "../i18n";
import { useI18n } from "../i18n/react";
import { parseLocalePreference } from "../i18n/locale";
import { GearIcon } from "./icons";
import "./AppPreferences.css";

export function AppPreferences({
  onOpenConfig, onOpenChange,
}: { onOpenConfig: () => void; onOpenChange: (open: boolean) => void }) {
  const { t, preference, locale, unsaved } = useI18n("common");
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const firstControl = useRef<HTMLButtonElement>(null);
  const languageControl = useRef<HTMLSelectElement>(null);
  const id = useId();
  const setExpanded = (next: boolean) => { setOpen(next); onOpenChange(next); };
  useEffect(() => {
    if (!open) return;
    firstControl.current?.focus();
    const outside = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setExpanded(false);
    };
    const escape = (event: KeyboardEvent) => {
      // Native select owns its option popup and handles its first Escape.
      if (event.key === "Escape" && !event.defaultPrevented) {
        if (event.target instanceof HTMLSelectElement && event.target.matches(":open")) return;
        event.preventDefault();
        event.stopPropagation();
        setExpanded(false);
        trigger.current?.focus();
      }
    };
    document.addEventListener("pointerdown", outside);
    root.current?.addEventListener("keydown", escape);
    const element = root.current;
    return () => {
      document.removeEventListener("pointerdown", outside);
      element?.removeEventListener("keydown", escape);
    };
  }, [open]);
  return <div ref={root} className="app-preferences">
    <button ref={trigger} type="button" className="sidebar-footer"
      aria-label={t("openSettings")} aria-expanded={open} aria-controls={open ? id : undefined}
      onClick={() => setExpanded(!open)}>
      <span className="sidebar-footer-left"><GearIcon /><span>{t("settings")}</span></span>
    </button>
    {open ? <div id={id} className="app-preferences-popover" role="dialog" aria-label={t("preferences")}>
      <button ref={firstControl} type="button" onClick={() => {
        setExpanded(false);
        onOpenConfig();
      }}>{t("openConfig")} <span aria-hidden="true">⌘,</span></button>
      <label htmlFor={`${id}-language`}>{t("language")}</label>
      <select ref={languageControl} id={`${id}-language`} value={preference}
        onChange={(event) => localeStore.setPreference(parseLocalePreference(event.target.value))}>
        <option value="system">{t("system")}</option>
        <option value="en">English</option>
        <option value="zh-CN">简体中文</option>
      </select>
      <div className="app-preferences-current">{t("currentLanguage", {
        language: locale === "en" ? "English" : "简体中文",
      })}</div>
      {unsaved ? <div className="app-preferences-unsaved" role="status">
        <span>{t("unsaved")}</span>
        <button type="button" onClick={() => {
          if (localeStore.retry()) languageControl.current?.focus();
        }}>{t("retry")}</button>
      </div> : null}
    </div> : null}
  </div>;
}
