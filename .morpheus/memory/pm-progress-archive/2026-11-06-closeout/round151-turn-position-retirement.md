# Round151 unused active turn position accessors

Owner dev3 commit30212f81c1cb0552271d5bbe98ae6120206856ef accepted and Git
merged. Base20bcb7584c146c52ed7320d0d6c66bc333c278b2.
Two files, exactly22 deletions: thread-history/src/lib.rs8 and
app-server-protocol/src/protocol/thread_history.rs14. Other bytes unchanged.

Both public active_turn_position methods and dedicated docs retired. Complete
symbol inventory has no calls/function items/traits/docs/examples/test consumers.
Keep active_turn_identity, snapshot, finish, other getters, both nominal builders,
usage owner position fallback and marker-before-mutation. No wrappers/aliases,
imports/dependencies/tests/lock/schema/wire changes. PM explicitly accepted
unknown external Rust source-breaking cost, not claiming external compatibility.
No runtime performance benefit claimed.

Full archive/exclusions checked including pre-tool-inspector performance
578458c42 identity addition/full snapshot retention, streaming/low-retention/
reverse rebuild exclusions and nominal-builder/new_turn gates. None reopened.
Fixed reviewer candidate GO, actual PASS before Cargo and final closeout PASS.
PM read full exact diff and report before Git merge.

Native dev3 target, incremental0/devdebug0/testdebug0/j4/locked:
- tests::basic_turns::active_turn_identity_tracks_empty_pending_and_finished_turns:
  exactly1 passed,138 filtered, wall23.92s.
- app-server-protocol --all-targets check exit0,15.19s.
- app-server debug build exit0,38.87s (Cargo36.93s).
- diff check PASS; identity/check no warnings. Build existing linker __eh_frame
  and proc-macro-error2 future warning retained.

Evidence /tmp/round151-dev3-report.json and
round151-dev3-{identity,protocol-check,app-debug}.{stdout,stderr}.log/.guard.jsonl.
2s disk/identity guards passed, free107802644480→107455381504 bytes,
target7513256→7833324KiB. No fmt/hydrate/cache/release/CLI build.
Owner checkout clean. Desktop installed-effective through Round152 complete
Capsule delivery; actual identities in round152-capsule-delivery.md.
All-target check is compilation, not protocol tests execution or replay/provider/
recovery E2E. Candidate and actual source must remain distinct if payload unchanged.
