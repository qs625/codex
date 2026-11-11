import assert from "node:assert/strict";
import test from "node:test";
import { createLocaleStore, LOCALE_STORAGE_KEY, resolveSystemLocale } from "./locale";
import { assertCatalogParity, getTranslator, registerCatalog } from "./index";
import { en, zhCN } from "./catalogs/common";

test("system uses first valid platform locale and maps every zh family to Simplified Chinese", () => {
  for (const value of ["zh", "zh-CN", "zh-Hans", "zh-Hant", "zh-TW", "zh-HK"]) {
    assert.equal(resolveSystemLocale([value]), "zh-CN");
  }
  for (const value of ["en", "en-US", "fr", "ja", "de"]) assert.equal(resolveSystemLocale([value, "zh"]), "en");
  assert.equal(resolveSystemLocale(["bad_locale", "zh-Hant"]), "zh-CN");
  assert.equal(resolveSystemLocale([]), "en");
});

test("one preference store handles corrupt/unavailable storage, live switch failure and retry", () => {
  let stored: string | null = "corrupt";
  let fail = false;
  let languages = ["zh-Hant"];
  const storage = {
    getItem: (key: string) => { assert.equal(key, LOCALE_STORAGE_KEY); return stored; },
    setItem: (_key: string, value: string) => { if (fail) throw Error("storage blocked"); stored = value; },
  };
  const store = createLocaleStore({ storage: () => storage, languages: () => languages });
  assert.deepEqual(store.getSnapshot(), { preference: "system", locale: "zh-CN", unsaved: false });
  let notifications = 0;
  const unsubscribe = store.subscribe(() => notifications++);
  assert.equal(store.setPreference("en"), true);
  languages = ["zh-TW"];
  store.refreshSystem();
  assert.equal(store.getSnapshot().locale, "en");
  fail = true;
  assert.equal(store.setPreference("zh-CN"), false);
  assert.deepEqual(store.getSnapshot(), { preference: "zh-CN", locale: "zh-CN", unsaved: true });
  fail = false;
  assert.equal(store.retry(), true);
  assert.equal(stored, "zh-CN");
  assert.equal(store.getSnapshot().unsaved, false);
  const restored = createLocaleStore({ storage: () => storage, languages: () => ["en"] });
  assert.equal(restored.getSnapshot().locale, "zh-CN");
  store.setPreference("system");
  languages = ["en"];
  store.refreshSystem();
  assert.equal(store.getSnapshot().locale, "en");
  const unavailable = createLocaleStore({ storage: () => { throw Error("unavailable"); }, languages: () => [] });
  assert.equal(unavailable.getSnapshot().locale, "en");
  assert.equal(unavailable.setPreference("zh-CN"), false);
  unsubscribe();
  const before = notifications;
  store.setPreference("en");
  assert.equal(notifications, before);
});

const domainEn = {
  choose: "Choose {{provider}}",
  records_one: "{{count}} record", records_other: "{{count}} records",
  choice_one: "One", choice_other: "Many",
  named_one: "{{name}} item", named_other: "{{count}} items",
} as const;
declare module "./index" { interface MessageNamespaces { fixture: typeof domainEn } }
test("domain catalog parity, typed interpolation and plural contract", () => {
  assertCatalogParity(en, zhCN);
  assert.throws(() => assertCatalogParity({ a: "A" }, { b: "B" }));
  assert.throws(() => assertCatalogParity({ a: "{{name}}" }, { a: "{{other}}" }));
  assert.throws(() => assertCatalogParity({ records_one: "{{count}} record" }, { records_one: "{{count}} 条" }));
  registerCatalog("fixture", domainEn, {
    choose: "选择 {{provider}}", records_one: "{{count}} 条", records_other: "{{count}} 条",
    choice_one: "一项", choice_other: "多项",
    named_one: "{{name}} 项", named_other: "{{count}} 项",
  });
  assert.equal(getTranslator("fixture", "zh-CN")("choose", { provider: "Provider A" }), "选择 Provider A");
  assert.equal(getTranslator("fixture", "en")("records", { count: 1 }), "1 record");
  assert.equal(getTranslator("fixture", "en")("records", { count: 2 }), "2 records");
  assert.equal(getTranslator("fixture", "zh-CN")("records", { count: 1 }), "1 条");
  assert.equal(getTranslator("fixture", "en")("choice", { count: 1 }), "One");
  assert.equal(getTranslator("fixture", "en")("named", { count: 1, name: "Named" }), "Named item");
});

// Checked by tsc, never executed with invalid keys at runtime.
function typeContract() {
  const t = getTranslator("fixture");
  // @ts-expect-error missing required interpolation
  t("choose");
  // @ts-expect-error wrong interpolation name
  t("choose", { wrong: "x" });
  // @ts-expect-error unknown semantic key
  t("missing");
  // @ts-expect-error plural count must be numeric
  t("records", { count: "2" });
  // @ts-expect-error a plural base requires count even with no count placeholder
  t("choice");
  // @ts-expect-error all branch-specific interpolations must be supplied
  t("named", { count: 1 });
  // @ts-expect-error branch text alone does not remove required numeric count
  t("named", { name: "Named" });
}
void typeContract;
