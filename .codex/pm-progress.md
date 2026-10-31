# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code cleanup and health work
through `2026-11-01 10:00 Asia/Shanghai`. Every tranche must have explicit
scope, independent review, relevant validation, and risk-appropriate Runtime
Capsule delivery. Stop new work at 10:00 and complete the final audit.

## Active Work

- id: `round11-rust-exec-leaf-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round11-rust-exec-leaf-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round9/Round10 installed-effective; checkout synchronized
  files: at most one bounded crate among exec-server or execpolicy
  base_commit: `9fb428a5a`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; scoped rustfmt, codex-exec-server tests, production cargo check, residual caller scan, and diff check pass.
  commit: `d8632489b5` (merge `b82fda121`)
  pending_capsule_delivery: true

- id: `round11-rust-shell-leaf-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round11-rust-shell-leaf-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round9/Round10 installed-effective; checkout synchronized
  files: `codex-rs/shell-utils`
  base_commit: `9fb428a5a`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; scoped rustfmt, codex-shell-utils tests 138/138, residual caller scan, and diff check pass.
  commit: `28b9b2fb2` (merge `a7315d4d5`)
  pending_capsule_delivery: true

- id: `round12-process-hardening-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round12-process-hardening-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round11 merge complete; checkout synchronized
  files: `codex-rs/process-hardening`
  base_commit: `300862e1a`
  status: deving
  next_action: Complete caller inventory; produce one reviewed bounded change or clean NO-GO.
  validation: Pending fixed-reviewer decision and target-crate verification.
  commit: pending

- id: `round12-stdio-uds-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round12-stdio-uds-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round11 merge complete; checkout synchronized
  files: `codex-rs/stdio-to-uds`
  base_commit: `300862e1a`
  status: deving
  next_action: Complete caller inventory; produce one reviewed bounded change or clean NO-GO.
  validation: Pending fixed-reviewer decision and target-crate verification.
  commit: pending

- id: `round12-browser-bounds-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round12-browser-bounds-surface`
  task_type: electron_private_surface_audit
  depends_on: Round11 merge complete; checkout synchronized
  files: `apps/root-worker-prototype/electron/browserPanelBounds.cjs` and its direct test
  base_commit: `300862e1a`
  status: deving
  next_action: Complete export/caller inventory; produce one reviewed bounded change or clean NO-GO.
  validation: Pending fixed-reviewer decision and focused Electron verification.
  commit: pending

## Installed Runtime Slice

- release: `sha256:eb91752d2f05cb83f6bd2d43128fb416a16e50e1ddefa07411ce8baec2906382`
  source_commit: `aead8795220c53acad927a5ab76bb47272b28e38`
  status: installed_effective
  committed_at: `2026-10-31T19:50:00.664+08:00`
  restart_request: `call_80f1989fa0bf40b382e1a1ffb55714e4`
  activation: Launcher result `committed_active`; control activation ID `31a4434a-6ecd-4bf3-b350-5961ebbe603b`.
  included_changes: Round9 privatizes OTEL Statsig configuration constants and the Electron overlay socket-path validator. Round10 privatizes the local-HTML containment helper and login API-key exchange helper; the independent login keyring golden test now matches the Morpheus home fixture and guards legacy-key separation.
  build_validation: Fixed reviewers passed all production tranches and the independent test repair. Canonical codex-login and codex-otel tests, Electron overlay/local-HTML/MCP suites, Electron entry gate, production frontend build, release app-server build, packaging, manifest, executable, and deep strict code-sign checks pass.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, payload registration, and committed selection all match this release; previous is `sha256:ebfe45318c64af8bb4aacd348efc78882bc151f148228e99f8f3506f36aa9951`. Payload PID 83337 and app-server PID 83350 run from the new artifact.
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
- Round8 service API Rust inventory is a reviewer-confirmed structural NO-GO: the three crates are public contract layers, private helpers have real callers, and low-reference partial network config DTOs remain public serde/config compatibility surface.
- Round9 requirements Rust inventory is a clean NO-GO: all private helpers have direct, test, function-item, macro, cfg, or schema-attribute callers; remaining public items carry config, policy, serde, or platform contracts.
- Round10 hooks/templates Rust inventory is a clean NO-GO: private helpers all have direct, attribute, cfg, macro, or test callers; remaining surfaces carry hook execution, event, schema, or template contracts.
- Round11 Electron `requestClientRelaunch` is a clean NO-GO because commit `6606860c5a` had already deleted the helper and is an ancestor of the audited base; current relaunch wiring remains live and unchanged.
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
