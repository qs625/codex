import { createInstance } from "i18next";
import { en, zhCN } from "./catalogs/common";
import { createLocaleStore, type AppLocale } from "./locale";

// Domain owners extend this interface and register their bundled catalog once,
// before rendering their domain. No remote loading or per-domain locale state.
export interface MessageNamespaces { common: typeof en }
type Namespace = keyof MessageNamespaces & string;
type StringKey<N extends Namespace> = keyof MessageNamespaces[N] & string;
type BaseKey<K extends string> = K extends `${infer Base}_one` | `${infer Base}_other` ? Base : K;
export type MessageKey<N extends Namespace> = BaseKey<StringKey<N>>;
type Source<N extends Namespace, K extends MessageKey<N>> =
  `${K}_other` extends StringKey<N> ?
    MessageNamespaces[N][Extract<`${K}_one` | `${K}_other`, StringKey<N>>] :
    K extends StringKey<N> ? MessageNamespaces[N][K] : never;
type Parameters<S> = S extends `${string}{{${infer Name}}}${infer Rest}` ? Name | Parameters<Rest> : never;
type RequiredNames<N extends Namespace, K extends MessageKey<N>> =
  Parameters<Source<N, K>> | (`${K}_other` extends StringKey<N> ? "count" : never);
type Options<N extends Namespace, K extends MessageKey<N>> =
  [RequiredNames<N, K>] extends [never] ? [options?: Record<string, never>] :
  [options: { [P in RequiredNames<N, K>]: P extends "count" ? number : string | number }];
export type Translator<N extends Namespace> = <K extends MessageKey<N>>(key: K, ...args: Options<N, K>) => string;

export const localeStore = createLocaleStore();
export const i18n = createInstance();
void i18n.init({
  lng: localeStore.getSnapshot().locale,
  fallbackLng: "en",
  supportedLngs: ["en", "zh-CN"],
  load: "currentOnly",
  initAsync: false,
  interpolation: { escapeValue: false },
  resources: { en: { common: en }, "zh-CN": { common: zhCN } },
});
localeStore.subscribe(() => {
  const locale = localeStore.getSnapshot().locale;
  if (i18n.language !== locale) void i18n.changeLanguage(locale);
});

function interpolationNames(text: string) {
  return [...new Set([...text.matchAll(/{{(\w+)}}/g)].map((match) => match[1]))].sort().join(",");
}
export function assertCatalogParity(source: Record<string, string>, translated: Record<string, string>) {
  const keys = Object.keys(source).sort();
  if (keys.join("\n") !== Object.keys(translated).sort().join("\n")) throw new Error("Translation catalog keys differ.");
  for (const key of keys) {
    const plural = key.match(/^(.*)_(one|other)$/);
    if (plural && (!(`${plural[1]}_one` in source) || !(`${plural[1]}_other` in source))) {
      throw new Error(`Translation plural branches incomplete: ${key}`);
    }
    if (interpolationNames(source[key]) !== interpolationNames(translated[key])) throw new Error(`Translation interpolation differs: ${key}`);
  }
}
export function registerCatalog<N extends Namespace>(
  namespace: N,
  source: MessageNamespaces[N] & Record<string, string>,
  translated: { [K in keyof MessageNamespaces[N]]: string },
) {
  assertCatalogParity(source, translated as Record<string, string>);
  i18n.addResourceBundle("en", namespace, source, true, true);
  i18n.addResourceBundle("zh-CN", namespace, translated, true, true);
}
assertCatalogParity(en, zhCN);

// Pure presentation helpers obtain a translator on each projection, or receive
// one from the caller. Never cache translated text in protocol/persisted facts.
export function getTranslator<N extends Namespace>(namespace: N, locale = localeStore.getSnapshot().locale): Translator<N> {
  const translate = i18n.getFixedT(locale, namespace);
  return ((key: string, options?: Record<string, string | number>) => translate(key, options)) as Translator<N>;
}
export function formatNumber(value: number | bigint, options?: Intl.NumberFormatOptions, locale: AppLocale = localeStore.getSnapshot().locale) {
  return new Intl.NumberFormat(locale, options).format(value);
}
export function formatDate(value: number | Date, options?: Intl.DateTimeFormatOptions, locale: AppLocale = localeStore.getSnapshot().locale) {
  return new Intl.DateTimeFormat(locale, options).format(value);
}
