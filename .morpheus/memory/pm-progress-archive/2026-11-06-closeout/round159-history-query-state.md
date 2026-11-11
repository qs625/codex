# Round159 unused history queries and dedicated state

Owner dev3 commitc8f90e341425488d3a11475151a84548f39298cc accepted and Git
merged after PM full actual diff/report inspection and fixed final review PASS.
Basef1f67495c0c20596b853984ef6c7468f8076c6e2.
Eight files, exactly24 deletions; all other bytes unchanged.

Complete remaining-query inventory retires two active_turn_start_index methods
and protocol has_active_turn. Both PendingTurn.rollout_start_index fields have
no other reads, so dedicated docs, constructor and rebind assignments retire
together. Preserve real thread-history has_active production consumers,
identity/snapshot, both nominal builders and all mutations, current/next rollout
indices, UUID/flags, id/turn_id_bound, compaction/checkpoint rebind and return.
rollout-api SnapshotTurnState.active_turn_start_index is a distinct live fork
truncation fact, untouched. No tests/import/deps/lock/schema/wire/wrappers changed.

Full archive/exclusions checked: Round43 forbids merging new_turn/PendingTurn
constructors and nominal/real timing changes; this independent sole-read
state retirement does neither. Round151/155 authorizations not reused.
PM accepts three public method source breaks, private layout and public builder
size/alignment/layout observable costs. No external Rust equivalence, size
reduction or runtime performance claim. No Debug/Serde/wire projection changes.

Important correction: candidate and initial reviewer incorrectly treated
protocol/thread_history/tests/mod.rs children as reachable. Root thread_history.rs
does not declare/include that directory. Its late/turn_state/snapshot tests are
orphaned. Prior snapshot “real test consumer” claim withdrawn; no connected direct
snapshot test proven. Keep snapshot under historical full-snapshot gate/brief.
No orphan exact commands ran, no zero-match results counted. No tests connected/
deleted this round. Further orphan-test audit is a separate queued item.

Actual diff and revised matrix passed fixed reviewer before Cargo:
- thread-history identity exact1 PASS;
- thread-history late restores/ignores context exact each1 PASS;
- thread-history compaction marker rebind exact1 PASS;
- connected protocol::tests::thread_and_turn::thread_history_ group15 PASS,
  244 filtered. Includes rebind/authority/prefix/schedule/legacy assertions.
- protocol all-target check exit0/8.82s; app debug exit0/39.01s (Cargo37.23s).
Total19 tests. Group is not assertion-equivalent to orphan tests or direct
snapshot coverage. No full state machine/replay/provider/recovery E2E claim.

Native existing dev3 target incremental0/devdebug0/testdebug0/j4/locked.
Evidence /tmp/round159-dev3-report.json and per-command stdout/stderr/guards.
2s identity/disk groups8/2/2/2/7/5/19 pass, free106439954432→106381430784 bytes,
target7832060→7879640KiB. Tests/check no warnings; build retains linker
__eh_frame and proc-macro-error2 future warnings. No fmt/hydrate/cache/release/CLI.
Tracked/untracked clean after commit; final reviewer verified evidence/bytes.
Desktop installed-effective through Round161 complete Capsule delivery.
Actual identities and bounded restart proof in round161-capsule-delivery.md.

Subsequent Round160 separately restores two protocol active-current snapshot
tests and executes them; this supplements rather than retroactively changes
Round159's original corrected coverage limits.
