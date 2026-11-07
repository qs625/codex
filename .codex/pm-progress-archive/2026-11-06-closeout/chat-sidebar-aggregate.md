# Chat sidebar aggregate retirement

2026-11-07: merged, pending_capsule_delivery. Installed bcb328b9 still precedes
this change. Continuous goal remains active.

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
