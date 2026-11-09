# R243 marketplace snapshot limited NO-GO

Dev3/fixed reviewer independently NO-GO at base2cb8cdf52.
Only marketplace_upgrade.rs ConfiguredGitMarketplace and config projection closure.
Full history/exclusions first: no previous complete NO-GO for this snapshot;
R99 error projection/R180 metadata reader/Round24 metadata are distinct preserved
closures, not substitutes for current evidence. Not whole-marketplace audit.

Snapshot fields name/required source/ref/normalized sparse/revision all consumed.
Constructor permits only Git, requires source Some (empty remains Some),
WARN-skips missing source, maps sparse None to empty, ignores last_updated.
ensure_unchanged rereads disk through same projection and compares typed Eq.
Counterexamples to raw MarketplaceConfig Eq: last_updated-only changes and sparse
None↔Some(empty) are equal today but raw config differs. Retiring type would
broaden conflicts or require new compare/normalizer/optional-field checks.
Tuple/raw carrier merely reconstructs current responsibilities: deletion set empty.

Names/upgrade, activation metadata and manager preflight/cache/error aggregation
consume snapshot. Unchanged gate is in after_activate callback before config
recording, not before activation. Do not move backup/rename/rollback/TempDir order.
No await/lock retirement; owned standard derived Clone/Eq, no custom Drop.
PM read type/constructor/Eq gate; fixed reviewer independently read necessary
consumers. Preserve current owner and invariants, no thin sort/names alternative.

No edits, branch, Rust/Cargo/fmt/build/tests/probe/bench/A-B/harness/new checkout/
cache actions or validation budget. No IO/freshness/rollback/recovery E2E claim.
All Done, no open issue, no migration/merge/Capsule required.
