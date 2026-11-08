# Round206 installed delivery

Complete canonical frontend/release app-server Capsule produced and activated.
Candidate and actual source: `7883e7c6312f5a99b7c423947ef91dec5175277f`.
Product commit: `945f58d74bc9c9a1defe1dff4317cce3f656f323`, Git merged.

- Release: `sha256:bc69e7c2c7f3768a668b3a286bf58de94ed7fd21531a437f5bd1e983bd1c8b43`.
- Control revision548764; Launcher22263 → payload95294 → app-server95373.
- Full manifest equality including metadata, signature and entrypoint PASS.
- App-server SHA256: `8d564ba4a293cebb4e5a7b83d63b887c869911773264061cb2cc38264b0ec52a`.
- Six Done full persisted statuses/provider/model/path, rollout hash/bytes and
  all task/input/abort counts exactly equal before/after.
- Active `/self` resumed through normal restart recovery input.
- Independent dsh5788 remains available (unauthenticated HTTP401).

Formal before baseline was sampled after owner/reviewer closing followups.
Original provisional baseline retained separately; formal and provisional
snapshots were exactly equal. No completed thread was sent a fake test input.
New-release diagnostic null does not repair old same-release supervisor_retry.

Evidence: `/tmp/morpheus-round206-{build.cjs,build.log,capsule.json,before.json,after.json,control.json,verification.json}`;
provisional baseline `/tmp/morpheus-round206-before-provisional.json`.
Strict verifier reused round167 logic with only evidence basename changed.
Raw implementation evidence is durably archived at
`/Users/bytedance/.morpheus/analysis-artifacts/round206-completed-agent-followup`,
with adjacent `.archive-manifest.json`; PM independently verified all70 file
sizes/SHA256 against original directory. results.json24 entries are execution/
diagnostic records, not24 passing tests.

Registry44/new real-cold durable positive and safety15/18 PASS; three failures
independently match exact base. Root-retained behavior, original incident live
state and full provider/process-restart recovery E2E remain unproven.
See [implementation](round206-native-cold-followup.md) and
[checkpoints](round206-validation-checkpoints.md) for API costs and limits.
Composer design may resume real installed-host validation; no UI implementation
approval follows from this delivery.
