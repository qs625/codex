# Round90: skill concrete dependency retirement

5182f97cd9d7bde8f75d265f40e8565179441989 Git merged to main.
Exactly2 files pure deletion4: skill-service manifest removes normal metrics-api/
shlex, matching lock skill-service array removes same2. No source/API/features/
Bazel/workspace definitions/package nodes/other arrays changed, no dev move.

Complete static inventory: lib/loader/manager/system/remote and path-linked
loader_tests/manager_tests; no build/bin/external tests/examples/benches.
52 inline/path test attributes inventoried,0 executed. Hidden/non-Rust,alias/
group/glob/root imports/include/macros/cfg/default/remote-http checked.
No consumer of either concrete direct edge.
Actual API owner skill-service-api has both mandatory dependencies:
injection/render use MetricsSink/counts; invocation_utils uses shlex::split.
Public forwarding of API types does not need a second direct dependency.
metrics-api has explicit installation/read functions, no exclusive auto-init;
shlex1.3 default std remains activated by API edge. No claim about arbitrary
whole-workspace feature equality or runtime performance/binary size.
default=[],remote-http five optional dependencies unchanged.
Bazel all_crate_deps derives from Cargo, no manual edge to edit.

Full archive/exclusions found prior skill loading/API/cache NO-GO and old299
output-truncation/300 remote URL baselines, none this two-edge closure.
Fixed reviewer independent audit GO then complete actual Final PASS before
all Rust; manual lock edits accepted directly by --locked, no metadata/fmt.
CARGO_INCREMENTAL=0 sequential:
- skill-service --all-targets --locked default check PASS66.29s wall.
- same --all-features check PASS44.23s wall.
- app-server --bin app-server --locked debug build PASS68.31s wall.
All use codex-rs/Cargo.toml manifest; log compiler durations differ slightly.
Logs /tmp/round90-dev3-{default-check,all-features-check,app-build,validation}.log.
Compilation is not tests,remote HTTP,metrics/recovery E2E,Bazel/cross-platform.
Existing linker/future-incompat warnings only. Disk18.27→17.16GiB,2s10GiB/
lock-hash guards untriggered; no cache/hydration. Owner clean/idle.
Stable architecture fact recorded,no new preference or agent-rule change.

Low-risk pending complete Capsule batch; installed77cafb3a/source d209b09e8
does not yet include this graph. No installed equivalence or source claim.

Round91 full Capsule build/restart/verification closes gap:release1f3dd2ed,
actual source57c989954 includes this graph. Manifest/signature/hash/process
checks PASS,six full Done snapshots unchanged. Installed-effective; pending
cleared. See round91-capsule-delivery.md.
