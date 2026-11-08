R212: borrow the fallback first query during search detail formatting

Checkout: /Users/bytedance/.morpheus/source_workspace-dev
Branch: perf/round212-search-detail-borrow
Baseline: ecd61bcc9c71376d21f40a13ec33c15ce78b727d
Commit: c17ccd26cadf9f97419bbc28d7299146a64b29db
Message: perf(turn-items): borrow fallback query during search formatting
Final reviewed/committed lib.rs SHA256:
9b76c6de6eaa14ceabf5632f22a21592a84b03f20a20a09b3efb75cacf0087c3
Fixed reviewer: /self/owner_dev/reviewer; discovery, harness/runner, actual
product and final cleanup reviews PASS. Commit wraps the identical final bytes.

Scope: turn-items/src/lib.rs private search_action_detail fallback only.
Before: clone the first query, then borrow that clone to format the multi-query
display String. After: borrow the original first query for formatting, or create
the same owned output in the non-formatting branch. Outer query.clone().filter,
query priority, empty first behavior, whitespace, suffix, complete action.clone,
all public types and caller diagnostics/await ordering remain unchanged.

Discovery history gate searched the full exclusions file and all archive Markdown
for turn-items paths and exact symbols. No full historical NO-GO for this helper.
Round179 event_mapping facade retention remains intact. The other local lead
(preview label clones) was rejected because its only in-repository caller is
inside a cfg(test) method. No wider candidate search.

Same-method actual public parse_turn_item A/B: 36 cases x32 = 1152 reported
samples per side, plus one unreported warm sample per case. 27 cases cross three
query states with nine queries shapes; nine action controls. Complete typed
WebSearchItem id/query/action assertions, full ResponseItem equality, all input
String len/capacity and queries Vec len/capacity retention PASS. Serialization is
additional validation outside the counting window. Raw reports carry expected
fixture contracts, not actual-output dumps. Actual values are asserted per sample.
Input construction, reserve, expected values, assertions, serialization, report
construction and output Drop are outside the window.

All 36 count groups stable. Eight savings groups:
query None or Some(empty), crossed with multi ASCII / Unicode / long / whitespace
first query: each saves one allocation request and one temporary free;
requested bytes saved respectively 5 / 7 / 3584 / 2, matching UTF-8 first.len().
Remaining 28 groups have zero differences, including all nine nonempty-query
priority controls. Full comparison is in comparison.json.

Runner uses the effective nested stable toolchain, absolute Cargo/rustc and
explicit RUSTC. Pre files are written before Popen and record source/config/
toolchain/build-env hashes. A/B input sets are identical; only approved lib.rs
differs. Guard/exception/normal-leader-exit checks retain bounded process-group
TERM/KILL cleanup, reaping the direct leader. Non-child descendants are not
claimed to be reaped by the runner. Disk/RSS guards are sampled best effort,
not hard quotas. Wall/RSS measurements are not optimization benefits.

Commands (all through run.py, locked/jobs2, incremental0, dev/test debug0):
baseline/after:
  cargo test --manifest-path codex-rs/Cargo.toml --locked -j 2
    -p codex-turn-items --lib round212_measurement::actual_parse_web_search
    -- --exact --test-threads=1
  Each => 1 PASS, 53 filtered.
focused:
  cargo test --manifest-path codex-rs/Cargo.toml --locked -j 2
    -p codex-turn-items --lib tests::parses_ -- --test-threads=1
  => 15 PASS, 39 filtered.
appdebug:
  cargo build --manifest-path codex-rs/Cargo.toml --locked -j 2
    -p app-server --bin app-server
  => PASS. All four phases child/runner exit0, guard/error null.

Temporary harness, after instrumented lib and diff archived here before removing
the module/harness. Cleanup does not modify product bytes. No Rust repetition
after cleanup; fixed reviewer checks the cleanup increment before commit.

Limits: synthetic actual-path allocation requests, not online frequency, RSS,
CPU, latency or recovery E2E evidence. Accepted removal of the temporary std
String allocation/Drop/OOM/address observation costs is not arbitrary custom
observation equivalence. No permanent measurement allocator or mirror test:
the low-impact two-line ownership change retains existing parser tests; the
temporary full oracle adds measurement coverage but is not permanent regression
coverage, and existing four WebSearch tests do not cover every multi-query case.
No CLI build, release, Capsule, restart, hydration or broad test suite.
