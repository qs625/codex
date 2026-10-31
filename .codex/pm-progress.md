# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code cleanup and health work
through `2026-11-01 10:00 Asia/Shanghai`. Every tranche must have explicit
scope, independent review, relevant validation, and risk-appropriate Runtime
Capsule delivery. Stop new work at 10:00 and complete the final audit.

## Active Work

- id: `round5-rust-file-git-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round5-rust-file-git-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round4 merge complete; checkout synchronized
  files: at most one bounded crate among git-info, git-baseline, or file-search
  base_commit: `ccd798947`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule after the independent terminal test debt is closed.
  validation: Fixed reviewer PASS; targeted rustfmt, codex-git-info tests, and diff check pass.
  commit: `a6755a0fe` (merge `23188b010`)
  pending_capsule_delivery: true

- id: `round5-electron-private-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round5-electron-private-surface`
  task_type: electron_private_surface_audit
  depends_on: Round4 merge complete; checkout synchronized
  files: one bounded Electron helper excluding all prior Round1-Round4 modules and protected runtime/startup areas
  base_commit: `ccd798947`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule after the independent terminal test debt is closed.
  validation: Fixed reviewer PASS; replay-focused tests 8/8, syntax/entry gate, production build, and diff check pass. Full terminalPanel suite has one deterministic pre-existing stale main.cjs text assertion; target Prettier has two pre-existing non-hunk formatting differences.
  commit: `6de34b684` (merge `8bc779943`)
  pending_capsule_delivery: true

- id: `round5-terminal-test-debt`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `fix/round5-terminal-test-debt`
  task_type: test_contract_repair
  depends_on: Round5 Electron merge; checkout synchronization
  files: `apps/root-worker-prototype/electron/terminalPanel.test.cjs` and only directly required production evidence
  base_commit: latest synchronized canonical
  status: merged_pending_capsule
  next_action: Run canonical batch validation, then include in the Round4/Round5 complete Runtime Capsule.
  validation: Fixed reviewer PASS after a P2 marker-ordering finding was repaired; terminalPanel tests 56/56, focused routing test, syntax/entry gate, and diff check pass. Target Prettier retains two pre-existing non-hunk formatting differences.
  commit: `798b4a8f4` (merge `7e120cfc2`)
  pending_capsule_delivery: true

- id: `round4-rust-private-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round4-rust-private-surface`
  task_type: rust_private_surface_audit
  depends_on: Round2/Round3 installed-effective
  files: one bounded non-TUI Rust module outside plugin marketplace, schema, persistence, lifecycle/recovery, provider, and codex_apps
  base_commit: `c57bfd248`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; targeted rustfmt, codex-features tests 47/47, and diff check pass.
  commit: `34fb6ef94` (merge `173558893`)
  pending_capsule_delivery: true

- id: `round4-electron-private-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round4-electron-private-surface`
  task_type: electron_private_surface_audit
  depends_on: Round2/Round3 installed-effective
  files: one bounded Electron helper module outside main, preload, Launcher, installedArtifactUpdate, threadCreateName, appServerClient, homeDefaults, and environment
  base_commit: `c57bfd248`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; gitPanel focused tests, syntax/entry gate, target Prettier, production build, and diff check pass.
  commit: `f799b8afd` (merge `c5736f9a3`)
  pending_capsule_delivery: true

## Installed Runtime Slice

- release: `sha256:069deb3c418c9090d43d7144b507819ffb14e510fe5a9f39746939efcf989c72`
  source_commit: `2d6527530ce9f91b37a734eccb97dcad54005edd`
  status: installed_effective
  committed_at: `2026-10-31T18:27:10.690+08:00`
  restart_request: `call_a69641bf28a3477c907b6a706b8edbd3`
  activation: Launcher result `committed_active`; control activation ID `52b47762-b526-4712-a68b-47c0c7e39073`.
  included_changes: Round2 narrows app-server client test-only exports and the voice transcript helper, and removes the unused TUI line-ending builder. Round3 privatizes Electron environment internals, removes the test-only run-config snapshot helper, and narrows the plugin marketplace parser to its parent module.
  build_validation: Fixed reviewers passed all six tranches. Canonical Electron tests pass 66/66, frontend focused tests pass 9/9, TUI wrapping and plugin-service marketplace tests pass, production frontend and debug/release app-server builds pass, and packaging, manifest, executable, and deep strict code-sign checks pass.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, payload registration, and committed selection all match this release; previous is `sha256:046097712421a7823f953299c09730e10bbe3f72604e51e4d4b155e7cad098fb`. Payload PID 46460 and app-server PID 46470 run from the new artifact.
  installed_validation: Renderer URL resolves inside the new artifact; UA contains Electron 37.10.3; document is complete; console has 0 errors and 0 warnings. Projects, `/self`, active Goal, conversation, and RightPanel restored.
  known_launcher_state: Historical control-state supervision remains `degraded`, observed at `2026-10-13T17:09:25.041Z`, because of old Computer Use helper/process-group residue. This delivery does not claim supervision is clean.

## Retained Decisions and Debt

- Browser preload handshake deduplication is closed NO-GO in the current scope. `preload.cjs` is a sandbox-loadable self-contained artifact; local `require()` extraction broke four preload sandbox tests. Revisit only with an explicit bundling/codegen design and packaged sandbox validation.
- Pure deletion of `latestPlansByThreadId` is NO-GO because plan-before-thread followed by an authoritative snapshot without a plan can lose the update.
- Broad Workspace-tabs, hydration, composer/send, Browser/Terminal/workspace, main, and RightPanel refactors remain NO-GO without a smaller evidence-backed boundary.
- Terminal standalone raw 8-bit C1 compatibility remains NO-GO without a concrete legacy producer and byte contract.
- The 34-item `thread.test.ts` baseline debt is closed; the canonical suite passes 348/348.
- Generic namespaced dynamic tools currently lack a canonical `item/completed` projection. Their request, response submission, provider follow-up, and turn completion work; the unnamespaced path retains completed-item coverage. This is independent of the codex_apps removal.
- Round4 frontend private-surface inventory is a clean NO-GO: remaining low-reference exports either have real production consumers, fall in explicit broad/UI/runtime exclusions, or are recent ownership hotspots. The fixed reviewer found no fresh safe candidate; no code or empty commit was produced.
- Round5 leaf Rust inventory is a clean NO-GO: ansi-escape, arg0, and async-utils retain real public, cross-crate, function-item, cancellation, or platform-specific consumers. The fixed reviewer confirmed that the Windows/MSVC arg0 gate cannot be replaced with host-only evidence.
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
