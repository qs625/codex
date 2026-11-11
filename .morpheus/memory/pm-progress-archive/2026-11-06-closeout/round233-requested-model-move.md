# R233 requested-model ownership

Dev3/fixed reviewer, base07216ea38; ownerdef9763b1ce751ee81824b26ecbf5d7040f001d8,
Git merge58da64622. Only service_api.rs block8+/9-: required formatting and one
requested_model.clone() retirement in original create_client async body.
No other clone/type/caller/adapter/selector/schema/API or tests changed.

Owned request/selection derived Clone without custom Drop; disjoint remaining
fields only. Unpolled future retains owned input, Some exact/empty/Unicode passes
original value, None still awaits original default-model refresh before typed
provider resolution. Telemetry/descriptor/client order unchanged.
R172 dyn construction and R205 adapter fallback capture NO-GO remain distinct;
complete history/exclusions gate and code-org41 stageone parity checked.
Accept standard clone/Drop/OOM retirement, selected capacity/address transfer and
provider-error cleanup difference; no arbitrary dyn/identity/Drop equality claim.

Fixed actual product/proof/script PASS. First fmtcheck1 only layout, script exited1,
debug not started; raw attempt1 retained. Target fmt0 then same fixed formatting
increment PASS; attempt2 fmtcheck0/debug0, Finished41.49s. No Rust test/build failure.
No new tests: None-refresh/pending/unpolled/Some-empty/provider-error order are
source-level proof only; debug compilation/linking is not dynamic recovery E2E.
No A/B/profile/quantified performance/clean/hydrate/release.
Ordinary shell preflight absolute compiler/RUSTC/wrapper/env/config+binary hashes,
locked/argv/raw logs/exits retained; no PGID/resourceguard/RSS capability.

Final reviewed/tested/committed source:
18a237d9d98b1e032c3c9f1bc27caf5d6f3125a081510dde642d2fbbcfb82dd6.
Runner33a99db7db2ca552d750ec23aa907502e5496dc2e9c2fcf1be3eb82769b46fd9.
Proof5a9054597b4cc77c8bc34ac729b9c6a4a4a790d9ff83446278ce3b82bcb00926.
PM read final diff/proof/raw exits and verified13 manifest size/SHA entries,
committed source and7025byte tar SHA:
70a945536a502dbcc6c02ad4f2ffe750cf7abc6c7cd102dc75934d5b60bc48c7.
Initial PM manifest reader expected bytes rather than size and failed; corrected
read verifies all entries. Merge had already executed after that read failure;
final acceptance occurred after successful corrected verification, no source changes.
Evidence /Users/bytedance/.morpheus/round233-evidence and sibling .tar.gz.
Cargo released. Pending R234 complete Capsule with R232; installed15342a5f unchanged.
