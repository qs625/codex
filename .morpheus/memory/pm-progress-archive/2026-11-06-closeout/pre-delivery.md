# PM Progress

## Current Goal

User priority override: pause all DeepSeek work and preserve its branches.
Close remaining exec/display, Annotation, catalog and installed-delivery work;
finish both design reviews and present them for explicit design approval.

Complete the conversation directionality/Annotation design approval, diagnose
and repair Annotation display projection, refresh the update-tool item design,
deliver the bounded Projects delete-button reveal fix, and finish the Runtime
restart recovery correction. Preserve typed history/model context, reload
behavior, accessibility, and user assets.

## Active Work

- `command-event-grouping-design`; owner `ui_design`; checkout none; branch
  canonical design assets; task_type `ui_design`; depends_on none; files
  `.morpheus/design/command-event-grouping/`; base_commit `ecaf72515`;
  status `discovery_in_progress`; next_action recover user intent and bounded
  contract from 11 existing assets, create unique authority only after scope
  assessment, fixed reviewer then user approval; validation none; commit none.
- `computer-use-act-frame-design`; owner queued; checkout none; branch none;
  task_type `ui_design`; depends_on available designer; files
  `.morpheus/design/computer-use-act-frame/`; base_commit `ecaf72515`;
  status `queued_reaudit`; next_action restore review of existing A–F/contract,
  verify trusted-host fail-closed preview and actual evidence; validation
  18 existing image references, no recovered PASS/user approval; commit none.
- `config-workspace-tab-design`; owner queued; checkout none; branch none;
  task_type `ui_design`; depends_on official Codex App reference access; files
  `.morpheus/design/config-workspace-tab/`; base_commit `ecaf72515`;
  status `blocked_reference_and_review`; next_action recover settings reference
  and full reviewer audit, then explicit user approval; validation old draft
  28 sections/47 images, explicit reviewer BLOCKED; commit none.
- `exec-tool-display`; owner `owner_dev_3`; checkout
  `source_workspace-dev-3`; branch owner-managed after preserving catalog work;
  task_type `bugfix`; depends_on none; files exec/wait runtime typed projection
  and necessary frontend consumption, exact scope pending diagnosis;
  base_commit `3c70320bb`; status `in_progress`; next_action trace missing
  exec/wait conversation items and investigate yielded cells with no nested
  output, obtain independent reviewer PASS, merge and deliver full Capsule;
  validation synchronous/async/error/reload/nested-tool regression matrix plus
  relevant builds; commit none.
- `deepseek-full-history-websocket`; owner `owner_dev_2`; checkout
  `source_workspace-dev-2`; branch owner-managed from canonical `f77dbf56c`;
  task_type `bugfix`; depends_on installed DeepSeek smoke exposing request
  `e28ca965-abc3-40ee-8fe4-2ddb1f80baef`; files
  `codex-rs/model-service/src/client/**`,
  `codex-rs/model-service/src/provider_runtime.rs`,
  `codex-rs/model-service-api/src/provider_runtime.rs`,
  `codex-rs/model-service-api/src/wire/**` and focused tests; base_commit
  `f77dbf56c`; status `merged_installed_blocked_by_resume_provider_drift`;
  implementation sends complete DeepSeek model-visible history while
  preserving OpenAI incremental behavior; validation API 65/65, WebSocket
  18/18, fixed reviewer Final PASS, Capsule `8dd8f9de…` activated from merge
  `437fdedbe`; commit `9a1312001`; next_action repair restart/resume provider
  binding before final installed smoke.
- `deepseek-resume-provider-binding`; owner none while paused; checkout
  none; saved branch `fix/deepseek-reasoning-text-runtime`
  at `926f6f8242a2da118c9d6e409a561ef62ff7caf8`;
  task_type `bugfix`; depends_on failed installed request
  `cf3b552d-1f26-4af2-8c88-25bb790a20e4`; files app-server resume/thread
  processors, thread-store/state metadata sync and focused tests; base_commit
  `3c70320bb`; status `paused_by_user`; prior commit `8c5c5c87e` repaired
  persisted/list/read/resume provider tuple, but installed Capsule
  `970fa7b1…` then sent the first recovery turn to ChatGPT and failed with
  `deepseek-flash model is not supported when using Codex with a ChatGPT
  account`; root thread restart preserved
  `run_config.modelProvider=deepseek` but rewrote persisted
  `threads.model_provider=openai`, causing the second DeepSeek tool request to
  miss full-history capability; next_action make the first post-resume/restart
  runtime model request use the repaired provider, not wait for the next user
  turn; validation must include an actual DeepSeek mock request immediately
  after resume plus consecutive tool rounds and child-status insertion; focused
  tests, app-server debug build, fixed reviewer Final PASS; commit none.
- `command-notification-display`; owner `owner_dev`; checkout
  `source_workspace-dev`; branch `refactor/round139-realtime-startup-visibility`;
  task_type `bugfix`; depends_on merged incoming-event directionality; files
  `apps/root-worker-prototype/src/lib/conversation*` and
  `codex-rs/command-service/src/unified_exec/**`; base_commit `ce83740f1`;
  status `merged_pending_capsule_delivery`; next_action verify installed inline
  commands retain their command item without a notification row while true
  background output/exit notifications remain visible; validation
  command-service/thread-service/app-server focused tests, restart/reload E2E,
  app-server debug build, frontend 121/121 and production build, scoped
  rustfmt, `git diff --check`, fixed reviewer Final PASS; superseded frontend
  heuristic commit `6afc7d898` / merge `455bc8df0`, corrective owner commit
  `b63c0159c`, merge `bf5cd44f0`.
