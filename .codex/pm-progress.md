# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: design-init-context-current-structured-tools
  owner: `/self/ui_design_2`
  checkout: `~/.morpheus/source_workspace`
  branch: `main`
  task_type: ui_design_correction
  depends_on: installed persistent Init Context RightPanel and typed injected-context history
  files: `.morpheus/design/init-context-current/review.html`; assets; current Init Context panel/typed projection implementation brief
  base_commit: `16eb57d13`
  status: design_in_progress
  next_action: Design a current-only Init Context view with no historical snapshot selector and structured tool-name presentation, then obtain the fixed reviewer PASS before requesting user approval.
  validation: User explicitly requested removal of “After compact” selection and wants only the current post-compact effective context. Tools must expose actual names in structured presentation rather than only a numeric count.
  commit: none

- id: design-app-annotation-draft-sync-revision-8
  owner: `/self/ui_design`
  checkout: `~/.morpheus/source_workspace`
  branch: `main`
  task_type: ui_design_correction
  depends_on: installed App Annotate Revision 7
  files: `.morpheus/design/annotate-self/review.html`; affected storyboard assets only
  base_commit: `5512238435e54cadf15694ae851186f34527c70e`
  status: design_revision_in_progress
  next_action: Revise the same authoritative board so comments are optional, Add to prompt upserts without clearing live selection UI, and only a successful send clears the matching annotation session; obtain fixed reviewer PASS before requesting user approval.
  validation: User reported that empty-comment selections cannot currently be added and that Add to prompt prematurely removes the on-page selection UI. Revision 8 must preserve Revision 7 Browser visual parity and define identity-safe Add/update/send/failure/thread behavior.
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

- release: `sha256:576aeeaef9e49a7ecfd894a6188d6ac75af03f129097d2e876dd133ee25e7e96`
  source_commit: `fcd672db117badacfb6505ce695dd828f5122125`
  status: installed_effective
  committed_at: `2026-10-30`
  included_changes: App Annotate Revision 7 plus the previously delivered normal-message-style inter-agent avatars and bubbles.
  validation: Revision 7 design `391a155a0`, owner `3f4693210`, canonical merge `92791fd32`; fixed reviewer final PASS. Canonical focused tests passed 73/73, real-Chromium regression 1/1, frontend production and release app-server builds passed with existing warnings only. Installed Electron 37.10.3 verified Browser-exact prospective/committed tokens (`2px #2563EB`, 3px radius, `.04/.08` fills), 20px round ordinal badge centered on target top-left, zero status surfaces, exactly one functional anchored editor with focused textarea and Cancel/Add/Send, zero composer live annotation UI, complete cleanup after Cancel, 1520×980 viewport/body parity and console 0 errors/warnings. Existing inter-agent bubble delivery remains included.
  launcher: Restart `call_ee1839c891b04142860da270d36d0728` completed `committed_active`. `externalCurrent` and the running `activeLaunch` match release `sha256:576aeeaef9e49a7ecfd894a6188d6ac75af03f129097d2e876dd133ee25e7e96`; capsule metadata source commit is exact at `fcd672db117badacfb6505ce695dd828f5122125`, active payload PID 50078 at final verification.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
