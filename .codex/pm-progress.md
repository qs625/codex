# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: feature-app-annotate-to-self
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `feature/app-annotate-self`
  task_type: app_shell_annotation_workflow_feature
  depends_on: exact `/self` project/thread contract and a controlled annotation/review capability
  files: `electron/appAnnotation.cjs`, its tests and main/preload wiring; `src/components/AppAnnotation.tsx`, its tests, App entry, electron types and styles
  base_commit: `43c5b411ee`
  status: implementation_rework_in_progress
  next_action: Designer clarifies the safe reduced contract and obtains its reviewer PASS; owner implements the dedicated durable delivery store plus typed AppAnnotation positive-history reconciliation, with post-dispatch absence remaining unresolved/blocked, then obtains fixed code reviewer PASS.
  validation: Final design is `.morpheus/design/annotate-self/review.html` at `6aa6e88fa`; its own fixed child reviewer passed the third round with 0 P0/P1/P2. Implementation `f0027a8eda` previously passed 141/141 focused tests and code review, but read-only audit confirmed a P1: post-dispatch cancel can lose identity while `turn/start` succeeds. Architecture audit then proved native turn submission has no authority that can atomically persist clientRequestId with durable turn acceptance; a mapping table would permit false-positive/false-negative half states. PM rejected a new AppAnnotation admission inbox/drainer as disproportionate and selected the safe reduced contract: pre-dispatch can be confirmed unsubmitted; post-dispatch reconciliation is positive typed-history evidence or durable unresolved/blocked, never absence-as-negative or automatic retry.
  commit: final design `6aa6e88fa`; implementation base `f0027a8eda74f0ff5703483ac4ab60cd00f4e05b` with canonical merge, rework pending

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
  validation: Design commit `c9cb0825d` defines chat-native spawn/followup/lifecycle messages, ordered content parts, member navigation, independent Tool Inspector selection, long-message disclosure and durable replay across nine full-product states. HTML-only review board commit `cf54f218c` passed Playwright validation with 9 storyboard steps, 27 loaded images, responsive single-column layout and zero console errors/warnings. No product implementation is claimed.
  commit: design `c9cb0825d0b02cba03b70c0064aeeaab62355513`; review board `cf54f218c8`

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

- release: `sha256:97af6566e5146275c8a956f1347e0ac9ef1eb484791a3a6ff88a465ab67e003b`
  source_commit: `fe667fbafdbeaf5df5df4c6d619d45802d66adf5`
  status: installed_effective
  committed_at: `2026-10-29T05:59:25.375Z`
  included_changes: all prior installed changes; Context Inspector is now an always-enabled, thread-scoped persistent `Init Context` RightPanel route with atomic typed snapshot selection, latest default, conversation section deep-links, new-snapshot notice, per-thread preferences, copy/a11y, unavailable recovery and narrow drawer behavior.
  validation: Design commit `e18096785`; owner commit `727037d3a`; canonical merge `fe667fbaf`; fixed reviewer final PASS after refresh-gate, timestamp conversion, copy and fixture corrections. Canonical focused tests passed 245/245; production and full release Capsule builds passed with existing warnings only. Restart `call_8a5a44b36ff9471c83a6ccc367d01688` completed `committed_active`; capsule metadata source commit is exact. Installed Electron 37.10.3 showed an enabled `Init Context` rail entry with no Close control, loaded the real post-compaction typed snapshot and selector, and preserved the active route and exact snapshot across reload. Selecting a tool transaction opened the independent Tool Inspector while Init Context remained active, mounted and unchanged; Escape closed only Tool Inspector and retained Init Context plus weak tool selection. Console reported zero errors/warnings.
  launcher: Candidate is committed active and running. `pendingSelection` and `lastFailure` are null. Supervision remains `degraded` because historical Computer Use process-group cleanup evidence contains untracked residual processes; do not describe supervision as fully healthy and do not kill those historical processes as part of this delivery.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
