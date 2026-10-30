# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code-health work through
`2026-10-31 10:00 Asia/Shanghai`. Start another bounded tranche only when no
merge, Capsule, restart, or installed acceptance work is in flight. At 10:00,
stop new work and complete the final audit and report.

## Active Work

- id: `code-health-2026-10-31-close`
  owner: `/self`
  checkout: `~/.morpheus/source_workspace`
  branch: `main`
  task_type: scheduled_goal_close
  depends_on: installed Runtime Capsule `sha256:dd889da2938294b7b823e9271996554f733dc763c8e5651a8f9ab68500c0445f`
  files: `.codex/pm-progress.md`
  base_commit: `db3c6901d59a1e063df0e5f8dd704f3b4d8806a6`
  status: awaiting_10am_close
  next_action: At 10:00 stop all new code-health work, confirm no active owner or delivery work remains, report residual debt and risk, then complete the Goal if its contract is satisfied.
  validation: The full merged tranche passed fixed reviews, focused frontend/controller and Rust tests, Electron tests, production frontend build, debug app-server build, canonical release build, Launcher activation, and installed Electron smoke validation.
  commit: none

## Installed Runtime Slice

- release: `sha256:dd889da2938294b7b823e9271996554f733dc763c8e5651a8f9ab68500c0445f`
  source_commit: `db3c6901d59a1e063df0e5f8dd704f3b4d8806a6`
  status: installed_effective
  committed_at: `2026-10-31T07:56:51+08:00`
  restart_request: `call_3ad0345e4ed94c5a9405ecb231348147`
  activation: Launcher result `committed_active`; control activation ID `eb2ec01d-7da5-4889-a6c6-5d4d26d547e9`.
  included_changes: All Round7 changes, corrected same-owner auth refresh E2E ownership, and typed permanent/transient external-auth refresh failure propagation so policy/protocol failures terminate the turn instead of entering retryable Stream recovery.
  build_validation: Fixed reviewer final PASS after three review rounds. Canonical login transient classification 1/1, model-service-api typed serde roundtrip 1/1, bridge classification 2/2, all four external-auth E2Es 4/4, debug and release app-server builds, Electron packaging, and manifest generation pass.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, payload registration, and committed candidate all match this release; previous is `sha256:5ed4e0b13b6fd0cc8f4c8b662e57b432568eacf16a7339afc680673fcd3b699b`. Payload PID 37770 and app-server PID 37774 run from the new artifact with PGID 37770. Deep strict code-sign verification passes.
  installed_validation: Renderer URL resolves inside the new artifact; UA contains Electron 37.10.3; document is complete; console has 0 errors and 0 warnings. Projects, `/self`, active Goal, conversation, cwd file tree, and RightPanel views restored.
  known_launcher_state: Historical control-state supervision remains `degraded`, observed at `2026-10-13T17:09:25.041Z`, because of old Computer Use helper/process-group residue. This delivery does not claim supervision is clean.

## Retained Decisions and Debt

- Browser preload handshake deduplication is closed NO-GO in the current scope. `preload.cjs` is a sandbox-loadable self-contained artifact; local `require()` extraction broke four preload sandbox tests. Revisit only with an explicit bundling/codegen design and packaged sandbox validation.
- Pure deletion of `latestPlansByThreadId` is NO-GO because plan-before-thread followed by an authoritative snapshot without a plan can lose the update.
- Broad Workspace-tabs, hydration, composer/send, Browser/Terminal/workspace, main, and RightPanel refactors remain NO-GO without a smaller evidence-backed boundary.
- Terminal standalone raw 8-bit C1 compatibility remains NO-GO without a concrete legacy producer and byte contract.
- `thread.test.ts` has 34 canonical baseline failures in Init Context/compact/child-completion cases. Restoring the deleted RunConfig label helpers produces the identical failure set, so they are independent debt.
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
