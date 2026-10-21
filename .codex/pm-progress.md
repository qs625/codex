# PM Progress

## Index

- [Current Goal](#current-goal)
- [Active Work](#active-work)
- [Installed Runtime Slice](#installed-runtime-slice)
- [Operational Notes](#operational-notes)
- [PM Progress Archive](pm-progress-archive/index.md)

## Current Goal

The ImageGen inline-rendering and Compact-safe, display-only Initialization Tools UI slices are complete and installed. Current installed release is `sha256:b82ef0b07943e51bcb7a9eb8d9b3ce78ee9343571d820ac82cebbdf691d82ee8` from canonical `990bda046cb94e1595fe899ab6d3e43dc08bb587`.

## Active Work

- id: imagegen-tool-call-item-projection
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `perf/thread-list-live-overlay-concurrency`
  task_type: cross_layer_display_bugfix
  depends_on: canonical `990bda046cb94e1595fe899ab6d3e43dc08bb587`; existing ImageGen inline result rendering
  files: ImageGen EventMsg/ResponseItem to ThreadItem projection and conversation normalization/rendering; focused live/reload tests
  base_commit: `990bda046cb94e1595fe899ab6d3e43dc08bb587`
  status: merged_pending_capsule_delivery
  design_intent: Every actual ImageGen invocation must appear at its causal timeline position as one typed tool-call audit item. That same item directly shows the structured invocation parameters (including prompt and any referenced-image/count selection), running/completed/failed status, and the returned generated image inline. Long parameters may be collapsed but remain fully inspectable; the image must not be reduced to a file link or separate orphan attachment. Live and reload views must agree.
  current_problem_model: Installed `/self` rollout contains `response_item.function_call(name=imagegen, namespace=image_gen, call_id=call_af545...)` and typed `event_msg.image_generation_end(status=completed)` with durable image URL/path, but the mounted conversation contains no ImageGen tool row. The final assistant message and file link are visible, proving generation succeeded; the missing layer is typed call/end projection or conversation normalization/rendering, not virtual-list reachability.
  invariants: use call_id to associate invocation/start/end/result into exactly one item; preserve causal ordering; show real invocation arguments without displaying base64 as text; failures remain visible and are not rendered as success; live and cold/reload projection match; image bytes/path do not require raw JSON or assistant-text parsing; existing command/function/custom tool items and URL/path-backed image rendering remain unchanged.
  prohibited_paths: no assistant Markdown/file-link workaround; no raw rollout JSON parsing in the client; no title/text inference; no duplicate synthetic call on reload; no generic tool regression; no unrelated conversation redesign.
  regression_matrix: running call with parameters; completed call with parameters plus inline image and saved path; failed call with parameters plus error and no success image; long prompt collapsed/expanded; referenced-image/count arguments; two sequential ImageGen calls; reload/cold history with exactly one item per call; ordering beside assistant/user/tool rows; missing/malformed end payload; existing command and generic function tool rows.
  next_action: Deliver together with the corrected Compact-time Tools change in one complete Runtime Capsule, restart once, then perform a fresh ImageGen call and verify one ToolRow contains safe arguments, terminal status and inline image in live and reload views.
  validation: Installed self-debug on 2026-10-21 found no ImageGen conversation item. Rollout `compact-000242.jsonl` contains the authoritative function call at line 290 and completed `image_generation_end` at line 292 for `call_af545b2c0de4404dae6a35f7cb4f5579`; DOM inspection shows only ordinary message/command rows. Owner implemented safe invocation-argument projection, bounded producer-side error sanitization, same-call typed failed ends for validation/selection/provider/cancel failures, terminal-monotonic call_id upsert, and generic ToolRow structured disclosure with URL/path inline images. Fixed reviewer completed three rounds and returned final Pass. Reported passes: tool-service production check; thread-history replay/status tests; app-server-protocol status and 2 schema fixtures; frontend focused 178/178; renderer production build; debug app-server build; diff check. The tool-service unit target is blocked by a pre-existing mock missing a runtime trait; full fmt is blocked by a pre-existing missing policy-engine test file. PM inspected the security/status/projection/frontend diff and accepted it. Owner commit was merged by Git into canonical `32325c731f24dc083a187f72aca495043aae4c37`; installed runtime validation remains outstanding.
  commit: owner `a71b470159d6fd55f273b5913bb36bafa79f02dc`; canonical merge `32325c731f24dc083a187f72aca495043aae4c37`

- id: legacy-compact-tools-backfill
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/sidebar-shared-index`
  task_type: runtime_context_transparency_bugfix
  depends_on: canonical `990bda046cb94e1595fe899ab6d3e43dc08bb587`; installed typed Initialization Tools preservation/UI
  files: authoritative ordinary-turn tool assembly, manual/pre-turn/mid-turn Compact call chain and successful history-replacement boundary; narrow typed injected-context discriminator/projection; existing Tools UI reuse; focused runtime/app-server/frontend tests
  base_commit: `990bda046cb94e1595fe899ab6d3e43dc08bb587`
  status: pm_rework_requested
  design_intent: For a legacy thread that predates typed Initialization Tools, its first successful Compact after upgrade captures that Compact's real effective ordinary-turn tool surface as a truthful, explicitly labeled Compact-time display/audit snapshot. Existing initialization snapshots win; later Compacts preserve the first capture without recomputing or updating it.
  current_problem_model: `/telebot` was created before the feature and no rollout or prior compact contains an Initialization Tools source fact, so the existing preservation logic has nothing to retain. The durable success boundary is after `replace_compacted_history(...).await?`; the Compact provider request intentionally uses `tools=[]` and therefore cannot supply the capture. The implementation must carry the ordinary turn's authoritative effective tool specs, including connector/skill eligibility, through manual, pre-turn and mid-turn Compact paths to that success boundary.
  invariants: backfill only after successful Compact; existing `InitializationTools` or prior `CompactionTools` prevents another capture; first captured id/payload remains stable across later Compact/reload; specs come from the same authoritative effective assembly used by the ordinary turn; item is display-only and excluded from ResponseItem, provider/model context, compact prompt and token accounting; failed/cancelled Compact leaves no snapshot.
  prohibited_paths: no use of Compact request `tools=[]`; no second tool discovery/eligibility implementation; no title/raw-marker inference; no renderer or `thread/read` fake; no mutation of historical rollout files; no pre-success persisted side effect; no extra state machine or persisted flag when presence of the typed canonical item is sufficient.
  regression_matrix: legacy manual/pre-turn/mid-turn or automatic Compact success; failed/cancelled Compact; existing initialization snapshot; existing compaction snapshot; repeated Compact id/payload stability; empty/full function/custom/namespace surfaces including connector/skills eligibility; live/cold/reload projection; model-context and token-accounting exclusion.
  next_action: Owner must answer and, if needed, fix two PM acceptance findings: first `built_tools` now runs before context recording/session-start hooks and its result is reused for first sampling, so prove those steps cannot change eligibility or invalidate/rebuild afterward without changing ordinary sampling semantics; manual Compact currently returns early when capture-only `built_tools` fails, so preserve prior Compact liveness by decoupling capture failure unless there is evidence that termination is required. Reuse the fixed reviewer and rerun affected tests/build before delivering an updated commit.
  validation: Owner completed implementation and fixed reviewer returned Pass. The first review found a high-risk stale-surface case when accepted pending connector mentions arrived; owner invalidated the prebuilt cache and rebuilds from full `sampling_request_input`, then reviewer passed follow-ups. Reported passes: thread-service compaction tool and initialization-suppression/empty-provider-tool focused tests; app-server initialization/pruning tests including repeated first-id/payload preservation; root-worker conversation/thread/component 486/486; app-server schema generation and fixture 1/1; scoped rustfmt; diff check; debug app-server build. Full workspace fmt remains blocked by pre-existing unrelated format differences. PM inspection of `518c29a57` found two unresolved semantic risks: pre-hook first-sampling tool reuse and capture assembly failure terminating manual Compact. Merge is paused pending owner evidence/fix and reviewer reapproval.
  commit: `518c29a57bdfbd387c8e0c733d0de3405e20e9d0`

- id: init-context-effective-tools-block
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/sidebar-shared-index`
  task_type: runtime_context_transparency_feature
  depends_on: canonical `9b8a386f1f8c4b7d8ac2b03561f6fdc3340d906b`; authoritative per-turn tool assembly
  files: initial-context assembly and effective tool-definition projection, plus focused context/provider tests
  base_commit: `9b8a386f1f8c4b7d8ac2b03561f6fdc3340d906b`
  status: installed_effective
  design_intent: Show a one-time initialization-time Tools snapshot in the client as a typed display/audit fact only. The user explicitly clarified that the Tools text must not be injected into model-visible init context or provider input, and therefore it must show the complete tool schemas without model-token budgeting, truncation or summary.
  current_problem_model: The first implementation persisted `InitContextSnapshot.tools_section` and built a developer ResponseItem, so the snapshot was displayed but also entered model-visible context. The correct boundary is a typed display-only event/item derived from init-time tool assembly, durable for reload without contributing to prompt history.
  invariants: the block truthfully identifies itself as the initialization-time snapshot and preserves complete ToolSpec schemas in deterministic order; later input/skills/connectors do not rewrite it; provider/model input bytes and `Prompt.tools` remain unchanged; no Tools display text enters ResponseItem/model history/compact context/token accounting; secrets and runtime-only metadata are not exposed; reload reproduces the display fact.
  prohibited_paths: no hard-coded tool inventory; no second discovery/eligibility implementation; no renderer-only fake display; no ResponseItem/developer-message injection; no `InitContextSnapshot.tools_section` model-context carry; no raw marker parsing; no schema truncation, parameter summary, omitted footer or model-token budget; no leaking credentials, headers or internal server metadata.
  regression_matrix: native-only; external-tool surface; dynamic/MCP tools; disabled/ineligible tools; deterministic ordering; empty set; duplicate/colliding names; long descriptions/schema bounds; reload/resume/model switch if init context is rebuilt; provider tool payload unchanged.
  next_action: None; Compact durability, virtual-list reachability and structured per-tool UI are installed and accepted.
  validation: Installed release `sha256:03670202390d11ad111e7bb514b438a80ccb46670dc2f693e3674260c0ad904d` exposed the semantic mismatch. Rework removes `InitContextSnapshot.tools_section`, all developer ResponseItem/ordinary/compact carry, and the bounded summary module. Initialization now emits complete pretty-serialized authoritative ToolSpec JSON only as a typed display/persisted InjectedContext item; empty is `[]`, assembly failure omits the item, ordinary/compact/resume do not recompute. Tests compare persisted JSON structurally with authoritative specs and assert initial model ResponseItems and compact replacement exclude the payload. Fixed reviewer passed design and all follow-up rounds. Four focused thread-service tests, app-server injected-context lib 30/30, frontend conversation 94/94, debug app-server build, production renderer build, scoped format/Prettier and diff checks passed. Broad thread-service has an unrelated stack-overflow test; one broad app-server fork fixture is blocked by an existing duplicate agent-path collision before the changed assertion. Complete Capsule `sha256:66ddcbbf73d4ad6bf096a4bc486c2877127291ddd0c21f361392010c274bfd0f` from canonical `fd0480e90f859408636aa2cb94ecb24e077170a4` became active through restart request `call_8481ef67aee2440fa2320c579e046989` with `committed_active`. Installed Electron acceptance created fresh thread `01a15cc8-d37a-7541-b3e4-17863d5b29a2`: `thread/read` returned exactly one `Initialization Tools` InjectedContext containing parseable 502,449-character JSON with 57 complete ToolSpecs and representative nested schema/required fields. The rollout contains that snapshot only as `EventMsg::ItemCompleted`; both ResponseItems and TurnContext contain no title, payload or `tools_section`. Reload preserved byte-identical content with SHA-256 `74076a928c6d02c29651645f63d7ef0d1cd4a51da31d767180efc953a9e9d8e1`; Electron console remained at zero errors and warnings. User-reported Compact loss reopened the slice. Commit `b5dced51a` added the minimal optional typed `InitializationTools` discriminator, preserved the earliest canonical item across live/cold/multiple Compact projections, and added ordered per-tool cards with recursive collapsible highlighted JSON and malformed fallback. Installed release `673c9c6d…` proved backend retention but exposed virtual-list bottom-follow making the preserved first cell unreachable without wheel intent. Follow-up `990bda046` corrected internal-versus-external scroll provenance in four frontend files; focused frontend 501/501, browser regression 1/1, production build, formatting and diff checks passed, and the fixed reviewer returned final Pass. Final Capsule `sha256:b82ef0b07943e51bcb7a9eb8d9b3ce78ee9343571d820ac82cebbdf691d82ee8` from canonical `990bda046cb94e1595fe899ab6d3e43dc08bb587` became active through restart `call_e9e4b70d2b4445c2add9d8f21022465c` with `committed_active`. Installed thread `01a15d1a-6da7-7b13-b2be-e8f99edfbfb9` completed a real manual Compact. After reload, programmatic no-wheel scroll from bottom to top remained at `scrollTop=0` after 1.2 seconds, the canonical Tools cell was visible, outer expansion produced exactly 57 default-collapsed tool buttons, expanding `spawn_agent` exposed nested JSON disclosure buttons and key/string/boolean highlight tokens, and console remained at zero errors/warnings. Rollout contains one typed display event and zero Tools content in ResponseItems or TurnContext.
  commit: initial owner `3c8db279b`; initial canonical merge `99b2df0c0706e166bc2ef7ce5f3be90c29502202`; display-only fix owner `09c5035541f0e9034b2c7d27223a97b6fcbfeee9`; canonical display-only merge `fd0480e90f859408636aa2cb94ecb24e077170a4`; Compact/UI `b5dced51af2aa3ba6e2c58e55ff176c0bbbee642`; virtual-list reachability `990bda046cb94e1595fe899ab6d3e43dc08bb587`

- id: imagegen-conversation-inline-rendering
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `perf/thread-list-live-overlay-concurrency`
  task_type: cross_layer_ui_feature
  depends_on: canonical `9b8a386f1f8c4b7d8ac2b03561f6fdc3340d906b`; installed native `image_gen.imagegen`
  files: native ImageGen typed completion/display event mapping, ThreadItem protocol only if existing content blocks are insufficient, conversation renderer and focused live/reload tests
  base_commit: `9b8a386f1f8c4b7d8ac2b03561f6fdc3340d906b`
  status: installed_effective
  design_intent: A successful generated image appears inline at its causal location in the conversation, with visible generation/tool provenance and the same result after reload. Prefer the smallest existing typed image/content-block path; add a new ThreadItem variant only if the current protocol cannot faithfully carry the generated-image fact.
  current_problem_model: The native tool returns a typed inline image plus a best-effort saved artifact, and the model can see the attachment, but the installed conversation UI showed only the assistant's filesystem link. The missing link may be backend EventMsg-to-ThreadItem projection, protocol transport, or renderer coverage.
  invariants: generated bytes/path never enter ad-hoc marker parsing; live and persisted replay use the same typed fact; failed generation is not rendered as success; artifact-save failure may still render the successful inline image; ordinary assistant image attachments and tool-call audit remain unchanged.
  prohibited_paths: no local-file Markdown workaround; no renderer parsing of raw tool JSON or assistant envelopes; no display-only ephemeral state that disappears on reload; no new item/schema if an existing typed image content block is sufficient; no unrelated conversation redesign.
  regression_matrix: live success; reload/restored success; generation failure; successful inline image with artifact-save failure; malformed/missing image payload; ordering beside tool call and assistant follow-up; existing user/assistant image attachments.
  next_action: None; production behavior is installed and the test-only hardening is merged.
  validation: Owner chose the existing typed tool-result item rather than a new item variant: optional `imageUrl` flows through EventMsg -> ThreadItem -> conversation normalization and persisted replay. Fixed reviewer approved after two rounds. Canonical schema exporter, schema fixtures 2/2, thread-history image replay, root-worker conversation suite, debug app-server build and production renderer build passed. PM installed release `sha256:03670202390d11ad111e7bb514b438a80ccb46670dc2f693e3674260c0ad904d`. Real ImageGen call `call_a893f5d230624d88be9790a982adb059` produced a durable ThreadItem with a PNG data URL and saved path. The initial whole-document `document.images=0` check was a virtual-list false negative. PM independently scanned the virtual scroll; at scrollTop 15500 the row mounted a visible `<img>` with class `attachment-image image-zoom-trigger`, alt `call_a893f5d230624d88be9790a982adb059.png`, data URL source, natural size 1254x1254 and zero console errors. Owner added component-level URL-backed/path-backed DOM tests; fixed reviewer approved after removing attribute-order-dependent assertions. Combined component/conversation tests passed 152/152, production renderer build and diff check passed.
  commit: production owner `5a2860ef6`; canonical production merge `3e6d91739e0c9bf3f1a1c3a273510d920a490391`; test hardening `218188e29`; canonical test merge `ce58958b972ef66ddcbaef627e2808cfe5f14c09`

- id: provider-attempt-first-event-telemetry
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/sidebar-shared-index`
  task_type: backend_observability
  depends_on: canonical `446f3b7caa0c8f1292407ee600831c2778d181ce`; installed ImageGen model-service attempt boundary
  files: existing model-service/transport tracing or OTEL attempt boundary and focused tests as proven by design audit
  base_commit: `446f3b7caa0c8f1292407ee600831c2778d181ce`
  status: installed_effective
  design_intent: Add narrow, anonymous per-attempt timing and transition evidence that distinguishes local request preparation, provider/queue first-event wait, retry/backoff, WebSocket reconnect and HTTP fallback without changing any transport or recovery behavior.
  current_problem_model: `/self` and other small threads show occasional 46–317 second first-event delays while local task-start to turn-context and renderer event-to-DOM costs are tens of milliseconds. Existing rollout evidence cannot distinguish provider queueing from WebSocket retry/fallback because it lacks attempt-level timing and transport transition facts.
  invariants: retryable failures keep existing automatic recovery; WebSocket, `previous_response_id`, retry counts/backoff, fallback and cancellation semantics remain unchanged; telemetry never enters model-visible context or changes request payloads.
  prohibited_paths: no prompt, tool arguments, headers, auth, cookies, URL query, response body or secret logging; no transport-policy changes; no new durable state machine or rollout schema without proof that existing telemetry cannot express the required facts.
  regression_matrix: WebSocket and HTTP success; first event timing; pre-send failure; retry/backoff; WS-to-HTTP fallback; cancellation; full versus suffix input; correlation isolation; connection reuse when observable; field-redaction assertions.
  next_action: None; installed delivery is complete. Use future naturally occurring latency spikes to compare the new trace-safe request/attempt timing and transition events.
  validation: Prior read-only latency audit established the measurement need and ruled out renderer time as the dominant delay, but could not attribute provider/transport first-event stalls. Fixed reviewer approved the corrected design after requiring per-send WS correlation and non-nested compact lifecycle. The first code review rejected the implementation for nine timing/correlation/lifecycle correctness issues; owner reworked it through five review rounds using owned guards and orthogonal instrumentation. Final and validation-sanity reviews report no P0/P1 and no sensitive fields. Owner validation passed model-service lib 184 tests, two focused WebSocket suites 21 tests, thread-service retry_backoff 3 tests, debug app-server build and diff check. PM inspected the 17-file diff, accepted the cross-boundary necessity, merged through Git, and repeated canonical model-service 184 tests plus retry_backoff 3 tests successfully. Complete Capsule build produced `sha256:0fb1012b5bdfa5ef133b42a7db0c33bec1a9926d50242f8f8e407b095f4dfeae`; restart request `call_cee4e88a28724ef9b162a211a2b58455` completed `committed_active`. Launcher externalCurrent, selected and activeLaunch all point to the new release and running payload. Self-debug attached to the exact installed Electron renderer, confirmed the release URL and Electron 37.10.3, and found zero console errors. Workspace/package fmt checks were blocked by pre-existing baseline/config issues; formatter-created unrelated churn was restored.
  commit: owner `5439b1a8828a0574da72f0183e113f16c8b2646c`; canonical merge `9b8a386f1f8c4b7d8ac2b03561f6fdc3340d906b`

- id: imagegen-skill-tool-capability-mismatch
  owner: /self/owner_dev_3
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `perf/thread-list-live-overlay-concurrency`
  task_type: runtime_tool_capability_bug
  depends_on: canonical `f7436210709939d5e3ef38567ae4c6500e20ce09`; current rustponsesapi/Codex-auth provider capability contract
  files: native image_gen tool spec/handler, existing provider/auth and Images API integration, existing typed image result/history path, focused tests as proven by behavior audit
  base_commit: `f7436210709939d5e3ef38567ae4c6500e20ce09`
  status: installed_effective
  design_intent: Implement image generation as a first-class Morpheus native tool using existing runtime boundaries, while matching the official image-generation product behavior and API protocol. Do not import or recreate the official generic extension framework, and never force the unsupported hosted Responses tool onto rustponsesapi.
  current_problem_model: Official Codex does not restore the hosted Responses tool for ChatGPT auth. Its current implementation installs a namespaced standalone `image_gen.imagegen` extension whose Images client reuses the same authenticated first-party provider, sending ChatGPT requests to `/backend-api/codex/images/generations|edits` with turn/originator metadata; API-key auth uses `/v1/images/...`. The main Responses request contains the namespaced extension tool and omits hosted `image_generation`. Morpheus has a general ExtensionRegistry but only installs file-subscription, never merged the upstream standalone image tranche, and independently disabled the unsupported hosted route in `03938241d9`. The bundled Skill therefore remained while both execution paths were unavailable. The existing `ProviderCapabilities.image_generation` meaning is hosted-route-specific in Morpheus and must not be reused as the standalone availability gate.
  next_action: None; installed delivery and non-billing wire verification are complete.
  validation: Read-only comparison against official upstream confirmed ChatGPT uses `/backend-api/codex/images/...` with the same auth provider and namespaced tool, while API-key uses `/v1/images/...`. Official standalone eligibility is `is_openai || requires_openai_auth || uses_openai_actor_authorization`. Commit A stabilized opaque thread image attachment identities. The first Commit B draft was rejected for ImageGeneration-specific durability/cold reconciliation and was reduced; its first submitted version was then rejected for omitting artifact save parity and replacing the official schema. Additive fix `755f65f07` restored official `referenced_image_paths` and recent-N max-5 schema, sandboxed path-backed edits, strict recent-N window behavior, 32 MiB limits and best-effort artifact saving while preserving completed inline output on save failure. Fixed reviewer approved after closing API migration, eligibility, multipart, filesystem containment/symlink and size-limit findings. Canonical Images client tests and debug app-server build passed. Complete Capsule build produced `sha256:3dec2c64383b41e4955093055c2ba9c7c0b24f137fb99626f22be2fe6da7597b`; restart request `call_57700c2bf86248b89fc62b6af4a106fa` completed `committed_active`. Launcher externalCurrent, selected and activeLaunch all point to the new release and entrypoint. Self-debug attached to its Electron renderer with zero console errors. The current installed turn's real tool surface contains `image_gen.imagegen` with the official selector schema and contains no hosted `image_generation`. No billed image request was sent.
  commit: Commit A owner `1bcb354447cbcaa00d789bf26a7ee2214bce9f5d`; Commit B `d12145728`; parity fix `755f65f07`; canonical merge `446f3b7caa0c8f1292407ee600831c2778d181ce`.

- id: terminal-stream-remount-focus-loss
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `perf/terminal-focus-avoid-thread-read`
  task_type: frontend_electron_correctness_bugfix
  depends_on: canonical `f7436210709939d5e3ef38567ae4c6500e20ce09`; existing Terminal session/list fallback and command notification contracts
  files: Terminal panel xterm lifecycle, Electron fallback refresh scheduling, and direct tests as proven by diagnosis
  base_commit: `f7436210709939d5e3ef38567ae4c6500e20ce09`
  status: installed_effective
  design_intent: Keep one xterm instance mounted while a command runs, apply output incrementally exactly once, and preserve the user's current composer focus unless an existing explicit Terminal-focus action requests focus.
  current_problem_model: Each output delta triggers append/write, but the read-only running-session fallback also requests `terminal/session/list`; its completion returns a growing full snapshot. That snapshot changes `replayBase64`, which is a TerminalPanel mount-effect dependency, so xterm is disposed, recreated, opened and replayed repeatedly. The focused DOM node disappears during remount, causing focus loss; `open()` itself does not focus.
  invariants: command bytes render exactly once and in order; one xterm instance survives ordinary streaming; snapshots are bootstrap/gap-reconciliation facts rather than per-delta render input; thread/session isolation holds; reload and real reconciliation recover complete output; explicit Terminal focus tokens retain current semantics; ordinary output never steals composer focus.
  prohibited_paths: no per-delta full snapshot replay; no keying/remounting xterm to refresh output; no blanket `terminal.focus()` or focus-restoration polling; no weakening command notification routing or dropping fallback recovery; no new durable state machine.
  regression_matrix: live incremental output; growing fallback snapshots; duplicate/out-of-order notification handling; reload/bootstrap; detected output gap reconciliation; command exit; multiple threads/sessions; composer focus during streaming; explicit focus action; focused frontend/Electron tests and production renderer build.
  next_action: None; installed delivery and real Electron acceptance are complete.
  validation: Read-only diagnosis traced focus loss to xterm remount caused by `replayBase64` churn. The mounted xterm now receives only incremental writes deduplicated by `lastSequence`; snapshot/replay/capability changes no longer remount it, while a leading snapshot or detected gap resets and replays through the same instance. A 1 MiB bounded pending tail covers the dynamic-mount window. Electron fallback refresh is per-thread immediate-first, single-flight, 250 ms cooldown with one trailing refresh, and completion cancels only when that thread has no other fallback. Fixed reviewer completed four implementation rounds plus a test-only review and returned P0/P1/P2=0. Owner validation passed Electron Terminal 51/51, TSX helper and TerminalPanel 28/28, production renderer build, syntax, Prettier and diff checks. PM accepted the seven-file design, merged through Git, and repeated both canonical suites successfully at 51/51 and 28/28. Complete Capsule build produced `sha256:09c579e32495e4ed2ac35fa5114f45ebde30e3fe02c2f0787b7b71b71f58519b`; restart request `call_ce24b7f722734c64b3214fc0e2392811` completed `committed_active`. Launcher control state proves externalCurrent, selected and activeLaunch all point to the new release, with prior release retained as externalPrevious. Self-debug attached to the installed Electron 37.10.3 renderer, found zero console errors, then generated ten delayed shell output chunks while focusing the conversation composer: the marked `.xterm` node was never removed, exactly one xterm remained connected, and active focus remained on `textarea.composer-input`. The temporary shell was terminated after acceptance.
  commit: owner `05f015e3297527a953b2cac5a4a025d4a4049f16`; canonical merge `34ca091c7f117ef2bd5414ba7f02f6e659e84e67`

- id: composer-successful-send-draft-residue
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/sidebar-shared-index`
  task_type: frontend_correctness_bugfix
  depends_on: canonical `f230b2e8c806a64e59eef6942305824eb1c725ec`; installed release `sha256:dab254e4a131d33101176806cb283c20dad6c61071341eeae4552343e6a359da`
  files: composer draft/submission flow and direct tests
  base_commit: `f230b2e8c806a64e59eef6942305824eb1c725ec`
  status: installed_effective
  design_intent: A confirmed successful send must consume exactly the submitted draft while preserving genuine new edits made during the in-flight request.
  current_problem_model: The successful consume path currently clears only when the current per-thread draft is the exact same object reference as the submitted draft. Any equivalent reference replacement during the request can leave the already-sent content visible; unconditional optimistic clearing would instead risk deleting new user input.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Installed self-debug attached to the real Electron renderer on CDP 9222 and found no console errors. Source inspection and owner regression proved the post-send strict-reference guard allowed an equivalent draft object replacement to leave accepted content visible. Owner added a conditional ordered-prefix consume across text, skills and images: equivalent drafts clear, safe appended content remains, any mismatched edit remains intact, and only removed current images are revoked. Composer draft/send-flow tests passed 22/22, Panels/IME tests passed 34/34, production build and diff check passed. The fixed reviewer personally reviewed without delegation and returned Pass. Canonical combined renderer/Electron/Rust regression and complete Capsule build passed. Release `sha256:10116d911a10a88101b24b06ddf67fe82ebfcbf0bc2d4341e8dc19c2e7083b66` from source `f7436210709939d5e3ef38567ae4c6500e20ce09` is active through activation `299a5cdb-164c-4048-b3dd-db618b937eae`, request `call_f0abab3cace04b0281256c456d7e7804`, with intent `consumed` and outcome `completed / committed_active`. Self-debug reattached to the installed renderer, confirmed the new release URL, an enabled empty composer and zero console errors; backend-free IPC substitution is prohibited by the immutable preload API, so no synthetic conversation message was injected.
  commit: owner and canonical `f74362107`

- id: conversation-selection-targeted-cleanup
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/sidebar-shared-index`
  task_type: frontend_performance
  depends_on: canonical `46e62199ec0b666d94d50022787a9556143fb1d8`
  files: `ConversationVirtualList.tsx` and direct tests
  base_commit: `46e62199ec0b666d94d50022787a9556143fb1d8`
  status: installed_effective
  design_intent: Stop building an entry-ID Set for every conversation cell on every streaming update; validate only actual selected entries while preserving all cleanup behavior.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Prior audit measured the current two-level index at approximately 0.304 ms for 1,000x10, 1.502 ms for 5,000x10 and 2.616 ms for 1,000x100 per cells update. Owner retained cell-level cleanup but now visits entries only for selected cells and clones state lazily on invalidation; 1,000 cells changed from 1,000 entry reads for both empty and two-selection cases to 0 and 2 reads. Conversation tests passed 57/57, production build and diff check passed. The fixed reviewer personally reviewed without delegation and returned Pass. Canonical combined validation and complete Capsule build passed; release `sha256:10116d911a10a88101b24b06ddf67fe82ebfcbf0bc2d4341e8dc19c2e7083b66` from source `f7436210709939d5e3ef38567ae4c6500e20ce09` is installed and running.
  commit: owner and canonical `4f006691d`

- id: terminal-relevant-notification-filter
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `perf/terminal-focus-avoid-thread-read`
  task_type: electron_performance
  depends_on: canonical `46e62199ec0b666d94d50022787a9556143fb1d8`
  files: Electron Terminal notification routing and direct tests
  base_commit: `46e62199ec0b666d94d50022787a9556143fb1d8`
  status: installed_effective
  design_intent: Prevent unrelated app-server notifications from traversing or queueing in every Terminal panel without changing renderer broadcast, restart handling or command output caching.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Prior audit proved all app-server notifications currently enter Terminal routing even though only command execution methods and commandExecution item events are consumed. Owner added a pure typed allowlist and preserved cache-before-filter plus the unfiltered app-server listener; unrelated notifications now cause zero Terminal panel traversals and zero queue entries, while all six relevant command notification forms retain the original P-panel route. Focused Terminal/lifecycle/restart tests, syntax checks and diff check passed. The fixed reviewer personally reviewed without delegation and returned Pass. Canonical combined validation and complete Capsule build passed; release `sha256:10116d911a10a88101b24b06ddf67fe82ebfcbf0bc2d4341e8dc19c2e7083b66` from source `f7436210709939d5e3ef38567ae4c6500e20ce09` is installed and running.
  commit: owner `c0f9ea0be77baa00cc02a869b71518e9e856a42b`; canonical merge `6edb1411e86ffb859eb8e77c804c6fe381286f8d`

- id: mcp-refresh-bounded-planning
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `perf/thread-list-live-overlay-concurrency`
  task_type: rust_backend_performance
  depends_on: canonical `46e62199ec0b666d94d50022787a9556143fb1d8`
  files: `codex-rs/app-server/src/mcp_refresh.rs` and direct tests
  base_commit: `46e62199ec0b666d94d50022787a9556143fb1d8`
  status: installed_effective
  design_intent: Run side-effect-free per-thread MCP refresh planning with bounded ordered concurrency while preserving strict atomic planning and serial submission ordering.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Prior audit traced snapshot, config-layer loading and MCP server planning as completely serial across all live threads. Owner introduced ordered `buffered(8)` planning while retaining all warning and command submission work in serial input order. Strict mode still collects all plans and submits nothing if any plan fails, returning the input-order first error; best-effort still attempts every thread. A 100-thread 5 ms delayed synthetic fixture improved from 851.25 ms to 142.38 ms, about 6.0x, with observed maximum concurrency 8. Focused tests, single-file rustfmt check, debug app-server build and diff check passed. The fixed reviewer personally reviewed all production, formatting and test additions without delegation and returned Pass. Canonical combined validation and complete Capsule build passed; release `sha256:10116d911a10a88101b24b06ddf67fe82ebfcbf0bc2d4341e8dc19c2e7083b66` from source `f7436210709939d5e3ef38567ae4c6500e20ce09` is installed and running.
  commit: owner `1f295c5d0ec0bb9870136f26a6721bc0dcfd9a1f`; canonical merge `f230b2e8c806a64e59eef6942305824eb1c725ec`

- id: selected-session-ancestry-single-index
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/sidebar-shared-index`
  task_type: frontend_performance
  depends_on: canonical `a51adebf11870eedb9e0296870e28114acfaf474`
  files: `apps/root-worker-prototype/src/App.tsx`, `src/lib/thread.ts`, direct tests
  base_commit: `a51adebf11870eedb9e0296870e28114acfaf474`
  status: installed_effective
  design_intent: Replace per-thread rebuilding of the full ancestry map with one invocation-local index for selected-root and session-membership derivation, while preserving all existing ancestry edge-case semantics.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Audit measured approximately 0.38/7.12/26.81/98.09 ms at 100/500/1000/2000 threads and proved the current derivation rebuilds the full map once per candidate. Owner implemented one invocation-local index plus root memo/path compression while preserving missing-parent, duplicate last-record, fallback and input-order behavior. Same-process deep-chain benchmark improved 100/500/1000/2000 from 0.353/7.724/31.772/129.594 ms to 0.020/0.072/0.152/0.251 ms. Focused tests passed 324/324, production build and diff check passed. The fixed reviewer found that the first version had not fully removed O(N²); the owner fixed it, added deep-chain instrumentation, and the same reviewer returned Pass. Canonical combined frontend validation and complete Capsule build passed; release `sha256:dab254e4a131d33101176806cb283c20dad6c61071341eeae4552343e6a359da` from source `46e62199ec0b666d94d50022787a9556143fb1d8` is active through activation `41cffac8-993f-4df8-b867-636c6b7d94ab`, request `call_671e6765a68346e0892277953c5c4ce0`, with intent `consumed` and outcome `completed / committed_active`.
  commit: owner `4e061e1c06e7be06410c45cb53b60c2ee07b6067`; canonical merge `7bfe967d53cc9292f7df39f6b74eddb7049520e9`

- id: bootstrap-skip-redundant-recovery-list
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `perf/terminal-focus-avoid-thread-read`
  task_type: electron_runtime_performance
  depends_on: canonical `a51adebf11870eedb9e0296870e28114acfaf474`
  files: Electron bootstrap recovery orchestrator, main wiring and direct tests
  base_commit: `a51adebf11870eedb9e0296870e28114acfaf474`
  status: installed_effective
  design_intent: Ordinary bootstrap with no typed durable recovery performs one metadata thread/list and no recovery fanout; real recovery retains the existing two-stage discovery, retry and liveness behavior.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Audit proved every bootstrap currently performs a second full paginated thread/list even when recoverPending yields no durable recovery, while main already has the typed recovery gate needed to distinguish the paths. Owner implemented a unified durable/pending/retryable gate: ordinary bootstrap now performs one list and no fanout/schedule, while real recovery retains two lists, two fanouts and existing retries. Six focused recovery/lifecycle/client suites, six-file syntax checks and diff check passed. The fixed reviewer personally reviewed without delegation and returned Pass. Canonical combined Electron validation and complete Capsule build passed; release `sha256:dab254e4a131d33101176806cb283c20dad6c61071341eeae4552343e6a359da` from source `46e62199ec0b666d94d50022787a9556143fb1d8` is active through activation `41cffac8-993f-4df8-b867-636c6b7d94ab`, request `call_671e6765a68346e0892277953c5c4ce0`, with intent `consumed` and outcome `completed / committed_active`.
  commit: owner and canonical `cd046d4777c91e367f268d5c013a19dc293e2f83`

- id: thread-list-page-scoped-agent-directory
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `perf/thread-list-live-overlay-concurrency`
  task_type: rust_backend_performance
  depends_on: canonical `a51adebf11870eedb9e0296870e28114acfaf474`
  files: thread-service-api agent directory request, thread-service control implementation, app-server listing integration and direct tests
  base_commit: `a51adebf11870eedb9e0296870e28114acfaf474`
  status: installed_effective
  design_intent: Resolve copied agent-directory facts for only the current thread/list page through a narrow provider-neutral exact-ID query instead of scanning the global persisted directory.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Audit traced a P-row thread/list page through global `/` directory enumeration, 1000-row state DB pagination and candidate lifecycle/history fallback, making cost depend on total stored threads T rather than page size P. Owner added a narrow copied-facts batch contract using ordered `buffered(8)` exact reads, one durable unavailable-set load, and external-live then native then persisted precedence. Counter tests prove 20 missing IDs cause 20 exact reads and zero global scans; an external live hit causes zero DB reads and zero global scans. Thread-service exact metadata tests, app-server listing tests, debug app-server build and diff check passed. Workspace-wide fmt remained blocked by unrelated existing formatting differences; changed lines were formatted and reviewed. The fixed reviewer found a P1 external-over-native precedence regression; the owner fixed it and the same reviewer passed all follow-up rounds. Canonical focused Rust tests, debug app-server build and complete Capsule build passed; release `sha256:dab254e4a131d33101176806cb283c20dad6c61071341eeae4552343e6a359da` from source `46e62199ec0b666d94d50022787a9556143fb1d8` is active through activation `41cffac8-993f-4df8-b867-636c6b7d94ab`, request `call_671e6765a68346e0892277953c5c4ce0`, with intent `consumed` and outcome `completed / committed_active`.
  commit: owner `080bda61da8a2ec78af65f9227e6299289584c6c`; canonical merge `46e62199ec0b666d94d50022787a9556143fb1d8`

- id: terminal-focus-without-full-thread-read
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `perf/terminal-focus-avoid-thread-read`
  task_type: electron_performance
  depends_on: canonical `cb98f8fec`; existing Terminal live-session and request-descriptor fallback contracts
  files: Electron Terminal focus path in `main.cjs`, `terminalPanel.cjs`, and focused tests
  base_commit: `cb98f8fec`
  status: installed_effective
  design_intent: Remove the unconditional full `thread/read(includeTurns: true)` from command focus while preserving live-session-first resolution and existing request-descriptor fallback.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Read-only audit proved every focus previously performed a full conversation snapshot before `terminal/session/list`. Owner removed the full read, retained live-session-first resolution plus validated running request fallback and output cache, and reported Terminal tests 43/43, syntax checks and diff checks passing. Fixed reviewer personally reviewed without delegation and returned Pass. Canonical combined Electron regression and Capsule packaging passed; release `sha256:c8120782baffa6dd1aaf778686feb5fa1b6bab014381d6c8a0aa6aa1a3a4dad5` from source `a51adebf11870eedb9e0296870e28114acfaf474` is active through activation `d3df0487-9563-49ba-bde2-e7d7fa7777b9`, request `call_4cf11e095fe242058c3d1cfff513c41e`, with intent `consumed` and outcome `completed / committed_active`.
  commit: owner `669a2d32beb026476d4dfdb7e7b943230278c040`; canonical merge `114dab0d1d3e743b2b887dbe6b05361c896881ee`

- id: thread-list-live-overlay-bounded-concurrency
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `perf/thread-list-live-overlay-concurrency`
  task_type: rust_backend_performance
  depends_on: canonical `cb98f8fec`; current ordered thread/list response and lifecycle reconcile/notification contract
  files: app-server thread processor `listing.rs` and direct tests/benchmark
  base_commit: `cb98f8fec`
  status: installed_effective
  design_intent: Collect side-effect-free live overlay facts with bounded concurrency, then apply state reconciliation and notifications in original row order. Do not widen provider traits or parallelize side effects.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Owner separated side-effect-free lifecycle/git fact collection into ordered `buffered(8)` work and retained all status mutation, state DB reconcile/write, notification and metadata projection in the original serial row loop. Focused listing tests passed 9/9 with one ignored manual benchmark; 100 synthetic rows improved from 339.26 ms serial to 45.18 ms bounded, about 7.5x. Debug app-server build, single-file formatting check and diff check passed. The fixed reviewer personally reviewed twice without delegation and returned Pass. Canonical focused tests, debug app-server build and Capsule packaging passed; release `sha256:c8120782baffa6dd1aaf778686feb5fa1b6bab014381d6c8a0aa6aa1a3a4dad5` from source `a51adebf11870eedb9e0296870e28114acfaf474` is active through activation `d3df0487-9563-49ba-bde2-e7d7fa7777b9`, request `call_4cf11e095fe242058c3d1cfff513c41e`, with intent `consumed` and outcome `completed / committed_active`.
  commit: owner `b8257903f45b0b2ed76b2024978563c21d7b7af7`; canonical merge `a51adebf11870eedb9e0296870e28114acfaf474`

- id: sidebar-single-index-build
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `perf/sidebar-shared-index`
  task_type: exclusive_frontend_performance
  depends_on: canonical `8c1de1911`; existing Sidebar tree output contract
  files: `apps/root-worker-prototype/src/lib/thread.ts`, corresponding tests and optional benchmark fixture
  base_commit: `8c1de1911`
  status: installed_effective
  design_intent: Replace per-root repeated full thread scans with one invocation-local index while preserving exact Sidebar grouping, ordering and output shape. Do not add caches, stores or persistent state.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Owner introduced one invocation-local thread/parent/root index while preserving grouping, sorting, duplicate/conflicting parent metadata and invalid graph behavior. Same-machine measurements improved 100/500/1000/2000-thread builds from approximately 0.58/3.79/14.61/45.94 ms to 0.24/0.56/1.02/2.26 ms. Focused tests passed 319/319, production build and diff checks passed. The fixed reviewer personally found a duplicate-ID compatibility regression; owner fixed it and the same reviewer returned Pass without delegation. Canonical focused tests, production build and Capsule packaging passed; release `sha256:c8120782baffa6dd1aaf778686feb5fa1b6bab014381d6c8a0aa6aa1a3a4dad5` from source `a51adebf11870eedb9e0296870e28114acfaf474` is active through activation `d3df0487-9563-49ba-bde2-e7d7fa7777b9`, request `call_4cf11e095fe242058c3d1cfff513c41e`, with intent `consumed` and outcome `completed / committed_active`.
  commit: owner `f2722af56a70c61c9414925b65908aa5a8e13b56`; canonical merge `274ab8c823a5ed89a1fb4157cad9d21129e961bf`

- id: restart-recovery-obsolete-path-cleanup
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: `main`
  task_type: exclusive_code_health_refactor
  depends_on: canonical `b7e3a3275dd4ca591fa86f2654a295d3fc6431d6`; installed release `a9341aa5…`; final direct sealed participant recovery contract
  files: `apps/root-worker-prototype/electron/threadAutoResume.cjs`, `main.cjs`, and directly related tests/exports
  base_commit: `b7e3a3275dd4ca591fa86f2654a295d3fc6431d6`
  status: installed_effective
  design_intent: Remove or narrow the obsolete exact receipt/lifecycle participant fanout path left behind after production recovery was simplified to sealed interrupted participant direct delivery. Preserve generic auto-resume and the installed direct recovery behavior.
  next_action: None; installed delivery and runtime activation are complete.
  validation: Production call-graph audit proved the obsolete exact receipt/lifecycle fanout had no caller after direct sealed participant delivery became authoritative. Fixed reviewer passed with no blocking findings and confirmed removal of the legacy failure reason does not affect persisted intent classification. Owner focused tests, six-file syntax checks and diff checks passed. PM inspected the six-file commit and ran the adjacent five-suite Electron recovery/lifecycle/client combination successfully. The tranche removed 680 lines and added 59, for a net reduction of 621 lines, without adding schema, state or abstraction. Canonical combined Electron regression and Capsule packaging passed; release `sha256:c8120782baffa6dd1aaf778686feb5fa1b6bab014381d6c8a0aa6aa1a3a4dad5` from source `a51adebf11870eedb9e0296870e28114acfaf474` is active through activation `d3df0487-9563-49ba-bde2-e7d7fa7777b9`, request `call_4cf11e095fe242058c3d1cfff513c41e`, with intent `consumed` and outcome `completed / committed_active`.
  commit: `3e69e86715524e5b3749112f94e3c8594ea6d350`

- id: active-nonrequester-restart-recovery-regression
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/runtime-restart-host-recovery-capture`
  task_type: complex_runtime_liveness_bugfix
  depends_on: canonical `73d4d61799b78cb1f51074601b99cc46fad32839`; installed release `a9217161…`; existing durable interruption receipt, activation-proof and typed recovery user-turn contracts
  files: restart participant capture/receipt, startup reconciliation and provider-neutral thread reactivation/message submission as proven by diagnosis; focused Electron/thread-service/app-server tests
  base_commit: `73d4d61799b78cb1f51074601b99cc46fad32839`
  status: installed_effective
  design_intent: Restore the existing end-to-end restart recovery contract for every authoritative active non-requester thread using the smallest sufficient correction at the fact-capture or reconciliation boundary. The committed Launcher activation is already proven; do not alter exact activation/source-generation proof unless evidence shows it rejects a valid receipt.
  current_problem_model: Full restart request `call_ef4c6a2d2bef4e3e99391334d4ddd759` committed activation `461bee56-e410-49c0-98b2-ad52dea79617`, but installed authoritative `thread/read` for `/telebot` thread `01a0c7ae-efa9-7ae1-af27-5b2becb39b0c` shows turn `01a15781-4bcb-72f3-8bbb-f5e31bcb2b9a` persisted as `interrupted` with no following recovery `userMessage` or `clientRecovery`. The next turn `01a15785-5422-7790-bd6a-bce4467392fa` contains only the user's manual `继续` and is now active, explaining why the project aggregate currently says Active although automatic recovery failed. Root cause may be missing non-requester participant capture/receipt, receipt reconciliation that only services the requester, or typed message/reactivation failure.
  invariants: retryable restart interruption never becomes terminal Failed/Done; typed recovery input is durable, model-visible, reload-visible and occurrence-scoped exactly once; completed durable items and confirmed tool results remain; explicit cancel and typed non-retryable failures stay terminal; ambiguous external side effects enter durable Blocked/reconciliation instead of auto-replay; multi-thread isolation and exact activation/source-generation proof remain.
  prohibited_paths: no `/telebot`, provider, tool-name, UI-text or fixture special case; no client-only badge/message repair; no fabricated tool output or history mutation; no blanket resume of Done threads; no weakening activation proof; no new schema, broad registry or parallel state machine without evidence existing typed facts cannot represent the contract.
  regression_matrix: active non-requester model request; requester `/self`; safe active/idempotent tool auto-continuation; ambiguous external side effect to Blocked; explicit cancel; already completed thread; typed message exactly once; duplicate bootstrap/reload and cold replay; multi-thread isolation; committed, fallback and source-recovered proof outcomes; focused Electron/thread-service/app-server tests and non-release app-server build.
  next_action: None. Remove from Active Work on the next progress refresh.
  validation: Installed UI and preload authority agree that `/telebot` was Active only after manual continuation. Before that manual turn, the prior active turn was durably `interrupted`; there was no recovery item between it and manual `继续`. Launcher current/selected/active all pointed to `a9217161…`, pending selection and last failure were empty. Owner found the exact `RuntimeRestartInterrupted` receipt and valid committed proof, while the intent remained `awaiting_candidate` with no claim/consume and autoresume completed only for the requester. Root cause was the app-server tagged outcome wire emitting `thread_id`/`turn_id` while Electron accepted only camelCase, so the sealed prepare report could not be durably captured and downstream eligibility/reactivate/send never ran. The accepted fix normalizes either wire spelling into canonical camelCase at the existing boundary; no schema, state machine or proof relaxation was added. Fixed reviewer passed two rounds. Owner validation: Electron 189/189, focused app-server lifecycle test, thread-service compile/filter, debug app-server build and diff check. PM inspected the three-file diff, accepted the narrow design, merged conflict-free, and canonical Electron recovery suite passed 43/43; canonical Rust focused test exited 0.
  commit: owner chain `37eb5ea720d10afc306a8fec2acbb5fd66f17f90`, `12fa57ee7e`, `19bb02c6ef`, `8fe34e1534`, `142b75a77687683b42dceface88c194d230a1fb4`, `72753ef00186f86ae400d29c9b3a09fb350bd2f5`; final canonical merge `b7e3a3275dd4ca591fa86f2654a295d3fc6431d6`
  installed_followup_evidence: Earlier activations separately proved receipt capture, participant-first ordering and typed history passthrough, but production recovery still failed because the participant send path accumulated lifecycle/history gates beyond the requested contract. The final simplification treats each complete native `interrupted` entry in the sealed prepare report as direct authority to submit one ordinary recovery user message through the existing provider-neutral subscribe/send path; Launcher proof and current lifecycle/history are not participant send gates. Canonical Electron recovery/lifecycle/client tests, syntax checks and diff checks passed, and the complete Capsule build succeeded. Final request `call_92408802f0da4c39bd908d539e53c497` committed activation `e286fb2c-b7eb-4ab6-887f-cb2b8140288b`, installed release `a9341aa5…`, and reached `phase: consumed` with `outcomePhase: completed`. Controlled participant `/self/owner_dev` received the ordinary typed recovery user message for that exact occurrence once, automatically started a new turn without manual resend, and reported Active lifecycle. Requester `/self` also recovered normally.

- id: frontend-renderer-performance-tranche
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: `main`
  task_type: exclusive_frontend_performance
  depends_on: canonical `c0c6e6a30`; installed release `515a50c8…`; existing long-conversation renderer/search/virtualization protections
  files: one measured Root Worker renderer hotspot and its focused tests/benchmark or profiling fixture
  base_commit: `c0c6e6a30`
  status: installed_effective_performance_accepted
  design_intent: Improve a real user-visible frontend bottleneck with a measurement-first, one-change-at-a-time tranche. Establish repeatable input-to-paint or equivalent main-thread evidence, then apply the smallest optimization that removes proven repeated work or excessive rendering without weakening correctness.
  current_problem_model: The user reports obvious composer input lag in the current installed app. Browser DevTools and Device Toolbar opened during installed acceptance have been closed, and the lag persists. Authoritative page-level CDP baseline on the real long conversation used 20 fixed keystrokes: 20/20 produced a long task; input-to-first-rAF median was approximately 98–99 ms, range 94.6–113.7 ms and p95 approximately 112 ms. Conversation/RightPanel/Sidebar DOM mutations were zero while CPU samples concentrated in remark find/replace, micromark tokenize/write/consume and GFM autolink/table tokenization. The working model is that top-level draft updates rerender visible Conversation rows and repeat Markdown parsing even though reconciliation commits no Conversation DOM changes.
  invariants: visible item ordering/content and typed history semantics remain exact; live updates cannot be dropped or delayed beyond existing contracts; active commands, streaming, search, Compact boundaries, tab switching and reload remain correct; expanded audit detail stays exact; accessibility and user interaction remain unchanged.
  prohibited_paths: no optimization without baseline evidence; no deleting/truncating/hiding history; no memoization with stale dependency risk; no global polling slowdown; no broad rewrite, new state machine or unrelated UI redesign; no benchmark-only shortcut that bypasses production behavior.
  regression_matrix: measured baseline and identical after scenario; active streaming and command updates; long static conversation idle; search and Compact projection; tab switch/reload; collapsed and expanded tool/audit rows; focused frontend tests, production renderer build, changed-file formatting and diff check.
  next_action: Complete. Preserve the memo/callback contract and installed benchmark as the regression baseline for future Conversation changes.
  validation: Baseline on release `515a50c8…` showed 7 visible conversation rows, 176 Conversation DOM elements, 281 RightPanel elements and 133 Sidebar elements. All 20 fixed keystrokes produced long tasks; input-to-rAF1 median was approximately 98–99 ms, p95 approximately 112 ms and range 94.6–113.7 ms. CPU was dominated by remark transforms, micromark core tokenization/AST construction and GFM extension tokenization. Controlled-textarea input-to-microtask was only 0–0.1 ms, proving the cost was downstream render work. Fixed reviewer completed two rounds, closed custom comparator prop omissions, render-phase ref mutation and bypassable guard findings, then final PASS with zero findings. Final implementation uses default `React.memo` all-props `Object.is` shallow comparison, empty-dependency stable callback proxies and commit-phase `useLayoutEffect` ref updates. Conversation focused tests 54/54, production renderer build (407 modules, 1.77 s; only existing >500 kB chunk warning), changed-file Prettier and `git diff --check` passed. PM inspected the exact three-file diff and accepted the design. Normal restart request `call_ef4c6a2d2bef4e3e99391334d4ddd759` produced exact `committed_active`; installed release `a9217161…` has source commit `686513770` containing performance commit `b0ceefc0f`. Authoritative empty-composer after benchmark on the same `/self` long conversation used the same 20 ASCII keys at 120 ms intervals: input-to-rAF1 median 3.0 ms, p95 3.4 ms, max 3.4 ms, and zero long tasks. The leading CPU samples became idle/program/GC and sparse application work; the prior dominant Markdown/micromark/GFM chain disappeared from leading samples. Visible rows were 10 at start and 11 after because the live conversation advanced, versus 7 at baseline; despite the heavier visible load, median and p95 improved by approximately 97%. Cleanup selected all and deleted backward through raw CDP, confirmed composer value `""`, and sent no message.
  commit: `b0ceefc0f31535835ec228c7fb5d8cb1579f6dde`

## Installed Runtime Slice

- release: `sha256:b82ef0b07943e51bcb7a9eb8d9b3ce78ee9343571d820ac82cebbdf691d82ee8`
  source_commit: `990bda046cb94e1595fe899ab6d3e43dc08bb587`
  status: installed_effective
  launcher: current/selected/active agree; previous `sha256:673c9c6d02718db859b664f28f780ef51f9d9ac31ce174c9d7100bf74f1373b2`; pending selection empty
  validation: restart request `call_e9e4b70d2b4445c2add9d8f21022465c` committed active; self-debug attached to the exact artifact renderer with Electron 37.10.3 and zero console errors; real manual Compact, cold reload, stable top reachability, 57 per-tool blocks, nested JSON folding/highlighting and model-context isolation passed
  included_changes: ImageGen inline conversation rendering; complete display-only ToolSpec snapshot; Compact preservation; structured per-tool JSON UI; virtual-list external-scroll reachability

## Operational Notes

- The complete pre-cleanup progress snapshot is archived at [2026-10-20.md](pm-progress-archive/2026-10-20.md).
- Runtime delivery and Browser installed acceptance are complete.
- The performance tranche is complete. The active restart recovery bugfix is assigned to the fixed dev owner; no conflicting runtime owner is active.
- Browser DevTools used for acceptance is closed. CDP target inspection after cleanup showed only the main renderer and an empty Browser page.
- A scheduled safe disk cleanup on 2026-10-20 released approximately 131 GiB while preserving source, history, current/previous/Seed and referenced candidates.
