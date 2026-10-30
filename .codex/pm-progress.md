# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code-health work through
`2026-10-31 10:00 Asia/Shanghai`. Start another bounded tranche only when no
merge, Capsule, restart, or installed acceptance work is in flight. At 10:00,
stop new work and complete the final audit and report.

## Active Work

- id: `round7-electron-surface-b`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round7-electron-surface-b`
  task_type: electron_surface_audit
  depends_on: first Electron candidate closed NO-GO because ancestor `6606860c5` already removed it
  files: bounded 1–2 file candidate under `apps/root-worker-prototype/electron`, excluding main/preload/navigation/relaunch/Launcher
  base_commit: `0b6c1b28e`
  status: merged_pending_capsule
  next_action: Batch this low-risk Electron production deletion into the next complete Runtime Capsule.
  validation: Fixed reviewer PASS before validation; threadConfig 11/11, syntax/entry gates, targeted Prettier, production frontend build, exact symbol inventory, and diff check pass.
  commit: `b49b24a3a`
  pending_capsule_delivery: true

- id: `round7-frontend-boundary`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round7-frontend-boundary`
  task_type: frontend_surface_audit
  depends_on: Round6 installed-effective; checkout synchronized to `0b6c1b28e`
  files: bounded 1–2 file candidate under `apps/root-worker-prototype/src`, excluding retained broad NO-GO areas
  base_commit: `0b6c1b28e`
  status: merged_pending_capsule
  next_action: Batch this low-risk frontend production deletion into the next complete Runtime Capsule.
  validation: Fixed reviewer PASS before validation; configSettings 22/22, SettingsPanel 6/6, targeted Prettier, production frontend build, and diff check pass.
  commit: `485809b1c`
  pending_capsule_delivery: true

- id: `round7-frontend-boundary-b`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round7-frontend-boundary-b`
  task_type: frontend_surface_audit
  depends_on: first frontend tranche merged; checkout must fast-forward before work
  files: bounded 1–2 file candidate under `apps/root-worker-prototype/src/lib`, excluding configSettings and retained broad NO-GO areas
  base_commit: latest canonical after synchronization
  status: merged_pending_capsule
  next_action: Batch this low-risk frontend production deletion into the next complete Runtime Capsule.
  validation: Fixed reviewer PASS before validation; three Conversation suites 192/192, targeted Prettier, production frontend build, exact symbol inventory, and diff check pass.
  commit: `5a9ebcbcb`
  pending_capsule_delivery: true

- id: `round7-rust-surface-b`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round7-rust-surface-b`
  task_type: rust_surface_audit
  depends_on: state/state-api/transport audit closed reviewed NO-GO; checkout must fast-forward before work
  files: bounded 1–2 file candidate under app-server-protocol/app-server, excluding wire/schema/generated/state-machine paths
  base_commit: latest canonical after synchronization
  status: merged_pending_capsule
  next_action: Batch this low-risk app-server inlining into the next complete Runtime Capsule; separately diagnose the downstream focused integration failure.
  validation: Fixed reviewer PASS before validation; targeted rustfmt, exact symbol inventory, diff check, and debug app-server build pass. Focused auth-refresh test reaches and passes the unchanged reason mapping assertion, then fails because the retry still uses the initial token; baseline status is under separate diagnosis.
  commit: `564871503`
  pending_capsule_delivery: true

- id: `round7-external-auth-refresh-diagnosis`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `bugdiag/external-auth-refresh-token-reuse`
  task_type: diagnosis_only
  depends_on: downstream failure observed while validating `564871503`
  files: read-only inspection of app-server account test, auth cache/update, and retry path
  base_commit: latest canonical after synchronization
  status: in_progress
  next_action: Prove baseline behavior and locate the failing layer; report a separate fix brief if warranted, without modifying code.
  validation: pending
  commit: none

