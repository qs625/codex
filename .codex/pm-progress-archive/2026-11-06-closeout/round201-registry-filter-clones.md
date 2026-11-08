# Round201 registry filter clones

Owner dev1 commit2f2fbbbe4aa3ee45d8bfa5f5bee40eeddf12ebd3 merged through Git.
Only agent-runtime/src/registry.rs changes: four then_some(clone) calls become
then(|| clone), +4/-4. Matching owned keys/tuple counted remain; locks, poison,
guards, atomics, predicates, first winner, paths and reservation/lifecycle remain.
No API/schema/dependency/authority or permanent mirrored tests introduced.
Fixed stage1/harness/actual-product/final-commit reviewer PASS.

Actual same-module temporary harness entered all four helpers through public
APIs. Baseline and after each exact exit0, 1 PASS/104 filtered, 28×32=896 reported
samples with complete state/rejection/Drop/poison/alias/Unicode oracle PASS.
The 24 no-match cases each have 32 stable samples per side: calls decrease by
actual helper scan_n; requested bytes decrease by sum(key.len), including commit
placeholder. At ambient32 long keys finish34/66062→2/152, register and
rehydrate34/65928→2/18; commit actual N33 gives35/65935→2/18.
Real N0 controls unchanged; commit ambient0 has actual N1.

Four hit controls preserve full raw/prefix/winner ranges. HashMap random seeds
make the three find_map prefixes differ across sides: no paired per-run
differences, identical scan order, or fixed hit savings are claimed. Finish
always scans all entries. Multi-alias is a synthetic first-winner oracle.
Counts combine alloc/alloc_zeroed/realloc; requested is cumulative requested
size/newsize, not live memory/RSS. Measurement includes real API ownership,
guard/lock/atomic costs; fixtures/snapshots/assertions are outside the window.
False clone/drop/OOM points disappear; true clone remains. No generalization
to custom Clone/Drop or production frequency/latency/contention/recovery E2E.

Existing registry tests41 PASS/64 filtered; app-server debug exit0. Both used
locked jobs2/incremental0/devdebug0/testdebug0. Focused tests still had temporary
allocator wiring but did not run measurement. Harness/wiring were removed and
independently reviewed as pure test-only cleanup; no claim final clean HEAD
was re-run through Rust. No bridge expansion, release/hydrate/clean/restart.
Four executions exit0, guard null, peak process-group RSS2.26GiB, minfree35.91GiB.

Evidence `/tmp/round201-dev1-evidence/` retains raw JSON, comparison, logs,
execution sidecars, phase recorder/guard and harness. Baseline phase was written
before starting; after phase verified all harness/lock/manifests/toolchain/env/
profile/config/runner/recorder identities equal except product registry hash.
Native aarch64/rustc1.97.1/cargo1.97.1. Reviewer independently verified evidence.

- harness 5df9545a9df2293b70c4263292c91d9c513b6e9f91d4a454a4d7bb22b9ec8bab
- lock 7689d219acc088da1f3f3b0817bd2c98923bca36274340070b468d060ac6b477
- baseline raw 9d8155321a9eba6c2a68014bd71ae7dfeda819d64475f0fd2ff9fb843996c216
- after raw c17e41e94b4e4970ea5cf8d0126e1e28292c96fcf96692ecec9c82f65c0ab78d
- baseline phase 90e6a09349a27779ee007fc41d12536babb8467a1237db2718f6c7ecae8d6953
- after phase 6a59feae7cca0f45ee534fd486989ca1edc53e72fb354f49a856aa6c1b0ed9eb

Low-risk pending_capsule_delivery. Installed R202 releasea51d77ed/source98b40ae59
does not include this commit. Historical dev1 design assets preserved.