- `restart-client-authority-cleanup`; owner `owner_dev_2`; checkout
  `source_workspace-dev-2`; branch `fix/runtime-restart-cold-projection`;
  task_type `runtime_bugfix`; depends_on installed Runtime restart recovery at
  `ecc30b39a`; files thread-service lifecycle/session manager, app-server
  teardown/status consumers, protocol event and focused tests; base_commit
  `c1de8478f`; status `merged_pending_capsule_delivery`; next_action combine
  with the pending command-notification and model-catalog fixes, build a full
  Runtime Capsule, restart, and prove active/idle restart recovery plus DB
  interruption survives generic transport cleanup; validation thread-service
  restart 7/7, normal goal pause 1/1, app-server restart cleanup 1/1, teardown
  6/6, two process-level restart regressions, app-server debug build,
  `git diff --check`, fixed reviewer Final PASS; owner commit `4b1bd4b631`,
  merge `6fae9921a`. Independent residual:
  `submission_loop_channel_close_aborts_active_turn_before_thread_stop_lifecycle`
  lacks `TurnAborted` and requires a later isolated fix.
- `openai-gpt-6-1-catalog`; owner `owner_dev_2`; checkout
  `source_workspace-dev-2`; branch owner-managed from canonical;
  task_type `model_catalog`;
  depends_on official OpenAI catalog evidence; files
  `codex-rs/model-service/src/lib.rs`, bundled `models.json`, cache/model-list
  focused tests; base_commit `3c70320bb`; status
  `installed_pending_smoke`; next_action installed catalog verification;
  implementation already canonical via merge `1a3782e909`, including 0.159.1
  compatibility, 0.155 cache invalidation and remote availability authority;
  validation fresh fixed reviewer PASS, manager 33/33, app-server model-list
  large-limit and remote-authority tests PASS, debug app-server build PASS;
  audit branch clean, no new product changes; commit
  `eab73cc2e503d62fe7e233175e63bd508c76c027`.
- `inter-agent-directionality-annotation-design`; owner `ui_design`; checkout
  none; branch canonical design assets; task_type `ui_design`; depends_on none;
  files `.morpheus/design/inter-agent-directionality/review.html` and `assets/`;
  base_commit `e1fe005b8`; status
  `design_complete_awaiting_user_approval`; next_action present the revised
  authoritative design and wait for explicit user confirmation before assigning
  any implementation owner; validation fresh fixed reviewer Final PASS,
  baseline plus A–R / 19 visual sections, 60 image references and 28 assets,
  host 22/22, real installed trusted-host image controls, keyboard/focus,
  390×844 layout and console checks passed; commit `1047f3d19`
  supersedes earlier `58c51db81` / `70a40bdc4` record. Inspector N–R accepted
  existing unarchived assets; no product implementation authorized yet.
- `annotation-display-wire-diagnosis`; owner `owner_dev`; checkout
  `source_workspace-dev`; branch owner-managed; task_type `bugfix`;
  depends_on none; files
  `codex-rs/app-server-protocol/**`,
  `apps/root-worker-prototype/src/lib/conversationUserInput.ts`,
  `apps/root-worker-prototype/src/lib/conversation.ts`, Annotation composer
  draft lifecycle and focused tests; base_commit `15683c69a`; status
  `merged_pending_capsule_delivery`; next_action installed Inspect live/reload
  verification; existing `908789392` and `6dd5acc91` confirmed canonical
  ancestors. Fresh review found and fixed original input projection fidelity
  in owner commit `6543987c6`, merged canonical; original scope:
  generated wire `destination_thread_id` versus
  expected `destinationThreadId`, add real-wire live/reload regressions, keep
  internal provenance in Inspect, and preserve all unsent annotations across
  repeated Annotate entry; clear the current annotation draft only after a
  successful accepted send, never on re-entry or failed send; validation
  frontend focused 263/263, protocol 2/2, debug app-server and production
  frontend builds PASS, fixed reviewer Final PASS; commit `6543987c6`.
- `update-tool-item-design`; owner `ui_design_2`; checkout none; branch
  canonical design assets; task_type `ui_design`; depends_on none; files
  `.morpheus/design/update-tool-item/review.html` and `assets/`; base_commit
  `15683c69a`; status `in_progress`; next_action replace the rejected rough
  design in place using screenshots from a genuinely running official Codex
  UI apply_patch/file-update flow, refine all five Morpheus states, and obtain
  fixed reviewer Final PASS before requesting user approval; validation
  pending authentic reference evidence, visual/accessibility checks and
  reviewer re-review;
  commit `aa2981cbd`.
## Installed Runtime Slice

Current observed selection (supersedes historical evidence below):
`sha256:970fa7b1052604888a3cb2f15aa5ff57b156758505f9dc4799e9b61ac40afefc`;
manifest source `3c70320bbc4e2fd2d173783ba721250e0553547d`.
Control revision `548459` selected/current/directChild agree; renderer CDP
also loads this release. Thus earlier command/restart/catalog merges are
already included; their remaining work is fresh installed verification,
while Annotation `6543987c6` and helper `a79ba8808` await new Capsule.
Historical record retained temporarily for end-of-delivery archival:

