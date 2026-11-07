# Chat sidebar aggregate retirement

2026-11-07: merged and installed-effective. Continuous goal remains active.

Owner dev commit `bb13de356b0d3a2c61b9534219eb5dad06d765a1`, base
`731559766bdba7e2304c515d5935be333f767ab7`, branch
`refactor/retire-chat-sidebar-aggregate`. Four files, 173 pure deletions:
thread.ts 54, types.ts 2, thread.test.ts 114, Panels.test.tsx 3.

Retired internal Chat group statusClass/updatedAt outputs, their forest summary
pass, threadCount/dominantStatusClass/allDone facts and two exclusive helpers.
App spreads the object but production App/Panels/navigation only consume the
conversations. No serialization or wire consumer was found. This deliberately
retires the unused output contract; it does not claim the old output values
remain. Project counts/max/null sentinel, canonical-root status, tree recursion,
Chat order, placeholder identity and navigation remain in their existing owners.
No new abstraction, UI component, wire/history or runtime change.

Fixed reviewer /self/owner_dev/reviewer initial and fixture-fix final reviews PASS
before validation. Exactly one obsolete Chat aggregate test retired (precedence,
all-done/todo/empty/max/negative group output); other test cases retained.

Validation evidence:

- `/tmp/chat-sidebar-aggregate-owning.log`: thread+AgentTree 360 tests,
  348 pass/12 fail; AgentTree 11 passed.
- `/tmp/chat-sidebar-baseline-tests.log`: base thread.ts/thread.test.ts copied
  into `/tmp/chat-sidebar-baseline-731559766`, other unchanged runtime source
  dependencies symlinked; 350 tests,338 pass/12 fail. This is not a fully
  independent checkout. Exact failing-name sets matched.
- `/tmp/chat-sidebar-thread-focused.log`: 77/77 covering sidebar grouping,
  project summaries/counts, sorting, labels, root identity, tree lifecycle,
  selection and navigation.
- `/tmp/chat-sidebar-panels-final.log`: focused Sidebar/Project tests 19/19.
- `/tmp/chat-sidebar-tsc-final.log`: exit0 after removal of one overlooked
  fixture updatedAt property; fixed reviewer re-reviewed final diff.
- `/tmp/chat-sidebar-vite.log`: build PASS, existing >500kB bundle warning.
- Diff check and precise retired-field/helper residual searches PASS.

Full suite is not green. The twelve matching existing failures concern exec/
notification conversation display, stale command order, same-turn compact
history, recovered compact output, compact child lifecycle, child completion
ordering, collab recipient targeting, turn lifecycle/live child items and restored
history. Exact names and assertions remain in both logs; no unrelated fixes made.
Project negative max has no independent retained case; null-sentinel algorithm
is unchanged. No real App clicking, Rust build or performance benchmark claimed.
Focused thread tests overlap the broad suite and are not added to its count.

Historical exclusion round24 covers plugin config layers, marketplace metadata,
collaboration templates and AgentTree helper NO-GO. Untracked owner assets
preserved. PM merged via Git; stable rule persisted in project-understanding.

## Installed-effective closeout

Canonical complete producer passed from source
`14fb26cb7640250a09fc88081a24c23383bdf529`; release
`sha256:7e30a3975e7afde9b2b8595ce1037934046a0327d51d734a24d87919cb9b1e83`.
Candidate and installed deep/strict codesign verification passed. Actual
app-server hash matches manifest:
`80080268ab829a2e7dddc44eca08dd417201fae8d8e16e2925d7cb29493d8fd9`.

After one complete restart, control revision548552 has current/selected/directChild
all matching this release, no lastDiagnostic. Observed process chain:
Launcher22263 → payload47440 → app-server47538. Active /self resumed normally.
Restart tool aborted at process handoff, with delivery established by subsequent
independent verification. No test rerun was needed after restart.

Six owner/reviewer full snapshots and task_started/user_message/turn_aborted
counts are JSON-identical before/after. Baseline followed all owner/reviewer
completion receipts; none were awakened during delivery.

Evidence: `/tmp/morpheus-chat-aggregate-{capsule,before,after,control}.json`,
`/tmp/morpheus-chat-aggregate-processes.txt`. No cache cleanup/ENOSPC occurred.
107 focused cases are thread77 + Panels19 + AgentTree11; thread77 overlaps broad
suite and is not additive to it. Existing broad-suite limitations remain above.
No real App click verification or performance improvement claim was added.
