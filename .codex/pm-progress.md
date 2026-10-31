# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code cleanup and health work
through `2026-11-01 10:00 Asia/Shanghai`. Every tranche must have explicit
scope, independent review, relevant validation, and risk-appropriate Runtime
Capsule delivery. Stop new work at 10:00 and complete the final audit.

## Active Work

- id: `round17-path-utils-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round17-path-utils-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round15/Round16 installed-effective; checkout synchronized
  files: `codex-rs/utils/path-utils`
  base_commit: `dc7cbc9b5`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; rustfmt, tests 6/6, all-target check, residual scan, and diff check pass.
  commit: `a6422224b7` (merge `1cf995e31`)
  pending_capsule_delivery: true

- id: `round18-string-utils-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round18-string-utils-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round17 merge complete; checkout synchronized
  files: `codex-rs/utils/string`
  base_commit: `157c2aa38`
  status: deving
  next_action: Complete caller inventory; produce one reviewed bounded change or clean NO-GO.
  validation: pending
  commit: pending

- id: `round18-image-utils-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round18-image-utils-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round17 merge complete; checkout synchronized
  files: `codex-rs/utils/image`
  base_commit: `157c2aa38`
  status: deving
  next_action: Complete caller inventory; produce one reviewed bounded change or clean NO-GO.
  validation: pending
  commit: pending

- id: `round18-browser-tabs-surface`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round18-browser-tabs-surface`
  task_type: electron_private_surface_audit
  depends_on: Round17 merge complete; checkout synchronized
  files: `apps/root-worker-prototype/electron/browserPanelTabs.cjs` and direct test
  base_commit: `157c2aa38`
  status: deving
  next_action: Complete export/caller inventory; produce one reviewed bounded change or clean NO-GO.
  validation: pending
  commit: pending

## Installed Runtime Slice

- release: `sha256:d9d91f93902d80672becebb00e103cb7d3b66256944612c05ebac13a5594f31a`
  source_commit: `42a72f749aafd8264177a5e44327dff7918e105e`
  status: installed_effective
  committed_at: `2026-10-31T20:53:45.311+08:00`
  restart_request: `call_4d21d52b881446e3887bb6b24ad456c5`
  activation: Launcher result `committed_active`; control activation ID `bb8c57f5-b026-4137-9fe9-ce3e74077339`.
  included_changes: Round15 narrows the internal Windows sandbox spawn-ready helper. Round16 deletes the zero-production-caller preload API mirror and its mirror-only test; the real self-contained preload remains unchanged.
  build_validation: Fixed reviewers passed both changes. Canonical Windows sandbox tests 2/2, real preload VM tests 7/7, Electron entry gate, production build, packaging, manifest, executable, and deep strict code-sign checks pass. Windows cross-check remains environment-blocked before crate code by missing C SDK headers.
  manifest: Schema 2, exact source commit, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries.
  launcher: New release is external current; previous is `sha256:eb91752d2f05cb83f6bd2d43128fb416a16e50e1ddefa07411ce8baec2906382`. Payload PID 4566 and app-server PID 4575 run from the new artifact.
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
- Round12 stdio-to-uds is a clean NO-GO: the only production named surfaces are the cross-crate public `run` contract and the runtime-owned binary entrypoint; relay ownership remains inside anonymous async blocks.
- Round12 Browser bounds is a clean NO-GO: both exports have live `main.cjs` consumers and focused tests, while the sole private sequence normalizer has a direct production caller.
- Round13 keyring-store is a clean NO-GO: it has no independent private helpers and its credential errors, backend types, traits, and shared test mock all have real cross-crate consumers.
- Round13 Electron app lifecycle is a clean NO-GO: all ten exports have live main wiring, and every private helper participates in the relaunch/recovery/update chain.
- Round14 linux-sandbox is a clean NO-GO: all private items have production callers and restricted constructors/accessors are used by sibling runtime or test modules; a tentative candidate was correctly withdrawn after residual scan.
- Round14 Browser config is a clean NO-GO: both exports are live production contracts for session partitioning and WebContentsView preferences, with no private helper.
- Round15 sandboxing-api is a clean NO-GO: private helpers have direct, function-item, trait, attribute, test, or platform callers, while low-frequency surfaces are public policy/schema contracts.
- Round15 Browser DevTools is a clean NO-GO: the controller export, all returned methods, and both private helpers participate in live Browser lifecycle wiring.
- Round16 cargo-bin is a clean NO-GO: all three private helpers are already module-private with production callers; remaining surfaces are public macro and cross-crate contracts.
- Round16 absolute-path is a clean NO-GO: private helpers have live validation/platform callers, `absolutize_from` requires parent visibility, and remaining types are public serde/schema/path contracts.
- Round17 home-dir is a clean NO-GO: all private items support MORPHEUS_HOME resolution/error behavior and public functions have broad cross-crate consumers.
- Round17 Browser security is a clean NO-GO: all six exports and four private helpers participate in the live navigation/normalization/security decision chain.
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