- release:
  `sha256:a69e022d7111c481438d4917279ec806920dc5814a4a77cb53f116e41cba1564`;
  source_commit: `ecc30b39a4851a18f03d11bb5544f3a47c9d2347`; status:
  `installed_effective`; activation: `bridge-ecc30b39a4-20261105T152412Z`.
- included_changes: minimal Runtime restart ownership and recovery, standard
  Electron cache reuse for Capsule production, and a bounded in-memory legacy
  `sourceGeneration` retry used only to cross the old-server compatibility
  boundary. New Rust protocol and durable state do not carry generation,
  participant reports, consume/readback state, or a client retry ledger.
- validation: fixed owner/reviewer PASS; Electron restart suites 107/107 and
  compatibility bridge suites 97/97; thread-service restart matrix 5/5;
  app-server restart regression 1/1; standard canonical producer generated the
  complete Capsule without overrides.
- migration: one authorized offline trusted-CLI selection crossed the
  old-server required-field boundary without editing control state. The
  temporary launchd job is removed. External previous remains
  `sha256:0dd59a2198c8be8bd974c139d870d3e4ac27550c02a6e838847905b7e2433221`.
- online_restart: request `call_18999d7c759e46bf90379be44b8a93aa`
  completed with Launcher result `selected_current`. Control revision advanced
  from `548420` to `548425`; selected, external current, and direct child all
  identify `a69e022d…`. Current process tree is Launcher `22263` -> payload
  `23156` -> app-server `23164`; ports 8920, 9222, and 9223 belong to that tree.
- recovery_evidence: durable history records the old turn abort at
  `2026-11-05T15:36:53Z`, new task start at `15:37:16Z`, and one ordinary
  `user_message` carrying the exact restart occurrence at `15:37:28Z`.
  State DB and installed UI then report `/self` as `active/running`; the
  installed renderer loads from this Capsule and has zero console errors.
- residual: `lastDiagnostic` records the intentionally exiting old payload
  (exit status 0) as `supervisor_retry` at `15:37:07Z`, even though the new
  child started at `15:37:09Z` and the restart completed `selected_current`.
  This is stale/misclassified supervision telemetry, not a failed selection or
  recovery. Audit it separately if Launcher diagnostic fidelity is prioritized.

## Retained Decisions and Debt

- Round140 `chatgpt/src/**` is a caller-complete NO-GO. The only workspace-zero-
  caller candidate is public `connectors::list_all_connectors`; history
  deliberately retained it as a convenience API while callers moved to the
  options variant. No deprecation, visibility intent, or authorization proves
  that unregistered external consumers can be broken.
- Round138 `secrets/src/**` is a caller-complete NO-GO. The crate-root
  keyring-account/service helpers are live persisted credential identity seams;
  private spelling would not narrow descendant reachability. All local
  encryption/storage and sanitizer helpers are live, and public manager/schema
  surfaces remain package/security contracts.
- Round138 `state-cli/src/**` is a caller-complete NO-GO. Its nested
  `pub(super)` matcher/formatter helpers are all called by the binary root and
  already have the minimum parent boundary; every private CLI/query/format
  helper is live. The stale root Justfile log recipe is separate entrypoint
  debt and does not prove the diagnostic binary dead.
- Round137 `feedback/src/**` is a caller-complete NO-GO. Its restricted module
  is a crate-root direct child, so private spelling would not change effective
  reachability. `FeedbackSnapshot::as_bytes` has live save/test callers and its
  crate-root impl visibility is likewise already effectively minimal.
- Round137 `openai-backend-client/src/**` is a caller-complete NO-GO.
  `pub(crate) mod types` is a direct crate-root child, making private spelling
  an equivalent domain. All private helpers are live; the apparent zero-workspace
  caller `Client::with_path_style` remains public API, while DTOs carry HTTP
  JSON, generated-model, and downstream consumer contracts.
- Round137 `features/src/**` is a caller-complete NO-GO. Legacy lookup is
  already parent-only; direct-child `pub(crate)` to `pub(super)` rewrites would
  be equivalent. Alias mapping, legacy toggles, config precedence, warnings,
  materialization, Serde/JsonSchema, and public registry consumers are live.
- Round136 `external-agent-sessions/src/**` is a caller-complete NO-GO. All
  private helpers are live; every `pub(super)` seam serves a sibling module and
  cannot become private without breaking callers. The apparently lookup-unused
  ledger fields are Serde-owned durable schema, so deletion is outside a
  behavior-preserving visibility tranche.
- Round136 `utils/stream-parser/src/**` is a caller-complete NO-GO. The only
  restricted production surface is in a crate-root direct child and has live
  sibling callers; `pub(crate)` to `pub(super)` would not narrow effective
  reachability, while private visibility would break `proposed_plan`.
- Round122 `ThreadTreeExpansionPreferences` and
  `MAX_THREAD_TREE_EXPANSION_PREFERENCES` are caller-complete NO-GOs. The
  focused test directly imports the type for fixture shape and the runtime
  constant for exact 512-entry bounded-pruning behavior.
- Round122 `DEFAULT_TERMINAL_DISPLAY_PREFERENCES` is a caller-complete NO-GO.
  The focused test directly imports the runtime value for missing/malformed
  fallback, font, numeric normalization, update, store, and reset contracts.
