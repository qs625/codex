# Round173: avoid discarded production fingerprints

Commit652f321945579eb97be270cbc0af19d5419b5902, fixed dev2, ff merged.
Only accepted_lines.rs/reducer.rs +102/-18. Production parser previously
normalized and double-hashed effective added lines, constructed a fingerprint
Vec, then passed it through EventInput to be discarded; wire field always [].
One private parser now accepts Option output sink: public API Some preserves
full summary, production None obtains only counts. Internal unused field and
transfer retired. No public type/API/serde or dependency changes.

Preserve original prefix/hunk/path/devnull behavior and path String allocations;
parse → zero gate → thread/config reads; turn event push → repo hash await →
accepted event → turn removal. Repo hashing remains real. No other reducer
state-machine/clone cleanup. Full archive/exclusions had no previous closure
NO-GO; scalar/Arc/context/queue/schema historical boundaries remain intact.

Same fixed reviewer harness PASS before baseline Cargo, actual product/after
harness PASS before after measurement, final harness-free diff PASS before
product validation. Temporary actual-crate allocator harness excluded from
commit. Baseline and after each exact1 passed; single test thread, System/TLS
window, jobs2/incremental0/locked/rustc1.97.1. Fixtures/clones/warmup/assertions/
hashes/JSON outside window; actual helper + drop inside. Old/new source and
harness snapshots retained.

37 semantic rows equal and allocation case keys equal, no regressions.
20k effective added lines ×5:

| Actual measured path | alloc before→after | realloc | requested bytes |
| --- | --- | --- | --- |
| old full parser→new count entry | 400010→5 | 65→0 | 32416605→25 |
| production helper, full context | 400060→55 | 65→0 | 32417320→740 |
| production helper, missing thread | 400010→5 | 65→0 | 32416605→25 |
| production helper, missing config | 400015→10 | 65→0 | 32416655→75 |

Empty/no-diff/deleted/no-path allocation controls unchanged. Public ordered
fingerprints, normalized-time wire hashes and None gates match; gate timing
also checked in diff. Synthetic actual-helper evidence does not prove online
frequency, end-to-end latency, git behavior or recovery E2E; not zero allocation.

Final product, harness/allocator removed: analytics lib73 passed/0ignored/
0filtered; locked all-target check exit0/53.88s; app-server locked debug build
exit0/1m02s. Scoped rustfmt/diff check PASS, lock unchanged. Existing linker
__eh_frame/proc-macro-error2 warnings only. Disk79→77GiB, target23→25GiB,
RAM36GiB; no hydration or owner release build.
Evidence /tmp/round173-dev2: baseline/after/lib/check/build stdout/stderr logs,
comparison.json, both source/harness snapshots, sha256.txt and final.patch.

Canonical complete frontend/release app-server Capsule build exit0, one restart.
Installed-effective release
`sha256:d78b9908341117eb01a70c141994b377e5571f5c87faec94965990047b58e382`,
candidate/actual source5dc55e9df7274262c383c851443fe1a9c9059585, manifest equal
including metadata. Signature, entrypoint and app-server hash
`56db092475d549bafa08511c57aa9a774d267cf45ba146b52cb6ac5b44cbd67a` PASS.
Control548711; Launcher22263 → payload18408 → app-server18417, unique chain.
lastDiagnostic null. Six post-closeout Done persisted status/model/path records,
full rollout hashes/bytes and typed event counts exactly equal before/after.
Active /self resumes. No test or measurement rerun required after restart.
New-release success does not establish repair of old same-release supervisor_retry.

Runtime evidence /tmp/morpheus-round173-{build.cjs,build.log,capsule.json,
before.json,after.json,verification.json,control.json}; round167 snapshot/verifier
reused, verifier round path substituted in memory. Three idle devs synchronized,
historical user materials preserved; no pending product delivery.
