import test from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_THEME_PREFERENCE,
  THEME_STORAGE_KEY,
  applyThemePreference,
  createThemeStore,
  parseThemePreference,
  readThemePreference,
  resolveThemePreference,
} from "./themePreference";

function createStorage(initial: Record<string, string> = {}) {
  const values = new Map(Object.entries(initial));
  return {
    values,
    getItem(key: string) {
      return values.get(key) ?? null;
    },
    setItem(key: string, value: string) {
      values.set(key, value);
    },
  };
}

function createMedia(initialMatches: boolean) {
  let matches = initialMatches;
  const listeners = new Set<() => void>();
  return {
    get matches() {
      return matches;
    },
    setMatches(next: boolean) {
      matches = next;
      for (const listener of listeners) listener();
    },
    addEventListener(_event: string, listener: () => void) {
      listeners.add(listener);
    },
    removeEventListener(_event: string, listener: () => void) {
      listeners.delete(listener);
    },
  };
}

function createDocument() {
  return {
    documentElement: {
      dataset: {} as Record<string, string>,
      style: {} as Record<string, string>,
    },
  } as unknown as Pick<Document, "documentElement">;
}

test("parse and read theme preference default invalid values to system", () => {
  assert.equal(DEFAULT_THEME_PREFERENCE, "system");
  assert.equal(parseThemePreference("dark"), "dark");
  assert.equal(parseThemePreference("light"), "light");
  assert.equal(parseThemePreference("system"), "system");
  assert.equal(parseThemePreference("sepia"), "system");
  assert.equal(parseThemePreference(null), "system");
  assert.equal(readThemePreference(createStorage()), "system");
  assert.equal(
    readThemePreference(createStorage({ [THEME_STORAGE_KEY]: "dark" })),
    "dark",
  );
  assert.equal(
    readThemePreference(createStorage({ [THEME_STORAGE_KEY]: "invalid" })),
    "system",
  );
  assert.equal(
    readThemePreference({
      getItem() {
        throw new Error("storage unavailable");
      },
      setItem() {},
    }),
    "system",
  );
});

test("resolve and apply write preference, resolved theme and color scheme", () => {
  assert.equal(resolveThemePreference("system", true), "dark");
  assert.equal(resolveThemePreference("system", false), "light");
  assert.equal(resolveThemePreference("dark", false), "dark");
  assert.equal(resolveThemePreference("light", true), "light");

  const doc = createDocument();
  assert.equal(applyThemePreference("system", doc, true), "dark");
  assert.deepEqual(doc.documentElement.dataset, {
    theme: "system",
    resolvedTheme: "dark",
  });
  assert.equal(doc.documentElement.style.colorScheme, "dark");
});

test("theme store persists preferences and only follows system media changes in system mode", () => {
  const storage = createStorage();
  const media = createMedia(false);
  const doc = createDocument();
  const store = createThemeStore({ storage: () => storage, media: () => media as never, doc: () => doc });
  const seen: string[] = [];
  const unsubscribe = store.subscribe((value) => seen.push(value));
  const resolvedSeen: string[] = [];
  const unsubscribeResolved = store.subscribeResolved((value) =>
    resolvedSeen.push(value),
  );

  assert.equal(store.getSnapshot(), "system");
  assert.equal(store.getResolvedSnapshot(), "light");
  assert.equal(doc.documentElement.dataset.resolvedTheme, "light");
  assert.equal(store.setPreference("dark"), true);
  assert.equal(store.getResolvedSnapshot(), "dark");
  assert.equal(storage.getItem(THEME_STORAGE_KEY), "dark");
  assert.equal(doc.documentElement.dataset.theme, "dark");
  assert.equal(doc.documentElement.dataset.resolvedTheme, "dark");
  assert.equal(doc.documentElement.style.colorScheme, "dark");

  media.setMatches(false);
  assert.equal(doc.documentElement.dataset.resolvedTheme, "dark");

  store.setPreference("system");
  assert.equal(doc.documentElement.dataset.resolvedTheme, "light");
  media.setMatches(true);
  assert.equal(doc.documentElement.dataset.resolvedTheme, "dark");
  assert.deepEqual(seen, ["dark", "system", "system"]);
  assert.deepEqual(resolvedSeen, ["dark", "light", "dark"]);

  unsubscribe();
  unsubscribeResolved();
  store.dispose();
});

test("theme store reports save failure and retry can persist the selected preference", () => {
  const storage = createStorage();
  let failWrites = true;
  const flakyStorage = {
    getItem: storage.getItem,
    setItem(key: string, value: string) {
      if (failWrites) throw new Error("quota exceeded");
      storage.setItem(key, value);
    },
  };
  const doc = createDocument();
  const store = createThemeStore({ storage: () => flakyStorage, media: () => null, doc: () => doc });

  assert.equal(store.setPreference("dark"), false);
  assert.equal(doc.documentElement.dataset.resolvedTheme, "dark");
  assert.equal(storage.getItem(THEME_STORAGE_KEY), null);
  failWrites = false;
  assert.equal(store.retry(), true);
  assert.equal(storage.getItem(THEME_STORAGE_KEY), "dark");
  store.dispose();
});
