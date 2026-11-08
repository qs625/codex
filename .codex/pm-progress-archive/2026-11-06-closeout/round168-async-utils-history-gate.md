# Round168: async-utils historical gate

Limited history-gate NO-GO, independently confirmed by fixed reviewer.
Authoritative gate: 2026-10-28-pre-tool-inspector-delivery.md:668–683,
code-health-292 no_go_completed. Revisit only after product work removes a
real production consumer; do not preemptively relocate/wrap.
Its historical complete inventory covers CancelErr, OrCancelExt, sole blanket
impl, nine production calls, two dependency edges and three race/result tests;
minimum behavior-preserving after-count equals before-count.
Round5 pre-delivery:425 and Round86 history gates:19–22 are continuations,
not replacement evidence. No exact exclusions hit does not negate full archive.

Current limited surface check confirms cancellation adapter and tokio select
completion/cancellation branches remain. No current cross-repository inventory
was performed; do not claim historical caller counts remain current or this
round is caller-complete. No new consumer/ownership retirement evidence.
Zero files/API/dependency changes or public source cost. No Cargo, tests, builds,
cache/worktree mutation, commit or restart. Static test roots are not execution
or full race/provider/recovery coverage. Dev1 tracked clean at a9a2630b3,
historical untracked materials preserved.

PM initial selection had not found the authoritative full-archive gate;
immediate targeted lookup corrected the selection and stopped rediscovery.
