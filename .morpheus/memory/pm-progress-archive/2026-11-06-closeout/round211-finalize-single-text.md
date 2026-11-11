# R211 single Text finalization

Superseding delivery: installed-effective in R214, releaseb343f112/source d328ce56d.

Owner dev1 commit `46fe6276ffc2a9cec82aa83a5bfacebdea2e97f0`, merged by Git.
Final fixed-review PASS and committed source SHA256:
`0629a81eeb41f252d886767e151edf9b9232ec9cba99c907237328cd12a2d2c4`.
PM independently checked the complete one-file +10/-3 diff and source hash.
Status: merged, pending_capsule_delivery; installed release remains92c19d4b,
source12b101589.

Single Text borrows its String into the original parser. Fallback preserves
separator-free collect and function-tail combined Drop. Facts, public stream
helper, citation priority, parser and callers remain unchanged. Production
caller is plural finalize_non_tool_response_items after handle await and before
facts.merge; singular helper is cfg(test). Full historical screening distinguished
R34 ContentItem projection and retired artifact markers from this change.

Actual A/B each48 groups×32=1536 samples passed full typed message/facts
assertions per sample. Reports retain expected contracts/counts, not actual
output dumps. PM independently checked paired contracts, stable counts,
toolchain/config/argv equality and product-only source hash change.
Ten nonempty single cases each save one allocation request and free in finalize
and pair: requested bytes8/3584/8/175/175/43/23/52/52/79. Short/whitespace8
reflect actual collect capacity, not text length. Facts/multi/empty controls
have zero difference. These are requested allocations, not RSS/CPU/online latency.

Focused12PASS/42filtered and app-server debug passed; all phases child/runner0,
guard/error null. Focused validation preceded cleanup. Final cleanup removed
four cfg(test) wiring lines and untracked harness, fixed reviewer approved the
increment; no post-cleanup Rust rerun claimed. Early obsolete runner gaps were
fixed and reviewed statically before execution; no failed baseline occurred.
Temporary oracle is not permanent coverage or runtime recovery E2E. Temporary
allocation/Drop/OOM/address costs are accepted, not arbitrary observation equivalence.

All24 raw files plus SHA256SUMS.json preserved in [round211-evidence](round211-evidence/).
PM checked every original and copied hash. DELIVERY.md holds exact commands,
case deltas and limits. Runner SHA69c7a7a304c9446eb828dccf4702feb01d960465425756b3a13c804a68a3ac09;
harness SHA662cac4ef2d570a84225e00e14390db11441eaa523fb610927a073b45c24d7d0.
