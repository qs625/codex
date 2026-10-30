# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code-health work through
`2026-10-31 10:00 Asia/Shanghai`. The current implementation tranche is frozen:
all accepted changes are merged, validated, packaged, restarted, and
installed-effective. Do not start another tranche before the 10:00 close.

## Active Work

- id: `narrow-system-notification-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/narrow-system-notification-surface`
  task_type: private_surface_narrowing
  depends_on: round5 App audit fixed-reviewer GO
  files: `apps/root-worker-prototype/src/lib/systemNotification.ts`, `apps/root-worker-prototype/src/lib/systemNotification.test.ts`
  base_commit: `58f645c40`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule with the current low-risk code-health tranche.
  validation: Fixed reviewer PASS before validation; notification adapter 5/5, completion policy 1/1, static export/caller inventory, targeted Prettier, diff check, and production frontend build pass.
  commit: `5813fa46b`
  pending_capsule_delivery: true

- id: `delete-unused-agent-job-item-mutators`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/delete-unused-agent-job-item-mutators`
  task_type: dead_runtime_surface_deletion
  depends_on: round5 Rust audit GO-1
  files: `codex-rs/state/src/runtime/agent_jobs.rs`
  base_commit: `58f645c40`
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule with the current code-health tranche.
  validation: Fixed reviewer PASS before validation and again after the approved claim-chain test; state agent_jobs 7/7, debug app-server build, targeted rustfmt, diff check, and exact deleted-symbol inventory pass.
  commit: `e27f3dc38`
  pending_capsule_delivery: true

- id: `delete-unused-agent-job-status-final-helper`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/delete-unused-agent-job-status-final-helper`
  task_type: dead_public_helper_deletion
  depends_on: round5 Rust audit GO-2; `delete-unused-agent-job-item-mutators` merged
  files: `codex-rs/state-api/src/agent_job.rs`
  base_commit: current canonical after GO-1 merge
  status: merged_pending_capsule
  next_action: Batch into the next Runtime Capsule with the current code-health tranche.
  validation: Fixed reviewer PASS before validation; state-api agent_job 8/8, state agent_jobs 7/7, debug app-server build, targeted rustfmt, diff check, and exact type-specific symbol inventory pass.
  commit: `7468c1c27`
  pending_capsule_delivery: true

- id: `code-health-2026-10-31-close`
  owner: `/self`
  checkout: `~/.morpheus/source_workspace`
  branch: `main`
  task_type: scheduled_goal_close
  depends_on: installed Runtime Capsule `sha256:40d76c56607cd416ea2a555b80539b2256b97705dc8860e5f34bfa6676df4d6d`
  files: `.codex/pm-progress.md`
  base_commit: `4ec7105e11da33a3f37631c9a8b5bac3422839a3`
  status: awaiting_10am_close
  next_action: At 10:00 stop all new code-health work, confirm no active owner or delivery work remains, report residual debt and risk, then complete the Goal if its contract is satisfied.
  validation: The full merged tranche passed fixed reviews, focused frontend/controller and Rust tests, Electron tests, production frontend build, debug app-server build, canonical release build, Launcher activation, and installed Electron smoke validation.
  commit: none

## Installed Runtime Slice

- release: `sha256:40d76c56607cd416ea2a555b80539b2256b97705dc8860e5f34bfa6676df4d6d`
  source_commit: `4ec7105e11da33a3f37631c9a8b5bac3422839a3`
  status: installed_effective
  committed_at: `2026-10-31T05:15:38+08:00`
  restart_request: `call_8d96920a6ecb4b9da6fea8e8cef09072`
  activation: Launcher result `committed_active`; control activation ID `15b3acc6-2d70-4744-911a-37d1ef426075`.
  included_changes: App File Preview, Thread Goal, Run Config, and Approval Request controller extractions; RightPanel Git diff, Git snapshot/commit-files, File Preview edit/save, and LSP definition controller extractions; dead or private Rust thread-status, compact, EventCommand, spawn-policy, and exec-request surfaces removed or narrowed; dead Electron residuals removed; three independent stale test fixtures repaired.
  build_validation: Canonical controller-focused tests 34/34; Definition/Git/File Preview/Conversation focused matrices; Electron main/preload syntax and lifecycle/navigation/tabs/Git matrices; command-service, file-subscription EventCommand, external-close, guardian compact, and compact-checkpoint suites; debug app-server build; production frontend build. Only pre-existing deprecation, chunk-size, macOS `__eh_frame`, and future-incompat warnings remain.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, and committed candidate all match this release; previous is `sha256:78bea4f80e17832fec0d26bf21bb6e3802c4c48a45bb04a1689b632ce9e61e83`. Payload PID 67892 and app-server PID 67896 run from the new artifact with PGID 67892. Deep strict code-sign verification passes.
  installed_validation: Renderer URL resolves inside the new artifact; UA contains Electron 37.10.3; document is complete; console has 0 errors and 0 warnings. Projects, `/self`, active Goal, conversation, cwd file tree, and RightPanel views restored. Opening and closing a real `package.json` File Preview succeeded without console errors.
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
