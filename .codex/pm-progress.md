# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: design-init-context-current-structured-tools
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `feature/init-context-json-schema`
  task_type: frontend_init_context_feature
  depends_on: installed persistent Init Context RightPanel and typed injected-context history
  files: Current-only Init Context panel; typed current snapshot projection; canonical tool list; structured JSON Schema disclosure; focused tests
  base_commit: `137ea1aa5`
  status: implementation_in_progress
  next_action: Owner completes a bounded installed-to-design gap analysis, implements the current-only panel and structured recursive JSON Schema disclosure, obtains fixed reviewer PASS, and returns a tested commit.
  validation: User explicitly approved implementation on 2026-10-30 and required expanded tools to render their real JSON Schema structurally. “After compact” selection must remain absent; tools expose canonical names, description, and schema rather than only a count, ordinal, or raw JSON dump. The design fixed reviewer previously returned PASS with no remaining blockers.
  commit: design `0c60e13ef`; implementation pending

- id: design-app-annotation-draft-sync-revision-8
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `fix/browser-annotation-destination`
  task_type: frontend_annotation_workflow_feature
  depends_on: installed App Annotate Revision 7
  files: App Annotation selection/editor/prompt snapshot lifecycle; shared Browser/App `conversationAnnotation` serialization; focused tests
  base_commit: `137ea1aa5`
  status: implementation_in_progress
  next_action: Owner completes a bounded Rev7-to-Revision-8 gap analysis, implements the full approved interaction contract plus both annotation destination fixes, obtains fixed reviewer PASS, and returns a tested commit.
  validation: User explicitly approved implementation of the latest annotation design on 2026-10-30. Revision 8 makes comments optional, defines Add as a keyed snapshot upsert that retains live selection UI, and clears only on exact matching confirmed send success. Browser and App annotation inputs must both carry their exact `destination_thread_id`; failed or mismatched sends must retain state. The design fixed reviewer previously returned PASS with no remaining P0/P1/P2.
  commit: design `b4bd9a57f`; implementation pending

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

- release: `sha256:05a1566e2c4e3ccaf2354f951903809bebc16cd2eac5a29afefd565c9392a4cd`
  source_commit: `5ddfc701475a045899290b8369763f5f4717f029`
  status: installed_effective
  committed_at: `2026-10-30`
  included_changes: Trusted canonical review-image host preview, plus all previously delivered App Annotate and inter-agent presentation changes.
  validation: Owner `b03cd6bd6f`, canonical merge `5ddfc7014`; independent code review PASS after three rounds. Focused Electron tests passed 30/30, BrowserPanel/RightPanel and conversation/markdown regressions passed, frontend production and release app-server builds passed, and payload signature plus app-server manifest hash matched. Installed Electron 37.10.3 opened the canonical annotate review through an opaque `morpheus-file-preview://document/...` authority: guest retained 75 markers with no fallback dialog or marker error, while the root renderer exposed one `ZoomableImage` toolbar with `−`, `+`, `Reset`, and `Copy`. Standalone annotate/init pages passed mouse/keyboard/close/backdrop/focus/narrow-screen/console checks; static migration passed 75/75 and 45/45 marker/ref/metadata/asset checks with one fallback dialog per page. Fixed UI reviewer final PASS with no P0/P1/P2.
  launcher: Restart `call_0ee224d8f2e1425f9940f5349af5dfcf` completed `committed_active`. `externalCurrent`, `selected`, and the running `activeLaunch` match release `sha256:05a1566e2c4e3ccaf2354f951903809bebc16cd2eac5a29afefd565c9392a4cd`; capsule metadata source commit is exact at `5ddfc701475a045899290b8369763f5f4717f029`. Historical control-state supervision remains `degraded` because of an older Computer Use helper/process-group residue; the current payload and app-server are running from the active capsule, so this delivery is installed-effective but supervision is not claimed clean.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
