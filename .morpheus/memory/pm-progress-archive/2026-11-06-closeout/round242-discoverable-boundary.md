# R242 discoverable boundary limited NO-GO

Dev1/fixed reviewer, based8f93f318, discovery_complete_no_go.
Only plugin-service/src/discoverable.rs considered, no second candidate or
whole-plugin/current caller-complete audit. Full history/exclusions checked:
plugin-memory-dead-api-removal, R129, Round6 exclusions157–170, R62 identity DTO
retirement, R92 explicit tool_service_api consumer and R180 dependency retention.
Historical dead projections/identity DTO removal does not retire real runtime.
Do not claim every current line had an individual prior NO-GO.

Current local facts: plugins_enabled and plugin_hooks_enabled gates suppress
different real dyn calls. Public tool_service_api::DiscoverablePluginInfo,
String→Anyhow error surface and effective hook sources/warnings projections
still have responsibilities. No new producer/consumer retirement facts.
Thin adaptation, moving calls or new helpers yields no net authority deletion.
Actual deletion set empty; original awaits/diagnostics/gates preserved.
PM read short source and R92/R180 original explicit retention.

No product/tests/docs edits by owner or Rust/Cargo/fmt/build/bench/probe/A-B,
new checkout/clean/hydrate; no implementation/validation/performance/E2E claim.
Original two dev1 untracked files preserved, only scheduling docs differed.
Fixed review naturally Done, no open issue, no Capsule required.
