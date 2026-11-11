# Round206 native cold followup repair

Owner dev3 commit945f58d74bc9c9a1defe1dff4317cce3f656f323, base8ed6c25b0,
Git merged into canonical. Four files +721/-60, including registry/control
production boundaries and their existing real test modules. Fixed final
committed review PASS/Done. Complete Capsule installed; see round206-installed-delivery.md.

Native subagent manager-cold resume with retained same-ID registration used
new-spawn path reservation, rejecting its own occupied path. Corrected fixture
normally shuts down the old writer, verifies typed same-ID ThreadNotFound,
durable Completed and retained registry, then old product reproduces precise
AlreadyExists. Corrected product preserves original identity and consumes a
new ordinary followup into the same durable thread/submission.

Same-ID ThreadSpawn resumes reuse existing metadata and registered-count guard;
absent paths retain original spawn flow, conflicting identities remain rejected.
Existing registry lock/token map owns final target/path/parent admission.
Guard distinguishes owned count increment, stays alive through failed resumed
runtime cleanup, and only rolls back its own path/token/ID. Typed close remains
authoritative and cannot be undone. Same-ID cross-path movement now refuses
while its original path token is active, then remains legal after release.
Metadata is not replaced by stale supplied snapshots.

No new public method/schema/map/ledger/generation/production test hook.
Existing commit_for_parent changes to &mut self: explicit Rust source API cost.
External call sites only adapt shared guard use; root branch unchanged.
Followup tool rejects root; adjacent root-retained candidate remains unproven/
unfixed. Actual reviewer incident live state and old external tombstone cause
remain unproven; no test input was sent to real reviewer.

Validation, all serial locked jobs2/incremental0/dev+testdebug0:

- registry44 PASS.
- real-cold exact1 PASS with default stack and reviewed test-only boxed resolver.
  ID/path/count/nickname/role/mode/last-task retained; pre-send durable boundary,
  actual submission ID linked to new TurnStarted and typed communication.
  Not a complete successful model turn or process-restart E2E.
- 18 distinct safety tests:15 PASS,3 failures reproduced individually on exact
  HEAD with products byte-equal HEAD. Root-level and old registry-loss tests
  SIGABRT stack overflow; repeated live resume missing persisted state on its
  second resume at original control_tests7666. No all-suite PASS claim.
- new4-combination close race is one of15 tests, not4 extra tests.
- app-server debug exit0 (Cargo58.28s); format/diff checks and format review PASS.
- 11GiB free disk/9GiB process-tree RSS guards never fired. Tree measurement is
  different from R205 process-group monitoring, not cross-round RSS evidence.

P1/P2 review findings, fixture failures, zero-test first command, original aborts,
LLDB bounded stack evidence, two exact product stashes/HEAD source and restore
proofs retained. See round206-validation-checkpoints.md for chronology.
Raw /tmp/round206-completed-agent-followup includes README.md,matrix.md,
matrix-deduplicated.json,results.json (24 raw execution/diagnostic entries, not
24 passing tests),delivery.json and all original logs/meta/patches/hashes.

Installed-effective in bc69e7c2/source7883e7c63 with strict full manifest,
signature/process and six Done persistence PASS; see round206-installed-delivery.md.
