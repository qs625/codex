# Round180 plugin bounded screening

2026-11-08; dev2/dev3 baseline350ba14d8, independent fixed reviewers agree
limited historical NO-GO, no open findings. No new caller-complete or whole-crate
audit, product edit, validation, Cargo/metadata/fmt/build/cache or owner commit.
No retired authority/public compatibility cost or required Capsule delivery.

Dev3: plugin-service→codex-tool-service-api remains required.
Actual [lib].name is tool_service_api, so package-name source search misses
discoverable.rs import and public Vec<DiscoverablePluginInfo> result.
Normal dependency, live lib/discoverable/tests wiring and derived Bazel deps
confirm the existing edge. Canonical tool-types identity through API re-export
does not remove direct crate-path resolution needs.
round92-plugin-transport-dependency.md13 explicitly retains this edge;
round62-boundary-audit.md27–36 records7124c2d17 canonical type migration.
Later373c16326 only retired transport-client. No new use-retirement fact.
No lock/features changes; replacing the edge with tool-types would be a
separate migration, not deletion of an unused dependency.

Dev2: marketplace_add/metadata.rs installed_marketplace_root_for_source and
find_marketplace_root_by_name share a user-config read/NotFound/parse prefix.
Exclusions460–466 Round24(base731559766) and chat-sidebar-aggregate.md49–51
retain source/name lookup duties and input/error timing.
Later84780e92c0/3602a14ef4 only split files. No new retirement fact.
A private reader could technically preserve call positions; this round does
not prove sharing impossible or historical symbol-by-symbol rejection.
Matching prefixes alone provide insufficient new ownership benefit to reopen.
Adjacent configured Value reader and list/upgrade errors are different scopes.

PM read the Round24 exclusion and Round92 explicit dependency retention.
Historical tests are not current PASS; no code means no new regression matrix.
Next dependency discovery should resolve manifest aliases and target lib names
before source matching, avoiding package-name false positives.
Progress compacted; idle dev checkouts synchronized by PM after archival commit.
