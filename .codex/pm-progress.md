# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: extract-file-tree-controller
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/file-tree-controller`
  task_type: bounded_behavior_preserving_frontend_refactor
  depends_on: Browser Annotation controller extraction and existing `fileTreeLiveRefresh` policy owner
  files: `apps/root-worker-prototype/src/App.tsx`; one file-tree controller hook; focused tests
  base_commit: `655e9a0f43eba37b9de3d7e656cdc99dcdb84b8f`
  status: ready_for_implementation
  next_action: Extract file-tree cache, watch, IO, fencing, reconciliation, and lazy expansion ownership into one narrow controller; obtain fixed-reviewer PASS before tests.
  validation: Preserve cwd/session/generation fencing, late watch cleanup, coalesced refresh, descendant pruning, preview/symbol/render ownership in App, and existing Electron watch behavior.
  commit: none

## Pending Capsule Delivery

- source_range: `42e77ee35..655e9a0f4`
  status: pending_capsule_delivery
  changes: External import runtime wrapper removal; Browser Annotation controller extraction; test-only initial-context helper-chain narrowing; external-agent import and canonical-tools compact test contracts aligned to current typed behavior.
  validation: All fixed reviewers PASS. External-agent configuration tests pass 9/9. Canonical-tools, compaction-tools, fresh-compact, and rollout-reconstruction focused suites pass 4/4, 4/4, 5/5, and 5/5 respectively.
  next_action: Merge the bounded file-tree controller tranche, then build one complete Capsule and verify installed state.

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
- The previously stale external-agent import and canonical-tools compact assertions have been replaced with typed behavior contracts and their focused suites are green. Any remaining broad-filter failures must be evaluated independently rather than inferred from those resolved cases.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
