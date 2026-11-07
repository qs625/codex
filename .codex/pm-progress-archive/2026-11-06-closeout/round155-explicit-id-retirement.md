# Round155 unused explicit turn ID accessors

Owner dev3 commit45f66c8f767c9c7b97fa4b8eb4b605dccb91aa88 accepted and Git
merged. Basee88c26e6ab82f5b2b6f0a2378081f539a3d7122f.
Two files: thread-history/src/lib.rs and app-server-protocol/protocol/thread_history.rs,
each getter6 lines plus separator1,14 total deletions. Initial16-line estimate
corrected before verification; no scope expansion, all other bytes unchanged.

Both public active_turn_id_if_explicit methods have no repository consumers,
function items/UFCS/traits/docs/examples/tests in complete symbol inventory.
PM separately accepted unknown external Rust source-breaking cost this round;
Round151 authorization not reused, no external compatibility/performance claim.

Preserve opened_explicitly real reads/writes/state machine, identity/snapshot/
has_active/start_index/finish, both nominal builders, usage explicit-id/position
fallback and marker-before-mutation. No imports/deps/tests/lock/schema/wire/
alias/wrapper changes. Full archive/exclusions checked including nominal-builder/
new_turn gate, identity attribution and Round151's then-limited scope. No old
complete NO-GO bypassed.

Fixed reviewer candidate GO, actual PASS before Cargo, final closeout PASS.
PM read full exact diff and actual report before Git merge.
Native existing dev3 target, incremental0/devdebug0/testdebug0/j4/locked:
- Exact tests::basic_turns::active_turn_identity_tracks_empty_pending_and_finished_turns:
  1 passed,138 filtered, exit0/13.09s.
- protocol all-target check exit0/8.80s.
- app-server debug build exit0/38.95s (Cargo37.64s).
- diff check PASS; identity/check no warnings, build retains linker __eh_frame
  and proc-macro-error2 future warnings.

Evidence /tmp/round155-dev3-report.json and
round155-dev3-{identity,protocol-check,app-debug}.{stdout,stderr}.log/.guard.jsonl.
2s disk/identity guard groups7/5/19 pass, free106917773312→106911956992 bytes,
target7833324→7832060KiB. No fmt/hydrate/cache/CLI/release/restart.
Owner checkout clean. Protocol check is compilation, not tests execution;
local identity/build evidence not full explicit-state/replay/provider/recovery E2E.

Low-risk source merge pending_capsule_delivery for subsequent complete batch.
Actual installed release remains f2698625/source502b54d33; not installed-effective.
