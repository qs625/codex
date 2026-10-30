# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: extract-file-preview-controller
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/extract-file-preview-controller`
  task_type: behavior_preserving_controller_extraction
  depends_on: round3 App audit PASS
  files: `apps/root-worker-prototype/src/App.tsx`, one new File Preview controller hook
  base_commit: `f05f851b2`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS; focused tests 117/117, production frontend build, and diff check pass. PM confirmed commit-phase root/thread identity, token+root fencing, LSP cleanup, save/history ordering and App composition ownership.
  commit: `2018c93c0`
  pending_capsule_delivery: true

- id: extract-thread-goal-controller
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/extract-thread-goal-controller`
  task_type: behavior_preserving_controller_extraction
  depends_on: extract-file-preview-controller merged
  files: `apps/root-worker-prototype/src/App.tsx`, one new Thread Goal controller
  base_commit: `a7c3d0aff`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS after correcting refresh-effect ordering; controller 6/6, Panels 39/39, related regressions 252/252, production frontend build and diff check pass.
  commit: `671e551fd`
  pending_capsule_delivery: true

- id: extract-run-config-controller
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/extract-run-config-controller`
  task_type: conditional_behavior_preserving_controller_extraction
  depends_on: extract-thread-goal-controller merged
  files: `apps/root-worker-prototype/src/App.tsx`, at most one new Run Config controller
  base_commit: `e557b0ed4`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Conditional gates and fixed reviewer PASS; controller 6/6, related regressions 118/118, production frontend build and diff checks pass. Raw map/gate remain encapsulated and App retains submit orchestration.
  commit: `9b1daa4dc`
  pending_capsule_delivery: true

- id: remove-dead-thread-status-wrapper
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/remove-dead-status-wrapper`
  task_type: dead_code_deletion
  depends_on: round3 Rust audit PASS
  files: `codex-rs/thread-service/src/thread/manager.rs`
  base_commit: `f05f851b2`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS; completion status test 1/1, subscribe_status 4/4, debug app-server build and diff check pass. External-close exact test has an independent persisted-spawn-edge fixture failure before status assertion.
  commit: `ade5c4733`
  pending_capsule_delivery: true

- id: remove-test-only-compact-facade
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/remove-test-only-compact-facade`
  task_type: production_compile_surface_narrowing
  depends_on: remove-dead-thread-status-wrapper merged
  files: thread-service compact facade and its direct test callers only
  base_commit: `c64d70ee5`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS; canonical helper 2/2, checkpoint 6/6, reconstruction 5/5, debug app-server build and diff check pass. Process-compacted-history filter is 8/9 because an independent guardian-label fixture expects `agentRole` but receives `other`.
  commit: `c81112c82`
  pending_capsule_delivery: true

- id: narrow-file-subscription-event-command
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/narrow-file-subscription-event-command`
  task_type: conditional_runtime_surface_narrowing
  depends_on: remove-test-only-compact-facade merged
  files: persisted EventCommand restore test and audited file-subscription direct-control surface only
  base_commit: `35643bf41`
  status: owner_complete_pm_acceptance
  next_action: Merge the accepted narrowing and batch it into the next Runtime Capsule.
  validation: Fixed reviewer PASS/GO; real persist-to-new-registry restore test, EventCommand 12/12, restore 3/3, subscription 9/9, display exact test, debug app-server build and diff check pass. Production restore/spawn/writer and append-message chain remain compiled.
  commit: `92a0d2eb4`
  pending_capsule_delivery: true

- id: remove-electron-dead-residuals
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/remove-electron-dead-residuals`
  task_type: dead_code_deletion
  depends_on: round3 Electron audit PASS
  files: `electron/main.cjs`
  base_commit: `f05f851b2`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS; Electron focused tests 89/89, `node --check`, exact residual/wiring inventory, and diff checks pass.
  commit: `6606860c5`
  pending_capsule_delivery: true

- id: extract-git-diff-preview-controller
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/extract-git-diff-preview-controller`
  task_type: behavior_preserving_controller_extraction
  depends_on: remove-electron-dead-residuals merged
  files: `apps/root-worker-prototype/src/components/RightPanel.tsx`, one new Git diff preview controller
  base_commit: `b2948e7e8`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS after closing dispose-race and direct-clear coverage findings; focused Git diff tests 7/7, Electron Git panel tests, frontend build and diff check pass. Broader RightPanel suite retains unrelated init-context/rail/browser baseline failures.
  commit: `adf90c9cd`
  pending_capsule_delivery: true

