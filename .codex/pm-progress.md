# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code cleanup and health work
through `2026-11-01 10:00 Asia/Shanghai`. Every tranche must have explicit
scope, independent review, relevant validation, and risk-appropriate Runtime
Capsule delivery. Stop new work at 10:00 and complete the final audit.

## Active Work

- id: `round24-pty-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round24-pty-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round22/Round23 installed-effective; checkout synchronized
  files: `codex-rs/utils/pty`
  base_commit: `0b2ba8059`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; owner and canonical tests 16/16, check, rustfmt, residual scan, and diff check pass. Windows runtime tests were not run locally; the cfg code is unchanged and crate visibility remains sufficient.
  commit: `05a7b73da` (merge `3e9c684a5`)
  pending_capsule_delivery: true

- id: `round24-electron-local-html-document`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round24-electron-local-html-document`
  task_type: electron_leaf_private_surface_audit
  depends_on: Round22/Round23 installed-effective; checkout synchronized
  files: `apps/root-worker-prototype/electron/localHtmlDocument.cjs` and direct test
  base_commit: `0b2ba8059`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; focused tests 8/8, syntax, Electron entry gate, production build, residual scan, and diff check pass.
  commit: `b9cd69bae` (merge `77d412246`)
  pending_capsule_delivery: true

- id: `round25-fuzzy-match-surface`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round25-fuzzy-match-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round24 merge complete; checkout synchronized
  files: `codex-rs/utils/fuzzy-match`
  base_commit: `e3fd84abe`
  status: dispatched
  next_action: Caller-complete inventory; at most one certain deletion or visibility narrowing; fixed review before validation.
  validation: pending
  commit: pending

- id: `round25-cli-utils-surface`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round25-cli-utils-surface`
  task_type: rust_leaf_private_surface_audit
  depends_on: Round24 merge complete; checkout synchronized
  files: `codex-rs/utils/cli`
  base_commit: `e3fd84abe`
  status: dispatched
  next_action: Caller-complete inventory; at most one certain deletion or visibility narrowing; fixed review before validation.
  validation: pending
  commit: pending

- id: `round25-electron-review-image-preview`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round25-electron-review-image-preview`
  task_type: electron_leaf_private_surface_audit
  depends_on: Round24 merge complete; checkout synchronized
  files: `apps/root-worker-prototype/electron/reviewImagePreview.cjs` and direct test
  base_commit: `e3fd84abe`
  status: dispatched
  next_action: Caller-complete export/private-helper inventory; at most one certain deletion or narrowing; fixed review before validation.
  validation: pending
  commit: pending

## Installed Runtime Slice

- release: `sha256:651913562806aae5850b1c1a4c94a0613d4888ea815055601995e8a5970bee27`
  source_commit: `225af604b740cb4cfcb2bc9f34b61e356af20ea3`
  status: installed_effective
  committed_at: `2026-10-31T21:39:13.514+08:00`
  restart_request: `call_e5f11b31006c4066862b742ddd33c680`
  activation: Launcher result `committed_active`; control activation ID `ea55b2e7-44ba-4c8a-8023-509eb02970eb`.
  included_changes: Round22 narrows the Linux sleep-inhibitor backend alias to its direct parent. Round23 privatizes the Markdown-image Windows absolute-path helper and removes redundant white-box assertions.
  build_validation: Fixed reviewers passed both changes. Canonical sleep-inhibitor tests 4/4, all-target host check, Markdown-image tests 6/6, Electron entry gate, production build, packaging, manifest, executable, and deep strict code-sign checks pass. Linux std target was unavailable for a direct cross-check of the cfg-gated alias-only change.
  manifest: Schema 2, exact source commit, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries.
  launcher: New release is external current; previous generation is `sha256:e9ed08d58f9168a3f923bbcc59ea96216bcf6d5dfa79c4482fcc3aa0d4c17647`. Payload PID 15710 and app-server PID 15714 run from the new artifact.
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
- Round18 string utils is a clean NO-GO: private modules/helpers are already at minimum visibility with real callers; remaining functions and re-exports are public contracts.
- Round18 image utils is a clean NO-GO: all private cache/format/decode helpers have live callers, while error and processing surfaces are cross-crate public contracts.
- Round19 approval-presets is a clean NO-GO: the crate consists only of a cross-crate public preset type, five production-consumed public fields, and a production/test/cfg-consumed public constructor.
- Round19 elapsed is a clean NO-GO: its sole private formatter is already module-private with a production caller, while the public duration formatter is consumed cross-crate as a function item.
- Round19 main Browser-tab URL helper is already-completed evidence, not a fresh candidate: ancestor `6606860c5a` removed the helper and its main import; the remaining equality helper has real module-local callers.
- Round20 backoff is a clean NO-GO: both private constants are already at minimum visibility with production callers, while the public backoff function is consumed by three crates and re-exported.
- Round20 json-to-toml is a clean NO-GO: it has no production-private item, and its sole converter is a recursive cross-crate public contract with app-server and MCP-server consumers.
- Round20 Electron file targets is a clean NO-GO: all three exports and the sole private resolver have live main, file-write, internal, or direct-test callers.
- Round21 OSS utilities is a clean NO-GO: both public provider helpers have TUI and exec production consumers, and the crate has no private item to narrow.
- Round21 readiness is a clean NO-GO: all private constants/helpers have live state-machine callers, while the trait, flag, token, and error surfaces are public compatibility contracts.
- Round21 Electron file preview languages is a clean NO-GO: its sole export is called by main's preview projection and covered by direct mapping tests; there is no private helper.
- Round22 stream parser is a clean NO-GO: all private state-machine pieces have live callers and its documented public parsers are consumed or re-exported across crates.
- Round22 Electron local file write is a clean NO-GO: its sole export is the live implementation of the public write-file IPC handler, with no private helper to narrow.
- Round23 output truncation is a clean NO-GO: it has no private production helper or restricted visibility; all public functions and re-exports have real consumers.
- Round23 sandbox summary is a clean NO-GO: both production functions are explicit public re-exports with live call chains or compatibility obligations, and exact wording is consumed by TUI classification.
- Round24 rustls provider is a clean NO-GO: its sole public initializer has multiple cross-crate production consumers, while its function-local `Once` is already the narrow global idempotency boundary.
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
