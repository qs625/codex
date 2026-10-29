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
  depends_on: `docs/superpowers/specs/spawn-followup-collaboration-ui.md`
  files: typed spawn/followup/child-notification conversation projection and navigation; exact scope to be assigned before implementation
  base_commit: `c9cb0825d0b02cba03b70c0064aeeaab62355513`
  status: design_complete_implementation_not_started
  next_action: Assign an available fixed owner with the authoritative nine-state story, independent Inspector ownership and typed-source constraint.
  validation: Design commit `c9cb0825d` defines chat-native spawn/followup/lifecycle messages, ordered content parts, member navigation, independent Tool Inspector selection, long-message disclosure and durable replay across nine full-product states. No product implementation is claimed.
  commit: design `c9cb0825d0b02cba03b70c0064aeeaab62355513`

- id: fix-persistent-init-context-panel
  owner: ui_design
  checkout: none
  branch: main
  task_type: rightpanel_ui_bugfix
  depends_on: current typed injected-context projection and Context Inspector renderer
  files: design spec and assets first; implementation expected in `App.tsx`, `RightPanel.tsx`, context inspector state/tests and styles
  base_commit: `c9cb0825d0b02cba03b70c0064aeeaab62355513`
  status: design_in_progress
  next_action: Complete the thread-scoped persistent Init Context panel contract, then assign a fixed frontend owner for implementation and installed-state delivery.
  validation: Installed code proves the current rail entry is disabled without `selectedInjectedContextItem`, active view falls back to Thread Analysis, and only a conversation selection can instantiate the panel. This is a selection-driven temporary Inspector, not the requested persistent view.
  commit: none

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

- release: `sha256:50aa76df0ada119400a94240b0b1aa928b11f0633d46782022e203243bf8af3d`
  source_commit: `6efc1788957e25208104b5613d4ea22e90b83b59`
  status: installed_effective
  committed_at: `2026-10-29T04:54:06.428Z`
  included_changes: all prior installed changes; ordinary/mixed Conversation v3 Tools groups now default collapsed; explicit per-conversation open choices survive lifecycle updates and virtualization; ordinary Tools cards reuse the exact agent message content column; inter-agent projection and independent Inspector ownership remain unchanged.
  validation: Design amendment commit `ab0b0f3b2`; owner commit `f74a46b4b`; canonical merge `6efc17889`; fixed reviewer final PASS. Canonical focused combination was 180/181 with all changed-area tests passing; the sole failure remains the pre-existing compact/context 300px virtualization fixture. Production and complete release Capsule builds passed with existing warnings only. Restart `call_501c28634ab140c98b7d5dee7bcf9836` completed `committed_active`; capsule metadata source commit is exact. Installed Electron 37.10.3 showed all ordinary groups initially `aria-expanded=false` with hidden bodies. Four measured Tools cards and agent messages matched exactly at `x=334,width=903,right=1237`; each used the shared 42px leading column and 14px row gap. Expand/select/collapse retained selection and the independent Inspector; Escape closed only Inspector, preserved weak selection and focused the collapsed header. Console reported zero errors/warnings.
  launcher: Candidate is committed active and running. `pendingSelection` and `lastFailure` are null. Supervision remains `degraded` because historical Computer Use process-group cleanup evidence contains untracked residual processes; do not describe supervision as fully healthy and do not kill those historical processes as part of this delivery.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
