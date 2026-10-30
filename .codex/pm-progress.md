# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: design-app-browser-annotation-visual-parity
  owner: `/self/ui_design`
  checkout: `~/.morpheus/source_workspace`
  branch: `main`
  task_type: ui_design_correction
  depends_on: installed App Annotate Revision 6 and current production Browser annotation
  files: `.morpheus/design/annotate-self/review.html`; affected storyboard assets only
  base_commit: `4663556d40eeafccd27b711e9b70bd7fde343647`
  status: design_revision_in_progress
  next_action: Capture real installed App and Browser annotation baselines, revise the same authoritative board to use Browser-consistent selection-box, ordinal badge and anchored comment popup, and obtain the fixed reviewer PASS before requesting user approval.
  validation: User explicitly reported that the App selection-box ordinal styling is inconsistent with Browser and that selecting no longer shows the expected popup input. Preserve the App-specific global entry and prospective/click-only ordinal lifecycle, but replace the Revision 6 popup=0/composer-only editing decision with one Browser-consistent anchored editor and a single editing source of truth.
  commit: none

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

- release: `sha256:afc0fa1a7b4d4c78d578e106f092f3387b618d732ad05f776bdf49b79b25a77c`
  source_commit: `04ce669cfad3c79939646f5028bdd152504dae4a`
  status: installed_effective
  committed_at: `2026-10-30`
  included_changes: App Annotate Revision 6 and normal-message-style inter-agent avatars and bubbles.
  validation: Annotate design `d810d4172` plus prospective correction `3407bf7a4`, owner `aa7bdbefb`, and inter-agent design `e9200e023`, owner `c37ff8b4a`; both fixed reviewers final PASS. Canonical focused tests passed Annotate 72/72 and Inter-agent 30/30; both real-Chromium regressions passed 1/1; frontend production and release app-server builds passed with existing warnings only. Installed Electron 37.10.3 verified the unique global Annotate action, zero popup/modebar/editor DOM, prospective solid ordinal `1`, click-only committed ordinal transition and prospective `2`, static composer draft card with dual actions, and zero residue after Cancel. Real typed outgoing and incoming inter-agent messages each rendered with one ordinary avatar and bubble, short `@owner_dev_2`, full path only in navigation identity, independent Inspector, zero lifecycle bubble, and renderer console 0 errors/warnings. Installed viewport and body remained exactly 1520×980.
  launcher: Restart `call_5b35a575a85e4247a450a46184a0df58` completed `committed_active`. `externalCurrent` and the running `activeLaunch` match release `sha256:afc0fa1a7b4d4c78d578e106f092f3387b618d732ad05f776bdf49b79b25a77c`; capsule metadata source commit is exact at `04ce669cfad3c79939646f5028bdd152504dae4a`, active payload PID 35818 at final verification.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
