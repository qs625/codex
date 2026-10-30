# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code-health work through
`2026-10-31 10:00 Asia/Shanghai`. Start another bounded tranche only when no
merge, Capsule, restart, or installed acceptance work is in flight. At 10:00,
stop new work and complete the final audit and report.

## Active Work

- id: `remove-test-only-capsule-exit-export`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/remove-test-only-capsule-exit-export`
  task_type: test_only_production_surface_narrowing
  depends_on: round6 Electron audit candidate A fixed-reviewer GO
  files: `apps/root-worker-prototype/electron/appLifecycle.cjs`, `apps/root-worker-prototype/electron/appLifecycle.test.cjs`
  base_commit: `3cdac974d`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS before validation; appLifecycle 30/30, syntax/entry gates, exact export/caller inventory, diff check, and production frontend build pass.
  commit: `57b906200`
  pending_capsule_delivery: true

- id: `remove-main-entry-derived-result`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/remove-main-entry-derived-result`
  task_type: unused_derived_result_deletion
  depends_on: round6 Electron audit candidate B; candidate A accepted or closed
  files: `apps/root-worker-prototype/electron/mainEntryGuard.cjs`, `apps/root-worker-prototype/electron/mainEntryGuard.test.cjs`
  base_commit: current owner checkout after candidate A
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS before validation; guard tests 4/4, syntax/entry gates, exact caller inventory, diff check, and production frontend build pass.
  commit: `08bd01aad`
  pending_capsule_delivery: true

- id: `repair-rightpanel-workflow-fixture-order`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `test/repair-rightpanel-workflow-fixture-order`
  task_type: stale_test_fixture_order_repair
  depends_on: round6 RightPanel diagnosis part A fixed-reviewer GO
  files: `apps/root-worker-prototype/src/components/RightPanel.test.tsx`
  base_commit: `3cdac974d`
  status: merged
  next_action: None; pure test repair needs no Runtime Capsule.
  validation: Fixed reviewer PASS; direct ContextInspector passes; TDZ removed; full suite now proves all 30 remaining failures share the missing Electron bridge family; production frontend build and diff check pass.
  commit: `fb26f626b`

- id: `repair-rightpanel-electron-bridge-harness`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `test/repair-rightpanel-electron-bridge-harness`
  task_type: stale_ssr_environment_fixture_repair
  depends_on: workflow fixture order repair merged; full suite re-enumerated 30/30 missing bridge family
  files: `apps/root-worker-prototype/src/components/RightPanel.test.tsx`
  base_commit: current owner checkout after fixture-order repair
  status: merged
  next_action: None; pure test repair needs no Runtime Capsule.
  validation: Fixed reviewer PASS; shared harness focused matrix 8/8, browser isolation, production frontend build and diff check pass; full suite improved from 95/125 to 124/125.
  commit: `79efb0452`

- id: `repair-rightpanel-direct-render-bridge`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `test/repair-rightpanel-direct-render-bridge`
  task_type: stale_direct_render_fixture_repair
  depends_on: shared bridge harness merged; sole remaining RightPanel failure identified
  files: `apps/root-worker-prototype/src/components/RightPanel.test.tsx`
  base_commit: current owner checkout after shared harness repair
  status: in_progress
  next_action: Make the sole direct-render goal-details test reuse the verified local bridge helper without changing assertions or production, review before focused/full suite and build.
  validation: Full suite currently 124/125; sole failure exact stack is missing `window.codexDesktop` at the direct render.
  commit: none

- id: `unify-remote-control-enrollment-dto`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/unify-remote-control-enrollment-dto`
  task_type: duplicate_dto_authority_narrowing
  depends_on: round6 Rust audit GO-2
  files: `codex-rs/state/src/runtime/remote_control.rs`, `codex-rs/state/src/runtime/api.rs`
  base_commit: `3cdac974d`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS before validation; state remote_control 2/2, transport persisted enrollment path, debug app-server build, duplicate DTO/conversion inventory, rustfmt and diff check pass.
  commit: `f6c96ead0`
  pending_capsule_delivery: true

- id: `delete-unused-state-log-wrapper`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/delete-unused-state-log-wrapper`
  task_type: dead_runtime_surface_deletion
  depends_on: round6 Rust audit GO-1; remote-control tranche accepted or closed
  files: `codex-rs/state/src/runtime/logs.rs`
  base_commit: current owner checkout after remote-control tranche
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule.
  validation: Fixed reviewer PASS before validation; state logs 23/23, debug app-server build, exact symbol inventory, rustfmt and diff check pass.
  commit: `4c145c584`
  pending_capsule_delivery: true

