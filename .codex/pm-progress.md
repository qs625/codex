# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: design-app-annotate-revision-6
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `feature/app-annotate-revision-6`
  task_type: frontend_annotation_ui_correction
  depends_on: installed Revision 5 and `.morpheus/design/annotate-self/review.html`
  files: `.morpheus/design/annotate-self/review.html`; sidebar global chrome; AppAnnotation controller; composer normal-flow annotation draft card; focused styles, fixtures and tests
  base_commit: `11532c4a1`
  status: merged_pending_capsule_delivery
  next_action: Include this canonical merge in the combined Runtime Capsule, then run installed-state storyboard acceptance for the global Annotate action, prospective/committed ordinal transition, normal-flow composer card, cancellation cleanup and thread isolation.
  validation: User explicitly approved the revised authoritative board. Owner focused tests passed 72/72, the real-Chromium app annotation regression passed 1/1, the frontend production build passed, and the fixed independent reviewer gave final PASS after the thread-switch isolation fix.
  commit: Revision 6 `d810d4172`; prospective ordinal correction `3407bf7a4`; owner `aa7bdbefb`; canonical merge `a41eaa0b6`

- id: design-inter-agent-message-bubbles
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `feature/inter-agent-message-bubbles`
  task_type: frontend_conversation_ui_correction
  depends_on: installed display-only inter-agent messages and `.morpheus/design/inter-agent-chat/review.html`
  files: `.morpheus/design/inter-agent-chat/review.html`; Conversation inter-agent avatar/bubble rendering; identity metadata projection; focused styles, fixtures and tests
  base_commit: `11532c4a1`
  status: merged_pending_capsule_delivery
  next_action: Include this canonical merge in the combined Runtime Capsule after the revised Annotate tranche is approved and merged, then run installed-state storyboard acceptance.
  validation: User explicitly requested normal-message-like avatars and message bubbles. The redesign must not reintroduce You/Parent labels, direction headers, full agent paths, lifecycle rows, composer recipient behavior or heavy audit cards.
  commit: design `e9200e023`; owner `c37ff8b4a`; canonical merge `72d884959`

- id: feature-runtime-event-inputs
  owner: unassigned
  checkout: unassigned
  branch: unassigned
  task_type: frontend_typed_runtime_event_ui_feature
  depends_on: `docs/superpowers/specs/runtime-event-inputs.md`
  files: typed command/schedule input-side conversation projection and command event grouping; exact scope to be assigned before implementation
  base_commit: `185085031294fbd824630cccf9da1270de5c87c7`
  status: design_complete_awaiting_user_approval
  next_action: Present the authoritative design and implementation scope to the user; do not assign an implementation owner until the user explicitly approves this design.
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

- release: `sha256:8a0af5800fc8317e503e66e5c6dc207a3d6b9d04681771cab8ae44c79640c15d`
  source_commit: `c0f06baa32d629070f294142cd894eccf7ba820c`
  status: installed_effective
  committed_at: `2026-10-29`
  included_changes: App Annotate Revision 5 and display-only typed inter-agent Conversation messages, including the installed short-mention correction.
  validation: Annotate owner `8d9e29770` and Inter-agent owners `e7ba0f0823`/`152507c88` plus short-mention follow-up `c5831f9af`; both fixed reviewers final PASS with 0 P0/P1/P2. Canonical focused tests passed Annotate 57/57, Electron 6/6, Inter-agent 32/32 and Rust protocol/model-input/app-server-protocol 1/1 each; both real-Chromium regressions passed 1/1; frontend production and release app-server builds passed with the existing chunk-size warning only. Installed Electron 37.10.3 verified the unique Annotate-before-New sidebar entry, synchronous selecting with zero modal, fixed ordinal `1`, Cancel/Add to prompt/Send now editor, and zero overlay/editor residue after cancel. Real typed outgoing and incoming inter-agent messages rendered as lightweight rows with `@owner_dev_2`; DOM/title/navigation retained full `/self/owner_dev_2`; lifecycle completion produced no extra Conversation message and renderer console had 0 errors/warnings.
  launcher: Restarts `call_355d7c18fafb4cee93c86325494fa2bf` and short-mention correction `call_151885530af841ae875fb1202bd0aa05` completed `committed_active`. Selected, externalCurrent, activeLaunch and committed candidate all match release `sha256:8a0af5800fc8317e503e66e5c6dc207a3d6b9d04681771cab8ae44c79640c15d`; capsule metadata source commit is exact at `c0f06baa32d629070f294142cd894eccf7ba820c`, active PID 99138 at final verification. Historical degraded-supervision residual evidence remains outside this delivery.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
