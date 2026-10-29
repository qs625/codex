# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: feature-app-annotate-revision-5
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `feature/app-annotate-self`
  task_type: frontend_typed_annotation_ui_feature
  depends_on: installed shared composer annotation lifecycle and `.morpheus/design/annotate-self/review.html`
  files: `.morpheus/design/annotate-self/review.html`; `apps/root-worker-prototype/src/components/AppAnnotation*`; sidebar header/action composition; composer/send integration in `App.tsx`; focused styles, fixtures and tests
  base_commit: `d46e7fc80`
  status: merged_pending_capsule_delivery
  next_action: Include canonical merge `d0b0f8822` in the combined Runtime Capsule after the Inter-agent tranche merges, then run installed-state storyboard acceptance.
  validation: Revision 5 places Annotate inside the existing Projects header `.sidebar-actions`, immediately left of New project/chat; both are 24×24 icon-only actions. Visual, DOM and focus order is Annotate → New → project list. The entry never becomes a separate header-bottom row or project item, the workspace top-strip count is zero, active state does not move it, and collapsed/400×900/200% states preserve the same global action group. Stable ordinals, synchronous selecting with zero modal, Browser-aligned dual actions, failure restoration, typed app_dom ownership and local HTML non-goals remain intact. Fixed reviewer PASS, 0 P0/P1/P2; all board resource, responsive, accessibility and console checks passed.
  commit: design Revision 5 `1b0c0be48`; owner `8d9e29770`; canonical merge `d0b0f8822`

- id: feature-inter-agent-mentions
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `feature/inter-agent-display-only`
  task_type: frontend_typed_conversation_ui_feature
  depends_on: `docs/superpowers/specs/spawn-followup-collaboration-ui.md`
  files: `.morpheus/design/inter-agent-chat/review.html`; typed `EventMsg -> ThreadItem` inter-agent message projection; Conversation rendering; focused styles and tests; Inspector/RightPanel ownership only where required to preserve existing behavior
  base_commit: `d0b0f8822` after the isolated tranche checkpoint and Git merge from canonical
  status: user_approved_implementation_in_progress
  next_action: Owner checkpoints the completed isolated projection/rendering tranche, Git-merges canonical `d0b0f8822`, adds the minimal selectThread navigation wiring and default collapsed behavior, then completes focused validation and fixed independent review before PM merge.
  validation: The authority is display-only: the user composer gains no agent recipient interaction. Parent-to-child messages show only a clickable `@subagent` plus actual content; child-to-parent uses a minimal agent avatar, `@subagent` and ordinary body text. There are no You/Parent labels, direction arrows, from/to headers, default paths or heavy cards. Long messages expand/collapse with stable identity/focus/scroll; ordered text/images and missing replay placeholders preserve part order. Lifecycle/status projects zero parent Conversation rows; state remains in agent tree/thread and complete audit in independent Inspector. Fixed reviewer PASS; 1440×900 and 400×900 board validation, resources, IDs, alt text and console checks passed.
  commit: prior designs `c9cb0825d`, `cf54f218c8` and `58b925b7a` rejected; authoritative display-only revision `19b789951`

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

- release: `sha256:2fdd86d48552c6e02e5cb93029d004201c35b24abbae88844d2031e881c875ce`
  source_commit: `0635fb6dc9d71fd83504ecd06beceabbac13aad8`
  status: installed_effective_with_known_action_choice_gap
  committed_at: `2026-10-29`
  included_changes: all prior installed changes plus shared App/Browser composer annotation lifecycle, secure local HTML BrowserPanel routing and the App Annotate production stylesheet/overlay stabilization fix.
  validation: Owner commit `fb2813a55` and canonical merge `96760dc3f`; fixed reviewer final PASS with 0 P0/P1/P2. Canonical tests passed 42/42 and real-Chrome production regression 1/1; frontend/release app-server Capsule build passed with existing warnings only. Restarts `call_d47ad0021e404122ad7cbe38ad4f8862` and recovery restart `call_eeba331e9ace43c78c2cddd4414985cc` completed `committed_active`; capsule metadata source commit is exact at `0635fb6dc`. Installed Electron 37.10.3 showed App Annotate normal tokens equal to Browser Annotate, fixed overlay z-index 122, 30-frame workspace header/conversation rect stability, pointer-transparent fixed highlight, fixed comment editor, successful save to one composer card and clean removal. Final non-invasive pass confirmed Escape closes selection and leaves zero cards. A CDP device-metrics installation test was explicitly abandoned after it left the renderer emulated; a full recovery restart restored the 1728×1085 renderer. The 400×900/200% evidence comes from the passing production-Chrome regression, not the installed Electron session.
  launcher: Candidate is committed active and running at release `sha256:2fdd86d48552c6e02e5cb93029d004201c35b24abbae88844d2031e881c875ce`, PID 72911 before the recovery restart. Selected, externalCurrent and activeLaunch matched; the post-recovery renderer loaded from the same release. Historical supervision caveats remain outside this delivery.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