- id: extract-git-snapshot-controller
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/extract-git-snapshot-controller`
  task_type: behavior_preserving_controller_extraction
  depends_on: extract-git-diff-preview-controller merged
  files: `apps/root-worker-prototype/src/components/RightPanel.tsx`, at most one new Git snapshot/commit-files controller
  base_commit: `64b6132f1`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS after correcting rapid-toggle state capture; snapshot lifecycle 4/4, related Git 10/10, gitPanelView 3/3, Electron Git panel test, frontend build and diff check pass.
  commit: `e781a82ca`
  pending_capsule_delivery: true

- id: extract-file-preview-edit-controller
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/extract-file-preview-edit-controller`
  task_type: behavior_preserving_controller_extraction
  depends_on: extract-git-snapshot-controller merged
  files: `apps/root-worker-prototype/src/components/RightPanel.tsx`, at most one new File Preview edit/save controller
  base_commit: `d2a287cc9`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS after adding path-window, callback-throw, root-capture and stale-rejection coverage; edit/save 10/10, RightPanel File Preview 16/16, App preview controller 7/7, frontend build and diff check pass.
  commit: `291a2222d`
  pending_capsule_delivery: true

- id: audit-rust-code-health-round4
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `audit/rust-code-health-round4`
  task_type: read_only_code_health_discovery
  depends_on: round3 Rust GO-1/2/3 merged
  files: bounded Rust runtime/thread-service/app-server surfaces
  base_commit: `64b6132f1`
  status: discovery_complete
  next_action: GO-1 dispatched; GO-2 remains queued for the same checkout.
  validation: No edits or builds; explicit module graph, net simplification, file cap, contract invariants and focused regression matrix.
  commit: none

- id: remove-single-variant-spawn-policy
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/remove-single-variant-spawn-policy`
  task_type: dead_variant_deletion
  depends_on: round4 Rust audit fixed-reviewer GO
  files: `codex-rs/command-service/src/spawn.rs`, `codex-rs/command-service/src/process_exec.rs`
  base_commit: `126eae3eb`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS; command-service lib tests, debug app-server build and diff check pass. Static old/new review preserves Linux parent-death order; local execution coverage is macOS only.
  commit: `ed9fe05f4`
  pending_capsule_delivery: true

- id: remove-inert-exec-command-copies
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/remove-inert-exec-command-copies`
  task_type: inert_private_field_deletion
  depends_on: remove-single-variant-spawn-policy merged
  files: `codex-rs/command-service/src/unified_exec/mod.rs`
  base_commit: `60ae4394f`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS; command-service lib tests 35/35, debug app-server build, exact private/public field inventory and diff check pass.
  commit: `e86a84a8d`
  pending_capsule_delivery: true

- id: extract-approval-request-controller
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/extract-approval-request-controller`
  task_type: behavior_preserving_controller_extraction
  depends_on: round4 App audit fixed-reviewer GO
  files: `apps/root-worker-prototype/src/App.tsx`, at most one new Approval Request controller
  base_commit: `60ae4394f`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS; controller 7/7, related regressions 80/80, approval UI cases and production frontend build pass. Two unrelated Conversation compact/context virtualization baselines remain failing.
  commit: `acf828c68`
  pending_capsule_delivery: true

- id: repair-external-close-spawn-edge-fixture
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `test/fix-external-close-spawn-edge-fixture`
  task_type: stale_test_fixture_repair
  depends_on: targeted fixture diagnosis fixed-reviewer GO
  files: `codex-rs/thread-service/src/agent/control_tests.rs`
  base_commit: `97bcc7e6b`
  status: merged
  next_action: None.
  validation: Fixed reviewer PASS; target external-close, adjacent external-completion and durable respawn tests pass. Fixture now creates a real Open edge and expects NotFound after live removal while typed Shutdown remains in the event.
  commit: `f25e0e048`

- id: diagnose-conversation-virtualization-baselines
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `audit/conversation-test-debts`
  task_type: read_only_test_debt_diagnosis
  depends_on: initial zero-command diagnosis blocked on missing evidence
  files: `Conversation.test.tsx` and directly related row projection/virtualization authority
  base_commit: `97bcc7e6b`
  status: merged
  next_action: None; the supposed second Conversation failure was a prior misattribution.
  validation: Fixed reviewer PASS; target and three authority/behavior exact tests pass. Production cap zero; only two typed fields added to one fixture.
  commit: `6a2dda51d`

- id: repair-guardian-compact-display-fixture
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `test/fix-guardian-compact-display-fixture`
  task_type: stale_test_assertion_repair
  depends_on: targeted fixture diagnosis fixed-reviewer GO
  files: `codex-rs/thread-service/src/session/tests/guardian_tests.rs`
  base_commit: `fdf04acfd`
  status: merged
  next_action: None.
  validation: Fixed reviewer PASS; target guardian compact test and two real-role positive coverage tests pass.
  commit: `f7fa5eb0f`

- id: dedupe-browser-preload-handshake
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/dedupe-browser-preload-handshake`
  task_type: duplicate_authority_deduplication
  depends_on: round4 Electron audit fixed-reviewer GO
  files: `apps/root-worker-prototype/electron/preload.cjs` plus existing focused test files
  base_commit: `2b0877e31`
  status: no_go_closed
  next_action: None in this scope. Any future dedup requires a separately designed and packaged self-contained preload bundling/codegen pipeline.
  validation: Module behavior tests passed, but preload sandbox suite exposed the hard self-contained artifact contract; fixed reviewer reversed GO to NO-GO and the checkout was restored clean with no commit.
  commit: none

