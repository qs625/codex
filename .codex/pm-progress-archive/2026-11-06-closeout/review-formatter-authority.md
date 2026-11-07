# Review formatter authority

2026-11-07: merged and installed-effective. Continuous goal remains active.

Owner dev3 branch refactor/review-formatter-authority, base4cefdea86,
commit `488250cf742c3a074b829ed468dcd64d6feb076f`.
Three files +75/-22: app-server bespoke event handler imports existing shared
renderer, helpers.rs deletes complete 20-line duplicate, thread-service
review_format.rs adds 74 lines/four exact-text tests. Shared production formatter
unchanged. Two algorithm authorities become one; no net-line-reduction or
performance claim. No new public API/abstraction.

PM and fixed /self/owner_dev_3/reviewer confirmed identical trim, findings,
fallback and blank-line joining. Final PASS preceded validation. Some/None event
location and started/completed payload/order unchanged. Local None fallback
constant stays live. History explanation-only formatting is a different contract
and remains unchanged. Stable authority rule persisted in project-understanding.

Validation:

- thread-service review_format::tests:4 passed/918 filtered,
  `/tmp/dev3-review-formatter-tests.log`. Exact bytes cover explanation whitespace,
  findings-only, both/multiple findings, empty/whitespace fallback.
- Existing app-server review_start_runs_review_turn_and_emits_code_review_item:
  1 passed/629 filtered, `/tmp/dev3-review-formatter-event.log`. Event case uses
  containment assertions; exact text is covered by formatter cases, not claimed
  as new event E2E coverage.
- First debug app-server build exit101: query-cache.bin ENOSPC,
  `/tmp/dev3-review-formatter-build.log`. Tool checkpoint also failed from disk
  exhaustion; no claim of completed build at that point.
- PM confirmed no Cargo/rustc in flight, removed only dev3
  codex-rs/target/debug/incremental (du8.9G). Free263MiB→6.6GiB; source/logs/other
  targets/assets untouched. CARGO_INCREMENTAL=0 debug app-server retry passed
  in1m07s, `/tmp/dev3-review-formatter-build-retry.log`; free about3.8GiB.
  Tests already passed were not repeated. Existing ld __eh_frame and
  proc-macro-error2 future incompat warnings remain.
- Diff check, exact scope and duplicate-definition/import residual checks PASS.

No full suite or new None-output event dynamic test; unchanged branch reviewed.
No wire/provider/history migration, release build or restart by owner. PM merged
via Git. Round27 non-candidates retained in code-health-audit-exclusions.md.

## Installed-effective closeout

Canonical full producer PASS from source
`ff590b7da835749966d791af9d805d6ec62eb59e`, release
`sha256:625c63827fef344a20b0d6027abcd2a09d45eadfad9815224e472a742e0a4c91`.
Candidate and installed deep/strict codesign PASS. Installed app-server hash
matches manifest `f108a6769d9a083b6f2d3fb4b66cef0df583a67dd1b84d5dfb2a125bdfb2227b`.

One complete restart completed. Control548558 current/selected/directChild all
match this release; lastDiagnostic absent. Observed chain Launcher22263 →
payload54857 → app-server54878. Active /self resumed normally. Restart tool
aborted at process handoff; independent post-restart checks prove delivery.

Six owner/reviewer full snapshots and task_started/user_message/turn_aborted
counts are JSON-identical. Baseline followed final receipts; none were awakened
during delivery. Existing tests needed no repetition after restart.

Evidence `/tmp/morpheus-review-formatter-{capsule,before,after,control}.json`,
`/tmp/morpheus-review-formatter-processes.txt`. Complete canonical producer had
no ENOSPC or extra cache cleanup; owner debug incident remains documented above.
Coverage limitations remain: no full suite or new None-output event dynamic
case; installation verification does not replace these tests.
