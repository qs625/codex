# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: repair-external-agent-import-test-contract
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `test/external-agent-import-contract`
  task_type: bounded_test_contract_repair
  depends_on: current initialization/history projection and external import request behavior
  files: `codex-rs/app-server/tests/suite/external_agent_config.rs`; production code only if evidence proves a real regression
  base_commit: `fab7846e6`
  status: diagnosis_in_progress
  next_action: Derive the current authoritative thread-item ordering and compact request contract, repair only stale assertions/fixtures, obtain fixed-reviewer PASS, and restore the external-agent filter to green.
  validation: Both failures reproduce on pre-refactor canonical baseline; do not change production behavior merely to satisfy fixed indices or obsolete request counts.
  commit: none

- id: audit-next-frontend-code-health-tranche
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `audit/frontend-code-health-next`
  task_type: read_only_code_health_discovery
  depends_on: Browser Annotation controller extraction complete
  files: Root Worker frontend/Electron only; no implementation until PM selects a bounded tranche
  base_commit: `fab7846e6`
  status: discovery_in_progress
  next_action: Identify at most three remaining high-leverage duplicate/overwide/dead ownership candidates, explicitly excluding UI redesign and already-cleaned annotation boundaries.
  validation: Each candidate must include concrete caller evidence, before/after ownership, minimum scope, regression matrix, and net complexity reduction.
  commit: none

- id: repair-canonical-tools-compact-test-contract
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `test/canonical-tools-compact-contract`
  task_type: bounded_test_contract_repair
  depends_on: current typed TurnContext/display snapshot ordering
  files: focused thread-service canonical-tools/compact tests; production code only if evidence proves a real regression
  base_commit: `fab7846e6`
  status: diagnosis_in_progress
  next_action: Determine why `compact_without_persistence_keeps_existing_canonical_tools_once` expects a final TurnContext that current production no longer emits, then repair the stale test or report a real behavior defect with evidence.
  validation: Preserve canonical tools exactly once, current initialization identity, compact history semantics, and all production paths; no assertion weakening without a stronger typed invariant.
  commit: none

## Pending Capsule Delivery

- source_range: `f82e6793e..fab7846e6`
  status: pending_capsule_delivery
  changes: External import runtime wrapper removal; Browser Annotation controller extraction; test-only initial-context helper-chain narrowing.
  validation: All fixed reviewers PASS. Canonical frontend/Electron/build and thread-service focused validation passed; external-agent filter remains 7 passed / 2 baseline-failed with both failures independently reproduced before the refactor.
  next_action: Restore the two known test contracts, merge any selected fourth-round tranche, then build one complete Capsule and verify installed state.

## Installed Runtime Slice

- release: `sha256:6136e8129e2e7cd24c67295c99115112cd626f86a4523246c32134353eb9b817`
  source_commit: `42e77ee350690cbf50ac48755e597347c372c255`
  status: installed_effective
  committed_at: `2026-10-30`
  included_changes: Six behavior-preserving code-health tranches on top of the prior installed slice: one MCP configured-server capability owner; removal of Annotation dead session/API compatibility surface; workflow discovery budget test aligned to frontmatter-only rendering; removal of single-implementation catalog runtime wrappers while retaining provider-neutral descriptor ownership; one App DOM legacy ordinal/comment normalization owner; response-only initial-context wrapper removed from production compile/API surface.
  validation: Fixed reviewers PASS for all six tranches. Canonical workflow-api tests passed 22/22; MCP refresh/processor/status/OAuth coverage passed; catalog processor and model-list coverage passed; initial-context/fresh-compact/rollout-reconstruction focused tests passed; frontend annotation/send suites passed; real-Chromium annotation regression passed; production frontend builds and debug app-server builds passed. The complete Runtime Capsule built from canonical main and restart `call_9fed215103f449f084b1181cc30a1b9f` completed `committed_active`. Installed Electron restored the active goal and `/self` conversation, loaded Projects and catalog-backed UI, and displayed Current Init Context with 12 sections and 59 tool specifications; console verification found zero errors and zero warnings.
  launcher: `externalCurrent`, `selected`, and `activeLaunch.payloadRegistration` all match release `sha256:6136e8129e2e7cd24c67295c99115112cd626f86a4523246c32134353eb9b817`; capsule metadata source commit is exact at `42e77ee350690cbf50ac48755e597347c372c255`. Payload PID 54790 runs from the active capsule. Historical control-state supervision remains `degraded` because of older Computer Use helper/process-group residue, so supervision is not claimed clean.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- The broad thread-service `compact` test filter has multiple pre-existing assertion failures, including `compact_without_persistence_keeps_existing_canonical_tools_once`; focused initial-context, fresh-compact, and rollout-reconstruction coverage passed, and the code-health diff did not alter the test-only wrapper body. Treat the broad failures as separate test-contract/runtime debt before relying on that suite as a global gate.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
