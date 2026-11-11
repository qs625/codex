# Desktop translation contract

The foundation is internal infrastructure, not desktop-wide translation Done.
`localeStore` alone owns `system | en | zh-CN` and localStorage. React consumers
use `useI18n("domain")`; never key/remount a component by locale. Pure presentation
functions accept a `Translator<"domain">` or call `getTranslator("domain")` per
projection, not once at module load. Recompute cached projections on locale
change; never translate persisted facts.

Each owner adds a bundled domain catalog module with English `as const`, Chinese
`satisfies Record<keyof typeof en, string>`, then augments `MessageNamespaces`
from `i18n/index` with `domain: typeof en`. At module scope call
`registerCatalog("domain", en, zhCN)` once, imported before that domain renders.
No placeholders/remote loaders. Each namespace owns its keys; common additions
and App/main wiring go through foundation owner. Registration validates exact
key/interpolation parity. Tests should import every owned catalog and check it.
`t` checks semantic keys and required interpolation arguments. Plural bases
always require numeric count, and require the union of all branch interpolations.
Plurals use
`name_one`/`name_other` in both catalogs, `t("name", { count })`; Chinese naturally
uses the other form. `formatNumber`/`formatDate` are display-only Intl helpers:
do not change machine calendar/timezone parts, ordering, search or precision.

Translate actions, product labels, states and explanations into natural Chinese.
Keep Morpheus, Agent, Thread, Skill, Tool, Provider, MCP, API, TTFT, model/tool/
provider IDs, config keys, paths, protocol, code, JSON, Markdown and Git names intact:
“选择 Provider”, “新建 Thread”. Keep Config/Compact/Inspector feature names
consistent where useful. Do not force word-for-word Chinese or add runtime term
replacement. User/model/tool/raw errors/code/paths/IDs/Exact/captured labels and
read Markdown content stay original. Init typed product headings/navigation do
translate; captured raw labels/provenance values do not. No machine translation
of user content.

Domain manifests: foundation/shell/Inspect/Analysis/native dev1; Config/account
dev2; conversation/composer/usage/Browser/Terminal dev3. Full path assignment is
the R283 clusters.json audit. Native InfoPlist permission purpose follows OS/
bundle localization, not instantaneous renderer language. Android is deferred.
