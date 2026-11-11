# Round199 complete Capsule delivery

R197 product597a60be7965676a26ff555c5097779bfd7c374c and R198
product1f01e02312bea187020fb1b3f6d80906c890dec0 are installed-effective.
Both fixed-owner/reviewer tranches were Git merged; focused tests/debug passed.
Relative to installed R196 sourceb46f52a5a, product changes are only merge.rs
+6/-7: four redundant Option source checks and hit-only temporary key clone.
No API/DTO/dependency/merge-policy changes. Their original coverage limitations
and allocation/OOM timing qualifications remain in their respective archives.

PM owner_main/canonical main, base/source
a70b7592b1f44d032afa503d4ea234884780c88a. Complete authoritative
installedArtifactUpdate.cjs producer via /tmp/morpheus-round199-build.cjs,
command2639 exit0; frontend pnpm build plus release app-server, jobs2,
incremental0. No debug payload substitution/cache hydration/clean.
Whole producer took about13 minutes; its normal captured command output is not
streamed, so empty build log during compilation was not failure evidence.

Exact /self request_runtime_restart returned aborted during normal handoff.
User confirmed client restart; PM then ran fresh snapshot and existing verifier
in memory with round167→round199. Both commands exit0. No tests/build repeated.
Candidate and actual manifest fully equal including metadata.

- release sha256:bfa047dbf96aa87336664cde17d0f1c34745e4dd00d146f171965d0169a952f9
- candidate/actual source a70b7592b1f44d032afa503d4ea234884780c88a
- control revision548755; Launcher22263 → payload97039 → app-server97047
- app-server SHA256 914f24c5bff6a78a44655fd8abe3d11e082dbb8eeb2fe178069633ce82a9856f
- selected==externalCurrent==directChild release; entrypoint/path/hash and
  deep strict codesign verification PASS; exactly one matching child server
- new-release diagnostic null; this does not repair old same-release
  supervisor_retry/exit0 shell issue
- six Done full persisted snapshots equal, including statuses/model/path,
  full rollout hashes/bytes and every typed event count; active /self resumes

Formal baseline captured after all owner/reviewer final followups. Preflight
also retained; dev3 histories naturally differ from R196 due R197/R198 work,
not from this restart. Formal before/after are byte-for-byte equal as JSON data.
This proves this desktop Capsule transition, not general provider/network or
sandbox safety E2E. R184 exact baseline/after V8 sandbox artifact404 remains.
Desktop Capsule has no standalone CLI installation claim.

Evidence /tmp/morpheus-round199-{build.cjs,build.log,capsule.json,preflight.json,
before.json,after.json,control.json,verification.json}.
R197/R198/R199 completed queue records removed during this closeout.
Stable rules clarified temporary Some-empty oracle versus permanent coverage;
no new user preference or agent-rule change required.
