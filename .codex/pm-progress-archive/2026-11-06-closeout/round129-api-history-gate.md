# Round129 API history gate — limited NO-GO

Dev3 read-only base2915b417c, branch audit/round121-config-errors.
Owner and fixed reviewer independently confirmed historical gates apply;
not an actual deletion review or a new caller-complete audit.
No product/test edits, Cargo, formatting, build, tests or cache operation.

Plugin gate: plugin-memory-dead-api-removal.md lines3–6 retires old
plugin-service/projections.rs and five exports while explicitly retaining actual
PluginRuntime methods/display callers. code-health-audit-exclusions.md
lines157–170 (sixth round9ce51c11a), especially169–170, forbids widening that
retirement into real runtime responsibilities. Current
plugin-service-api/src/runtime.rs PluginRuntime is the retained runtime boundary,
not the retired projection copy. Limited current evidence includes
mcp-service/connectors.rs connector_ids and thread-service/session/turn_context.rs
API use. No new consumer or responsibility retirement fact.

Skill gate: exclusions lines354–358 (round18 f424816c4) follows round5 and
historical146–148 duplicate removal: service root/module API reexports do not
establish a new retirement. SkillsLoadInput default allowlist and builder retain
semantics. Current skill-service-api/src/manager.rs new defaults allowlist None;
with_allowlist_patterns overrides it. thread-service/skills.rs consumes
config.agent_skill_patterns and skill-service/manager_tests.rs wires the builder.
Test definitions were inspected, not executed.

No deletable closure; before/after authority unchanged. No public API cost.
No expansion to load_outcome/description/roots/Round127 or a third candidate.
Loading, diagnostics/source, provider-neutral and recovery ownership retained.
Reopen only with new consumer/responsibility evidence, not a moved API path.
