export type LocalePreference = "system" | "en" | "zh-CN";
export type AppLocale = "en" | "zh-CN";
export const LOCALE_STORAGE_KEY = "morpheus.ui.locale";

export function parseLocalePreference(value: unknown): LocalePreference {
  return value === "en" || value === "zh-CN" ? value : "system";
}

export function resolveSystemLocale(languages: readonly string[]): AppLocale {
  for (const language of languages) {
    try {
      const locale = Intl.getCanonicalLocales(language)[0];
      if (locale) return locale.split("-")[0].toLowerCase() === "zh" ? "zh-CN" : "en";
    } catch { /* Skip malformed platform entries. */ }
  }
  return "en";
}

export function platformLanguages(): readonly string[] {
  if (typeof navigator === "undefined") return [];
  return navigator.languages?.length ? navigator.languages : [navigator.language];
}

type Storage = Pick<globalThis.Storage, "getItem" | "setItem">;
export function createLocaleStore({
  storage = () => window.localStorage,
  languages = platformLanguages,
}: {
  storage?: () => Storage;
  languages?: () => readonly string[];
} = {}) {
  let preference: LocalePreference = "system";
  try { preference = parseLocalePreference(storage().getItem(LOCALE_STORAGE_KEY)); } catch { /* System fallback. */ }
  const resolve = () => preference === "system" ? resolveSystemLocale(languages()) : preference;
  let snapshot = { preference, locale: resolve(), unsaved: false };
  const listeners = new Set<() => void>();
  function publish(unsaved: boolean) {
    const next = { preference, locale: resolve(), unsaved };
    if (next.preference === snapshot.preference && next.locale === snapshot.locale && next.unsaved === snapshot.unsaved) return;
    snapshot = next;
    listeners.forEach((listener) => listener());
  }
  function setPreference(value: LocalePreference) {
    preference = parseLocalePreference(value);
    let saved = true;
    try { storage().setItem(LOCALE_STORAGE_KEY, preference); } catch { saved = false; }
    publish(!saved);
    return saved;
  }
  return {
    getSnapshot: () => snapshot,
    subscribe: (listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; },
    setPreference,
    retry: () => setPreference(preference),
    refreshSystem: () => { if (preference === "system") publish(snapshot.unsaved); },
  };
}
