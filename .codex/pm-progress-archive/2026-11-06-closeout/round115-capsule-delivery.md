# Round115 complete Capsule delivery

Round114 owner160e53c99 Git merged and independently reviewed; same-method
18case measurement, payload1/ToolCall12 tests and app-server debug passed.
Canonical installedArtifactUpdate.cjs rebuilt frontend and release app-server
from28382c7cd9f38b560ecd5eaa060deb71537d57f7, producer exit0/ok=true.
Incoming manifest equals result, entrypoint exists, strict deep signature PASS.
One request_runtime_restart returned aborted at the exit boundary; client
restarted and /self resumed. No duplicate restart.

Actual installed acceptance:

- release sha256:eeca21bb132415ce0925e3e400a6243f7acbddb36802ae9dd211921ad957de84
- candidate/actual source28382c7cd9f38b560ecd5eaa060deb71537d57f7
- full manifest equality including metadata; selected==externalCurrent,
  directChild release, entrypoint, strict deep signature and binary hash PASS
- app-server SHA2562372ae1bb83f3f62d117eeeb0b375842bac6f0919cf271445dbd1a92c922e02d
- control548667; Launcher22263 → payload99588 → app-server99607
- lastDiagnostic null; fresh six-thread persisted full Done snapshots exactly equal

Baseline captured after all owner/reviewer final followups; no worker turn
occurred afterward. Selected six persisted snapshots and typed task/input/abort
counts are not all history or nested-tool/provider recovery E2E coverage.
Log allocation benefit remains synthetic fragment-only; production sink
formatting, upstream parsing clones and online latency are not measured.
Old same-release Launcher supervision blocker remains independent; this new
release without diagnostic does not prove it fixed.

Evidence /tmp/morpheus-round115-{build.cjs,build.log,capsule.json,before.json,
after.json,verify.py,verification.json,control.json}.
No additional stable user preference or agent rule change arose from delivery.
