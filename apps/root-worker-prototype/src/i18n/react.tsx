import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { I18nextProvider, useTranslation } from "react-i18next";
import { getTranslator, i18n, localeStore, type MessageNamespaces } from "./index";
import "./catalogs/native";

export function useLocale() {
  return useSyncExternalStore(localeStore.subscribe, localeStore.getSnapshot, localeStore.getSnapshot);
}
export function useI18n<N extends keyof MessageNamespaces & string>(namespace: N) {
  const snapshot = useLocale();
  useTranslation(namespace, { i18n, useSuspense: false });
  return { ...snapshot, t: getTranslator(namespace, snapshot.locale) };
}
export function LocaleProvider({ children }: { children: ReactNode }) {
  const { locale } = useLocale();
  const previous = useRef(locale);
  const [announcement, setAnnouncement] = useState("");
  useEffect(() => {
    document.documentElement.lang = locale;
    document.title = getTranslator("common", locale)("appTitle");
    void window.codexDesktop?.setUiLocale?.(locale).catch((error) => {
      console.error("Native UI locale update failed", error);
    });
    if (previous.current !== locale) {
      setAnnouncement(getTranslator("common", locale)("switched", {
        language: locale === "en" ? "English" : "简体中文",
      }));
      previous.current = locale;
    }
  }, [locale]);
  useEffect(() => {
    const update = () => localeStore.refreshSystem();
    window.addEventListener("languagechange", update);
    return () => window.removeEventListener("languagechange", update);
  }, []);
  return <I18nextProvider i18n={i18n}>
    {children}
    <span className="locale-announcement" role="status" aria-live="polite">{announcement}</span>
  </I18nextProvider>;
}
