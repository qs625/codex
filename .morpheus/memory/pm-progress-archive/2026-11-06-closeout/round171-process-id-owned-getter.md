# Round171: ProcessId owned getter retirement

Fixed dev1 owner/reviewer candidate GO, actual diff Final PASS before Cargo,
and commit/log closeout PASS. Full historical screening found no prior complete
NO-GO for this getter; filesystem output aliases and ByteChunk/base64 diagnostics
are separate retained responsibilities.

Complete ProcessId declaration/alias/reexport, method/UFCS/function-item and
trait/caller inventory found zero into_inner consumers. Same-name calls belong
to ByteChunk, PoisonError, readers or sockets. ProcessId's real wire fields,
identity map/session/client/server/rmcp and ExecProcess borrowing consumers stay.
From<ProcessId> for String directly returns value.0 without the getter.

Commit `439c7be0d1a0d362aff47f8f9241ed0c8857e24b`, ff merged. Only lib.rs
three-line getter plus blank line removed (-4/+0). Preserve all other methods,
traits/blanket conversions, serde/derives/private field, ByteChunk, FS aliases
and tests. PM explicitly accepts external getter calls/function-item Rust source
break through both public type paths; no external compatibility/performance claim.

Validation serial jobs2/incremental0/devdebug0/testdebug0, all exit0:

- locked protocol lib tests: actual 3 passed, 0 filtered, 18.12s.
- locked protocol all-target check: 8.63s.
- locked app-server debug build: 60.68s.

Logs `/tmp/round171-dev1-validation/{report.json,test.log,check.log,build.log}`.
Test/check no warnings; build existing __eh_frame/proc-macro-error2 warnings.
RAM38654705664bytes/nativearm64; target10086392→10234108KiB,
free85254299648→85087383552bytes. No hydration or owner release build.
Three lib tests cover FS JSON/HTTP timeout, not getter-specific behavior or
exec/recovery E2E. No mirror test added.

Canonical complete frontend/release app-server Capsule build exit0; one restart.
Release `sha256:bff784ef4c0a816a335a3024bae5da4b076e540aee1726ef14a4d40b204a3d40`
is unchanged in content. Candidate source45b5bdfd7880817453ab1ee9badb59d21974c528;
actual manifest sourcea9bf47920402e8c8bd69b550049078b44af35cfb remains old.
Manifest differs only in metadata; entries/launch/target match. Signature,
entrypoint and app-server hash
`3e92b9d3c07cb73716591491f5abe676b3938b05c4aa2c1782b5a5bf2a756f25` PASS.
Thus installed-content-equivalent, not new payload content or updated artifact
origin, and not byte-equal manifest.

Control548708, Launcher22263 → payload11511 → app-server11519, unique chain.
Known same-release supervisor_retry/exit0 repeated at 2026-11-08T00:34:21.868Z;
automatic relaunch succeeded and /self resumed. Shell delivery gate remains,
not a new getter regression or repaired supervision claim.
Six post-closeout Done status/model/path records, full rollout hashes/bytes and
typed event counts exactly equal before/after. No necessary test rerun.
Evidence /tmp/morpheus-round171-{build.cjs,build.log,capsule.json,before.json,
after.json,verification.json,control.json}; snapshot.py and verifier reused
from round167 (verifier round path substituted to round171 in memory).
Three idle devs synchronized; historical user materials preserved.