- Round121 `WorkflowStageView`, `WorkflowTimelineItem`, and `WorkflowRunView`
  are caller-complete NO-GOs. `RightPanel.tsx` imports all three by name for
  component props and indexed-access status typing, so they are real
  cross-module UI contracts rather than implementation-only aggregates.
- Round121 `approval_review_runtime_impl`, `approval_review_session_impl`, and
  `approval_support_impl` module visibility is caller-complete NO-GO. Parent
  and crate-sibling approval, guardian, state, capability, and test consumers
  explicitly name these modules, so private child visibility would break
  legitimate non-descendant paths.
- Round119 `collab_spawn_error` / `collab_agent_error` is a caller-complete
  NO-GO. Their special variants, target-ID sources, UnsupportedOperation input
  sets, and fallback prefixes differ. A shared mode/enum/closure helper would
  retain all branching while obscuring spawn versus existing-agent semantics.
- Round117 `thread-service/src/agent/role.rs` is a caller-complete NO-GO. Its
  crate-local role-application re-export serves next-turn mutation, native
  spawn, and integration-test callers, while its private test module verifies
  role-to-plugin/skill discovery. Both surfaces already have minimum necessary
  visibility.
- Round117 `runtimeRestartProgress.ts` is a caller-complete NO-GO. All three
  exports and eight private projection helpers are live. Distinct runtime,
  lifecycle, bootstrap-proof, and supervision paths preserve proof authority,
  conservative outcome ranking, request identity, fallback, and stale-evidence
  semantics and cannot be merged safely.
- Round116 `thread-service/src/agent/job_tools.rs` is a caller-complete NO-GO.
  The file is the complete `SessionAgentJobCaller` dynamic adapter: all seven
  trait methods and its capability downcast helper are live in durable job
  state, worker lifecycle, result attribution, concurrency, cancellation, and
  status subscription.
- Round116 `clientLifecycleStatus.ts` is a caller-complete NO-GO. Its sole
  export is the typed Runtime Capsule failure projection used by `App.tsx` and
  direct tests; the module has no additional helper or type surface to narrow.
- Round115 `thread-service/src/agent/external.rs` is a caller-complete NO-GO.
  Registry state, three provider transports, JSON-RPC/SSE parsers, external
  tool envelopes, cancellation, terminal ordering, restore facts, and the
  test-only parser/reconnect seams all have live callers or wire obligations.
- Round115 `browserUrl.ts` is a caller-complete NO-GO. Its sole export serves
  two production navigation paths, direct tests, and source assertions; every
  private helper participates in scheme parsing, protocol allowlisting, or
  local-host fallback security. The only safe type surface was already
  privatized historically.
- Round114 `thread-service/src/agent/control.rs` is a caller-complete NO-GO.
  Every private, restricted, and test-only helper has a real caller in
  external dispatch/history, native lifecycle, directory/security resolution,
  or test instrumentation. The compatibility `register_session_root` no-op
  still has a cross-file caller; deleting it requires a separate contract
  change and cannot be inferred from its body.
- Round113 `ThreadOrigin` / `SessionSource` is a caller-complete NO-GO.
  `ThreadOrigin` was deliberately established as the canonical cross-layer
  name alongside the generated schema, while deprecated `SessionSource`
  intentionally preserves compatibility. Current frontend named-import counts
  do not override those explicit API and history contracts.
- Round113 `thread-service/src/thread/manager.rs` residual surface is a
  caller-complete NO-GO. Shutdown aggregation, materialization, resume/fork,
  spawn finalization, store/error mapping, reservation/Drop state, concurrency
  hooks, operation capture, and remaining test-support helpers all have live
  callers or state-machine obligations. No independent safe group remains.
- Round112 `thread-service/src/test_support.rs` is a caller-complete NO-GO.
  All eighteen public symbols have real workspace consumers. The lowest
  reference provider helpers remain live, while the module is explicitly
  cross-crate test support, is feature-gated and glob re-exported by
  `app-server-client`, and the Cargo package is not marked non-publishable.
  Further visibility narrowing therefore has intentional public test-support
  contract ambiguity and must not be inferred from workspace reference counts.
- Round102 confirmed a pre-existing cross-layer contract drift: generated
  `app-server-protocol/schema/typescript/ThreadItem.ts` still declares
  `commandActions` while the current frontend `ThreadItem.commandExecution`
  contract and its production consumers do not. Round102 changed only
  frontend test fixtures and did not modify generated or production contracts.
  Any repair requires a separate schema ownership and generation audit.
- Round101 workspace-object drag is a caller-complete single-file NO-GO.
  Legacy raw browser/terminal values intentionally produce kind-only payloads,
  and consumers use missing identity to select unbound routing, while the
  authoritative union requires `browserTabId`/`terminalTabId`. A sound repair
  requires a coherent payload-union, consumer-routing, and test migration.
- Round101 conversation model-stream recovery category is a caller-complete
  single-file NO-GO. Runtime display rows honestly use `toolCategory:
  "system"`, but `ConversationEntry` and ToolRow do not own that category. A
  future coherent contract tranche must add the category, presentation/icon,
  and tests; it must not be cast or mapped to an unrelated category.
