# Round162 protocol turn-context regression restoration

Owner dev1 commit4f69793462840f900bbbc75f1e8fa3ad248a7c23 accepted and Git
merged after fixed actual/final review PASS and PM full diff/report inspection.
Basecf341222493b809055abbf529e6ab858765c057d. Two test files +102/-60.

Two unconnected protocol late_turn_items tests now run under real
protocol::tests::thread_and_turn:
rollout_turn_context_restores_following_implicit_user_turn_id and
rollout_turn_context_ignores_initial_response_item_context.
Keep original names/assertions/expected; only common indentation and function-local
imports differ. Necessary private turn_context_item_with_id fixture retains
all original fields/values/order with explicit type imports.
No production/deps/schema/API changes, no whole orphan root connection.
Other93 orphan attributes, old helper's five remaining uses and existing
compaction fixture unchanged. Different nominal crate tests are not substitutes.

Original60-line block SHA256
1c0d988ae5f224ac34634ed8100714acb5ec1c1f8739f4b79c097a21e2fa3740;
fixture original SHA256
7067d587233275bfdde8fd0eb3a5ce1c8e68e7ae6bb5c5fd4417f2f6ef2608d7.
Reviewer checked exact block/fixture equivalence and unchanged remainders.
Full archive/exclusions, R159/R160 and old root wiring decisions checked.

Owner locked/incremental0/devdebug0/testdebug0/j4:
- Two full exact context tests each1 passed/262 filtered,12.93s/0.95s.
- Existing history group15 passed/248 filtered,0.64s.
- R160 snapshot two exact tests each1 passed/262 filtered,0.62s/0.64s.
- protocol all-target check exit0/6.23s; app debug build exit0/2.63s.
Total19 distinct tests. diff check PASS. Tests/check no warning, build retains
linker __eh_frame/proc-macro-error2 future warning.
Evidence /tmp/round162-dev1-validation/report.json and seven step logs.
Free102221250560→102218444800 bytes; target10093032→10093040KiB.
Native arm64/owned existing target/no hydrate are owner process records, not
extra facts independently proved by report. No fmt/cache/expanded tests.
Tracked/index clean; two historical assets retained.

Direct coverage proves original protocol identity and initial response-item
display exclusion cases. Not None/empty IDs, other rebinding/fallback/recovery
E2E. Test-only, no standalone Capsule restart or public migration required.
