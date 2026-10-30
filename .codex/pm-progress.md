# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code-health work through
`2026-10-31 10:00 Asia/Shanghai`. Start another bounded tranche only when no
merge, Capsule, restart, or installed acceptance work is in flight. At 10:00,
stop new work and complete the final audit and report.

## Active Work

- id: `audit-electron-code-health-round6`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `audit/electron-code-health-round6`
  task_type: read_only_code_health_discovery
  depends_on: round5 installed-effective
  files: bounded Electron lifecycle/IPC helper modules outside the closed preload and broad main NO-GO surfaces
  base_commit: `78fd8b42c`
  status: in_progress
  next_action: Return at most two one- or two-file deletion/narrowing candidates with exact callers, ownership, invariants, tests, and packaged-runtime risk; otherwise NO-GO.
  validation: read-only; no tests or builds
  commit: none

- id: `diagnose-rightpanel-test-debt-round6`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `audit/rightpanel-test-debt-round6`
  task_type: read_only_test_debt_diagnosis
  depends_on: 30 pre-existing RightPanel render-harness/Init Context failures
  files: `RightPanel.test.tsx` harness and only the minimal directly authoritative Init Context/render setup
  base_commit: `78fd8b42c`
  status: in_progress
  next_action: Reproduce one representative failure, classify shared root cause and whether a bounded fixture/harness correction can close the debt without production behavior change; return GO/NO-GO with exact regression matrix.
  validation: read-only diagnosis may run only the narrow representative test; no edits/builds/format
  commit: none

- id: `audit-rust-code-health-round6`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `audit/rust-code-health-round6`
  task_type: read_only_code_health_discovery
  depends_on: round5 agent-job surface installed-effective
  files: bounded state/runtime helper surfaces excluding agent jobs and prior thread/command work
  base_commit: `78fd8b42c`
  status: in_progress
  next_action: Return at most two independently mergeable deletion/ownership-narrowing candidates with exact callers, file caps, invariants, and focused validation; otherwise NO-GO.
  validation: read-only; no tests/builds/rustfmt
  commit: none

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
