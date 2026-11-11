# Round198 connector lookup ownership

Product 1f01e02312bea187020fb1b3f6d80906c890dec0, parent6ea9f0135,
dev3, Git merged by PM. Only merge.rs +2/-3: get_mut(&connector.id)
keeps Q=String; clone owned map key only on miss. Retire temporary hit key.
Initial key clone, R195 constructor, R197 guards, public API, duplicate initial
last winner, accessible first-fill/name/plugin policies, URL and sorting remain.
R12/R61/R118 duties retained; no complete NO-GO found for this temporary clone.

Fixed reviewer candidate/measurement GO, exact Q=String correction GO
(as_str withdrawn), actual harness PASS before baseline, actual product PASS
before after/checks, final commit PASS/Done. PM read actual harness/diff,
raw counts, hashes, logs and final review. No permanent test changes.

Actual public helper temporary example, not an algorithm copy; independent
13-field expected outputs. Inputs/expected/warmup/printing/drop outside TLS
allocation window. Same harness SHA256
6b29edcf292dcfedb66165e6f49ac312f5c2583542cb51e890d1652e8a0dbd04,
same lock7689d219acc088da1f3f3b0817bd2c98923bca36274340070b468d060ac6b477,
same toolchain/env/profile. Baseline completed before product edit.
Both runs 9 cases ×32 repetitions, all output oracles pass; all per-case counts
stable despite HashMap randomization. Output id capacity checked except semantic
multi-output case; internal map key capacity is not dynamically observed.

Per-call savings (allocations/requested bytes):
ASCII hit 1/8; Unicode hit1/10; long hit1/16384; spare hit1/8;
empty hit and empty spare0/0; pure miss0/0; repeat-after-miss two hits2/16;
semantic two hits2/2, realloc remains1/96. No RSS/peak/online latency claim.
Miss allocation occurs later; allocator/OOM timing is not equivalent.
Some-empty description/first logo priority exercised by temporary semantic oracle;
no dedicated permanent Some-empty regression was added.

Serial locked jobs2/incremental0/devdebug0/testdebug0:
merge::tests2 PASS/10filtered; chatgpt loaded/loading exact each1 PASS/5filtered;
app-server bin debug exit0, Cargo1m10s. Existing ts-rs serde alias parse,
linker compact-unwind and proc-macro-error2 future compatibility warnings retained.
No release, CLI/TUI, network/UI/recovery E2E, dynamic Bazel or cross-platform
verification; no cache hydrate/clean. Temporary harness moved out before commit.

Evidence /tmp/round198-connector-lookup/:
round198_alloc.rs, baseline.json, after.json, comparison.json, environment.json,
baseline-hashes.txt, after-hashes.txt, toolchain.txt, after-toolchain.txt,
baseline.log, after.log, merge.log, loaded.log, loading.log, app-debug.log.
There is no results.json.

Low-risk merged_pending_capsule_delivery alongside R197. Installed R196
sourceb46f52a5a excludes both changes; Git merge is not installed-effective.

R199 update: both changes now installed-effective in complete
Capsulebfa047db/sourcea70b7592b; full manifest/signature/process and six Done
persisted snapshots PASS. See round199-batch-delivery.md.
