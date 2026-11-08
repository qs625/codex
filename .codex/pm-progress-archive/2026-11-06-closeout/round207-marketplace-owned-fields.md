# Round207 marketplace metadata ownership

Dev1 base f86e22bf7, branch perf/round207-marketplace-owned-fields.
Owner commit ff17bb00c15773496956438301477048508d648a, fixed final
committed review PASS. PM Git merged; installed in3ceb9a49/source180ad2886,
see round208-installed-delivery.md.
Temporary harness/allocator/wiring removed; no Rust rerun after test-only
cleanup, independently reviewed final product diff only +3/-3.

Installed Git metadata overlay only: move owned manifest.version into
local_version; take old interface.category before replacing interface.
No new abstraction/API/cache/schema. Both original manifest reads, freshness/
error phases, seen-before-restriction firstwinner and diagnostics remain.
Some empty category still overrides cached category; raw empty version is
normalized to None by the real parser.

History: performance183 plugin inventory metadata IO/freshness NO-GO remains;
Round99 error projections and075e9a6aa retired configured-map reader are separate.
No resurrection or repeated audit claim for those ownership boundaries.

Fixed candidate/harness/actual product review PASS. Actual list method includes
filesystem/store/parser/output costs. Baseline and after each one exact test
PASS, eight cases ×32 samples =256 per side; warmups and semantic controls are
separate. PM independently compared all case identities, full typed outcome
oracle strings (including errors/order) and all256 allocation deltas:

| Case | Fewer allocation requests | Fewer requested bytes |
| --- | ---: | ---: |
| short version/category, separately | 1 | 5 |
| long version/category, separately | 1 | 2048 |
| combined | 2 | 2053 |
| None/raw-empty-version/empty-category | 0 | 0 |

Whole-method costs are retained: combined179calls/26872bytes→177/24819.
Counts cover allocation/zero/reallocation requests; not RSS, live retained
memory, production invocation frequency or end-to-end latency.
IO ordering/count preservation is source diff evidence, not syscall measurement.

Seven live marketplace tests PASS. App-server debug exit0, Cargo40.60s,
runner41.47s. Serial locked jobs2/incremental0/dev+testdebug0, guardnull;
11GiB disk/9GiB process-tree RSS thresholds. Baseline74.54s/after14.46s
include different compilation states and are not performance improvements.
R207 released Cargo slot to R208 after appdebug; no further Rust planned.

Raw `/tmp/round207-dev1-evidence`: baseline/after JSON+logs+phase hashes,
comparison.json, focused/app-debug logs and execution metadata, runner.
Actual harness hash:
`76c4c287321a4941b0c28394de50e7bbd9bc2725806fead0961cb0f9bdbefa21`.
Temporary oracle is not permanent coverage or recovery E2E.

PM copied20 evidence files to
`/Users/bytedance/.morpheus/analysis-artifacts/round207-marketplace-owned-fields`
and independently verified every size/SHA256 against originals; adjacent
`.archive-manifest.json` retains the inventory.
