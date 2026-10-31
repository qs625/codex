# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code cleanup and health work
through `2026-11-01 10:00 Asia/Shanghai`. Every tranche must have explicit
scope, independent review, relevant validation, and risk-appropriate Runtime
Capsule delivery. Stop new work at 10:00 and complete the final audit.

## Active Work

- id: `round10-rust-auth-client-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round10-rust-auth-client-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round9 merge complete; checkout synchronized
  files: at most one bounded crate among login, chatgpt, or client-identity
  base_commit: `cbf44ccfb`
  status: merged_pending_capsule
  next_action: Close the independent keyring store-key test debt, then include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; target server tests 13/13 and diff check pass. Full codex-login suite is blocked by the independently reproduced keyring home-directory hash assertion.
  commit: `907174142` (merge `5ea9a4394`)
  pending_capsule_delivery: true

- id: `round10-electron-private-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round10-electron-private-surface`
  task_type: electron_private_surface_audit
  depends_on: Round9 merge complete; checkout synchronized
  files: one bounded Electron helper excluding all prior Round1-Round9 modules and protected runtime/startup areas
  base_commit: `cbf44ccfb`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule after keyring test debt closes.
  validation: Fixed reviewer PASS; focused tests 8/8 including symlink escape and canonical containment, syntax/entry gate, production build, and diff check pass. Target-file Prettier retains pre-existing debt.
  commit: `99bc0f3b2` (merge `8686a73c0`)
  pending_capsule_delivery: true

- id: `round10-login-keyring-test-debt`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `fix/round10-login-keyring-test-debt`
  task_type: test_contract_repair
  depends_on: Round10 login merge; checkout synchronization
  files: login auth storage test and only directly required production evidence
  base_commit: latest synchronized canonical
  status: merged_pending_capsule
  next_action: Run canonical batch validation, then include in the Round9/Round10 complete Runtime Capsule.
  validation: Fixed reviewer PASS; exact test 1/1, auth storage tests 16/16, complete codex-login suite 115/115, target rustfmt, and diff check pass.
  commit: `91ffa3da5` (merge `715b822b5`)
  pending_capsule_delivery: true

- id: `round9-rust-telemetry-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round9-rust-telemetry-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round6-Round8 installed-effective
  files: at most one bounded crate among metrics-api, otel, or otel-init
  base_commit: `b11a56b59`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; scoped rustfmt, codex-otel tests, residual caller scan, and diff check pass.
  commit: `a762b51cc` (merge `8289a8c8c`)
  pending_capsule_delivery: true

- id: `round9-electron-private-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round9-electron-private-surface`
  task_type: electron_private_surface_audit
  depends_on: Round6-Round8 installed-effective
  files: one bounded Electron helper excluding all prior Round1-Round8 modules and protected runtime/startup areas
  base_commit: `b11a56b59`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; Overlay and MCP focused suites, syntax/entry gate, production build, and diff check pass. Target-file Prettier retains pre-existing whole-file debt.
  commit: `8b5dc71ac` (merge `64730b646`)
  pending_capsule_delivery: true

## Installed Runtime Slice

- release: `sha256:ebfe45318c64af8bb4aacd348efc78882bc151f148228e99f8f3506f36aa9951`
  source_commit: `07c0981515c71561b757c31fa225d6d10f4a3b5d`
  status: installed_effective
  committed_at: `2026-10-31T19:22:45.130+08:00`
  restart_request: `call_521699a92ad04348a1a8f529c4a6de41`
  activation: Launcher result `committed_active`; control activation ID `be09c541-1546-43be-b1e8-6ecdc258d695`.
  included_changes: Round6 privatizes the Browser URL comparator; Round7 privatizes Browser attached-tab synchronization and narrows the file-subscription unsubscribe tool to its parent module; Round8 privatizes the Computer Use target mismatch helper and the feedback capacity constructor.
  build_validation: Fixed reviewers passed all five tranches. Canonical Browser, Computer Use, MCP bridge, file-subscription, and feedback suites pass; Electron entry gate, production frontend build, release app-server build, packaging, manifest, executable, and deep strict code-sign checks pass.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, payload registration, and committed selection all match this release; previous is `sha256:488c0df6f5cae403ecee6439de9fc54778e056b439d203e33cd90aed73b3cfda`. Payload PID 70557 and app-server PID 70565 run from the new artifact.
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
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
