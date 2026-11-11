# Run-config and MCP authority closeout

Installed-effective on 2026-11-07. Continuous code-health goal remains active.

## Scope and independent review

Both owners started from `06fc5a876680ee5fab20a8f2973435d7a45ef165`.
Fixed independent reviewers returned final PASS before validation.

- owner_dev, `refactor/retire-run-config-provenance`, commit `04def0f61`:
  runConfig.ts and runConfig.test.ts, ten pure deletions. Retired private
  RunConfigDisplaySummary.provenance, five writes and four expected fields.
  All test cases remain. Labels, selection, provider-null, availability fallback,
  current-only selection and Apply gates retain their existing behavior.
- owner_dev_3, `refactor/mcp-exposure-authority`, commit
  `955c4c732753cea42982168e9ae284c5cc8530be`: tool_exposure.rs, lib.rs and
  service.rs, 19 additions/12 deletions including a 15-line identity test.
  mcp-service-api owns McpToolExposure; the service preserves its public
  re-export and returns the builder value directly. Duplicate DTO/projection
  retired; thresholds, Apps/Computer Use, deduplication and deferred Option
  semantics remain unchanged. PM integrated both through Git merge.

## Validation and limits

- Frontend: runConfig/Picker/controller 48 tests and focused Panels pending
  Apply test 1; total 49. TypeScript zero diagnostics, Vite and diff checks PASS.
  Logs: `/tmp/run-config-provenance-{tests,panels,tsc,vite}.log`.
- MCP: six tool_exposure tests PASS, 142 filtered; API cargo check and debug
  app-server build PASS, including downstream thread-service compilation.
  Logs: `/tmp/dev3-mcp-exposure-{tests,api-check,app-server}.log`.
  First successful test output was truncated; incremental rerun retained the
  complete log and does not count as six additional tests.
- Total distinct focused tests: 55. Full canonical Capsule producer PASS.
- Identity test covers bidirectional API/service assignment and Some(empty);
  it does not directly invoke the builder/trait. Production direct return is
  covered by compilation. Existing five algorithm tests remain.
- API derives Clone/Debug/Default are a capability superset; nominal identity
  unification was explicitly accepted. Repository-external trait coherence and
  type_name dependencies are unknown. No real MCP connection integration,
  whole-crate suite or performance benchmark was claimed.
- Git-panel and permissions parser/error candidates remained NO-GO; detailed
  round-23 evidence is in code-health-audit-exclusions.md.

## Complete installed Capsule

- Source: `0fd447212164702dbb876da48dba15f7dc125def`.
- Release: `sha256:bcb328b9a44463d4ef8d5dbd7acdbad101909de4784d8693dcc53ddf4cdae444`.
- Control revision 548549; current/selected/directChild release agree;
  lastDiagnostic null.
- Process chain: Launcher 22263 → payload 44525 → app-server 44546.
- Installed deep/strict signature verification PASS; app-server manifest hash
  equals actual `80080268ab829a2e7dddc44eca08dd417201fae8d8e16e2925d7cb29493d8fd9`.
- Six owner/reviewer complete status snapshots and task_started/user_message/
  turn_aborted counts are JSON-identical before/after. Baseline was collected
  after final owner receipts; no additional owner followup was sent afterward.
- Active /self resumed normally. Restart tool aborted at process handoff;
  independent post-restart evidence establishes successful delivery.
- Evidence: `/tmp/morpheus-runconfig-mcp-{capsule,before,after,control}.json`
  and `/tmp/morpheus-runconfig-mcp-processes.txt`.
- No cache cleanup or ENOSPC in this batch. Untracked design/generated assets
  remain preserved. Documentation-only closeout needs no further restart.
