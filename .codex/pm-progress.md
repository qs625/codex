# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: cleanup-workflow-context-budget-test
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `test/workflow-context-budget-contract`
  task_type: bounded_test_contract_cleanup
  depends_on: current frontmatter-only workflow discovery rendering contract
  files: `codex-rs/workflow-api/src/lib.rs`
  base_commit: `d32ce98c4cc5bc39228c9c5b923806dc1552f113`
  status: implementation_in_progress
  next_action: Replace the stale instructions-heavy fixture with real frontmatter budget pressure, preserve the production renderer, obtain fixed-reviewer PASS, and validate the focused workflow-api contract.
  validation: The test tries to exhaust the budget with long workflow instructions, while the current renderer emits frontmatter rather than instructions. The failure is outside the spawn-history-forking diff and did not block that delivery.
  commit: none

- id: narrow-mcp-configured-server-capability
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/mcp-configured-server-owner`
  task_type: behavior_preserving_runtime_boundary_refactor
  depends_on: existing `McpRefreshRuntime::configured_mcp_servers`
  files: `codex-rs/app-server/src/mcp_refresh.rs`; `codex-rs/app-server/src/request_processors/mcp_processor.rs`
  base_commit: `d32ce98c4cc5bc39228c9c5b923806dc1552f113`
  status: implementation_in_progress
  next_action: Make one existing narrow runtime the sole configured-server capability owner, delete duplicate declaration/impl/fake, obtain fixed-reviewer PASS, then run focused MCP tests and debug app-server build.
  validation: Discovery found the same production expression and duplicate fake capability in refresh and OAuth request paths; no protocol, persistence, state-machine, or behavior change is allowed.
  commit: none

- id: remove-annotation-dead-compat
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/annotation-dead-compat`
  task_type: behavior_preserving_dead_surface_removal
  depends_on: installed Annotation Revision 8
  files: `apps/root-worker-prototype/src/components/BrowserPanel.tsx`; `apps/root-worker-prototype/src/lib/browserAnnotation.ts`; focused annotation tests
  base_commit: `d32ce98c4cc5bc39228c9c5b923806dc1552f113`
  status: implementation_in_progress
  next_action: Reconfirm zero readers, remove four unused session fields and two test-only compat exports, obtain fixed-reviewer PASS, then run focused frontend tests and production build.
  validation: Discovery found the session fields written but never read and both exports referenced only by self-maintaining tests; delivery identity, generation fencing, draft lifecycle, IPC, and UI must remain unchanged.
  commit: none

## Installed Runtime Slice

- release: `sha256:d212b96d7522cd060a4bec3a0abb715c1ffa2402db30eca12effba11f031cd4f`
  source_commit: `a072f7547b53997f50d5edcfd68b6cf655f7c282`
  status: installed_effective
  committed_at: `2026-10-30`
  included_changes: App Annotation Revision 8 and shared Browser/App annotation destination fix; Current-only Init Context; Electron `thread/read` top-level metadata preservation; deterministic legacy Init Context identity recovery; authoritative persisted tool-fact compatibility; structured JSON Schema disclosure; trusted review-image host and all earlier installed changes.
  validation: Annotation owner `9a44f4d27f`, merge `7f78a76db`; Init Context owner `3d8ec4125`, merge `75bf81687`; Electron transport owner `7fb9f77ee4`, merge `4e25d8e18`; legacy identity owner `37f1c3caaf`, merge `e56ca6741`; tool-fact compatibility owner `202b4d26d`, final runtime merge `a072f7547`; fixed reviewers final PASS. Canonical focused protocol tests passed 7/7 and the debug app-server and production frontend builds passed. Installed `/self` thread `01a162d1-ba7f-7e50-bc36-af9833dd56ce` returns `effectiveInitContext.id=6688ba84-518b-4139-992e-f7426e69ca3c`, `effectiveFromTurnId=01a18c2e-1037-7f51-a2d4-9a31ab8d2533`, 12 sections, 59 tool facts, and zero missing canonical names. The current-only UI has no historical selector; expanding `functions.spawn_agent` shows its real description and complete object schema with `Properties`, required `agent_type`, `message`, and `task_name`. Installed Annotation Revision 8 accepts an empty comment, produces `App DOM · 1 selection` / `No comment`, and retains the live editor with `✓ Added to prompt`; the test draft was removed. Console verification found zero errors and zero warnings.
  launcher: Restart `call_9c888ec0b68c4dbc97f119ccf1660d11` completed `committed_active`; `externalCurrent`, `selected`, and the running `activeLaunch` match release `sha256:d212b96d7522cd060a4bec3a0abb715c1ffa2402db30eca12effba11f031cd4f`, whose capsule metadata source commit is exact at `a072f7547b53997f50d5edcfd68b6cf655f7c282`. Payload PID 33241 runs from the active capsule. Historical control-state supervision remains `degraded` because of older Computer Use helper/process-group residue, so supervision is not claimed clean.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
