# Round99: two marketplace diagnostic projections retained

Owner dev3 at c1adb85b1; fixed reviewer independently agreed limited NO-GO
for both candidates. No edits, Rust, tests or cache operations.

Before each closure, exact paths/symbols and generalized marketplace error terms
were checked against full archive and exclusions. Earlier metadata/fixture
decisions were not treated as complete prior audits of these projections.

A: plugin-service/src/marketplace.rs MarketplaceListError retains path/message.
list_marketplaces_with_home:346 warns and aggregates partial failures;
manager:630–632 passes errors to CLI plugin_cmd:318/349/395/399–400, which matches
configuration by path and reports the message. marketplace.rs:799–801 connects
marketplace_tests; :1046–1053 checks bad snapshot diagnostics and partial success.

B: marketplace_upgrade.rs ConfiguredMarketplaceUpgradeError retains
marketplace_name/message. upgrade:91 and manager:916 produce per-marketplace and
cache-refresh failures. Root lib:39 exposes public aliases; manager:853–856 warns;
CLI marketplace_cmd:229–239 prints fields and uses all_succeeded for total failure.
Manager and CLI tests are connected, but do not establish direct full coverage of
upgrade error aggregation.

No removable closure exists. No helper or common String facade is justified by
the different path/name contracts. This is a limited live service→CLI/WARN
inspection, not a marketplace-wide caller-complete audit or persisted/model
context audit. No source/error-chain/diagnostic timing change or test claim.

Owner subsequently fast-forwarded to actual main 2c485e67c, clean, then idle.