- id: `round7-electron-surface-c`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round7-electron-surface-c`
  task_type: electron_surface_audit
  depends_on: surface-b merged; checkout must fast-forward before work
  files: bounded thread-list/self-project/config-adjacent Electron candidate, excluding retained high-risk areas
  base_commit: latest canonical after synchronization
  status: in_progress
  next_action: Find at most one new evidence-backed deletion or narrowing, fixed-review it, then validate; return NO-GO if none is safe.
  validation: pending
  commit: pending

- id: `round7-frontend-boundary-c`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round7-frontend-boundary-c`
  task_type: frontend_surface_audit
  depends_on: surface-b merged; checkout must fast-forward before work
  files: bounded 1–2 file candidate under `src/lib`, excluding prior Round7 files and retained broad NO-GO areas
  base_commit: latest canonical after synchronization
  status: in_progress
  next_action: Find at most one new evidence-backed deletion or narrowing, fixed-review it, then validate; return NO-GO if none is safe.
  validation: pending
  commit: pending

- id: `code-health-2026-10-31-close`
  owner: `/self`
  checkout: `~/.morpheus/source_workspace`
  branch: `main`
  task_type: scheduled_goal_close
  depends_on: installed Runtime Capsule `sha256:08f8589ae969ae91648e6b7fb158d8d52ae5a2676ca9918c76cc27d6b13c284d`
  files: `.codex/pm-progress.md`
  base_commit: `c7cbd1c32d3f5857cdf8865a3c99b89255afc544`
  status: awaiting_10am_close
  next_action: At 10:00 stop all new code-health work, confirm no active owner or delivery work remains, report residual debt and risk, then complete the Goal if its contract is satisfied.
  validation: The full merged tranche passed fixed reviews, focused frontend/controller and Rust tests, Electron tests, production frontend build, debug app-server build, canonical release build, Launcher activation, and installed Electron smoke validation.
  commit: none

## Installed Runtime Slice

- release: `sha256:08f8589ae969ae91648e6b7fb158d8d52ae5a2676ca9918c76cc27d6b13c284d`
  source_commit: `c7cbd1c32d3f5857cdf8865a3c99b89255afc544`
  status: installed_effective
  committed_at: `2026-10-31T06:16:35+08:00`
  restart_request: `call_fb4ff25da0f64cbe974ca733b098076b`
  activation: Launcher result `committed_active`; control activation ID `54e94cf0-a989-448d-9327-f2c84350b941`.
  included_changes: All Round5 changes, plus two Electron production-surface narrowings, one remote-control enrollment DTO authority unification, one dead State log wrapper deletion, and three RightPanel test-harness repairs.
  build_validation: Fixed reviewers PASS before validation. Canonical RightPanel 125/125, Electron appLifecycle/mainEntryGuard exact tests and entry gates, state remote-control 2/2, state logs 23/23, transport persisted enrollment path, production frontend build, debug and release app-server builds, Electron packaging, and manifest generation pass. Only pre-existing Node deprecation and chunk-size warnings remain.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, payload registration, and committed candidate all match this release; previous is `sha256:b996b0ab4245b3472596802c6c5f4cf1119df8157eeba1526a706fb19d08e93f`. Payload PID 86902 and app-server PID 86906 run from the new artifact with PGID 86902. Deep strict code-sign verification passes.
  installed_validation: Renderer URL resolves inside the new artifact; UA contains Electron 37.10.3; document is complete; console has 0 errors and 0 warnings. Projects, `/self`, active Goal, conversation, cwd file tree, and RightPanel views restored.
  known_launcher_state: Historical control-state supervision remains `degraded`, observed at `2026-10-13T17:09:25.041Z`, because of old Computer Use helper/process-group residue. This delivery does not claim supervision is clean.

## Retained Decisions and Debt

- Browser preload handshake deduplication is closed NO-GO in the current scope. `preload.cjs` is a sandbox-loadable self-contained artifact; local `require()` extraction broke four preload sandbox tests. Revisit only with an explicit bundling/codegen design and packaged sandbox validation.
- Pure deletion of `latestPlansByThreadId` is NO-GO because plan-before-thread followed by an authoritative snapshot without a plan can lose the update.
- Broad Workspace-tabs, hydration, composer/send, Browser/Terminal/workspace, main, and RightPanel refactors remain NO-GO without a smaller evidence-backed boundary.
- Terminal standalone raw 8-bit C1 compatibility remains NO-GO without a concrete legacy producer and byte contract.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
