# Round189 unused config requirements test runtime

Dev3 baseline43c377875; bc63ecebb8ce933844637e67e36f41e4626c0720 Git merged.
Two files +0/-2: config-requirements dev tokio[macros,rt] and matching lock
membership. Source/API/BUILD/constraints/parser diagnostics/other edges unchanged.
Complete Cargo/BUILD/2rs inventory: 49 live synchronous tests/helpers, no runtime
consumer. fill_missing_take macro only Option take/Sourced/source clone.
No include/generated/build/custom targets/features/init dependency.
Real network/FS constraints, typed exec-policy/parser and source owners retained.
Full archive/exclusions/history preserves old test import fix/permissions loader
and diagnostics contracts; no complete retention gate for this edge.
Creation428b278d3f and split84780e92c0 establish history, not unused causality.
Tokio1.49.0 registry manifest default=[], macros→tokio-macros, rt=[], build=false,
no links. Accept unused explicit macros/rt request narrowing, not default/std
removal, final/external union equality, package disappearance or performance.
Bazel actual derived normal/test targets stay; no dynamic Bazel validation.

Fixed candidate GO, actual PASS before Cargo, final commit PASS, all Done.
Serial jobs2/incremental0/devdebug0/testdebug0 locked lib tests/alltargets/app debug
exit0; wrapper wall14.49/1.68/2.13s. Cargo compile13.03/check1.62/build2.05s.
Actual tests49 passed/0 failed/0 ignored/0 filtered, execution0.01s.
PM read native results, exact diff and logs.
Evidence /tmp/round189-config-requirements-runtime/{results.json,lib-tests.log,
alltargets.log,app-debug.log}. Tests/check no warnings; app existing __eh_frame
compact-unwind and proc-macro-error2 future-incompat warnings retained.
RAM36GiB/disk55→55GiB free/memory-pressure free66→66%, no guard triggered.
No cache/hydration/clean/release/metadata/fmt/sandbox/old reruns/new checkout.
No new tests or altered sync behavior; 49 local assertions are not comprehensive
configuration/permission safety/recovery E2E/cross-platform/Bazel validation.
Low-risk dev-only request pending batch delivery with R188.
Installed R187 df0e6da5/sourcef03ef12f1 excludes this graph; no installed equivalence.

R190 closes this historical pending boundary: complete build/restart verified
installed-content-equivalent, actual source unchanged. See round190-dev-batch-delivery.md.
