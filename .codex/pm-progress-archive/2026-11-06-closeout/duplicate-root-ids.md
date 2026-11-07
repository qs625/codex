# Duplicate-root ID view retirement

2026-11-07: merged, pending complete Capsule delivery. Goal remains active.

Owner dev branch refactor/retire-duplicate-root-ids, base866463306,
commit `4295d59cd108590141d9099d0c8ead1e95b3f2be`.
Four files/nine pure deletions: thread.ts4, types.ts1, thread.test.ts3,
Panels.test.tsx1. Retired internal view duplicateRootThreadIds and its exclusive
ID map/private parameter chain. Three tests retained with only dead-field
assertions removed; no new tests/helper/state.

Caller-complete inventory found App/Panel/navigation consuming actual final tree
and summary; whole-object propagation has no key enumeration/serialization
consumer. Renderer package is private. Internal output shape is intentionally
narrowed, not claimed wholly equivalent. duplicateRootThreads/slice/sorting,
canonical root, duplicate trees, grouping/prepass and summary remain unchanged.
No wire/history/persistence/provider/runtime changes or performance claim.

Fixed /self/owner_dev/reviewer Final PASS before validation.
77 focused tests PASS: thread46, AgentTree11, Panels19, routing1. The routing
case exercises existing findProjectByRootIdentity → send payload threadId.
tsc exit0, Vite PASS (existing >500kB warning), diff check and residual searches
PASS. Static test declarations match base: thread340, Panels44; these are not
full execution counts.

Logs `/tmp/duplicate-root-ids-{thread,agent-tree,panels,routing,tsc,vite}.log`.
No full thread suite rerun, no claim that the preceding 12 known failures are
green. Project negative max lacks independent retained test; unchanged null
sentinel algorithm reviewed. No real App clicks, Rust or live model validation.
Untracked assets preserved. Round25 workflow/resources NO-GO evidence lives in
code-health-audit-exclusions.md. PM merged through Git and persisted stable rule.
