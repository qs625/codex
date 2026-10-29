# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: feature-inter-agent-mentions
  owner: unassigned
  checkout: unassigned
  branch: unassigned
  task_type: frontend_typed_conversation_ui_feature
  depends_on: `docs/superpowers/specs/inter-agent-mentions.md`
  files: typed spawn/followup/child-notification conversation projection and navigation; exact scope to be assigned before implementation
  base_commit: `185085031294fbd824630cccf9da1270de5c87c7`
  status: design_complete_implementation_not_started
  next_action: Assign an available fixed owner with the spec's interaction contract, typed-source constraint and focused regression matrix.
  validation: Design commit `185085031` defines chat-native message content, lightweight `@member` navigation, separate Inspector hit targets and lifecycle/status semantics. No product implementation is claimed.
  commit: design `185085031294fbd824630cccf9da1270de5c87c7`

- id: feature-runtime-event-inputs
  owner: unassigned
  checkout: unassigned
  branch: unassigned
  task_type: frontend_typed_runtime_event_ui_feature
  depends_on: `docs/superpowers/specs/runtime-event-inputs.md`
  files: typed command/schedule input-side conversation projection and command event grouping; exact scope to be assigned before implementation
  base_commit: `185085031294fbd824630cccf9da1270de5c87c7`
  status: design_complete_implementation_not_started
  next_action: Assign an available fixed owner with the input-side source identity, command merge and audit-preservation contracts.
  validation: Design commit `185085031` places runtime-origin events on the input side, keeps typed audit items and merges command start/output/exit visually without hiding lifecycle facts. No product implementation is claimed.
  commit: design `185085031294fbd824630cccf9da1270de5c87c7`

- id: cleanup-workflow-context-budget-test
  owner: unassigned
  checkout: unassigned
  branch: unassigned
  task_type: bounded_test_contract_cleanup
  depends_on: current frontmatter-only workflow discovery rendering contract
  files: `codex-rs/workflow-api/src/lib.rs`
  base_commit: `185085031294fbd824630cccf9da1270de5c87c7`
  status: diagnosed_not_started
  next_action: Reconcile `tests::rendered_context_has_total_budget` with `render_available_workflows_body`; preserve the current product contract unless a separate product decision changes it.
  validation: The test tries to exhaust the budget with long workflow instructions, while the current renderer emits frontmatter rather than instructions. The failure is outside the spawn-history-forking diff and did not block that delivery.
  commit: none

## Installed Runtime Slice

- release: `sha256:c77416cb12d9a03778ad79bd3b5645e812ec7dc792a53102ca398363a7b154ad`
  source_commit: `78abf3004cbf89195b6c092563b09d3f11b16822`
  status: installed_effective
  committed_at: `2026-10-29T04:09:18.281Z`
  included_changes: all prior installed changes; corrected Tool Inspector ownership; real Conversation v3 Tools group/header/ordinary and command transaction rows; independent Inspector workspace surface; Browser native overlay coordination; typed selection, focus recovery and narrow-screen presentation.
  validation: Design contract commit `90167728a`; owner commit `4ef174031`; canonical merge `78abf3004`. Fixed reviewer passed after Browser overlay, focus/Escape, grouping, selection and memo-boundary fixes. Canonical focused tests passed 234/234 and production build passed. Complete schema-v2 Capsule was cold-built after cache cleanup, signed and copied with exact source commit. Restart `call_a21e23a67ac044f9a9fad4f7e401de26` completed `committed_active`. Installed Electron 37.10.3 ran from the exact release URL and showed real v3 Tools groups/rows. With File Preview active, opening and switching Tool Inspector transactions kept the cwd tree mounted and visible; one selected row remained, command output used one Inspector-local xterm, Escape closed only the Inspector and restored row focus, and console reported zero errors/warnings.
  launcher: Candidate is committed active and running. `pendingSelection` and `lastFailure` are null. Supervision remains `degraded` because historical Computer Use process-group cleanup evidence contains untracked residual processes; do not describe supervision as fully healthy and do not kill those historical processes as part of this delivery.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
