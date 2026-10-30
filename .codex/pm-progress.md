# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: extract-voice-realtime-controller
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/voice-realtime-controller`
  task_type: bounded_behavior_preserving_frontend_refactor
  depends_on: installed-effective file-tree tranche and existing single global app-server notification subscription
  files: `apps/root-worker-prototype/src/App.tsx`; one voice realtime controller hook; focused tests
  base_commit: `2add17b4cad592e8ee667c7d0799d4fc93ee8d0c`
  status: ready_for_implementation
  next_action: Reconfirm the voice state-machine boundary, then extract WebRTC/media/final-transcript lifecycle behind one narrow controller while retaining App's global notification subscription and composer ownership.
  validation: Preserve media cleanup, waiter settlement, draft projection, notification ordering, start/stop/cancel/error behavior, and all existing voice UI/IPC contracts; fixed reviewer PASS before tests.
  commit: none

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
