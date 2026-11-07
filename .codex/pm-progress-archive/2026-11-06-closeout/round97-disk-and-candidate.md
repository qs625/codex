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

## Activation closeout

Resumed delivery after user-prioritized cleanup. Fresh baseline captured at
/tmp/morpheus-round97-activation-before.json after all owner followups; original
before snapshot preserved. One exact /self restart returned aborted at shutdown,
current thread resumed. Full six Done objects equal fresh baseline; counts
170/48/195/78/176/68,input1/1/1/1/3/1,abort all0.
Control548644,Launcher22263→payload59238→app-server59246,no lastDiagnostic.
Actual release7dfb5866 matches candidate. Actual manifest source
7f70a4f8b13f3b6062751f1f0c55721078a327f3 differs from original candidate ba0a07e86.
Only metadata.sourceCommit differs; all nonmetadata keys including entries,
launch,target are equal. Git source difference is3 documentation files only.
Do not claim full manifest equality or replace original candidate source.
Deep strict signature,launch entrypoint,process chain and app-server hash PASS:
2ce6ecc5c1801582ab935eeef0b0bc69db6670e993452bbcaadb92cf0e1e3163.
Round96 installed-effective,pending cleared; no test/recovery E2E claim.
Evidence /tmp/morpheus-round97-{after.json,control.json,verification.json},
activation-verify.py; df available144GiB after restart.
Progress compacted,three idle dev synchronized; empty caches not hydrated.