- id: `code-health-2026-10-31-close`
  owner: `/self`
  checkout: `~/.morpheus/source_workspace`
  branch: `main`
  task_type: scheduled_goal_close
  depends_on: installed Runtime Capsule `sha256:b996b0ab4245b3472596802c6c5f4cf1119df8157eeba1526a706fb19d08e93f`
  files: `.codex/pm-progress.md`
  base_commit: `85dd53f32709426925ccceaab1be13ce600bc0f6`
  status: awaiting_10am_close
  next_action: At 10:00 stop all new code-health work, confirm no active owner or delivery work remains, report residual debt and risk, then complete the Goal if its contract is satisfied.
  validation: The full merged tranche passed fixed reviews, focused frontend/controller and Rust tests, Electron tests, production frontend build, debug app-server build, canonical release build, Launcher activation, and installed Electron smoke validation.
  commit: none

## Installed Runtime Slice

- release: `sha256:b996b0ab4245b3472596802c6c5f4cf1119df8157eeba1526a706fb19d08e93f`
  source_commit: `85dd53f32709426925ccceaab1be13ce600bc0f6`
  status: installed_effective
  committed_at: `2026-10-31T05:44:53+08:00`
  restart_request: `call_22be51b80b664b4496a9169e32f52552`
  activation: Launcher result `committed_active`; control activation ID `05b241ae-1856-4d94-b9cc-918b459f0a9f`.
  included_changes: All changes from release `40d76c...`, plus system notification public exports narrowed from three to one; two zero-caller agent-job item SQL mutators deleted while preserving the atomic running-with-thread claim path; zero-caller `AgentJobStatus::is_final` deleted.
  build_validation: Fixed reviewers PASS before validation. Canonical notification adapter 5/5, completion policy 1/1, state-api agent_job 8/8, state agent_jobs 7/7, production frontend build, debug app-server build, complete release app-server build, Electron packaging, and manifest generation pass. Only pre-existing Node deprecation and chunk-size warnings remain.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, and committed candidate all match this release; previous is `sha256:40d76c56607cd416ea2a555b80539b2256b97705dc8860e5f34bfa6676df4d6d`. Payload PID 77016 and app-server PID 77020 run from the new artifact with PGID 77016. Deep strict code-sign verification passes.
  installed_validation: Renderer URL resolves inside the new artifact; UA contains Electron 37.10.3; document is complete; console has 0 errors and 0 warnings. Projects, `/self`, active Goal, conversation, cwd file tree, and RightPanel views restored.
  known_launcher_state: Historical control-state supervision remains `degraded`, observed at `2026-10-13T17:09:25.041Z`, because of old Computer Use helper/process-group residue. This delivery does not claim supervision is clean.

## Retained Decisions and Debt

- Browser preload handshake deduplication is closed NO-GO in the current scope. `preload.cjs` is a sandbox-loadable self-contained artifact; local `require()` extraction broke four preload sandbox tests. Revisit only with an explicit bundling/codegen design and packaged sandbox validation.
- Pure deletion of `latestPlansByThreadId` is NO-GO because plan-before-thread followed by an authoritative snapshot without a plan can lose the update.
- Broad Workspace-tabs, hydration, composer/send, Browser/Terminal/workspace, main, and RightPanel refactors remain NO-GO without a smaller evidence-backed boundary.
- The full `RightPanel.test.tsx` file still has 30 pre-existing render-harness/Init Context failures. The new definition-controller tests pass 8/8; do not attribute the broad failures to this tranche.
- Terminal standalone raw 8-bit C1 compatibility remains NO-GO without a concrete legacy producer and byte contract.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
