# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code cleanup and health work
through `2026-11-01 10:00 Asia/Shanghai`. Every tranche must have explicit
scope, independent review, relevant validation, and risk-appropriate Runtime
Capsule delivery. Stop new work at 10:00 and complete the final audit.

## Active Work

- id: `round1-electron-main-dead-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round1-electron-main-dead-surface`
  task_type: dead_surface_audit_and_narrowing
  depends_on: none
  files: `apps/root-worker-prototype/electron/main.cjs` only unless one directly coupled test is required
  base_commit: `e7c3b6c0995d96ba27aa556a190aafb922e22dbe`
  status: closed_no_go_already_satisfied
  next_action: None. Both candidates and the coupled import were already deleted by ancestor `6606860c5`; real relaunch and Browser navigation helpers remain live.
  validation: Repository inventory and Git -S history confirm no current definitions/callers and a clean checkout; no implementation, review, test, or Capsule work is required.
  commit: none

- id: `remove-codex-apps-mcp-tools`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `feature/remove-codex-apps-mcp-tools`
  task_type: product_surface_removal
  depends_on: round1 Electron tranche closed with no diff
  files: host-owned `codex_apps` MCP registration/exposure path and directly coupled tests; exact set pending inventory
  base_commit: `e7c3b6c0995d96ba27aa556a190aafb922e22dbe`
  status: merged_pending_capsule
  next_action: Build a complete canonical Runtime Capsule, restart once, and verify installed new-turn direct/deferred/tool_search exposure excludes codex_apps while generic MCP remains available.
  validation: Fixed reviewer final PASS after preventing a namespaced-round-trip coverage regression. Canonical exposure 5/5, namespace unit/integration, hidden dynamic tool, `client_app` namespaced round-trip, old-history replay, production frontend build, and debug app-server build pass.
  commit: `0f852ec7d` (merge `14d0eec21`)
  pending_capsule_delivery: true

- id: `round1-frontend-dead-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round1-frontend-dead-surface`
  task_type: frontend_surface_audit_and_narrowing
  depends_on: none
  files: bounded frontend helper/module outside retained NO-GO areas
  base_commit: `e7c3b6c0995d96ba27aa556a190aafb922e22dbe`
  status: merged_pending_capsule
  next_action: Include in the next complete Runtime Capsule with the inserted product removal.
  validation: Fixed reviewer PASS; adjacent icon consumer test 11/11, Prettier, production build, and diff check pass. Full `tsc --noEmit` remains blocked by unrelated baseline App/annotation/test errors.
  commit: `7aba2ab9e` (merge `dfa381a48`)
  pending_capsule_delivery: true

- id: `round1-rust-dead-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round1-rust-dead-surface`
  task_type: rust_surface_audit_and_narrowing
  depends_on: none
  files: bounded Rust module outside schema, persistence, and lifecycle state machines
  base_commit: `e7c3b6c0995d96ba27aa556a190aafb922e22dbe`
  status: merged_pending_capsule
  next_action: Include in the next complete Runtime Capsule with the inserted product removal.
  validation: Fixed reviewer PASS; pending replay focused test and codex-cli build pass. Full TUI lib suite is blocked by a pre-existing stack overflow; stable rustfmt cannot apply the repository nightly import grouping, while the target file has no format diff.
  commit: `a5cff9dc3` (merge `4ff953b96`)
  pending_capsule_delivery: true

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
