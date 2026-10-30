# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

None. The merged batch is at a Capsule delivery gate; do not start another
tranche until installed-effective verification completes.

## Pending Capsule Delivery

- source_range: `6e948ccfd..7626dc7c3`
  status: building_complete_runtime_capsule
  changes: Voice realtime, Self Command, panel resize, and selected-thread project-resource lifecycle ownership extracted from App; three test-only Rust surfaces removed from production compilation; compact checkpoint and active-collision reconstruction tests aligned to typed persisted/display/model-visible contracts.
  validation: All fixed reviewers PASS. Canonical voice tests 87/87, Self Command 19/19, panel/UI 152/152, project-resource/UI 182/182, app-server reconstruction 4/4, compact checkpoint 6/6, fresh compact 5/5, context-manager focused tests, and debug app-server build pass. Target Rust source warnings are eliminated; only the existing macOS linker and dependency future-incompat notices remain.
  next_action: Build and activate one complete Runtime Capsule, then verify identity, restored state, controller-owned UI paths, and console.

## Installed Runtime Slice

- release: `sha256:37ee3d5be8e8f5e745863501c95216af585b25f11a04927d8706c9d9841a5a1f`
  source_commit: `6e948ccfd58217e34e87d5b11a2b863137d9ce84`
  status: installed_effective
  committed_at: `2026-10-31`
  included_changes: External import runtime wrapper removal; Browser Annotation controller extraction; test-only initial-context helper-chain narrowing; typed external-agent import and canonical-tools compact test contracts; one file-tree live IO/lifecycle controller extracted from App while preserving preview, symbol, workspace, rendering, IPC, and pure refresh-policy ownership.
  validation: All fixed reviewers PASS. External-agent configuration tests pass 9/9; canonical-tools, compaction-tools, fresh-compact, and rollout-reconstruction focused suites pass 4/4, 4/4, 5/5, and 5/5. Canonical file-tree/controller/RightPanel tests pass 113/113; Electron local-directory-watch passes 3/3; production frontend build passes with only the existing large-chunk warning. Restart `call_ac19b9de534f4664b2f9fe0a41b07c0e` completed `committed_active`. Installed Electron restored `/self`, the completed Goal, conversation and Projects; File Preview loaded the real cwd tree; Electron UA was confirmed; renderer console contained zero errors and zero warnings.
  launcher: `externalCurrent`, `selected`, and `activeLaunch.payloadRegistration` all match release `sha256:37ee3d5be8e8f5e745863501c95216af585b25f11a04927d8706c9d9841a5a1f`; capsule metadata source commit is exact at `6e948ccfd58217e34e87d5b11a2b863137d9ce84`. Payload PID 16695 runs from the active capsule. Historical control-state supervision remains `degraded` because of older Computer Use helper/process-group residue, so supervision is not claimed clean.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- The previously stale external-agent import and canonical-tools compact assertions have been replaced with typed behavior contracts and their focused suites are green. Any remaining broad-filter failures must be evaluated independently rather than inferred from those resolved cases.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
