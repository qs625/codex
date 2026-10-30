# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: feature-review-image-preview-host
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `feature/review-image-preview-host`
  task_type: frontend_runtime_security_feature
  depends_on: approved design `4bd774128`; trusted local HTML navigation; existing Conversation `ZoomableImage`
  files: trusted local review document authority; declarative image marker reader; exact `assets/` resolver; document-bound opaque asset registry; renderer/preload bridge; `ZoomableImage` host adapter; focused tests
  base_commit: `4bd77412867c4607b8dc0f315a0792b4f9070579`
  status: implementation_in_progress
  next_action: Owner implements the approved host-first viewer contract, obtains fixed reviewer PASS, and returns a tested commit for canonical merge and full Runtime Capsule delivery.
  validation: User explicitly approved the authoritative 8-step design. The bridge must remain unavailable to arbitrary Browser pages, never expose paths or URLs across the bridge, fail closed on typed resolver rejection, and preserve standalone dialog fallback only when host capability is absent or unsupported.
  commit: pending

- id: design-init-context-current-structured-tools
  owner: `/self/ui_design_2`
  checkout: `~/.morpheus/source_workspace`
  branch: `main`
  task_type: ui_design_correction
  depends_on: installed persistent Init Context RightPanel and typed injected-context history
  files: `.morpheus/design/init-context-current/review.html`; assets; current Init Context panel/typed projection implementation brief
  base_commit: `16eb57d13`
  status: design_complete_awaiting_user_approval
  next_action: Present the authoritative current-only Init Context design and minimum typed backend requirement to the user; do not assign implementation before explicit approval.
  validation: User explicitly requested removal of “After compact” selection and wants only the current post-compact effective context. The fixed reviewer returned PASS with no remaining blockers; structured Tools expose canonical names rather than only a numeric count.
  commit: design `0c60e13ef`

- id: design-app-annotation-draft-sync-revision-8
  owner: `/self/ui_design`
  checkout: `~/.morpheus/source_workspace`
  branch: `main`
  task_type: ui_design_correction
  depends_on: installed App Annotate Revision 7
  files: `.morpheus/design/annotate-self/review.html`; affected storyboard assets only
  base_commit: `5512238435e54cadf15694ae851186f34527c70e`
  status: design_complete_awaiting_user_approval
  next_action: Present Revision 8 to the user and wait for explicit approval before assigning a product implementation owner.
  validation: Revision 8 makes comments optional, defines Add as a keyed snapshot upsert that retains live selection UI, and clears only on exact matching confirmed send success. The fixed reviewer returned PASS with no remaining P0/P1/P2; 41 referenced assets are closed with no missing or unreferenced files.
  commit: design `b4bd9a57f`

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
