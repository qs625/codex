# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code cleanup and health work
through `2026-11-01 10:00 Asia/Shanghai`. Every tranche must have explicit
scope, independent review, relevant validation, and risk-appropriate Runtime
Capsule delivery. Stop new work at 10:00 and complete the final audit.

## Active Work

- id: `round8-rust-service-api-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round8-rust-service-api-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round7 merge complete; checkout synchronized
  files: at most one bounded crate among network-proxy-api, openai-files-api, or permissions-service-api
  base_commit: `ed7da0147`
  status: in_progress
  next_action: Inventory callers and select at most one private deletion or visibility narrowing; public API/DTO surface is NO-GO.
  validation: pending
  commit: pending

- id: `round8-rust-history-usage-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round8-rust-history-usage-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round7 merge complete; checkout synchronized
  files: at most one bounded crate among message-history, context-usage, or feedback
  base_commit: `ed7da0147`
  status: in_progress
  next_action: Inventory callers and select at most one deletion or visibility narrowing; persistence/history semantics are NO-GO.
  validation: pending
  commit: pending

- id: `round8-electron-private-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round8-electron-private-surface`
  task_type: electron_private_surface_audit
  depends_on: Round7 merge complete; checkout synchronized
  files: one bounded Electron helper excluding all prior Round1-Round7 modules and protected runtime/startup areas
  base_commit: `ed7da0147`
  status: in_progress
  next_action: Inventory callers and select at most one deletion or visibility narrowing; fixed reviewer PASS before validation.
  validation: pending
  commit: pending

- id: `round7-rust-file-service-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round7-rust-file-service-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round6 merge complete; checkout synchronized
  files: at most one bounded crate among file-system, file-watcher, or file-subscription
  base_commit: `23fa14343`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; scoped rustfmt, codex-file-subscription tests, and diff check pass.
  commit: `e08b9c298` (merge `f3d20a2b7`)
  pending_capsule_delivery: true

- id: `round7-electron-private-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round7-electron-private-surface`
  task_type: electron_private_surface_audit
  depends_on: Round6 merge complete; checkout synchronized
  files: one bounded Electron helper excluding all prior Round1-Round6 modules and protected runtime/startup areas
  base_commit: `23fa14343`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; focused tests 21/21, syntax/entry gate, production build, and diff check pass. Target-file Prettier retains pre-existing non-hunk formatting debt.
  commit: `0f7bc783f` (merge `a8b7308ba`)
  pending_capsule_delivery: true

- id: `round6-electron-private-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round6-electron-private-surface`
  task_type: electron_private_surface_audit
  depends_on: Round4/Round5 installed-effective
  files: one bounded Electron helper excluding all prior Round1-Round5 modules and protected runtime/startup areas
  base_commit: `dca9ca62a`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; focused tests 37/37, syntax/entry gate, production build, production-file Prettier, and diff check pass. Test-file Prettier retains pre-existing whole-file debt outside the touched hunk.
  commit: `948eb8e4c` (merge `8656e865d`)
  pending_capsule_delivery: true

## Installed Runtime Slice

- release: `sha256:488c0df6f5cae403ecee6439de9fc54778e056b439d203e33cd90aed73b3cfda`
  source_commit: `3f86f1c6cebf5ccb084b4d2d1dcf700c83fa3ea1`
  status: installed_effective
  committed_at: `2026-10-31T18:55:05.838+08:00`
  restart_request: `call_bc5b6b2bf96d40b9a841f428a3a39b5e`
  activation: Launcher result `committed_active`; control activation ID `f2d96c44-5767-497e-8c86-e9d4de8de6cb`.
  included_changes: Round4 privatizes the Electron git diff size limit and narrows the legacy feature lookup to its parent module. Round5 privatizes two terminal replay primitives, narrows four git-info operation helpers, and repairs the stale terminal routing source-contract test.
  build_validation: Fixed reviewers passed all implemented tranches. Canonical gitPanel and terminalPanel suites, codex-features and codex-git-info tests, Electron entry gate, production frontend build, release app-server build, packaging, manifest, executable, and deep strict code-sign checks pass.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, payload registration, and committed selection all match this release; previous is `sha256:069deb3c418c9090d43d7144b507819ffb14e510fe5a9f39746939efcf989c72`. Payload PID 59368 and app-server PID 59372 run from the new artifact.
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
- Round6 identity/context Rust inventory is a reviewer-confirmed structural NO-GO: private helpers have real callers, `InstallContext::from_exe` is an intentional public injectable detection API, and jsonrpc-types is re-exported wire/schema surface.
- Round6 API leaf Rust inventory is a clean NO-GO: private helpers have production or direct-test callers, while the remaining auth/client/feedback items are public DTO, serde, transport, retry, or telemetry contracts.
- Round7 auth/storage Rust inventory is a reviewer-confirmed structural NO-GO: private helpers and platform backends have real consumers, while the low-reference AWS and LM Studio items are intentional public APIs.
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
