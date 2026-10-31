# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code cleanup and health work
through `2026-11-01 10:00 Asia/Shanghai`. Every tranche must have explicit
scope, independent review, relevant validation, and risk-appropriate Runtime
Capsule delivery. Stop new work at 10:00 and complete the final audit.

## Active Work

- id: `round38-electron-installed-artifact-update`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round38-electron-installed-artifact-update`
  task_type: electron_leaf_private_surface_audit
  depends_on: Round36/37 installed-effective; checkout synchronized
  files: `apps/root-worker-prototype/electron/installedArtifactUpdate.cjs` and direct tests/callers
  base_commit: `a23bb97b2`
  status: merged_pending_capsule
  next_action: Include in the next batched complete Runtime Capsule.
  validation: Fixed reviewer PASS; canonical artifact/worker/lifecycle suites, syntax, Electron entry gate, production build, residual scan, and exact diff checks pass.
  commit: `b729a06c2` (merge `6fb9e65e4`)
  pending_capsule_delivery: true

- id: `round39-electron-runtime-capsule`
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/round39-electron-runtime-capsule`
  task_type: electron_leaf_private_surface_audit
  depends_on: Round38 merged; checkout synchronized
  files: `apps/root-worker-prototype/electron/runtimeCapsule.cjs` and direct tests/callers
  base_commit: `862446519`
  status: merged_pending_capsule
  next_action: Include in the Round38/39 complete Runtime Capsule.
  validation: Fixed reviewer PASS; canonical Capsule/packager/worker suites, syntax, Electron entry gate, production build, app-server debug build, residual scan, and exact diff checks pass.
  commit: `4bfb883ea` (merge `8f788439b`)
  pending_capsule_delivery: true

- id: `round39-electron-computer-use-overlay-bridge`
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/round39-electron-computer-use-overlay-bridge`
  task_type: electron_leaf_private_surface_audit
  depends_on: Round38 merged; checkout synchronized
  files: `apps/root-worker-prototype/electron/computerUseOverlayBridge.cjs` and direct tests/callers
  base_commit: `862446519`
  status: merged_pending_capsule
  next_action: Include in the Round38/39 complete Runtime Capsule.
  validation: Fixed reviewer PASS; canonical overlay and MCP integration suites, syntax, Electron entry gate, production build, residual scan, and exact diff checks pass.
  commit: `ad5992928` (merge `80bf9345c`)
  pending_capsule_delivery: true

- id: `round39-electron-lsp-workspace-roots`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/round39-electron-lsp-workspace-roots`
  task_type: electron_leaf_private_surface_audit
  depends_on: Round38 merged; checkout synchronized
  files: `apps/root-worker-prototype/electron/lsp/workspaceRoots.cjs` and direct tests/callers
  base_commit: `862446519`
  status: merged_pending_capsule
  next_action: Include in the Round38/39 complete Runtime Capsule.
  validation: Fixed reviewer PASS; canonical workspace-root/manager suites pass 15/15; syntax, Electron entry gate, production build, residual scan, and exact diff checks pass.
  commit: `6f13727d5` (merge `8af5f6e38`)
  pending_capsule_delivery: true

## Installed Runtime Slice

