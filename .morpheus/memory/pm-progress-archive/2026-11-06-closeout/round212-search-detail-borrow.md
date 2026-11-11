# R212 search detail fallback

Superseding delivery: installed-effective in R214, releaseb343f112/source d328ce56d.

Dev1 commit `c17ccd26cadf9f97419bbc28d7299146a64b29db`, Git merged.
Fixed reviewer discovery/runner/harness/product/cleanup PASS. PM independently
checked two-line committed diff and final source SHA256
`9b76c6de6eaa14ceabf5632f22a21592a84b03f20a20a09b3efb75cacf0087c3`.
Merged pending Capsule; installed release92c19d4b/source12b101589 unchanged.

Private search_action_detail fallback borrows first query for multi formatting,
else returns owned text. Outer query clone/filter, nonempty priority, Some-empty
fallback, empty-first/no-trim, suffix, owned action/id and consumers unchanged.
Real parse_turn_item production caller is stream_events_utils before contributor
await. Preview-label candidate stopped because its only caller is cfg(test).
Full exclusions/archive screening found no complete NO-GO for this helper.

Actual public parse_turn_item each36×32=1152 samples passed full typed id/query/
action oracle, input fields/capacity retained checks and serialization.
PM independently checked all paired literal contracts and stable counts.
Eight None/Some-empty query×multi/Unicode/long/whitespace groups save1allocation
request/1free and5/7/3584/2UTF8 bytes (twice each); other28 groups zero, including
nine priority groups. Reports contain expected contracts, not actual dumps;
actual consistency is proved by per-sample typed assertions in reviewed harness.
Effective argv/cwd/toolchain/buildenv match; only lib.rs hash differs.

Focused15PASS/39filtered (including4websearch) and appdebug PASS; all four
phases child/runner0 guard/errornull independently checked. Temporary wiring/
harness removed and incrementally reviewed; no post-cleanup Rust run claimed.
Temporary oracle is not permanent coverage or recovery E2E. Existing tests do
not cover every multi-query case. Synthetic request allocations do not establish
online frequency, CPU/RSS/latency. Temporary std Drop/OOM/address cost retirement
is accepted, not arbitrary observation equivalence. Runner guard is sampled;
only direct child is reaped, no claim to reap all descendants.

[Raw evidence](round212-evidence/) contains25 files plus SHA256SUMS.json.
PM verified all originals and preserved copy hashes; DELIVERY.md records exact
commands, matrix and limitations.
