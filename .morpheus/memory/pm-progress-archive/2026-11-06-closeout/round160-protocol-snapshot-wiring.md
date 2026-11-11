# Round160 protocol active snapshot test restoration

Owner dev1 commitdfc5ace21d4ed78df079bc4862305386632800da accepted and Git
merged after fixed actual/incremental/final review PASS and PM full diff/report
inspection. Base94d9c810e7bb842f094d5daade161c868405ba25.
Only two test files +147/-135; no production/deps/API/schema changes.

Root graph confirms protocol/thread_history/tests directory not reachable from
Rust mod/path/include, Cargo bins or Bazel source globs. Ten files with97 static
test attributes, not executed count. Other crate's equivalent tests cannot prove
protocol nominal coverage. Historical Aug07/Aug18 and Round159 records checked.

Move two whole tests from orphan turn_state.rs into connected
protocol/tests/thread_and_turn.rs:
patch_apply_begin_updates_active_turn_snapshot_with_file_change and
apply_patch_approval_request_updates_active_turn_snapshot_with_file_change.
Only add five function-local imports each plus separator. Removing imports yields
original135-line block exactly, SHA256
604497a9f606efd03b56ffdcf2c928ff390f070536d1f9f000d3e26121eb31e3.
Original live content, orphan remainder, helpers and95 other attributes unchanged.

Direct protocol builder now executes original active-current snapshot assertions:
turn ID/InProgress, complete user/file-change items vector, Add content/kind,
approval attempt display ID distinct from call ID. Preserve both builders;
no inference about last snapshot fallback/reset/checkpoint/recovery E2E.

Owner native arm64/incremental0/devdebug0/testdebug0/j4/locked:
- Each full protocol::tests::thread_and_turn::<original-name> --exact:
  1 passed/260 filtered, exit0/23.55s and0.99s.
- Connected thread_history_ group15 passed/246 filtered, exit0/0.63s.
- protocol all-target check exit0/14.71s.
- app-server debug build exit0/131.41s.
Total17 distinct tests. Tests/check no warnings; build retains linker __eh_frame
and proc-macro-error2 future warnings. diff check PASS, no fmt/hydrate.

Evidence /tmp/round160-dev1-validation/{report.json,patch.log,approval.log,
history.log,check.log,build.log}. Free106333589504→102735605760 bytes,
target5957664→10093032KiB. No cache operations. Earlier unknown-revision
exit128 was PM ambiguous fast-forward abbreviation, corrected before editing,
not Rust execution. Tracked/index clean, two historical assets retained.
Test-only change needs no independent restart; complete Round159 delivery
will include integrated source. No new migration/public compatibility cost.
