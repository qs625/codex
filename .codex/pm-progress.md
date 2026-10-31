# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code cleanup and health work
through `2026-11-01 10:00 Asia/Shanghai`. Every tranche must have explicit
scope, independent review, relevant validation, and risk-appropriate Runtime
Capsule delivery. Stop new work at 10:00 and complete the final audit.

## Active Work

- id: `round2-electron-module-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round2-electron-module-surface`
  task_type: electron_private_surface_audit
  depends_on: Round1 installed-effective
  files: one bounded Electron helper module excluding main, preload, Launcher, and prior thread-name areas
  base_commit: `8c42d41c735b034e6f24848197dae3892a2bd387`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; app-server client tests 60/60, syntax/entry gates, production build, and diff check pass. Whole-file Prettier remains blocked by pre-existing CJS formatting debt; touched lines match formatter output.
  commit: `7b3afb9cc` (merge `11a1e216c`)
  pending_capsule_delivery: true

- id: `round2-frontend-module-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round2-frontend-module-surface`
  task_type: frontend_private_surface_audit
  depends_on: Round1 installed-effective
  files: one bounded non-UI-contract frontend utility/module outside retained broad NO-GO areas
  base_commit: `8c42d41c735b034e6f24848197dae3892a2bd387`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; voice input tests 2/2, Prettier, production build, and diff check pass. Full TypeScript check retains unrelated baseline errors.
  commit: `bcc77b99d` (merge `686282242`)
  pending_capsule_delivery: true

- id: `round2-rust-module-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round2-rust-module-surface`
  task_type: rust_private_surface_audit
  depends_on: Round1 installed-effective
  files: one bounded Rust module outside TUI app-command, schema, persistence, and lifecycle/recovery
  base_commit: `8c42d41c735b034e6f24848197dae3892a2bd387`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; targeted rustfmt, wrapping tests, codex-cli build, and diff check pass.
  commit: `29154ee47` (merge `c2875d5d5`)
  pending_capsule_delivery: true

- id: `round3-electron-private-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round3-electron-private-surface`
  task_type: electron_private_surface_audit
  depends_on: round2 Electron merged; checkout sync required
  files: one bounded Electron helper module excluding all prior Round1/Round2 areas
  base_commit: latest synchronized canonical
  status: merged_pending_capsule
  next_action: Include in the Round2/Round3 batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; environment tests 6/6, syntax/entry gates, Prettier, production build, and diff check pass.
  commit: `a8ea60d15` (merge `a7bc8fd82`)
  pending_capsule_delivery: true

- id: `round3-frontend-private-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round3-frontend-private-surface`
  task_type: frontend_private_surface_audit
  depends_on: round2 frontend merged; checkout sync required
  files: one bounded frontend utility outside prior and retained NO-GO areas
  base_commit: latest synchronized canonical
  status: merged_pending_capsule
  next_action: Include in the Round2/Round3 batched complete Runtime Capsule.
  validation: Fixed reviewer PASS after final formatted-diff review; run-config tests 7/7, Prettier, production build, and diff check pass. Full TypeScript check retains unrelated baseline errors.
  commit: `f946e3b35` (merge `daae2446a`)
  pending_capsule_delivery: true

- id: `round3-rust-private-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round3-rust-private-surface`
  task_type: rust_private_surface_audit
  depends_on: round2 Rust merged; checkout sync required
  files: one bounded non-TUI Rust module outside schema/persistence/lifecycle
  base_commit: latest synchronized canonical
  status: merged_pending_capsule
  next_action: Include in the Round2/Round3 batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; plugin-service marketplace tests, scoped rustfmt, app-server debug build, and diff check pass.
  commit: `15fc8b522` (merge `3486cf75d`)
  pending_capsule_delivery: true

## Installed Runtime Slice

- release: `sha256:046097712421a7823f953299c09730e10bbe3f72604e51e4d4b155e7cad098fb`
  source_commit: `3e777cc468c37d65cb94466ceb908d9de32d66b5`
  status: installed_effective
  committed_at: `2026-10-31T18:00:57.880+08:00`
  restart_request: `call_2838288aba5d4aad8b5e0adc8c44765b`
  activation: Launcher result `committed_active`; control activation ID `9cf99a3f-9700-4f47-9de4-74e0f42f4759`.
  included_changes: Native new turns no longer direct/deferred/tool_search expose `codex_apps` MCP tools and reject new `codex_app` dynamic namespaces, while generic MCP, Computer Use, plugin/auth infrastructure, old history, and external codex_cli remain. Round1 also removes the unused frontend `MoreIcon` and TUI `AppCommand::shutdown()` wrapper.
  build_validation: Fixed reviewers passed all implemented tranches. Canonical MCP exposure 5/5, namespace unit/integration, hidden dynamic tool, namespaced round-trip, old-history replay, focused cleanup tests, production frontend build, debug/release app-server builds, packaging, manifest, executable, and deep strict code-sign checks pass.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, payload registration, and committed selection all match this release; previous is `sha256:cda83fe70bb9824aa5bf586795f14da2c317c413d17da48cb40b60aa6225371d`. Payload PID 35143 and app-server PID 35469 run from the new artifact.
  installed_validation: Renderer URL resolves inside the new artifact; UA contains Electron 37.10.3; document is complete; console has 0 errors and 0 warnings. Projects, `/self`, active Goal, conversation, cwd file tree, and RightPanel views restored. Installed `tool_search` for Codex Apps/Gmail/Calendar returns no `mcp__codex_apps__*` tools while generic Computer Use remains discoverable.
  known_launcher_state: Historical control-state supervision remains `degraded`, observed at `2026-10-13T17:09:25.041Z`, because of old Computer Use helper/process-group residue. This delivery does not claim supervision is clean.

## Retained Decisions and Debt

- Browser preload handshake deduplication is closed NO-GO in the current scope. `preload.cjs` is a sandbox-loadable self-contained artifact; local `require()` extraction broke four preload sandbox tests. Revisit only with an explicit bundling/codegen design and packaged sandbox validation.
- Pure deletion of `latestPlansByThreadId` is NO-GO because plan-before-thread followed by an authoritative snapshot without a plan can lose the update.
- Broad Workspace-tabs, hydration, composer/send, Browser/Terminal/workspace, main, and RightPanel refactors remain NO-GO without a smaller evidence-backed boundary.
- Terminal standalone raw 8-bit C1 compatibility remains NO-GO without a concrete legacy producer and byte contract.
- The 34-item `thread.test.ts` baseline debt is closed; the canonical suite passes 348/348.
- Generic namespaced dynamic tools currently lack a canonical `item/completed` projection. Their request, response submission, provider follow-up, and turn completion work; the unnamespaced path retains completed-item coverage. This is independent of the codex_apps removal.
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
