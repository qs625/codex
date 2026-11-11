# Round174: borrow retained analytics config

Commitb48ff681ea592d3582f484f24c250033c2a53975, fixed dev2, ff merged.
Only reducer.rs +191/-15, including176 cfgtest lines. Both synchronous event
helpers borrow TurnState.resolved_config at original gate/tuple positions.
Retained state owns the fact; only true owned output model/provider/cwd cloned.
Copy fields explicit dereference; approval/reviewer borrowed Display.
No new DTO/helper/API/schema/lifetime abstraction.

Preserve every other clone, R173 diff/count/zero/thread/config sequence, tuple
evaluation order, permissions internal derivation, clocks, repo await/event/remove.
No borrow crosses await. Concrete derived Clone config fields are owned values;
no open dyn constructor timing contract. Full historical screening found no
complete prior NO-GO for these clones; adjacent scalar/context/sampling retained.

Same fixed reviewer harness PASS before baseline, baseline exact1 success before
product edit, product/after harness PASS before after, final harness-free diff
PASS before final validation. Same harness bytes before/after, actual crate
helpers; System/TLS/exact/testthreads1/rustc1.97.1/dev profile/jobs2/locked/
incremental0. Each turn call's by-value client/runtime/id parameters prepared
with TLS disabled; helper+owned output drop in window. Fixtures/warmup/assert/
hash/JSON outside. Baseline1 passed/73filtered, after1 passed/74filtered.
14 full SEM/WIRE pairs equal; 21-field retained snapshots/repeated calls stable.

All measurements100 calls per row:

| Actual helper/config | alloc before→after | requested bytes before→after |
| --- | --- | --- |
| accepted disabled/external | 1100→600 | 10500→4900 |
| turn disabled | 1000→600 | 10600→5300 |
| turn external | 1300→900 | 13200→7900 |
| accepted readonly | 1200→600 | 16100→4900 |
| turn readonly | 1900→1400 | 42900→32000 |
| accepted managed | 1500→600 | 51700→4900 |
| turn managed | 195400→194600 | 8415700→8369200 |
| accepted large | 11500→600 | 10153900→924500 |
| turn large | 218200→207400 | 1103190200→1094062700 |

Realloc unchanged (readonly turn100; managed102700; large103500). Accepted
no-diff/zero/missing-thread/missing-config controls unchanged. Large permissions
internal derivation dominates and remains; synthetic scaling is not production
size/frequency or end-to-end latency/recovery E2E evidence. Not zero allocation.

One four-profile regression asserts full accepted event/cwd,15 config turn output
fields with independent fixed expectations,21 retained fields and repeated full
turn wire. Existing tests unchanged. Final lib74 passed/0ignored/0filtered;
locked all-target check exit0/2.05s; app-server debug exit0/18.09s; scoped fmt/
diff check PASS, lock unchanged. Existing linker/proc-macro warnings only.
Disk77GiB; target25→24GiB without cache mutation/hydration/owner release build.
Evidence /tmp/round174-dev2 baseline/after/lib/check/build stdout/stderr,
same-byte harness snapshots, actual reducer snapshots, comparison.json,
sha256.txt, final.patch. Temporary harness excluded from commit.

Canonical complete frontend/release app-server Capsule build exit0, one restart.
Installed-effective release
`sha256:9a5c20383543dda9cd877ab71cc6e53b612d84d765a649f2ecda4ec456c34060`,
candidate/actual source094925fe93952622c6f46869d71371de311323ab,
manifest equal including metadata. Signature, entrypoint and app-server hash
`0dbca5c6495720dfda83e782c467a2ebe0a0cd1d502060660368ad83beed61c7` PASS.
Control548714; Launcher22263 → payload23982 → app-server23992, unique chain.
lastDiagnostic null. Six post-closeout Done persisted status/model/path records,
full rollout hashes/bytes and typed event counts exactly equal before/after;
active /self resumes. No test/measurement rerun necessary after restart.
New-release activation does not prove old same-release supervisor_retry repaired.
Evidence /tmp/morpheus-round174-{build.cjs,build.log,capsule.json,before.json,
after.json,verification.json,control.json}; round167 snapshot/verifier reused,
verifier round path substituted in memory. Three devs synchronized, historical
materials preserved; no pending product delivery.
