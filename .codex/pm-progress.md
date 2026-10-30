# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: remove-catalog-runtime-wrappers
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/catalog-runtime-wrappers`
  task_type: behavior_preserving_runtime_boundary_refactor
  depends_on: concrete `ThreadService` model catalog and provider-neutral `ThreadProviderCatalogRuntime`
  files: `codex-rs/app-server/src/models.rs`; `codex-rs/app-server/src/request_processors/catalog_processor.rs`
  base_commit: `7d36bb4a178242c02c48031de476b4262b2c06d9`
  status: implementation_in_progress
  next_action: Remove only single-implementation local catalog wrappers that provide no fake seam, preserve provider-neutral descriptor ownership, obtain fixed-reviewer PASS, then run focused catalog tests and debug app-server build.
  validation: Discovery found `ModelCatalogRuntime` and `CatalogRuntime` form two delegation layers with only `ThreadService` implementations and no test substitutes; scope must pause if caller or test injection evidence contradicts this.
  commit: none

- id: centralize-app-dom-selection-normalization
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/app-dom-selection-normalization`
  task_type: behavior_preserving_compatibility_rule_deduplication
  depends_on: App DOM annotation live editor and persisted conversation projection
  files: App DOM annotation pure helper; `AppAnnotation.tsx`; `conversationUserInput.ts`; focused tests
  base_commit: `7d36bb4a178242c02c48031de476b4262b2c06d9`
  status: implementation_in_progress
  next_action: Give ordinal/comment fallback one pure owner, retain display decoration and Electron validation at their existing boundaries, obtain fixed-reviewer PASS, then run focused annotation tests and production build.
  validation: Discovery found duplicate `ordinal > 0 ? ordinal : index + 1` and selection-comment-or-batch-comment semantics in live reopen and history projection; empty-string `||` fallback must remain exact.
  commit: none

- id: hide-response-only-initial-context-facade
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/test-only-initial-context-facade`
  task_type: behavior_preserving_dead_production_api_removal
  depends_on: authoritative initial-context assembler and fresh compact production path
  files: `codex-rs/thread-service/src/session/events_history.rs`; only directly required test helper visibility/callers
  base_commit: `7d36bb4a178242c02c48031de476b4262b2c06d9`
  status: implementation_in_progress
  next_action: Prove the response-only wrapper has no production caller, make it test-only or move it to a test helper with minimal churn, obtain fixed-reviewer PASS, then run focused thread-service tests and debug app-server build.
  validation: Discovery found production compact uses `build_fresh_compact_initial_context`; the old `#[allow(dead_code)]` wrapper is consumed only by unit tests. Pause if cfg/module visibility causes broad callsite churn.
  commit: none

## Pending Capsule Delivery

- source_range: `53914ef77..7d36bb4a1`
  status: pending_capsule_delivery
  changes: MCP configured-server runtime ownership deduplication; Annotation dead compatibility surface removal; workflow context budget test contract repair.
  validation: All fixed reviewers PASS. Canonical workflow-api tests, MCP focused tests, app-server binary build, frontend/Electron focused tests, production frontend build, and `git diff --check` passed.
  next_action: Batch with the next low-risk code-health tranche, then build one complete Runtime Capsule and perform installed-effective verification.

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
