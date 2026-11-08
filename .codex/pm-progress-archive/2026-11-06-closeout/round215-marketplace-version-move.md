# R215 load marketplace version ownership

Superseding delivery: installed-effective R218, c29238f7/source1833fc821.

Dev2 commit `df9104aaa0c98f5a338d6a9bd0abbec4ca9c7eeb`, Git merged.
Only marketplace.rs +2/-6: consume manifest once into(version,keywords).
Keywords already moved; only version copy retired. No helper/API/schema.
Remaining fields still drop at map closure end; resolver interface clone,
reads/freshness, first-match/skip/error/WARN behavior remain.
Source version capacity/address transfer and std temporary Drop/OOM costs
accepted, not same-capacity or arbitrary custom observation equivalence.
Raw empty/whitespace version normalizes None; no public Some-empty claim.

Fixed reviewer candidate/preparation/product/cleanup PASS. P2 fixture gap
(empty category override needed nonempty manifest category) corrected before
Rust and incrementally reviewed; no failed Rust phase. Final reviewed/committed
SHA256 `19d7ea671518cb767457f5b63f2029ba8ecee19b28b5c81abec146ef8e2be092`
independently checked by PM along with complete committed diff.
Full history screening preserves R99/183/207/213 distinct boundaries.

Actual public load A/B each21×32=672 samples. Full typed Marketplace/Err
fields/Display/source checked per sample; actual Debug/Err projection and full
WARN strings equal per key. WARN separate unmeasured calls, NoSubscriber counts.
PM independently checked every pair,21stable groups and source/config gates:
only marketplace.rs hash changed, effective compiler/env/cwd/argv matched.
Ten benefit cases: seven single versions save(1request,5bytes,1windowfree),
long saves(1,2048,1), mixed/duplicate each(2,10,2). Eleven zero controls include
rich manifest without version. All raw samples retained; no filtering.

27 marketplace tests PASS/192filtered with temporary measurement explicitly
skipped; appdebug exit0/runner0 guard/errornull; rustfmt/diff checks PASS.
PM read formal sidecars/stdout. Validation preceded cleanup of three temporary
module lines; cleanup review proves final product bytes, not post-cleanup Rust.
Temporary oracle not permanent coverage or permissions/recovery E2E. Requested
allocations not IO/RSS/CPU/online frequency or latency. Reads preserved by source
diff, not syscall measurement.

PM verified31 persistent file sizes/hashes and original /tmp matches in
`/Users/bytedance/.morpheus/analysis-artifacts/round215-marketplace-version-move`.
Contains all phase counts/pre/meta/logs, source before/after, runner/harness,
comparison, fixed review record and delivery.
Status merged_pending_capsule_delivery. Installed remains b343f112/source
d328ce56d. Low-risk change waits next appropriate complete Capsule batch.
