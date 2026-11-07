# Round119 complete Capsule delivery

Round118 owner54f63bedf was Git merged after actual-source measurements,
independent review,22 focused tests and app-server debug PASS.
Canonical installedArtifactUpdate.cjs rebuilt frontend and release app-server
from628435791f57baafba35f29ef0b94b1c3a588fe4; producer exit0/ok=true.
Incoming manifest equality, entrypoint existence and deep strict signature PASS.
One request_runtime_restart returned aborted at the exit boundary. Client
restarted and /self resumed; no second restart.

Actual installed acceptance PASS:

- release sha256:fcf0ecee9faedf1ed17a5ea5eb3e10444ea8018c0cf382b91e3377e54b30c8c0
- candidate/actual source628435791f57baafba35f29ef0b94b1c3a588fe4
- full manifest equality including source; selected==externalCurrent,
  directChild release and entrypoint match; strict signature and hash PASS
- app-server SHA256470bea35bbca8427578609501c3aa006ac0f11106eae05867535e8c34a61a32d
- control548670; Launcher22263 → payload4474 → app-server4482
- lastDiagnostic null; fresh six persisted full Done snapshots exactly equal

Baseline followed final owner/reviewer closeout, with no worker turn afterward.
Selected persisted status/task/input/abort snapshots are not all history or
provider/nested recovery E2E. Actual-method allocation benefit remains limited
to the measured method, without online frequency or latency claims.
Capsule contains desktop app-server, not independent TUI/CLI installation.
Old same-release Launcher classification blocker remains independent; no
diagnostic on a new release does not prove it fixed.

Evidence /tmp/morpheus-round119-{build.cjs,build.log,capsule.json,before.json,
after.json,verify.py,verification.json,control.json}.
No additional stable user preference or agent rule change arose from delivery.
