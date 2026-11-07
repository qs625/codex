# Round126 complete Capsule delivery

Round125 ownerb5d09c83e Git merged after independent review, actual-source
90-path allocation/contract comparison,2 tests and app-server debug PASS.
Canonical installedArtifactUpdate.cjs rebuilt frontend and release app-server
from8993c2f5b509ad26827f6b34e4f229d1f82fcd83; exit0/ok=true.
Incoming full manifest, entrypoint and deep strict signature passed.
One request_runtime_restart returned aborted at expected exit boundary;
client restarted and /self resumed. No duplicate restart.

Actual installed acceptance PASS:

- release sha256:3046725958c1fff94ac15b6069c1316cacdcf1023a6d4740a60e9e211d81c1e6
- candidate/actual source8993c2f5b509ad26827f6b34e4f229d1f82fcd83
- full manifest equality including source; selected==externalCurrent,
  directChild release/entrypoint, strict signature and binary hash PASS
- app-server SHA25632fd157723be291ae45f91ee81d414f69dac31b106122cbc05dc3196b8db8af4
- control548676; Launcher22263 → payload17535 → app-server17543
- lastDiagnostic null; fresh six persisted full Done snapshots exactly equal

Baseline followed owner/reviewer final closeout, no subsequent worker turns.
Selected persisted status/task/input/abort counts are not all history or
provider/tool execution recovery E2E. Actual synthetic helper/concrete allocation
results do not prove online frequency or latency. Capsule is desktop runtime,
not independent TUI/CLI installation.
Old same-release Launcher classification blocker remains; absence of diagnostic
on this new release does not prove it fixed.

Evidence /tmp/morpheus-round126-{build.cjs,build.log,capsule.json,before.json,
after.json,verify.py,verification.json,control.json}.
No new stable user preference or agent rule change arose from delivery.
