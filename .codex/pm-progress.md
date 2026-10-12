# PM Progress

## Index

- [Current Goal](#current-goal)
- [Active Work](#active-work)
- [Installed Runtime Slice](#installed-runtime-slice)
- [PM Progress Archive](pm-progress-archive/index.md)
- [Known Issues](#known-issues)

## Current Goal

Adjust the thread tree card hierarchy so each row shows path and agent role on the first line, lifecycle status on the second line, with a consistent indentation increment across tree levels.

## Active Work

- id: thread-tree-role-status-layout
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/thread-tree-role-status-layout`
  task_type: low_risk_user_visible_ui_adjustment
  depends_on: canonical `607ed336e6d8b6a9e11e6fc46b5813e65d67a320`; existing thread tree typed lifecycle and agent-role facts
  files: `apps/root-worker-prototype/src/components/AgentTree.tsx`, thread tree styles and focused component/lib tests as required
  base_commit: `607ed336e6d8b6a9e11e6fc46b5813e65d67a320`
  status: installed_effective
  product_contract: The first line of every thread tree card presents the path/label and agent role together; the second line presents only the lifecycle status name. Tree expand/collapse, selection, count, status dot, deletion and context-menu behavior remain unchanged. Every parent-child transition uses the same visual indentation increment, including levels 1->2 and 2->3.
  design_anchor: Reuse the current installed thread tree card shown in the user screenshot; this is a small hierarchy/spacing correction, so no new image generation is needed.
  design_intent: Improve scanability by grouping stable identity facts on line one and reserving line two for dynamic status, while making hierarchy depth visually regular.
  invariants: Preserve typed role and lifecycle sources; preserve accessible status label, truncation, count alignment, selected/hover states, and narrow sidebar behavior.
  prohibited_paths: No hardcoded role/status strings, no per-depth one-off margin patches, no change to runtime/thread data semantics, no unrelated sidebar redesign, and no removal of the status dot.
  regression_matrix: root and nested agents with/without children; depths 0-3; long path and role truncation; active/waiting/failed/completed status labels; selected/hover/collapsed states; descendant count; deleting placeholder.
  installed_diagnosis: Installed release `sha256:94d77652716a73c7d9449b2a9b43373bf6eaba25118a582bea22442dc8e50c6a` showed `/self/owner_dev` as green `Active` even though both `listThreads` and authoritative `thread/read` returned `lifecycleStatus: final/completed`. The canonical change already makes final lifecycle status authoritative for the tree and displays `Done`; immediate delivery is now required.
  next_action: none
  validation: Owner passed AgentTree 5/5, Panels 28/28, thread 273/273, production frontend build and `git diff --check`; fixed reviewer completed iterative review plus PM-requested role-adjacency re-review with no blocking finding. PM repeated AgentTree 5/5, Panels 28/28, thread 273/273, production frontend build and `git diff --check` on canonical main. PM design acceptance confirmed adjacent path/role, a dedicated typed status row, fixed 18px depth increments, bounded truncation and non-shrinking descendant counts.
  commit: owner `4848673d725c0b6fff2f7fa7a97af12d5258e9b2`; adjacency rework `330785481b392823b1342bc7241cd0046980b05e`; canonical merge `5d6e3d48a`
  installed_delivery: Capsule source commit `b5d72927737c9c8b52fecf2e6f555058e4ed6547`; release `sha256:71b8a4774db4387ede41a9214e4e7596aa9b157a7bde8fb06703283126d6e1a6`; request `call_zzhUWoRpenmshAupMtgjtyon`; committed activation `310de40e-cf42-49cb-993f-45be857f9546`; committed receipt revision `203040`; source generation `23943-1791774703895`; active generation `23943-1791780461518`; previous release `sha256:94d77652716a73c7d9449b2a9b43373bf6eaba25118a582bea22442dc8e50c6a`.
  installed_validation: Launcher selected/externalCurrent/activeLaunch all point to release `71b8a477...`, active phase is running, last failure is absent, Runtime app strict/deep codesign passed, Electron and app-server payloads are arm64. Installed renderer URL comes from the new artifact, Electron 37.10.3, ready state complete, zero console errors/warnings and zero error boundaries. `/self/owner_dev` renders `Done` with `tree-inline-status done`, matching authoritative `final/completed`; its path/role share the first visual line, status occupies the second line, and measured depth 1/2 row offsets advance by exactly 18px. Generated `dist-seed-capsule` was moved to recoverable Trash path `/Users/bytedance/.Trash/morpheus-dist-seed-capsule-b5d729277`.
  pending_capsule_delivery: none

- id: runtime-restart-recovery-release-proof
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/runtime-restart-recovery-release-proof`
  task_type: runtime_restart_truthful_completion_and_recovery_bugfix
  depends_on: canonical `509eba49550063cabb2be1b9e26c660847ce54a8`; installed schema-v5 Launcher; request `call_fUxHOobLuUfwgUXRY4sj2v1U`; activation `c05c0eb1-571e-49b1-bf0d-4d3551469d1a`; candidate `sha256:b8302e5f7422266dbd6ebecec9eee5a9dca8a4bff9116e5d0feb38c20c93e5ad`
  files: `apps/root-worker-prototype/electron/runtimeRestartIntent.cjs`, bootstrap/recovery call sites, `apps/root-worker-prototype/src/lib/runtimeRestartProgress.ts`, typed restart status/progress contracts and focused tests; Launcher/control read plumbing only if authoritative proof requires it
  base_commit: `509eba49550063cabb2be1b9e26c660847ce54a8`
  status: installed_effective
  problem_model: The request imported the expected candidate but automatic recovery relaunched old release `6751d07d...`; durable intent still reached `outcomePhase:"completed"` and UI stated “new capsule started.” Completion currently proves host recovery/intent consumption, not committed Launcher release identity.
  design_intent: A restart is completed/recovered only when the new host proves that the intended activation/release is committed and selected/current/active in authoritative Launcher state. UI wording may state only typed facts carried by that proof.
  invariants: One complete Runtime restart; no duplicate request for the same activation; Launcher remains selection authority; intent remains durable/crash-recoverable/idempotent; previous/Seed fallback and same-release semantics remain intact; orphan warnings remain non-gating; trust/signature/manifest failures remain strict.
  prohibited_paths: No success inference from process restart, new host id, intent consumption, time, request id, source commit or UI bootstrap alone. No `control.json` mutation, Launcher bypass, mismatch swallowing, request/release special case, or wording-only fix.
  expected_implementation: Persist expected activation/release identity; split host-resumed from candidate-active if necessary; verify selected/externalCurrent/activeLaunch against authoritative Launcher status before completed/recovered; add typed pending, mismatch, fallback and proof-unavailable outcomes; migrate legacy intents conservatively.
  validation: Required matrix covers committed active candidate, old-release relaunch, previous/Seed fallback, armed-not-committed, unavailable proof, repeated bootstrap, same-release restart, identity mismatch, crash between host resume and commit, and legacy intents. Focused intent/progress/lifecycle tests, frontend build, syntax/diff checks, debug app-server build only if backend startup changes, and fixed reviewer approval are required.
  design_review_finding: Owner commit `abc07383819f99ee316b1096d613d63837483958` correctly requires release/generation evidence but does not prove the expected activation was the Launcher commit. `pendingSelection.activationId` is cleared by `commit_pending_selection`, `ControlState` has no durable committed-selection receipt, and Electron accepts any later same-release active generation. This can misattribute an unrelated activation and makes the current activation-proof wording an overclaim.
  owner_runtime_note: The original fixed owner thread was rebuilt once on the same dev-3 checkout after three provider websocket/hosted-tool interruptions; its preserved uncommitted rework was handed to the replacement fixed owner without reset or file copying.
  reviewer_rework_findings: The rebuilt fixed reviewer blocked the first receipt increment on two P1s and one P2: incomplete running payload-generation validation; a crash window between fallback control CAS and separate failure evidence persistence; and insufficient validation of receipt timestamp/candidate completeness. Owner is fixing these before re-review.
  pm_design_acceptance: Passed. Schema v6 stores a bounded committed-selection receipt and bounded last failure; normal observed-empty, degraded availability-first and same-release commits share the CAS-bound commit path; fallback attribution is durable in control state; v5 migration fabricates no receipt; Electron requires exact activation/release/full source generation plus valid receipt metadata and a complete distinct running payload generation.
  next_action: none; retain the recoverable previous App bundle backup until routine cleanup
  validation: runtime-launcher 76 lib + 2 bin tests; Electron focused groups passed; frontend 94/94 and production build passed; debug app-server build passed; syntax/rustfmt/diff checks passed; fixed reviewer final P0/P1/P2 = 0. Complete mac package passed with arm64 Launcher/payload/app-server and deep/strict signing. Installed schema v6 migration passed. Legacy request `call_DSwreWhsCLy9tq4jbFHUzFqc` conservatively projected proof unavailable while Launcher authority showed the candidate committed/active. Fresh installed acceptance request `call_ebxnGGt4EMgFd2UE5IeYr1ni` produced receipt revision 201997 for activation `538853cd-779c-4e0d-aa92-755772cfa016`, exact source generation `23943-1791771329363`, and new active generation `23943-1791771463127`. Self-debug showed the matching success text, installed artifact URL, Electron 37.10.3, ready state complete, zero console errors/warnings and zero error boundaries.
  commit: owner baseline `abc07383819f99ee316b1096d613d63837483958`; activation receipt rework `194fb92661`; canonical merge `e9af10da8`
  installed_delivery: canonical/source `038bebe0b945b0ca757b729fb2c022da7b88e9c3`; Launcher SHA-256 `176dc3eeae7cccf0b3fc64edea433dbaa1cf983a9ad0c6aee69022f7d4ffbbab`; Seed `sha256:e51ebd5b1c8f2781a6834fbc19e6e31ab4eda416d2c2052a0b5bbd340d8afc03`; active external `sha256:0624bd6767b54ae4300a5b0eb307221175affd8bed3f9b94454311a6722cf66f`; previous App backup `/Users/bytedance/.Trash/root-worker-update-BoTzpE/Root Worker Prototype.app`
  pending_sync_from_main: clear after fast-forwarding the fixed dev checkouts to the delivery record commit
  pending_capsule_delivery: none

- id: full-stack-code-health-large-tranche-56
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: exclusive_full_stack_architecture_refactor
  depends_on: installed schema-v6 baseline at canonical `0f101a11d`
  files: `codex-rs/thread-service-api/src/lib.rs`, `codex-rs/thread-service/src/thread/manager.rs`, `codex-rs/app-server/src/live_thread_runtime.rs`, remaining app-server live-runtime consumers and focused fakes/tests
  base_commit: `d8900a113e180fb3d644f3892e2a30af35a693d9`
  status: completed_on_canonical_main
  selected_seam: Make the narrow provider-neutral `LiveThread*Runtime` contracts object-safe so app-server callers can depend on them directly and delete the nearly isomorphic `AppServerLiveThread*` mirror family.
  design_intent: Move return-type erasure to the provider-neutral owning boundary, migrate callers/fakes directly, delete the superseded mirror/delegation path in the same tranche, preserve behavior and provider parity, and avoid adding another abstraction layer.
  preserved_wip: stash `4bf7e7c5b10578ed88eb14e8f8029ccf04e50918` named `pm-paused-full-stack-code-health-large-tranche-56-2026-10-10`; tracked WIP only
  current_wip: none; canonical main worktree is clean. Recoverable historical stash remains preserved and must not be reapplied over the completed commit.
  invariants: Do not run beside product development, merge/restart or installed validation. Preserve typed history/display/model-context separation, runtime lifecycle ordering, provider parity, Capsule contracts and persisted compatibility.
  prohibited_paths: No broad registry/facade restoration, behavior changes hidden in the refactor, weakened tests, parallel legacy/new ownership left behind, or destructive resolution that discards newer canonical runtime semantics.
  regression_matrix: object-safety assertions for migrated traits; focused thread-service manager/runtime tests; focused app-server processor/fake-runtime suites; provider parity and persisted/reload coverage; listener/lifecycle ordering; source-shape assertion removing the superseded mirror traits; debug app-server build; diff check.
  next_action: none; retain stash `4bf7e7c5b10578ed88eb14e8f8029ccf04e50918` until routine cleanup confirms it is no longer needed
  validation: fixed reviewer two rounds, final P0/P1/P2/P3 = 0; `cargo test -p thread-service-api` passed; two exact relevant thread-service tests passed with `RUST_MIN_STACK=33554432` after default-stack overflow; app-server source-shape, MCP refresh, MCP processor and feedback focused tests passed; debug app-server build passed; `git diff --check` passed. One lifecycle status assertion remains a separately recorded pre-existing/current semantic failure; full `cargo fmt --check` remains blocked by unrelated existing formatting drift.
  commit: `038f799e7ad69285bb586f804491bc5571d9b594`
  pending_capsule_delivery: none

- id: restore-inter-agent-single-card-presentation
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/restore-inter-agent-single-card`
  task_type: high_priority_user_visible_ui_regression
  depends_on: safe pause of `full-stack-code-health-large-tranche-56`; commit `b19333875b3e9b6df52ffe4e72a366a034711368` introduced the regression while adding typed follow-up image projection
  files: `apps/root-worker-prototype/src/components/Conversation.tsx`, `apps/root-worker-prototype/src/styles.css`, focused conversation presentation/virtualization/search tests; projection code only if required to preserve single-card presentation without losing typed content
  base_commit: `038f799e7ad69285bb586f804491bc5571d9b594`
  status: installed_effective
  product_contract: Inter-agent follow-up, received message and child completion remain one coherent conversation card. Route, status, time and text content belong to that card; text must not be rendered as a separate sibling “Follow-up content” card. Typed image support remains, and ordered text/image parts render inside the same card rather than outside it. Existing collapse/audit behavior, direction styling and multi-entry grouping remain consistent.
  design_intent: Revert the unintended visual/layout expansion from `b19333875b3` without reverting typed history/protocol/image capability. Presentation should preserve the old compact single-card hierarchy while supporting ordered typed parts within the card.
  invariants: No runtime/history/provider contract rollback; native and external agent messages remain provider-neutral; text-only legacy and typed paths converge visually; reload/live rendering match; image failure placeholders remain bounded and accessible; search and virtualization still index/measure visible content correctly.
  prohibited_paths: No protocol rollback, dropping images, flattening typed parts to lossy plain text, duplicate text in summary and body, sibling content card, operation-specific hardcoding for only the screenshot case, or broad unrelated restyling.
  regression_matrix: outgoing follow-up text-only; incoming follow-up; child completion; typed text-only; image-only; text-image-text order; unavailable image; single and grouped entries; collapsed/open state; live notification and reload; conversation search; virtualization measurement.
  implementation: `InterAgentToolRow` again owns one direct `.inter-agent-card`: single-entry ordered typed content renders inside the visible summary; grouped ordered content renders after each entry header and before its selected audit details, all inside the group card. The sibling `.inter-agent-card-stack` and separate bordered content surface are removed. Typed text/image ordering, zoom, bounded unavailable placeholder, route/status/time, direction styling, grouping and audit remain. Image activation prevents the summary disclosure default and stops propagation so zoom never toggles audit state.
  review: Fixed reviewer `/self/owner_dev/reviewer` completed three main static rounds plus two validation-failure incremental rounds. Review found and closed summary default activation, grouped audit fixture placement, browser-test cleanup/default-discovery, and unusable Electron test-runner assumptions. Final review approved the production hierarchy and explicit real-Chromium regression with no blocking findings.
  validation: Owner passed the Conversation component suite; explicit real Chrome headless regression 1/1 proving image click opens the lightbox without changing `details.open` or toggle count; conversation projection 82/82; conversation search 9/9; virtualization 10/10; thread live/reload normalization 272/272; root-worker production Vite build; and `git diff --check`. PM repeated the canonical focused suites, real Chrome regression, production build and diff check successfully. Complete macOS Runtime Capsule packaging rebuilt release app-server and Electron payload, signed the Runtime app and Computer Use helper, and produced source commit `b78fbaa7ba85ee1679edb0aeb2ecda238ec770b3`. Launcher schema-v6 committed-selection revision 202713 proves activation `fbd13277-c318-4165-a8b1-416e8baabb2e` committed release `sha256:94d77652716a73c7d9449b2a9b43373bf6eaba25118a582bea22442dc8e50c6a` from source generation `23943-1791771463127`; active generation `23943-1791774703895` is running with no last failure. Installed self-debug attached to the new artifact, Electron 37.10.3, ready state complete, zero console errors/warnings and zero error boundaries. Visible installed DOM had three inter-agent cards, zero `.inter-agent-card-stack`, two typed content surfaces both inside their owning cards and zero sibling content surfaces; route/status/time/body were present in the same card. Real-browser regression covers image zoom without disclosure toggle, while focused reload/search/virtualization suites passed.
  next_action: none
  commit: owner `2698aa78feed7175ff303c5b098e7d40d28e8121`; progress `beaf108a5e74fff06baab963b97caf0d2b7a6587`; canonical merge `b78fbaa7ba85ee1679edb0aeb2ecda238ec770b3`
  installed_delivery: release `sha256:94d77652716a73c7d9449b2a9b43373bf6eaba25118a582bea22442dc8e50c6a`; committed activation `fbd13277-c318-4165-a8b1-416e8baabb2e`; committed receipt revision 202713; active generation `23943-1791774703895`; previous release `sha256:0624bd6767b54ae4300a5b0eb307221175affd8bed3f9b94454311a6722cf66f`
  pending_capsule_delivery: none

## Installed Runtime Slice

- id: canonical-509eba495-installed-delivery
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: complete_desktop_bundle_runtime_capsule_delivery
  depends_on: merged Computer Use, live snapshot/Compact, typed image, rustponsesapi capability, and schema-v5 Launcher changes
  files: installed `/Applications/Root Worker Prototype.app`, Seed Capsule, external artifact, Launcher control, installed Electron renderer
  base_commit: `509eba49550063cabb2be1b9e26c660847ce54a8`
  status: superseded_by_schema_v6_delivery
  desktop_evidence: Launcher SHA-256 `fad3e87f4c7386f7808bcaae47bffc4d9161503e09221351bb23add54cb386ce`; Seed `sha256:b2598a8caf79bf3908ddc6d204aebc1a0fb71843ebea855d432afaba7dc482b2`; strict/deep signing passed; payload and app-server are arm64.
  restart_evidence: The single request `call_fUxHOobLuUfwgUXRY4sj2v1U` imported activation `c05c0eb1-571e-49b1-bf0d-4d3551469d1a` / candidate `sha256:b8302e5f7422266dbd6ebecec9eee5a9dca8a4bff9116e5d0feb38c20c93e5ad` but falsely completed while the old release remained active. PM continued the same activation with official Launcher `select-candidate`/`arm-candidate` and exact source-generation handoff; no second restart request was issued.
  control_evidence: schema v5; selected/externalCurrent/activeLaunch all `b8302e5f...`; externalPrevious `6751d07d...`; pending selection null; active phase running; supervision `cooperative_observed_empty`; Launcher/payload/app-server paths and parentage point to the installed/new artifact. Historical PID 90266 remains but did not gate availability.
  renderer_evidence: Playwright attached to the installed `b8302e5f...` renderer at the actual CDP endpoint. URL is inside the installed artifact, UA includes Electron 37.10.3, console is 0 errors/0 warnings, and `.app-error-boundary` count is 0.
  next_action: none; retained as prior-slice history
  validation: passed as described below
  commit: canonical `509eba49550063cabb2be1b9e26c660847ce54a8`
  pending_capsule_delivery: none

- id: runtime-capsule-orphaned-old-app-server-processes
  owner: /self/owner_dev_3
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/runtime-capsule-orphan-supervision`
  task_type: schema_v5_availability_first_orphan_supervision
  depends_on: installed desktop bundle above
  files: Runtime Launcher supervision/control, Electron lifecycle/status UI
  base_commit: `c050702c92c82b6f7c5dd87b860c7dcf1e814b0f`
  status: installed_effective
  validation: schema-v5 takeover and final external selection passed; strongly attributed cleanup is bounded; ambiguity/residual warnings do not block selection/spawn/fallback; historical PID 90266 stayed visible without causing Blocked.
  commit: owner `971695453ba6dd93eaea986242f0180d25ce430e`; canonical merge `66300dd8d6`
  pending_capsule_delivery: none

- id: compact-summary-thread-read-projection
  owner: /self/owner_dev_2
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/live-thread-snapshot-compact-reload`
  task_type: provider_neutral_live_snapshot_and_compact_reload_bugfix
  depends_on: installed runtime above
  files: provider-neutral live display snapshot, loaded/cold read split, compact rendering and virtualization
  base_commit: `0d4bbedd5`
  status: installed_effective
  validation: Direct `window.codexDesktop.readThread(id, true)` returned complete typed snapshots for `/self`, `/self/owner_dev`, and `/self/owner_dev_2`. `/self` contained one `contextCompaction`, ordered command/notification facts and stable ids. UI rendered exactly one full inline `Context compacted` region; real wheel scroll-up remained held after 1.8 seconds; reload returned to bottom and kept one Compact; console/error-boundary checks passed.
  commit: rework owner `cc58289b7`; canonical merge `9b227846b`; format merge `368637fe7`
  pending_capsule_delivery: none

- id: followup-task-image-content-client-projection
  owner: /self/owner_dev_2
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/followup-task-image-content-projection`
  task_type: typed_inter_agent_image_history_and_client_projection_bugfix
  depends_on: installed runtime above; a real live follow-up additionally requires an already-visible parent attachment id
  files: inter-agent content/events, thread history/replay, app-server protocol, conversation rendering/search
  base_commit: `16e9512a5bf89f6a524109c0d3a4edab4815f2b6`
  status: installed_effective_with_live_attachment_fixture_unavailable
  validation: Frontend/thread/search/render suite passed 412/412, including typed image visibility and search excluding payloads. Native sender normalization/fail-closed tests passed 13/13. Receiver protocol projection test passed. PM did not bypass attachment authorization or inject Base64/IDs to fake a live fixture.
  next_action: run image-only, text-image-text and multi-image live/reload once the parent thread naturally has a visible attachment; no rebuild required
  commit: owner `b19333875b3e9b6df52ffe4e72a366a034711368`; canonical merge `7fdbef311634b0ec64e84b0d4b281deffc9d76e4`
  pending_capsule_delivery: none

- id: computer-use-unified-target-interface
  owner: /self/owner_dev
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/computer-use-firefox-settext-installed`
  task_type: visibility_neutral_target_bound_computer_use
  depends_on: installed runtime above; successful live semantic actions require stable helper Accessibility trust
  files: Swift helper/MCP action schemas, policy/audit, target-bound candidate matching
  base_commit: `d8900a113e180fb3d644f3892e2a30af35a693d9`
  status: installed_effective_with_permission_gated_live_recheck
  validation: Real installed session kept Morpheus foreground and Firefox background. Stable helper reported `accessibilityTrusted:false`; target lookup was blocked with typed `needs-permission` before dispatch, Firefox remained background and no input occurred. This proves permission fail-closed. Successful background `setText` was not claimed without permission; focused owner/canonical suites and prior installed AXPress/unsupported-action evidence remain valid.
  next_action: when Accessibility trust is restored, rerun Firefox address-bar `setText`, ambiguity/stale target and Chromium/Safari press/click matrix without rebuilding
  commit: rework owner `c6d5b6e9233825276e3c64089b9d0a4bb4513450`; canonical merge `0d4bbedd5`
  pending_capsule_delivery: none

- id: rustponsesapi-web-search-content-capability
  owner: /self/owner_dev_3
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/rustponses-web-search-content-capability`
  task_type: provider_capability_model_and_hosted_tool_schema_bugfix
  depends_on: installed runtime above
  files: provider runtime capability, tool planning/configuration, turn context
  base_commit: `cb138124f42cd9ba1e5dc9fa611f5a6c0a854987`
  status: installed_effective
  validation: `codex_backend_turn_configs_clamp_image_web_search_to_text` passed and verifies initial/resumed/per-turn clamp from model `TextAndImage` preference to text-only ChatGPT/rustponsesapi. Lower tool-service filtered tests remain blocked by the documented pre-existing missing dev-dependency/import baseline; owner validation passed model-service/tool-config, `cargo check -p codex-tool-service --lib`, debug app-server build and reviewer approval.
  commit: owner `26059a49486838135faf18ba49b1153a36820fd1`; canonical merge `34f756e83c030eed15deb761f3b5106902bf7cb7`
  pending_capsule_delivery: none

## PM Progress Archive

- Archive index: [pm-progress-archive/index.md](pm-progress-archive/index.md)
- 2026-10-11 closeout: [pm-progress-archive/2026-10-11.md](pm-progress-archive/2026-10-11.md)

## Known Issues

- `runtime-restart-recovery-release-proof`: host/intent recovery can overclaim success without proving committed active release identity. Active owner task above.
- Computer Use helper currently lacks verified Accessibility trust, so success-path Firefox `setText` cannot be rerun. Fail-closed behavior is verified.
- Typed image live acceptance still needs a naturally visible parent attachment id; authorization must not be bypassed.
- Historical app-server PID 90266 remains. Schema-v5 correctly does not block availability; do not kill by broad name/port/UID matching.
- `codex-tool-service` filtered library tests have a pre-existing missing dev-dependency/import baseline; use the previously passing library check and focused turn-context test until that baseline is repaired.
- Browser first-navigation investigation was cancelled on 2026-10-09 and must not be merged.
