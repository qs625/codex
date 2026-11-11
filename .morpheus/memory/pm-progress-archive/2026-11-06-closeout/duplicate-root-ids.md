# Duplicate-root ID view retirement

2026-11-07: merged and installed-effective. Goal remains active.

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

## Installed-effective closeout

Canonical full producer PASS from source
`6670ccececbad776bc374287505678d2ce9db7e4`, release
`sha256:73ce843cb6a3f0eb9447b968c0aa24e743001484640434c212fa16995655f732`.
Candidate and installed deep/strict codesign PASS. Installed app-server SHA256
matches manifest `80080268ab829a2e7dddc44eca08dd417201fae8d8e16e2925d7cb29493d8fd9`.

After one complete restart, control revision548555 has current/selected/directChild
all on this release, no lastDiagnostic. Process chain Launcher22263 →
payload51019 → app-server51033. Active /self resumed. Restart tool aborted at
process handoff; subsequent independent verification proves delivery.

Six owner/reviewer full status snapshots and task_started/user_message/
turn_aborted counts are JSON-identical. Baseline followed all final owner/
reviewer receipts; no subsequent followup awakened them during delivery.

Evidence `/tmp/morpheus-duplicate-root-{capsule,before,after,control}.json` and
`/tmp/morpheus-duplicate-root-processes.txt`. No test rerun needed after restart.
No cache cleanup or ENOSPC in this batch. Existing coverage limitations above
remain; installation does not establish real App clicking or performance gains.
