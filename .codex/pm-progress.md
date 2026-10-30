# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: fix-init-context-persistent-identity
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `fix/init-context-legacy-identity`
  task_type: installed_runtime_bugfix
  depends_on: installed Current-only Init Context release `1a0bc762…`; typed `ThreadReadResponse.effectiveInitContext`
  files: backend legacy-only typed reconstruction/persistence boundary and effective-context tests
  base_commit: `4e25d8e18`
  status: implementation_in_progress
  next_action: Owner extracts the existing legacy sections-to-typed-context reconstruction into one authoritative durable upgrade boundary, proves stable/reloadable identity, obtains reviewer PASS, and returns a tested commit for immediate Capsule delivery.
  validation: Electron top-level response loss is fixed and merged at `4e25d8e18`. Remaining gap affects legacy-only started threads whose TurnContext lacks prepared typed identity; the fix must preserve real sections, produce an atomically retrievable item+identity, remain idempotent across reload/concurrent reads, and leave never-started threads as none.
  commit: transport `7fb9f77ee4` / merge `4e25d8e18`; backend compatibility pending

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

- release: `sha256:1a0bc762718bcc9daf03895d5f4c1ece89b25915d7d65c42a4403f7b50eafa1b`
  source_commit: `75bf816878617d3730e850fe2f95f30c49ff25d8`
  status: installed_effective
  committed_at: `2026-10-30`
  included_changes: App Annotation Revision 8 and shared Browser/App annotation destination fix; Current-only Init Context with typed effective identity and structured JSON Schema disclosure; trusted review-image host and all earlier installed changes.
  validation: Annotation owner `9a44f4d27f`, merge `7f78a76db`; Init Context owner `3d8ec4125`, merge `75bf81687`; both fixed reviewers final PASS. Canonical combined validation passed Electron annotation tests 21/21, focused frontend annotation/context/schema tests, real-Chromium context inspector including 360px overflow, and production frontend build. Owner Rust focused tests, schema codegen, and debug app-server build passed. Installed Electron verified empty-comment App Annotation Add, prompt snapshot (`App DOM · 1 selection`, `No comment`), retained live editor and synced state, then removed the test draft with console 0 errors/warnings. Installed Init Context is current-only with no historical selector; the restored `/self` thread had no typed effective snapshot, so installed content expansion was not available and remains covered by the passed recursive viewer unit/browser matrix rather than claimed as an installed data-path observation.
  launcher: Restart `call_3b25b8c57f774a4d979eb1c23e009f34` completed `committed_active` after one earlier candidate build failed before activation on a transient `@electron/packager` fetch. `externalCurrent`, `selected`, and the running `activeLaunch` match release `sha256:1a0bc762718bcc9daf03895d5f4c1ece89b25915d7d65c42a4403f7b50eafa1b`; capsule metadata source commit is exact at `75bf816878617d3730e850fe2f95f30c49ff25d8`. Payload PID 17641 and app-server PID 17650 run from the active capsule; payload signature verification passed. Historical control-state supervision remains `degraded` because of older Computer Use helper/process-group residue, so supervision is not claimed clean.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
