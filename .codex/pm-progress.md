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
  depends_on: installed Runtime Capsule `sha256:cda83fe70bb9824aa5bf586795f14da2c317c413d17da48cb40b60aa6225371d`
  files: `.codex/pm-progress.md`
  base_commit: `bd1d63edcffa83b4f773dd0c9eaee57ab9bc0d73`
  status: awaiting_10am_close
  next_action: At 10:00 confirm no active owner, command, merge, Capsule, restart, or installed acceptance work remains; report retained NO-GO decisions and historical Launcher risk; then complete the Goal.
  validation: Round8 is merged, fully validated, installed-effective, and accepted in the Electron renderer. No new code-health tranche may start.
  commit: none

## Installed Runtime Slice

- release: `sha256:cda83fe70bb9824aa5bf586795f14da2c317c413d17da48cb40b60aa6225371d`
  source_commit: `bd1d63edcffa83b4f773dd0c9eaee57ab9bc0d73`
  status: installed_effective
  committed_at: `2026-10-31T08:27:44+08:00`
  restart_request: `call_e9fbdc97ab6f4aeea64ef21ec7c92d87`
  activation: Launcher result `committed_active`; control activation ID `bfc75e65-8e31-4b25-9913-7040940ec6aa`.
  included_changes: Round8 narrows the zero-caller `CHAT_PLACEHOLDER_NAME` export while preserving its internal comparison. Independent test-only repairs close WebSocket stream arity, model-client fake-result typing, and all 34 stale `thread.test.ts` expectations.
  build_validation: Fixed reviewers passed every tranche. Canonical WebSocket integration 16/16, model-service focused test 1/1 with 211 tests listed, `thread.test.ts` 348/348, thread-create-name 3/3, Electron syntax/entry gates, production frontend build, debug and release app-server builds, packaging, and manifest generation pass.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, payload registration, and committed candidate all match this release; previous is `sha256:dd889da2938294b7b823e9271996554f733dc763c8e5651a8f9ab68500c0445f`. Payload PID 46999 and app-server PID 47003 run from the new artifact. Deep strict code-sign verification passes.
  installed_validation: Renderer URL resolves inside the new artifact; UA contains Electron 37.10.3; document is complete; console has 0 errors and 0 warnings. Projects, `/self`, active Goal, conversation, cwd file tree, and RightPanel views restored.
  known_launcher_state: Historical control-state supervision remains `degraded`, observed at `2026-10-13T17:09:25.041Z`, because of old Computer Use helper/process-group residue. This delivery does not claim supervision is clean.

## Retained Decisions and Debt

- Browser preload handshake deduplication is closed NO-GO in the current scope. `preload.cjs` is a sandbox-loadable self-contained artifact; local `require()` extraction broke four preload sandbox tests. Revisit only with an explicit bundling/codegen design and packaged sandbox validation.
- Pure deletion of `latestPlansByThreadId` is NO-GO because plan-before-thread followed by an authoritative snapshot without a plan can lose the update.
- Broad Workspace-tabs, hydration, composer/send, Browser/Terminal/workspace, main, and RightPanel refactors remain NO-GO without a smaller evidence-backed boundary.
- Terminal standalone raw 8-bit C1 compatibility remains NO-GO without a concrete legacy producer and byte contract.
- The 34-item `thread.test.ts` baseline debt is closed; the canonical suite passes 348/348.
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