- release: `sha256:18429d174d2ee73e1f7200c149e8210271baa5c07ccca21dd45895717cbb865c`
  source_commit: `4c39cd3e8da038458a1940bb05023bf150c89b23`
  status: installed_effective
  committed_at: `2026-10-31T23:20:59.418+08:00`
  restart_request: `call_1fde9998d38e4d668e8491a2dc675af2`
  activation: Launcher result `committed_active`; control activation ID `531997d6-77c4-4888-92e6-5486c13bb0eb`.
  included_changes: Round36 narrows two unused Electron CommonJS exports and deletes one zero-caller lifecycle helper/export. Round37 deletes one zero-caller main-process review-image marker/export; its two LSP audits are clean NO-GO.
  build_validation: Fixed reviewers passed all four code changes. Canonical recovery and review-image suites, syntax, Electron entry gate, app-server debug/release builds, production build, packaging, manifest, executable, and deep strict code-sign checks pass.
  manifest: Schema 2, exact source commit, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries.
  launcher: New release is external current; previous generation is `sha256:88b9fe28b37cf95ec67bf62a618e4916eeb33e8464ff0c140a02ebc95ee21f28`. Payload PID 40025 and app-server PID 40029 run from the new artifact.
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
- Round25 fuzzy match is a clean NO-GO: its sole production function is public and consumed by five TUI modules; the remaining functions are live test-harness entries.
- Round26 system notification is a clean NO-GO: both exports, the text normalizer, and both bounds constants are live across IPC, normalization, and direct-test paths.
- Round26 remote debugging is a clean NO-GO: all exports and private helpers have production or direct-test callers, and the complete config shape participates in proxy wiring.
- Round27 environment is a clean NO-GO: both exports have production or direct-test callers, every private helper/state item participates in PATH composition, and macOS/non-macOS behavior remains directly covered.
- Round27 home defaults is a clean NO-GO: the production entry and all private helpers are live; the two otherwise unimported finder exports are intentional CommonJS owner APIs whose external consumers cannot be safely excluded.
- Round27 source assertions is a clean NO-GO: all three exports are live test infrastructure with direct structure-test callers, and the module has no private helper.
- Round28 thread-create naming is a clean NO-GO: the sole export is live production/test wiring, and its private placeholder constant implements required chat-name fallback.
- Round28 thread-read response is a clean NO-GO: its sole export is live IPC/hydration wiring, and the whole-response spread intentionally preserves current and future top-level metadata.
- Round28 preload subscriptions is a clean NO-GO: its sole export is live direct-test infrastructure, while the packaged preload must remain sandbox-self-contained and cannot require the helper.
- Round29 permission handlers is a clean NO-GO: all three exports form the live Electron check/request permission lifecycle and preserve the default-session and Browser-panel security policies.
- Round29 restart recovery prompts is a clean NO-GO: all exports and the private normalizer participate in durable/model-visible recovery delivery, exact markers, and tested fallback ordering.
- Round29 thread list is a clean NO-GO: both exports serve metadata-only navigation/self/context or loaded-thread restart discovery, with no private helper.
- Round30 main-entry guard is a clean NO-GO: its sole export is the real package entry guard and owns durable failure evidence plus fail-fast exit behavior.
- Round30 payload launch is a clean NO-GO: all functions and closures participate in generation-proof validation and single-instance activation; the otherwise unimported key map is an intentional CommonJS surface.
- Round30 bootstrap recovery is a clean NO-GO: both exports and the private recovery closure participate in ordering, retry scheduling, durable proof, and failed-result re-entry.
- Round31 self-project is a clean NO-GO: all exports and private items participate in source-only `/self` materialization, managed cleanup, or system-thread persistence.
- Round31 self-project thread is a clean NO-GO: all functions participate in global `/self` identity, thread materialization, duplicate cleanup, or command delivery; its otherwise unimported name constant is intentional CommonJS API.
- Round31 thread lifecycle status is a clean NO-GO: the production normalizer, private final-status normalizer, and direct-test Done-boundary export are all live contract surfaces.
- Round32 turn start is a clean NO-GO: all exports and private helpers participate in live turn-start request, runtime overlay, resume, or service-tier precedence semantics.
- Round32 local directory watch is a clean NO-GO: both exports, all coordinator methods, and private closures/state participate in watch, debounce, stale-event filtering, error, or cleanup behavior.
- Round33 Browser panel surface is a clean NO-GO: all 15 exports have production callers and the private attached-tab helper has three bookkeeping callers.
- Round33 Browser navigation state is a clean NO-GO: all 11 exports and both private helpers participate in navigation, timeout, redirect, URL safety, race, or direct contract-test paths.
- Round33 local file preview is a clean NO-GO: all four exports are production or internal/direct-test contracts for PDF MIME, opaque URLs, protocol authority, and preview projection.
- Round34 terminal replay is a clean NO-GO: all ten exports and three private helpers participate in panel re-exports, bounded replay storage, sequence/cache reconciliation, truncation, or cleanup.
- Round35 local Markdown image is a clean NO-GO: all exports and private items participate in IPC, path security, Windows path compatibility, MIME/signature validation, size bounds, or typed errors.
- Round35 thread snapshots is a clean NO-GO: both exports and all private helpers participate in persisted/live normalization, merge authority, item matching, or ordering.
- Round35 Git panel parsing is a clean NO-GO: all 15 exports are production-used or whole-object re-exported, and all private graph helpers are live parsing dependencies.
- Round37 LSP status is a clean NO-GO: all five exports have direct production lifecycle callers and direct tests; the module has no private helper.
- Round37 LSP file target is a clean NO-GO: its class export, factories, projection methods, manager re-export identity, and instance shape are all live contracts.
- Round38 remote debugging proxy is a clean NO-GO: all nine exports and 47 top-level/closure functions have production, direct-test, or lifecycle/security callers.
- Round38 Browser page annotation is a clean NO-GO: all eight exports and eight private helpers participate in main/preload wiring, typed bounds, or top-frame/generation trust gates.
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
