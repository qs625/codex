# Round97: disk recovery and built candidate, pending activation

User asked to prioritize disk cleanup before candidate activation. All three
dev owners idle,tracked source clean,no Cargo/rustc or process using these
target binaries. Ran cargo clean with explicit target-dir for each dev only.
No source/asset/canonical target/active/rollback/candidate Capsule removal.
dev3 removed371570 files,93.8GiB logical;dev1 370832 files,92.1GiB;
dev2 184362 files,65.3GiB. Actual df available about11→144GiB.
Logical Cargo totals are not physical reclaimed bytes (APFS sharing).
Logs /tmp/round97-dev{1,2,3}-clean.log. No hydration. End dev1 retains exactly
historical annotation-input-inspect/generated assets;dev2/dev3 clean.
Future cache restoration needs specific task and explicit source/destination
codex-rs paths; no automatic hydration after ff.

After dev3 clean,canonical complete producer built candidate source
ba0a07e86abf14901924190884487c5a5529045f.
Release sha256:7dfb5866253acc1fc3d1bed0cf779c0e11435b8541085f6aa650295d270c8879.
Producer success,manifest equals result,entrypoint exists,deep strict signature
PASS. Candidate includes round96. Not restarted/installed: actual remains
28cccef4/sourcef233683c1. No content-equivalence claim.
Evidence /tmp/morpheus-round97-{build.log,capsule.json,before.json}.
Original before snapshot predates extra cache-closeout followups to owners;
recapture after their completion before activation,retain old baseline evidence.
No rebuild needed solely for later docs or disk cleanup. Await normal delivery
continuation: one restart,actual identity/hash/process/signature/Done snapshots.
No new stable project fact/preference beyond existing cache ownership rules.
