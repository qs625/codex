import { useSyncExternalStore } from "react";
import { readBrowserLocalStorage } from "./shared";

export const THEME_STORAGE_KEY = "morpheus.theme";

export type ThemePreference = "system" | "light" | "dark";
export type ResolvedTheme = "light" | "dark";

export const DEFAULT_THEME_PREFERENCE: ThemePreference = "system";

const DARK_QUERY = "(prefers-color-scheme: dark)";

type ThemeStorage = Pick<Storage, "getItem" | "setItem">;

export function parseThemePreference(value: unknown): ThemePreference {
  return value === "light" || value === "dark" || value === "system"
    ? value
    : DEFAULT_THEME_PREFERENCE;
}

export function readThemePreference(
  storage: ThemeStorage | null | undefined = readBrowserLocalStorage(),
): ThemePreference {
  if (!storage) return DEFAULT_THEME_PREFERENCE;
  try {
    return parseThemePreference(storage.getItem(THEME_STORAGE_KEY));
  } catch {
    return DEFAULT_THEME_PREFERENCE;
  }
}

export function resolveThemePreference(
  preference: ThemePreference,
  systemPrefersDark: boolean,
): ResolvedTheme {
  if (preference === "dark") return "dark";
  if (preference === "light") return "light";
  return systemPrefersDark ? "dark" : "light";
}

export function systemPrefersDark(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  try {
    return window.matchMedia(DARK_QUERY).matches;
  } catch {
    return false;
  }
}

export function applyThemePreference(
  preference: ThemePreference,
  doc: Pick<Document, "documentElement"> | null | undefined =
    typeof document === "undefined" ? null : document,
  prefersDark: boolean = systemPrefersDark(),
): ResolvedTheme {
  const resolved = resolveThemePreference(preference, prefersDark);
  if (doc?.documentElement) {
    doc.documentElement.dataset.theme = preference;
    doc.documentElement.dataset.resolvedTheme = resolved;
    doc.documentElement.style.colorScheme = resolved;
  }
  return resolved;
}

type ThemeStoreOptions = {
  storage?: () => ThemeStorage | null | undefined;
  media?: () => MediaQueryList | null;
  doc?: () => Pick<Document, "documentElement"> | null;
};

export function createThemeStore({
  storage = readBrowserLocalStorage,
  media = () =>
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia(DARK_QUERY)
      : null,
  doc = () => (typeof document === "undefined" ? null : document),
}: ThemeStoreOptions = {}) {
  let preference: ThemePreference = readThemePreference(storage());
  const mediaQuery = media();
  let resolved: ResolvedTheme = applyThemePreference(
    preference,
    doc(),
    mediaQuery?.matches ?? false,
  );
  const listeners = new Set<(value: ThemePreference) => void>();
  const resolvedListeners = new Set<(value: ResolvedTheme) => void>();

  function notifyPreference() {
    for (const listener of listeners) listener(preference);
  }

  function notifyResolved(previous: ResolvedTheme) {
    if (resolved === previous) return;
    for (const listener of resolvedListeners) listener(resolved);
  }

  function handleSystemChange() {
    if (preference !== "system") return;
    const next = applyThemePreference(preference, doc(), mediaQuery?.matches ?? false);
    if (next !== resolved) {
      const previous = resolved;
      resolved = next;
      notifyPreference();
      notifyResolved(previous);
    }
  }
  mediaQuery?.addEventListener?.("change", handleSystemChange);

  return {
    getSnapshot: () => preference,
    getResolvedSnapshot: () => resolved,
    subscribe: (listener: (value: ThemePreference) => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    subscribeResolved: (listener: (value: ResolvedTheme) => void) => {
      resolvedListeners.add(listener);
      return () => {
        resolvedListeners.delete(listener);
      };
    },
    setPreference: (value: ThemePreference) => {
      const next = parseThemePreference(value);
      let saved = true;
      try {
        const target = storage();
        if (target) target.setItem(THEME_STORAGE_KEY, next);
        else saved = false;
      } catch {
        saved = false;
      }
      const previousResolved = resolved;
      preference = next;
      resolved = applyThemePreference(
        preference,
        doc(),
        mediaQuery?.matches ?? false,
      );
      notifyPreference();
      notifyResolved(previousResolved);
      return saved;
    },
    retry: () => {
      let saved = true;
      try {
        const target = storage();
        if (target) target.setItem(THEME_STORAGE_KEY, preference);
        else saved = false;
      } catch {
        saved = false;
      }
      return saved;
    },
    dispose: () => {
      mediaQuery?.removeEventListener?.("change", handleSystemChange);
    },
  };
}

export const themeStore = createThemeStore();

export function useResolvedTheme(): ResolvedTheme {
  return useSyncExternalStore(
    themeStore.subscribeResolved,
    themeStore.getResolvedSnapshot,
    themeStore.getResolvedSnapshot,
  );
}
