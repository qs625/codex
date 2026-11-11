# R217 instruction label predicate

Superseding delivery: installed-effective R218, c29238f7/source1833fc821.

Dev1 commit `6bc06a18bc274194eaa6e0ab1f324465bd327761`, Git merged.
Only lib.rs opening label block +5/-6: single instruction predicate, then original
generic-prefix branch. Context-manager retains generic||legacy authority and
short circuit. All other classifier bytes, static return type and caller
ownership/await/lock/cancellation boundaries unchanged.
Production consumers are events_history initial/compact display assembly and
legacy_init_context snapshot projection. Explicit-None syntax candidate stopped
for insufficient value; no typed variants removed. Historical R34/179/211/212
and Instructions/AGENTS compatibility preserved after complete history screening.

Fixed discovery/product/runner review PASS. Static exact-source replacement and
truth table checked; PM read actual/committed diff and source SHA256
`87f5e06efa0865d599d4acaecee00fd036908f1316995836621ca94a98124185`.
Four existing exact category/generic/legacy/agent-role tests each1PASS52filtered;
appdebug PASS, all5phase child/runner0 guard/errornull independently checked.
All pre source hashes match reviewed bytes; no later edits/temporary wiring/fmt.
Commit wraps same reviewed bytes, no metadata-only review repeated.

No allocator/collector/A-B/new tests. Existing cases do not cover complete
malformed/case/Unicode matrix or recovery E2E. Retired duplicate pure evaluation's
temporary std Vec alloc/Drop/OOM costs accepted, not arbitrary equivalence.
No quantitative allocation/CPU/RSS/online latency claim.

PM verified26 raw files plus SHA256SUMS.json and preserved byte-identical copies:
`/Users/bytedance/.morpheus/analysis-artifacts/round217-context-label-predicate`.
Includes5phase logs/pre/meta, runner/static truth/diffs/results/DELIVERY.
Merged pending complete Capsule with R215/R216.
