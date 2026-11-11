# R238 Bedrock header filter limited NO-GO

Dev1/fixed reviewer agree NO-GO at basecc28674d1. Scope only
model-service/src/amazon_bedrock/auth.rs::remove_headers_not_preserved_by_bedrock_mantle
and required apply_auth→body preparation→sign await caller. Not full Bedrock audit.
Complete history/exclusions gate and R71/R79 auth/signing boundaries preserved.

Workspace http requirement1.3.1 resolves lock1.4.0; separate0.2.12 irrelevant.
Exact registry http-1.4.0 HeaderMap has iter_mut952/keys982/drain1067/remove1572,
no retain/extract_if. PM independently checked these methods. Existing remove
deletes all extra values of a selected unique header key; do not substitute a
HashMap API assumption. Drain/take/rebuild or repeat searches add representations/
multivalue reinsertion/order/capacity/Drop/sign-input proof cost without a simple
net deletion. No dependency upgrade/helper/unsafe or predicate alteration.
Future actual API/contract change is needed to reconsider this narrow closure.

Deletion set empty. Existing single-value test inventory is not executed proof
of multivalue/order/AWS signing. Zero source/tests edits, Rust/Cargo/fmt/build/
tests/bench/probe, new checkout/clean/hydrate. Original two dev1 untracked retained.
No open issue, no new validation/Capsule needed; discovery_complete_no_go.
