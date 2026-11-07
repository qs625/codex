# Round131 workspace metadata ownership

Candidate generated from current concrete same-field private DTO cluster:
turn-metadata/src/lib.rs WorkspaceGitMetadata and TurnMetadataWorkspace plus
their sole identity From. Dev2 base b24f292b8; fixed reviewer candidate GO.
PM read source and historical gates, then authorized two-file implementation,
not Cargo/tests/formatting/build yet.

Historical exclusion round16 (exclusions312–335) retains git-info collect versus
turn metadata distinct fields/sampling times, origin versus full fetch map/dirty
snapshot, and GitInfo to ApiGitInfo typed/schema projection. This candidate
does not touch those cross-owner responsibilities. Old10-28 archive716–726
retires an unused get_git_remote_urls wrapper while retaining real turn consumers.
No previous complete NO-GO for this same-module sampled-result DTO closure.

Proposed: keep TurnMetadataWorkspace with existing Clone/Debug/Serialize/Default,
field declaration order and serde attrs. Move original is_empty to it, change
two producers/bag parameter/fetch return and insert directly; delete duplicate
WorkspaceGitMetadata and From. No new helper, API, trait, dependency or schema.
No clone optimization or performance claim.

Preserve allNone versus Some(false)/Some(empty map)/Some(empty hash); root None
omits workspace, root Some plus nonempty metadata inserts original root. Keep
the direct-header early None condition, ASCII serializer errors, lossy path,
BTreeMap order, base metadata, join sampling, task/root/empty gates, locks/Poison,
successful serialization before update, cancellation and client metadata merge.
Connected tests should assert independent full JSON and ASCII bytes, omission,
sentinels and ordering, without new sampling stubs or harness.
Existing eight tests include real git clean false/Unicode header plus seven
state sandbox/source/time/MCP/client-reserved merge cases; inventoried, not yet
run this round. No full provider/timeout/concurrent recovery E2E claim.

Actual two-file diff: lib.rs +10/-27, tests.rs +104. Fixed reviewer Final PASS;
PM read complete actual diff before authorizing serial lib tests and app-server
debug build, --locked and CARGO_INCREMENTAL=0. No formatting or cache hydration.
Reviewed SHA256 lib a5d54b077a1c8c09bf5399c9fe5526244b64ccff15de9618af651279a4e7ac55;
tests a2e4cc0187f4388ec5765c90d92b6498d251952f3a2b65b58b32c0c659f82340;
lock f142bb52cad65d0191922c8de0f9392194fd156709cb2db301b471308036a011.
Two new connected tests use seven root/Option/sentinel cases and full independent
ASCII/parsed JSON golden for Unicode and field/map ordering.
Validation: all 10 lib tests passed (0 failed/ignored/filtered), compile38.90s,
execute0.27s. App-server debug build exit0 in23.73s. ld __eh_frame >16MB and
proc-macro-error2 future-incompat warnings retained, not warning-free.
Logs /tmp/round131-dev2-{tests,build}.{stdout,stderr}.log and disk.log.
Minimum sampled free space127727173632 bytes (118.955GiB), all guards passed.
Fixed reviewer final closeout PASS before owner commit, no source drift.
Owner commit5bbd87d243b3dc460ace82d03e2ff8312554c65b, two files only, clean.
PM inspected committed product diff, accepted connected tests and merged by Git.
Desktop installed-effective through Round132 complete Capsule delivery;
actual identity and bounded restart evidence in round132-capsule-delivery.md.