- id: extract-file-preview-definition-controller
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/extract-file-preview-definition-controller`
  task_type: behavior_preserving_controller_extraction
  depends_on: round4 Electron audit GO-2; preload dedup closed NO-GO
  files: `apps/root-worker-prototype/src/components/RightPanel.tsx`, at most one new LSP definition interaction controller
  base_commit: `fdf04acfd`
  status: owner_complete_pm_acceptance
  next_action: Merge after PM acceptance and include in the next Runtime Capsule.
  validation: Fixed reviewer PASS after two lifecycle blockers were corrected; definition focused tests 8/8, production frontend build, diff check and new-controller format check pass. Broader RightPanel suite retains 30 unrelated render-harness/Init Context baseline failures.
  commit: `3cc7cb5eb`
  pending_capsule_delivery: true

## Installed Runtime Slice

- release: `sha256:78bea4f80e17832fec0d26bf21bb6e3802c4c48a45bb04a1689b632ce9e61e83`
  source_commit: `6c9bacb6b0577bfb5c9da13e2fdc4897c720b4ae`
  status: installed_effective
  committed_at: `2026-10-31`
  included_changes: Voice realtime, Self Command, panel resize, and selected-thread project-resource lifecycle ownership extracted from App; three test-only Rust surfaces removed from production compilation; compact checkpoint and active-collision reconstruction tests aligned to typed persisted/display/model-visible contracts.
  validation: All fixed reviewers PASS. Canonical voice tests 87/87, Self Command 19/19, panel/UI 152/152, project-resource/UI 182/182, app-server reconstruction 4/4, compact checkpoint 6/6, fresh compact 5/5, context-manager focused tests, and debug app-server build pass. Restart `call_b5b19cb3a7ed4780846f6fe43d03e991` completed `committed_active`. Installed Electron restored the active Goal, `/self` conversation and Projects; Self Command opened with the packaged `/self` project and closed without submission; File Preview loaded the real cwd tree; Electron UA was confirmed; renderer console contained zero errors and zero warnings.
  launcher: `externalCurrent`, `selected`, and `activeLaunch.payloadRegistration` all match release `sha256:78bea4f80e17832fec0d26bf21bb6e3802c4c48a45bb04a1689b632ce9e61e83`; capsule metadata source commit is exact at `6c9bacb6b0577bfb5c9da13e2fdc4897c720b4ae`. Payload PID 42080 runs from the active capsule. Historical control-state supervision remains `degraded` because of older Computer Use helper/process-group residue, so supervision is not claimed clean.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- The previously stale external-agent import and canonical-tools compact assertions have been replaced with typed behavior contracts and their focused suites are green. Any remaining broad-filter failures must be evaluated independently rather than inferred from those resolved cases.
- `external_close_status_changed_event_carries_shutdown_payload` currently fails before its status assertion because the fixture lacks an open persisted spawn edge. The adjacent external-completion status test and `subscribe_status` suite pass; treat this as independent fixture debt, not evidence against the dead-wrapper deletion.
- `process_compacted_history_preserves_separate_guardian_developer_message` currently expects guardian label `agentRole` but receives `other`; it is an independent baseline/fixture debt not reached or affected by the removed no-caller compact facade.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