- Round100 send-message thread snapshot is a caller-complete NO-GO in the
  single-file scope. Authoritative `Thread.modelProvider` requires `string`,
  while run-config selection, production send behavior, and tests require an
  explicit provider-neutral `null`. A sound repair must either make the
  authoritative Thread field nullable with a complete consumer/IPC audit or
  introduce a distinct transient run-config/send snapshot type; casts,
  omission, fallback, or an incomplete Thread are forbidden.
- Round91 Electron-independent Node/tooling screening is a caller-complete clean NO-GO. The Computer Use MCP exports have production/file-entry/direct-test consumers and retained integration contracts; the overlay helper is a file entry; OpenAI Docs sample helpers have internal callers; `sourceAssertions.cjs` exports have direct CJS test consumers. The only newly found low-reference exports were in excluded Electron runtime scope.
- Round88 `ActiveVoiceSession` is a caller-complete clean NO-GO. `useVoiceRealtimeController.ts` imports the alias by name and uses it in an exported helper parameter and hook session ref; privatizing it would break the current module contract.
- Round88 Electron helper screening is a caller-complete clean NO-GO. Low-reference exports were already covered by retained audits or still have production, direct-test, compatibility, dynamic, IPC, event, package, or security contracts. The remaining `threadCreateName` helper has a live main IPC caller and direct tests; Computer Use single-reference names remain inside the previously audited native/dynamic security boundary.
- Round83 `requestClientRelaunch` is a stale candidate and clean NO-GO. The dead function was already deleted by ancestor `6606860c5a`; current/base product search has zero matches while the live `appRelaunch`/`fullRelaunch` recovery wiring remains intact. Do not repeat absent source-history changes.
- Round77 synchronous conversation search is a caller-complete clean NO-GO. The synchronous builder is the direct semantic oracle for async parity and is used by focused and conversation-projection tests to define Unicode/searchability/compaction behavior; removing or privatizing it would rewrite test intent.
- Round76 thread selection policy is a caller-complete clean NO-GO. All production decisions, retry guards, compact convergence, loading projection, and retry-state types are live; the two zero-production-caller helpers are direct tested stale-selection and hydration contracts, while the remaining exported decision types have public/state-machine ambiguity.
- Round76 terminal command focus is a caller-complete clean NO-GO. Both request types, all three runtime functions, and the sequencer state have production type/value callers and direct coverage for thread ownership, token freshness, availability, tab matching, monotonic sequencing, and stale-result protection.
- Round76 thread-analysis command focus is a caller-complete clean NO-GO. Its resolver is live in App and RightPanel, its target type is imported and re-exported by RightPanel, and the command-only/null-thread/missing-command normalization plus Terminal handoff remain coherent.
- Round72 approval requests is a caller-complete clean NO-GO. All three public functions are statically consumed by the production approval controller, and the private request types, method constants, and fifteen classification/response helpers all have internal callers; approval ordering and wire/UI ownership remain coherent.
- Round72 file-preview memory is a caller-complete clean NO-GO. Its root-keyed memory type, project preview update/save guard/read/restore functions all have production, direct-test, or controller-test consumers; immutable cache, save identity, root switching, and visibility ownership are coherent.
- Round71 run-config update is a caller-complete clean NO-GO. `RunConfigUpdateGate`, both public methods, `applyRunConfigUpdate`, and the pending-thread ownership state have production and direct-test consumers; merge, omission/null precedence, persist-before-publish, and per-thread overlap semantics remain coherent.
- Round71 related-thread context is a caller-complete clean NO-GO. Its context type, derivation, activity-text limit, lifecycle label, and all private message/line/truncation helpers have production, test, type-only, or internal consumers; selection, ordering, bounds, and model-visible/UI projection ownership are coherent.
- Round70 panel sizing is a caller-complete clean NO-GO. `ResizablePanel`, both default width ratios, `widthFromRatio`, `clampPanelWidth`, and all four private min/max ratio constants have production, test, type-only, or internal consumers. Geometry and controller ownership are coherent; do not repeat absent caller or contract changes.
- Round42 Electron LSP manager is a caller-complete clean NO-GO. All three exports, nine prototype methods, constructor injections, cache lifecycle callbacks, and main/preload IPC paths have production, internal, or direct-test consumers; no reflective or generated consumer gap was found.
- Round42 installed artifact worker is a caller-complete clean NO-GO. The file is a `worker_threads` path entry; its top-level `run` chain, `serializeError`, wire schema, and five-file bundle/source-copy compatibility contract are all live.
- Round42 native Swift audit removed only zero-caller `currentCursor()` in `69b5f7011`. Fixed review passed; selectors, delegates, closures, C callbacks, dynamic symbols, library probes, AX/WindowServer evidence, permissions, recipient proof, dispatch, screenshots, typed errors, and timeouts remain unchanged.
- Round43 LSP workspace roots is a caller-complete clean NO-GO. Its sole export and all four private helpers are live through manager defaults, adapter callbacks, Cargo workspace resolution, marker lookup, and direct tests; the earlier Cargo helper export narrowing is not repeated.
- Round43 permission handlers is a caller-complete clean NO-GO. All three exports and Electron check/request callbacks are live through default-session and Browser-partition registration; ownership, classification, origin projection, ordering, and default grant/deny policy remain intact.
- Round43 file preview languages is a caller-complete clean NO-GO. Its sole export owns the extension/case/fallback mapping used by main's text preview DTO and renderer editor/markdown selection; binary image/PDF boundaries remain owned by main and local preview paths.
- Round44 Browser DevTools is a caller-complete clean NO-GO. Its controller export, two private helpers, all open/close methods, and Electron `destroyed` event chain are live through main, surface lifecycle, tab disposal, and direct tests.
- Round44 thread create-name is a caller-complete clean NO-GO. Its sole export and `Chat` placeholder constant preserve the UI intent to `thread/start` then conditional durable `thread/name/set` contract, with direct tests covering trim, blank, chat, and project modes.
- Round44 remote debugging is a caller-complete clean NO-GO. All exports and parse/apply helpers are live through startup, direct tests, env/CLI/CDP switch contracts, proxy setup, target waiting, and backend JSON requests; the prior proxy audit was not repeated.
- Round45 local Markdown image is a caller-complete clean NO-GO. All five exports and private path/error/failure helpers are live through renderer/preload/main IPC, filesystem and MIME/signature validation, byte/race limits, typed errors, direct tests, and generated-source assertions; the earlier private helper narrowing is not repeated.
- Round45 Browser panel config is a caller-complete clean NO-GO. Both exports are live through WebContentsView security preferences, absolute preload validation, stable partition identity, protocol/permission session wiring, diagnostics, and direct tests.
- Round45 system notification is a caller-complete clean NO-GO. Both exports, its text normalizer, and length constants are live through renderer/preload/main IPC, Electron constructor/show handling, typed invalid/unavailable/failure/success results, and direct tests.
- Round46 Browser navigation state is a caller-complete clean NO-GO. All eleven exports, two private helpers, and Electron navigation/loading/failure/destroy event chains are live through exact webContents state projection and extensive direct/generated-source tests; the earlier URL comparison export narrowing is not repeated.
- Round46 local file write is a caller-complete clean NO-GO. Its sole export is the renderer/preload/main IPC write endpoint; validation, target parsing delegation, before/write/after filesystem ordering, UTF-8 result projection, and direct tests are all live.
- Round46 thread lifecycle status is a caller-complete clean NO-GO. Both exports, final-result normalizer, legacy/current wire strings, notification/list/read/collab projections, and renderer taxonomy consumers are all live.
- Round47 Browser panel bounds is a caller-complete clean NO-GO. Both exports and the sequence helper are live through renderer geometry/ResizeObserver/window resize, preload IPC, main stale-sequence gating, visibility guards, surface attachment, and direct/generated-source tests.
- Round47 local directory watch is a caller-complete clean NO-GO. Both exports, all coordinator methods, FS watch/error callbacks, returned close function, debounce ordering, generation ownership, and renderer/preload/main subscription lifecycle are live.
- Round47 thread config is a caller-complete clean NO-GO. All five exports, nested-object helper, chat compat constant, create/self/list/realtime builders, UI payload fields, and adjacent resume/override omission precedence are live wire/config contracts.
- Round48 Browser panel surface is a caller-complete clean NO-GO. All fifteen exports and its private attached-tab ownership helper are live through main's payload, visibility, bounds, attach/detach, cleanup, and exact-tab DevTools paths; the earlier export privatization is not repeated.
- Round48 local file preview is a caller-complete clean NO-GO. All four exports are live through PDF detection, opaque URL construction, the stable preview protocol, main's token registry/resolver, renderer display, direct tests, and source assertions.
- Round48 thread read response is a caller-complete clean NO-GO. Its sole export is live through main read/hydration/auto-resume callers; the wide response spread and `normalizeThread` then persisted run-config application preserve current and future wire fields plus omission/null precedence.
- Round49 review image preview is a caller-complete clean NO-GO. All seven exports, path/containment/stable-FD/signature helpers, size and handle limits, guest/host/version channels, renderer/preload/main consumers, and security/source-assertion tests are live; two prior export narrowings are not repeated.
- Round49 restart recovery prompts is a caller-complete clean NO-GO. All three exports and the private string guard are live through main, runtime launch state, thread auto-resume, direct tests, and recovery evidence/phase/fallback ordering.
- Round49 thread snapshots is a caller-complete clean NO-GO. All eighteen functions are called internally or externally; normalization is production-live, while merge is retained as a direct contract boundary with extensive ordering, identity, deduplication, usage, active-state, compaction, and dynamic-tool tests.
- Round50 Browser panel tabs is a caller-complete clean NO-GO. All four exports and the private close-selection helper are live through exact tab/view create/select/close/dispose/reattach lifecycle, surface ownership, renderer IPC, direct tests, and generated assertions; the earlier helper export privatization is not repeated.
- Round50 file targets is a caller-complete clean NO-GO. All three exports and the private path resolver are live through open/read/write IPC, local-link classification, cwd/workspace and file URL resolution, Windows/UNC semantics, preload APIs, renderer controllers, and direct tests.
- Round50 turn input is a caller-complete clean NO-GO. Its sole export and both private helpers are live at the composer-to-app-server `UserInput` boundary; skill/text/annotation/image ordering, identity fallback, bounds, omission/null, and Rust wire keys are all contractually consumed.
- Round51 home defaults privatizes only the zero-caller `findDefaultConfigSeedPath` export in `3072ce639`; its definition and internal seed lookup remain live and unchanged.
- Round51 payload launch removes only the zero-caller `GENERATION_ENVIRONMENT_KEYS` export in `670213fb6`; the internal mapping, single-instance generation guard, hidden event callbacks, and launch semantics remain unchanged.
- Round51 turn start is a caller-complete clean NO-GO. All four exports, both private resolvers, input forwarding, runtime cache, resume precedence, thread overlay, and omission-versus-null service-tier wire semantics are live.
- Round52 home defaults privatizes only the zero-caller `findDefaultCompactPromptSeedPath` export in `103ed913d`; the function, internal call, explicit/packaged/source fallback, I/O, and return behavior remain unchanged.
- Round52 environment is a caller-complete clean NO-GO. Both exports and all private PATH, shell-probe, cache, platform, split/join, and dedup helpers have production, direct-test, or internal consumers; the module is also an installed worker-bundle asset.
- Round52 preload subscriptions is a caller-complete clean NO-GO and confirms the earlier Round28 boundary. Its sole export is a direct-test seam; the packaged preload must remain sandbox-self-contained, and all five IPC subscriptions have live sender, renderer, and cleanup paths.
- Round53 self project thread privatizes only the zero-caller `SELF_PROJECT_THREAD_NAME` export in `651d7e321`; the constant and all `/self` identity, rename, materialization, reuse, cleanup, IPC, recovery, and result behavior remain unchanged.
- Round53 self project is a caller-complete clean NO-GO. All five exports and the private persisted-record reader are live through production, direct tests, managed-only identity checks, invalid-file fallback, and workspace eligibility call sites.
- Round53 main entry guard is a caller-complete clean NO-GO. Its sole export is the package entry chain; direct tests lock failure evidence, logging, single exit, load-once behavior, and lazy require ordering.
- Round54 Browser page annotation is a caller-complete clean NO-GO. All eight exports, normalization and sender helpers, channel constants, guest/main/desktop preload bridges, renderer controller, lifecycle cleanup, and source assertions are live.
- Round54 Git panel parsing is a caller-complete clean NO-GO. All fifteen exports and graph private helpers have production, direct-test, internal function-item, or full `gitPanel.cjs` compatibility re-export consumers.
- Round54 bootstrap runtime recovery is a caller-complete clean NO-GO. Both exports, returned task surface, private starter, injected callbacks, retry scheduling, two-phase fanout, durable refresh, typed-failure re-entry, and task dedupe are live recovery/liveness contracts.
- Round55 Terminal replay is a caller-complete clean NO-GO. All ten exports and both private helpers have terminal panel/main, compatibility re-export, direct-test, cache-lifecycle, or bounded replay consumers.
- Round55 Runtime Capsule privatizes only the zero-caller `CAPSULE_MANIFEST_FILE` export in `52d489c75`; the constant still owns manifest writing, sidecar exclusion, and reserved-name validation.
- Round55 Computer Use overlay bridge is a caller-complete clean NO-GO. All three exports and every private helper have JavaScript, Rust, Swift, socket callback, ownership, timeout, correlation, cleanup, or typed-error consumers.
- Round56 Runtime Launcher wrapper is a caller-complete clean NO-GO. All six exports and five private helpers have main, packaging-script, direct-test, status/request, normalization, path-resolution, or typed-error callers.
- Round56 source assertions is a caller-complete clean NO-GO. All three exports are consumed by Browser source-structure tests, and `sourceIndex` is also an internal dependency of `sourceSlice`; the TypeScript renderer helper is a separate module boundary.
- Round56 thread list is a caller-complete clean NO-GO. Both exports have bootstrap, recovery, self-command, local-context, callback/DI, pagination, and direct-test callers; the metadata-only `useStateDbOnly` wire contract remains intact.
- Round57 Git panel wrapper is a caller-complete clean NO-GO. All nineteen exports, including fifteen identity-preserving parser re-exports, and all twenty-seven private execution/content/diff/error helpers have production, IPC callback, compatibility, direct-test, or internal callers.
- Round57 Runtime launch state is a caller-complete clean NO-GO. All six exports and the entire evidence read/claim/deliver/release/consume, identity, classification, timestamp, numeric, and string helper chain are live recovery contracts.
- Round57 thread auto-resume removes only the zero-caller `isCompletedFinalLifecycleStatus` helper and export in `a4ba8659b`; the active-running eligibility gate and all occurrence, fanout, retry, cancellation, error, and reload behavior remain unchanged.
- Round58 Runtime restart intent is a caller-complete clean NO-GO. All five exports and forty-three private durable-state, claim, proof, activation/release identity, recovery, progress, and promise/callback helpers are live.
- Round58 remote debugging proxy is a caller-complete clean NO-GO. All nine exports and all HTTP, WebSocket, frame, header/body rewrite, Target lifecycle, timer, session, and cleanup helpers have active callbacks or direct-test consumers.
- Round58 Computer Use overlay is a caller-complete clean NO-GO. All three exports, class methods, private helpers, renderer string APIs, DOM selectors, workspace callbacks, timers, socket/native owner-lease, and normal-destroy reuse paths are live.
- Round59 app-server client is a caller-complete clean NO-GO. All thirteen exports, thirty-one top-level helpers, and twenty-two lifecycle/wire/event/timer/request-correlation class methods have production, internal, prototype, or direct-test callers.
- Round59 installed artifact updater removes only the zero-caller `COMPUTER_USE_HELPER_PAYLOAD_PATH_RELATIVE_PATH` constant/export in `a7d7dc373`; staging, verification, signing, manifest, worker, packaging, and cleanup behavior remain unchanged.
- Round59 Computer Use manager removes only the zero-caller derived `shouldAllowComputerUseAction` export in `54f279882`; normalization, classification, runtime policy, permissions, side-effect, native dispatch, and exact-window gates remain unchanged.
- Round60 Terminal panel is a caller-complete clean NO-GO. All thirty-three exports and forty private helpers are live; seven `terminalReplay` compatibility re-exports preserve whole-object identity and remain directly tested.
- Round60 Runtime Capsule privatizes only the zero-caller `CAPSULE_SCHEMA_VERSION` export in `8d76739f2`; the constant and internal schema-2 creation/validation, hashing, and manifest behavior remain unchanged.
- Round60 workspace privatizes only the zero-caller `MORPHEUS_SOURCE_INSTRUCTION_FILE_NAME` export in `eacd5f485`; the constant still owns the source-workspace instruction path, while source detection, packaged fallback, operational workspace, and `/self` eligibility remain unchanged.
- Round61 Runtime Capsule privatizes only the zero-caller `LEGACY_PROHIBITED_PROCESS_BEHAVIORS` export in `f0f11249c`; the constant and internal legacy manifest validation remain unchanged.
- Round61 `requestClientRelaunch` is a stale-candidate clean NO-GO: ancestor commit `6606860c5a` already removed it, and the current base has no definition or caller. Existing `appRelaunch` / `fullRelaunch` wiring remains live and unchanged; do not repeat this audit.
- Round62 Runtime Capsule privatizes only the zero-caller `computeRuntimeCapsulePreimage` export in `150e00876`; the function and internal canonical preimage/release-ID/SHA-256 chain remain unchanged.
- Round62 workspace privatizes only the zero-caller `MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME` export in `cd1bcd9fc`; the constant and internal `MORPHEUS_HOME/instructions` path assembly remain unchanged.
- Round63 Runtime Capsule privatizes only the zero-caller `resolvePortableSymlinkTarget` export in `b5269397c`; the function and internal collect/validate symlink security chain remain unchanged.
- Round63 workspace privatizes only the zero-caller `morpheusSourceInstructionContent` export in `bb30c9c59`; the function, managed instruction template, interpolation, and internal write path remain unchanged.
- Round64 Browser panel security is a caller-complete clean NO-GO. All six exports and four private helpers are live through main Browser lifecycle/security wiring, direct tests, or internal normalization chains; ownership remains in the security module.
- Round64 workspace privatizes only the zero-caller async `ensureWorkspaceExists` export in `5762ad27d`; the function, recursive mkdir, return path, error propagation, and internal `ensureDefaultWorkspace` call remain unchanged.
- Round65 Runtime Capsule final audit is a caller-complete clean NO-GO. All six remaining exports have production packaging/updater or direct-test consumers, and every private constant/helper is live in manifest, entry, symlink, canonical-preimage, validation, ordering, or security chains. Do not repeat unless callers or contract materially change.
- Round65 workspace privatizes only the zero-caller `isSourceWorkspaceSync` export in `3c213b89c`; the predicate and both internal source-workspace resolution calls remain unchanged.
- Round66 installed artifact updater privatizes only the zero-caller `buildRuntimeSources` export in `9d2aac61c`; the function and internal update orchestration call remain unchanged. Its final caller-complete audit is closed; do not repeat unless callers or contract materially change.
- Round66 workspace final audit is a caller-complete clean NO-GO. All nine remaining exports, four private functions, and four private constants are live through production, direct lifecycle tests, worker/package consumers, or internal workspace/instruction chains. Do not repeat unless callers or module boundary materially change.
- Round67 Computer Use privatizes only the zero-caller `normalizeModifiers` export in `4830ec8c8`; the function and internal trace/keyboard/hotkey normalization calls remain unchanged. Its final caller-complete audit is closed; do not repeat unless callers or module contract materially change.
- Round68 voice capture privatizes only the zero-caller `PendingVoiceStop` type in `c78954043`; the type shape, returned projection, promise identity, stop sequencing, and all runtime code remain unchanged.
- Round68 thread-tree preferences privatizes only the zero-caller `ThreadTreeExpansionPreference` type in `b92266304`; the aggregate shape, 512-entry cap, storage format/order, expansion/collapse, and selection-reveal behavior remain unchanged. The module final audit is closed absent caller/type-publication changes.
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
- Round40 LSP adapters is a clean NO-GO: its sole export, private constants, and all five adapter objects are consumed through production selection and dynamic adapter properties.
- Round40 local HTML document is a clean NO-GO: all five exports, four registry closures, and private helpers participate in canonical containment, opaque identity, asset authority, or direct contracts.
- Round41 LSP client is a clean NO-GO: all three exports and every prototype method have production, direct-test, internal, or process-callback callers.
- Round41 Browser page preload is a clean NO-GO: it has no CommonJS exports, and all 28 internal functions, listeners, channels, markers, and bounds participate in the self-contained sandbox contract.
- External ChatGPT refresh liveness is closed: same-owner token rotation succeeds; owner mismatch, invalid JWT, and client rejection remain permanent typed failures and now reach terminal failed turn without attempt 2; transport/channel/timeout errors remain transient.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
