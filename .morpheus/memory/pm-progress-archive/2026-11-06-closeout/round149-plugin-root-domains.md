# Round149 plugin root domain projections

Owner dev1/fixed reviewer independently conclude local NO-GO, no open issue.
Base4cb6930ec321217409d86dd32d9f2b2465eaadb7, tracked/index clean and two
historical assets retained. No edits/Cargo/metadata/fmt/build/cache operations.

PluginSkillRoot and PluginAgentDir both contain path/plugin_id but represent
different sources and conflict policies. Skill roots come from active manifest/
default skill roots, first input path wins then sort. Agent dirs derive root/
agents, sort by (path,plugin_id) then dedup path. Shared root with zeta before
alpha yields zeta skill owner but alpha agent owner. Cannot merge algorithms.

Inventory covers load_outcome/types, loader producers, API runtime and concrete
manager, three thread skill callers and role loader consumers. Skill input expands
to User/LOCAL_FS/plugin provenance; agent loader preserves plugin provenance,
existing role priority and duplicate warning. Both nominal DTOs/exports consumed.
Alias/common DTO introduces public return/construction migration without retiring
policy authority; generic helper adds no demonstrated responsibility benefit.

Preserve enabled/no-error gate, agent-only active plugins, root sources,
sort/dedup order, configuration awaits and I/O/warning ownership. Summary
capability eligibility cannot replace active-plugin eligibility.
Three relevant outcome tests and loader/manager split tests are connected,
not executed. Agent shared-root winner currently lacks direct test; existing
tests do not prove policy equivalence. No full plugin/skill/recovery E2E claim.

Full archive/exclusions checked by paths/types/symbols/domain/rounds.
Round47 retired path-only EffectiveSkillRoots trait, not current real projections.
Round127/129 summary/roots boundaries and old config-layer NO-GO preserved.
New limited inventory NO-GO, not whole-domain ban. Zero implementation/validation
or delivery required.
