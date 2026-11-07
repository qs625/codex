# Round123 complete Capsule delivery

Round122 owner59175d3bb was Git merged after actual render before/after,
independent review,22 tests, skill-service check and app-server debug PASS.
Canonical installedArtifactUpdate.cjs rebuilt frontend and release app-server
from4fecdce4c9595e8da7fb09fcba0e3fae23f49919; producer exit0/ok=true.
Incoming manifest equality, entrypoint and deep strict signature passed.
One request_runtime_restart returned aborted at the exit boundary; client
restarted and /self resumed. No repeated restart.

Actual installed acceptance PASS:

- release sha256:3151ded4cbab1c434052f033e43e518b57275759103346f4bdb40221ffc1fb30
- candidate/actual source4fecdce4c9595e8da7fb09fcba0e3fae23f49919
- full manifest equality including source; selected==externalCurrent,
  directChild release/entrypoint match; strict signature and binary hash PASS
- app-server SHA256fed3284cd4569e74bc01ceff282874923cfdc42816f93f6781eaa4c3d5990adc
- control548673; Launcher22263 → payload11979 → app-server11987
- lastDiagnostic null; fresh six persisted full Done snapshots exactly equal

Baseline followed owner/reviewer final closeout and no worker turn afterward.
Selected persisted state and typed task/input/abort counts are not all history
or startup/provider/nested recovery E2E coverage. Render synthetic measurement
does not prove online frequency/latency. Downstream body/protocol projections
were outside its measurement boundary. Desktop Capsule is not independent
TUI/CLI installation.
Old same-release Launcher classification blocker remains; absence of diagnostic
on this new release does not prove it fixed.

Evidence /tmp/morpheus-round123-{build.cjs,build.log,capsule.json,before.json,
after.json,verify.py,verification.json,control.json}.
No new stable user preference or agent rule change arose from delivery.
